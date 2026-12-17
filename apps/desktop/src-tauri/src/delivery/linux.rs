//! Linux paste delivery: the clipboard (`linux_clipboard.rs`), the window in front and the paste
//! keys on X11 (`linux_x11.rs`), and the screen lock (logind). The rules are in
//! `linux_rules.rs`. On Wayland the keys are pressed through the RemoteDesktop portal
//! (`linux_wayland.rs`).
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};

use super::linux_clipboard::ClipboardOwner;
use super::linux_rules::{
    clipboard_targets, decide_paste, display_name, is_locked, keyboard_recovery, lock_session_path,
    parse_desktop_entry, paste_after_grant, paste_key, restore_on_unlock, session_kind,
    session_label, wait_for_restore, DesktopEntry, KeyboardRecovery, KeyboardStatus, LinuxStep,
    SessionKind, PASTE_AFTER_GRANT, PASTE_RESTORE_WAIT,
};
use super::linux_wayland::WaylandKeyboard;
use super::linux_x11;
use super::paste_keys::load_overrides;
use super::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, History,
    NotificationStatus, PasteInput, PermissionPane, Permissions,
};
use crate::store::CaptureKind;

/// One paste at a time, from the clipboard write through the keystroke.
static PASTE: Mutex<()> = Mutex::new(());

/// The paste lock, waiting at most `PASTE_LOCK_WAIT` for a paste in progress; `None` if it is
/// still held (the capture then stays copied).
fn lock_paste_briefly() -> Option<std::sync::MutexGuard<'static, ()>> {
    const PASTE_LOCK_WAIT: Duration = Duration::from_secs(1);
    let start = Instant::now();
    loop {
        match PASTE.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                if start.elapsed() >= PASTE_LOCK_WAIT {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

pub struct LinuxDelivery {
    overrides_file: PathBuf,
    dry_run: AtomicBool,
    /// Created on the first paste: the session may not be ready when the app starts. One owner
    /// serves the clipboard for the app's lifetime.
    owner: Mutex<Option<ClipboardOwner>>,
    /// On a Wayland session: the portal keyboard that presses the paste keys.
    keyboard: Option<Arc<WaylandKeyboard>>,
    /// Counts pastes: a capture waiting on a keyboard grant is only pasted while it is still
    /// the newest.
    generation: Arc<AtomicU64>,
}

impl LinuxDelivery {
    pub fn new(overrides_file: PathBuf) -> Self {
        LinuxDelivery {
            overrides_file,
            dry_run: AtomicBool::new(false),
            owner: Mutex::new(None),
            keyboard: None,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// On a Wayland session: the portal keyboard that presses the paste keys.
    pub fn with_keyboard(mut self, keyboard: Option<Arc<WaylandKeyboard>>) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// Debug only: write the clipboard but never press a key.
    pub fn set_dry_run(&self, on: bool) {
        self.dry_run.store(on, Ordering::SeqCst);
    }

    /// Presses the paste keys through the portal. Wayland can't say which app is in front, so
    /// the class is unknown (Ctrl+V unless `paste-keys.json` names the empty class). A failed
    /// press leaves the capture copied: it is on the clipboard already.
    fn press_wayland(&self, cap: &PasteInput) -> DeliveryResult {
        let Some(keyboard) = &self.keyboard else {
            return copied(CopyReason::NoKeyboard);
        };
        let key = paste_key("", cap.kind, &load_overrides(&self.overrides_file));
        // `paste` runs on a blocking thread (`spawn_blocking`), never inside an async task, so
        // blocking on the runtime here is allowed.
        match tauri::async_runtime::block_on(keyboard.press(key)) {
            Ok(()) => DeliveryResult {
                mode: DeliveryMode::Paste,
                result: DeliveryOutcome::Pasted,
                app: None,
                folder: None,
                message: None,
                reason: None,
                kind: None,
            },
            Err(_) => copied(CopyReason::NoKeyboard),
        }
    }

    fn write_clipboard(&self, session: SessionKind, cap: &PasteInput) -> anyhow::Result<()> {
        let targets = build_targets(cap)?;
        let mut owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if owner.is_none() {
            *owner = Some(ClipboardOwner::start(session).context("could not open the clipboard")?);
        }
        owner
            .as_ref()
            .ok_or_else(|| anyhow!("no clipboard"))?
            .set(targets)
            .context("could not write the capture to the clipboard")
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn current_session() -> SessionKind {
    session_kind(
        env("XDG_SESSION_TYPE").as_deref(),
        env("WAYLAND_DISPLAY").as_deref(),
        env("DISPLAY").as_deref(),
    )
}

fn absolute(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// The clipboard content for a capture. A photo offers its PNG (decoded and re-encoded once
/// from the agent JPEG; left out if that fails) and the JPEG, plus the file and its path; a
/// video or file offers the file and its path.
fn build_targets(cap: &PasteInput) -> anyhow::Result<Vec<(&'static str, Vec<u8>)>> {
    match cap.kind {
        CaptureKind::Photo => {
            let jpg = cap
                .agent_jpeg
                .as_deref()
                .ok_or_else(|| anyhow!("photo has no JPEG to copy"))?;
            let bytes = std::fs::read(jpg).with_context(|| format!("reading {}", jpg.display()))?;
            let png = png_from(&bytes);
            Ok(clipboard_targets(
                cap.kind,
                &absolute(jpg),
                png,
                Some(bytes),
            ))
        }
        CaptureKind::Video | CaptureKind::File => Ok(clipboard_targets(
            cap.kind,
            &absolute(&cap.original),
            None,
            None,
        )),
        CaptureKind::Screenshot => {
            anyhow::bail!("screenshots are copied by the screenshot session")
        }
        CaptureKind::Recording => {
            anyhow::bail!("recordings are copied by the recording session")
        }
    }
}

/// Serves recordings put on the clipboard as files; made on the first one, then kept for the
/// app's lifetime, like the paste delivery's owner. With it, the file it serves and the
/// owner's generation right after it took the clipboard: an unchanged generation means the
/// clipboard still holds that file.
static FILE_OWNER: Mutex<Option<(ClipboardOwner, Option<(PathBuf, i64)>)>> = Mutex::new(None);

/// Puts `path` on the clipboard as a file: `text/uri-list`, `x-special/gnome-copied-files` and
/// the path as text, so a file manager, a chat app or a terminal can paste it.
pub fn write_file_clipboard(path: &Path, history: History) -> anyhow::Result<()> {
    let path = absolute(path);
    let mut targets = super::linux_rules::file_clipboard_targets(&path);
    if history == History::Skip {
        targets.push(super::linux_rules::no_history_target());
    }
    let mut owner = FILE_OWNER.lock().unwrap_or_else(|e| e.into_inner());
    if owner.is_none() {
        *owner = Some((
            ClipboardOwner::start(current_session()).context("could not open the clipboard")?,
            None,
        ));
    }
    let (owner, last) = owner.as_mut().ok_or_else(|| anyhow!("no clipboard"))?;
    // A failed set leaves the owner serving what it served (its generation unchanged): the
    // file copied before stays remembered, still ours to clear.
    owner
        .set(targets)
        .context("could not put the recording on the clipboard")?;
    *last = Some((path, owner.generation()));
    Ok(())
}

/// Empties the clipboard if it still holds `path` as [`write_file_clipboard`] put it there
/// (nothing else was copied since); else leaves it alone.
pub fn clear_file_clipboard(path: &Path) -> anyhow::Result<()> {
    let path = absolute(path);
    let mut owner = FILE_OWNER.lock().unwrap_or_else(|e| e.into_inner());
    let Some((owner, last)) = owner.as_mut() else {
        return Ok(());
    };
    if last.as_ref() != Some(&(path, owner.generation())) {
        return Ok(());
    }
    *last = None;
    // No targets: owned, offering nothing.
    owner
        .set_targets(Vec::new())
        .context("could not clear the clipboard")
}

fn png_from(jpeg: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(jpeg).ok()?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn copied(reason: CopyReason) -> DeliveryResult {
    DeliveryResult {
        mode: DeliveryMode::Paste,
        result: DeliveryOutcome::Copied,
        app: None,
        folder: None,
        message: None,
        reason: Some(reason),
        kind: None,
    }
}

impl Delivery for LinuxDelivery {
    fn copy(&self, cap: &PasteInput) -> Result<(), String> {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        self.write_clipboard(current_session(), cap)
            .map_err(|e| format!("{e:#}"))
    }

    fn paste(&self, cap: &PasteInput) -> DeliveryResult {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let session = current_session();
        // The clipboard comes first: copying is the fallback for every path below.
        if let Err(e) = self.write_clipboard(session, cap) {
            return DeliveryResult::failed_os(DeliveryMode::Paste, format!("{e:#}"));
        }
        let dry_run = self.dry_run.load(Ordering::SeqCst);
        let x11_target = if session == SessionKind::X11 {
            linux_x11::active_target()
        } else {
            None
        };
        let locked = screen_locked();
        let wayland_keyboard = match session {
            SessionKind::Wayland => self.keyboard.as_ref(),
            _ => None,
        };
        let mut keyboard = match wayland_keyboard {
            Some(k) => k.status(),
            // No portal task: the keyboard can't be asked, which reads as refused.
            None => KeyboardStatus::Refused,
        };
        let mut has_token = wayland_keyboard.is_some_and(|k| k.has_token());
        // Access saved but not live yet (just unlocked, or just started): wait briefly for
        // the silent restore, so this paste presses the keys instead of only copying. Safe
        // here: `paste` runs on a blocking thread (see `press_wayland`).
        if let Some(k) = wayland_keyboard {
            if wait_for_restore(keyboard, has_token, locked, dry_run) {
                keyboard = tauri::async_runtime::block_on(k.restore(PASTE_RESTORE_WAIT));
                // A token the portal no longer knows is deleted: this paste then asks.
                has_token = k.has_token();
            }
        }
        let step = decide_paste(session, x11_target, dry_run, locked, keyboard);
        let (wm_class, name) = match step {
            LinuxStep::Copy(reason) => {
                // Without a token the first paste asks: the dialog shows. With one (a restore
                // that has not finished yet) it restores silently. This paste is already
                // copied and never waits for the outcome; if access comes within
                // `PASTE_AFTER_GRANT` and no newer capture came, its keys are pressed then (the
                // clipboard still holds it).
                let recovery = keyboard_recovery(keyboard, has_token);
                if reason == CopyReason::NoKeyboard && recovery != KeyboardRecovery::Nothing {
                    if let Some(k) = wayland_keyboard {
                        let key = paste_key("", cap.kind, &load_overrides(&self.overrides_file));
                        let (k, now) = (k.clone(), self.generation.clone());
                        let asked_at = Instant::now();
                        tauri::async_runtime::spawn(async move {
                            let status = match recovery {
                                KeyboardRecovery::Restore => k.restore(PASTE_AFTER_GRANT).await,
                                _ => k.ask().await,
                            };
                            if status != KeyboardStatus::Granted {
                                return;
                            }
                            // On a blocking thread, holding the paste lock: no newer paste
                            // can start between the check and the key press, and this press
                            // can't land in the middle of one.
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                let Some(_one_at_a_time) = lock_paste_briefly() else {
                                    return;
                                };
                                // The owner may have locked the screen since: Ctrl+V would go
                                // to the lock screen.
                                if paste_after_grant(
                                    asked_at.elapsed(),
                                    PASTE_AFTER_GRANT,
                                    generation,
                                    now.load(Ordering::SeqCst),
                                ) && !screen_locked()
                                {
                                    let _ = tauri::async_runtime::block_on(k.press(key));
                                }
                            })
                            .await;
                        });
                    }
                }
                return copied(reason);
            }
            LinuxStep::PressX11 { wm_class, name } => (wm_class, name),
            LinuxStep::PressWayland => return self.press_wayland(cap),
        };
        let key = paste_key(&wm_class, cap.kind, &load_overrides(&self.overrides_file));
        // The capture is already on the clipboard: say so, as the Wayland path does.
        if let Err(e) = linux_x11::press(key) {
            eprintln!("X11 key press failed: {e:#}");
            return copied(CopyReason::NoTarget);
        }
        DeliveryResult {
            mode: DeliveryMode::Paste,
            result: DeliveryOutcome::Pasted,
            app: Some(name),
            folder: None,
            message: None,
            reason: None,
            kind: None,
        }
    }
}

// ---------------------------------------------------------------- app names

/// The directories holding `*.desktop` files: `$XDG_DATA_HOME/applications` (default
/// `~/.local/share`), then each of `$XDG_DATA_DIRS` (default `/usr/local/share:/usr/share`).
fn desktop_dirs(
    xdg_data_home: Option<&str>,
    home: Option<&Path>,
    xdg_data_dirs: Option<&str>,
) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    match (xdg_data_home, home) {
        (Some(h), _) => bases.push(PathBuf::from(h)),
        (None, Some(home)) => bases.push(home.join(".local/share")),
        _ => {}
    }
    let dirs = xdg_data_dirs.unwrap_or("/usr/local/share:/usr/share");
    bases.extend(dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    bases.into_iter().map(|b| b.join("applications")).collect()
}

/// The desktop-file ID of `path` under `base`: the path relative to it with a slash turned into
/// a dash and the `.desktop` suffix dropped (`kde4/foo.desktop` is `kde4-foo`).
fn desktop_id(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?.to_str()?;
    let id = rel.strip_suffix(".desktop")?;
    Some(id.replace('/', "-"))
}

/// Every `.desktop` file under `dir`, subdirectories included.
fn desktop_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|f| f.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            desktop_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
            out.push(path);
        }
    }
}

fn load_desktop_entries() -> Vec<DesktopEntry> {
    let home = dirs::home_dir();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in desktop_dirs(
        env("XDG_DATA_HOME").as_deref(),
        home.as_deref(),
        env("XDG_DATA_DIRS").as_deref(),
    ) {
        let mut files = Vec::new();
        desktop_files(&dir, &mut files);
        for path in files {
            let Some(id) = desktop_id(&dir, &path) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // An earlier data dir wins over a later one for the same ID.
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(entry) = parse_desktop_entry(&text, &id) {
                out.push(entry);
            }
        }
    }
    out
}

/// The name the phone shows for a window class, from the installed desktop entries (read once).
pub fn app_display_name(wm_class: &str) -> String {
    static ENTRIES: OnceLock<Vec<DesktopEntry>> = OnceLock::new();
    display_name(wm_class, ENTRIES.get_or_init(load_desktop_entries))
}

// ---------------------------------------------------------------- screen lock

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_TIMEOUT: Duration = Duration::from_secs(2);

/// The logind object path of a session id: characters outside `[A-Za-z0-9]` and a leading digit
/// are escaped as `_` and two hex digits. No id means the caller's own session, `auto`.
fn session_object_path(id: Option<&str>) -> String {
    let Some(id) = id else {
        return "/org/freedesktop/login1/session/auto".to_string();
    };
    let mut out = String::from("/org/freedesktop/login1/session/");
    for (i, b) in id.bytes().enumerate() {
        if b.is_ascii_alphanumeric() && !(i == 0 && b.is_ascii_digit()) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("_{b:02x}"));
        }
    }
    out
}

async fn logind_bool(proxy: &zbus::Proxy<'_>, name: &str) -> Option<bool> {
    proxy.get_property::<bool>(name).await.ok()
}

/// The object path of the user's graphical session, logind's `Display` on `user/self`: the
/// session that shows the lock screen, whatever session this process was started from.
async fn logind_display_session(conn: &zbus::Connection) -> Option<String> {
    let proxy = zbus::Proxy::new(
        conn,
        LOGIND,
        "/org/freedesktop/login1/user/self",
        "org.freedesktop.login1.User",
    )
    .await
    .ok()?;
    let (_id, path) = proxy
        .get_property::<(String, zbus::OwnedObjectPath)>("Display")
        .await
        .ok()?;
    Some(path.as_str().to_string())
}

/// The session logind is asked about, and its `LockedHint` and `Active`. The user's display
/// session first: `XDG_SESSION_ID` may name an SSH session, and an app scope has no `auto`.
fn logind_lock_state() -> Option<(String, Option<bool>, Option<bool>)> {
    crate::platform::dbus_block_on(async {
        let conn = zbus::Connection::system().await.ok()?;
        let path = lock_session_path(
            logind_display_session(&conn).await.as_deref(),
            session_object_path(env("XDG_SESSION_ID").as_deref()),
        );
        let proxy = zbus::Proxy::new(
            &conn,
            LOGIND,
            path.clone(),
            "org.freedesktop.login1.Session",
        )
        .await
        .ok()?;
        let hint = logind_bool(&proxy, "LockedHint").await;
        let active = logind_bool(&proxy, "Active").await;
        Some((path, hint, active))
    })
}

/// Whether the screen is locked or the session is not the active one, per logind. Any D-Bus
/// failure (no system bus, no session) is unknown, and unknown is not locked.
pub fn screen_locked() -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    // Its own thread, so a stuck bus cannot hold up the paste.
    std::thread::spawn(move || {
        let _ = tx.send(logind_lock_state());
    });
    match rx.recv_timeout(LOGIND_TIMEOUT) {
        Ok(Some((_, hint, active))) => is_locked(hint, active),
        _ => false,
    }
}

/// The bool in a logind property value; `None` for any other type.
fn value_bool(v: &zbus::Variant<'_>) -> Option<bool> {
    match v {
        zbus::Variant::Bool(b) => Some(*b),
        _ => None,
    }
}

/// Follows the lock state of the session `screen_locked` asks about (logind's `LockedHint` and
/// `Active`, from its PropertiesChanged signal) and calls `on_change(was_locked, now_locked)`
/// each time it changes. Blocks while the system bus is up, so run it on its own thread.
fn watch_lock(mut on_change: impl FnMut(bool, bool)) -> zbus::Result<()> {
    use futures_util::StreamExt;
    const SESSION: &str = "org.freedesktop.login1.Session";
    crate::platform::dbus_block_on(async {
        let conn = zbus::Connection::system().await?;
        let path = lock_session_path(
            logind_display_session(&conn).await.as_deref(),
            session_object_path(env("XDG_SESSION_ID").as_deref()),
        );
        let properties = zbus::fdo::PropertiesProxy::builder(&conn)
            .destination(LOGIND)
            .path(path.clone())
            .build()
            .await?;
        // Subscribe before looking, so a change in between is not missed.
        let mut changes = properties.receive_properties_changed().await?;
        let session = zbus::Proxy::new(&conn, LOGIND, path, SESSION).await?;
        let mut hint = logind_bool(&session, "LockedHint").await;
        let mut active = logind_bool(&session, "Active").await;
        let mut was_locked = is_locked(hint, active);
        while let Some(change) = changes.next().await {
            let Ok(args) = change.args() else {
                continue;
            };
            if args.interface_name().as_str() != SESSION {
                continue;
            }
            let changed = args.changed_properties();
            if let Some(v) = changed.get("LockedHint").and_then(value_bool) {
                hint = Some(v);
            }
            if let Some(v) = changed.get("Active").and_then(value_bool) {
                active = Some(v);
            }
            let now_locked = is_locked(hint, active);
            if now_locked != was_locked {
                on_change(was_locked, now_locked);
                was_locked = now_locked;
            }
        }
        Ok(())
    })
}

/// The Wayland keyboard, when this is a Wayland session: started once, shared by paste and
/// Settings. A watcher thread restores it as soon as the screen unlocks (no restore is tried
/// while it is locked), so the first paste after unlock finds access live.
pub fn start_keyboard(token_file: PathBuf) -> Option<Arc<WaylandKeyboard>> {
    if current_session() != SessionKind::Wayland {
        return None;
    }
    // One token per launch context: see `portal_launch_key`.
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let token_file = super::linux_rules::portal_token_file(
        &token_file,
        super::linux_rules::portal_launch_key(&cgroup).as_deref(),
    );
    let keyboard = WaylandKeyboard::start(token_file);
    let watched = keyboard.clone();
    let spawned = std::thread::Builder::new()
        .name("unlock-watch".into())
        .spawn(move || {
            let watching = watch_lock(|was_locked, now_locked| {
                if restore_on_unlock(
                    was_locked,
                    now_locked,
                    watched.status(),
                    watched.has_token(),
                ) {
                    watched.restore_after_unlock();
                }
            });
            // Without the watcher, the first paste after unlock waits for the restore instead.
            if let Err(e) = watching {
                eprintln!("could not watch the screen lock: {e}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("could not watch the screen lock: {e}");
    }
    Some(keyboard)
}

/// `x11` or `wayland` for Settings; none without a graphical session.
pub fn current_session_label() -> Option<&'static str> {
    session_label(current_session())
}

pub struct LinuxPermissions {
    keyboard: Option<Arc<WaylandKeyboard>>,
}

impl LinuxPermissions {
    pub fn new(keyboard: Option<Arc<WaylandKeyboard>>) -> Self {
        LinuxPermissions { keyboard }
    }
}

impl Permissions for LinuxPermissions {
    /// Linux has no Accessibility permission to ask for; Wayland's keyboard access is
    /// `keyboard`.
    fn accessibility(&self) -> bool {
        true
    }

    fn notifications(&self) -> NotificationStatus {
        NotificationStatus::NotDetermined
    }

    fn prompt_accessibility(&self) {}

    /// "Accessibility" is the keyboard row on Wayland: it shows the portal dialog.
    fn open_settings(&self, which: PermissionPane) {
        if which == PermissionPane::Accessibility {
            if let Some(k) = &self.keyboard {
                k.ask_in_background();
            }
        }
    }

    fn keyboard(&self) -> Option<KeyboardStatus> {
        self.keyboard.as_ref().map(|k| k.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_dirs_default_and_env() {
        let dirs = desktop_dirs(None, Some(Path::new("/home/a")), None);
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/home/a/.local/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
                PathBuf::from("/usr/share/applications"),
            ]
        );
        let dirs = desktop_dirs(Some("/d"), None, Some("/x::/var/lib/snapd/desktop"));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/d/applications"),
                PathBuf::from("/x/applications"),
                PathBuf::from("/var/lib/snapd/desktop/applications"),
            ]
        );
    }

    #[test]
    fn session_path_escapes_like_sd_bus() {
        assert_eq!(
            session_object_path(None),
            "/org/freedesktop/login1/session/auto"
        );
        assert_eq!(
            session_object_path(Some("c2")),
            "/org/freedesktop/login1/session/c2"
        );
        assert_eq!(
            session_object_path(Some("3")),
            "/org/freedesktop/login1/session/_33"
        );
    }

    #[test]
    fn desktop_id_joins_subdirectories_with_dashes() {
        let base = Path::new("/usr/share/applications");
        assert_eq!(
            desktop_id(base, &base.join("firefox.desktop")).as_deref(),
            Some("firefox")
        );
        assert_eq!(
            desktop_id(base, &base.join("kde4/foo.desktop")).as_deref(),
            Some("kde4-foo")
        );
        assert_eq!(desktop_id(base, &base.join("readme.txt")), None);
    }

    #[test]
    fn jpeg_becomes_png() {
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 30, 30]));
        let mut jpeg = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let png = png_from(&jpeg.into_inner()).expect("png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn png_from_bad_jpeg_is_none() {
        assert_eq!(png_from(b"not a jpeg"), None);
    }

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    }

    /// What another app reads from the clipboard, and with which tool: `wl-paste` on Wayland
    /// (it may fail on GNOME, which has no data-control), else `xclip` through X11 or XWayland.
    /// `target` `None` lists the types.
    fn clipboard_read(target: Option<&str>) -> (&'static str, String) {
        let wayland = current_session() == SessionKind::Wayland;
        let wl = match target {
            Some(t) => run("wl-paste", &["--no-newline", "--type", t]),
            None => run("wl-paste", &["-l"]),
        };
        if let Some(out) = wl.filter(|o| wayland && !o.trim().is_empty()) {
            return ("wl-paste", out);
        }
        let x = run(
            "xclip",
            &["-selection", "clipboard", "-o", "-t", target.unwrap_or("TARGETS")],
        );
        ("xclip", x.expect("wl-paste or xclip reads the clipboard"))
    }

    #[test]
    #[ignore = "needs a desktop session and wl-paste or xclip"]
    fn lx_clipboard_file_is_uri_list() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a b.webm");
        std::fs::write(&file, b"webm").unwrap();
        write_file_clipboard(&file, History::Skip).unwrap();
        let (tool, types) = clipboard_read(None);
        println!("clipboard types ({tool}):\n{types}");
        let lines: Vec<&str> = types.lines().map(str::trim).collect();
        assert!(lines.contains(&"text/uri-list"), "{types}");
        assert!(lines.contains(&"x-special/gnome-copied-files"), "{types}");
        assert!(lines.contains(&"UTF8_STRING"), "{types}");
        let url = url::Url::from_file_path(file.canonicalize().unwrap()).unwrap();
        let (tool, uris) = clipboard_read(Some("text/uri-list"));
        println!("text/uri-list ({tool}): {uris:?}");
        assert_eq!(uris, format!("{url}\r\n"));
        assert!(uris.contains("a%20b.webm"), "{uris}");
    }

    #[test]
    #[ignore = "needs a logind session"]
    fn prints_the_lock_session() {
        println!("lock state: {:?}", logind_lock_state());
        println!("screen_locked: {}", screen_locked());
    }

    /// On a desktop session: the lock watcher subscribes and keeps running (it returns at
    /// once if logind can't be watched). Lock and unlock meanwhile to see the changes.
    #[test]
    #[ignore = "needs logind on the system bus"]
    fn watches_the_lock_session() {
        let watcher = std::thread::spawn(|| {
            watch_lock(|was, now| println!("locked: {was} -> {now}")).map_err(|e| e.to_string())
        });
        std::thread::sleep(Duration::from_secs(2));
        assert!(!watcher.is_finished(), "{:?}", watcher.join());
    }
}
