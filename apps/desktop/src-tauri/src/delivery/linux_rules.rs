//! The Linux paste rules that don't need Linux: which session we are in, which keys to press,
//! when to copy only, and the clipboard formats' bytes. Plain functions, so they are tested
//! on every OS; the X11 and Wayland calls that use them live in the Linux backend.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use url::Url;

use super::paste_keys::PasteKey;
use super::CopyReason;
use crate::store::CaptureKind;

/// Which display server the desktop session runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    X11,
    Wayland,
    None,
}

/// `XDG_SESSION_TYPE` wins when it is `x11` or `wayland`. Otherwise `WAYLAND_DISPLAY` set means
/// Wayland, `DISPLAY` set means X11, and neither means no graphical session.
pub fn session_kind(
    xdg_session_type: Option<&str>,
    wayland_display: Option<&str>,
    display: Option<&str>,
) -> SessionKind {
    match xdg_session_type.map(str::to_ascii_lowercase).as_deref() {
        Some("x11") => return SessionKind::X11,
        Some("wayland") => return SessionKind::Wayland,
        _ => {}
    }
    if wayland_display.is_some_and(|v| !v.is_empty()) {
        SessionKind::Wayland
    } else if display.is_some_and(|v| !v.is_empty()) {
        SessionKind::X11
    } else {
        SessionKind::None
    }
}

/// Terminal windows' `WM_CLASS` / app ids, lower case. Their paste shortcut is Ctrl+Shift+V
/// for anything but an image.
pub const TERMINAL_CLASSES: [&str; 14] = [
    "gnome-terminal-server",
    "org.gnome.console",
    "kgx",
    "konsole",
    "kitty",
    "alacritty",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
    "xterm",
    "tilix",
    "terminator",
    "xfce4-terminal",
    "foot",
    "warp",
];

/// The paste keys for the window with class `wm_class`. In a known terminal a photo is Ctrl+V
/// (the agent reads the image from the clipboard) and a video or file Ctrl+Shift+V (a text
/// paste of the path). Everything else is Ctrl+V. `paste-keys.json` can name a class to
/// override every kind (case-insensitive; `"cmd"` means Ctrl here).
pub fn paste_key(
    wm_class: &str,
    kind: CaptureKind,
    overrides: &HashMap<String, PasteKey>,
) -> PasteKey {
    let class = wm_class.to_ascii_lowercase();
    if let Some(k) = overrides
        .iter()
        .find(|(name, _)| name.to_ascii_lowercase() == class)
        .map(|(_, k)| *k)
    {
        return if k == PasteKey::Cmd {
            PasteKey::Ctrl
        } else {
            k
        };
    }
    if TERMINAL_CLASSES.contains(&class.as_str()) && kind != CaptureKind::Photo {
        PasteKey::CtrlShift
    } else {
        PasteKey::Ctrl
    }
}

fn file_urls(paths: &[&Path]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|p| Url::from_file_path(p).ok())
        .map(String::from)
        .collect()
}

/// `text/uri-list`: one `file://` URL per line, each line ending `\r\n`.
pub fn uri_list(paths: &[&Path]) -> String {
    file_urls(paths)
        .iter()
        .map(|u| format!("{u}\r\n"))
        .collect()
}

/// `x-special/gnome-copied-files`: `copy`, then the URLs, one per line, no trailing newline.
pub fn gnome_copied_files(paths: &[&Path]) -> String {
    let mut s = String::from("copy");
    for u in file_urls(paths) {
        s.push('\n');
        s.push_str(&u);
    }
    s
}

/// The type clipboard history (Klipper, and GNOME extensions that follow it) reads to leave a
/// write out: a clipboard write offering it is not remembered.
pub const NO_HISTORY_MIME: &str = "x-kde-passwordManagerHint";

/// The target that keeps a write out of clipboard history.
pub fn no_history_target() -> (&'static str, Vec<u8>) {
    (NO_HISTORY_MIME, b"secret".to_vec())
}

/// Whether `XDG_CURRENT_DESKTOP` (a `:`-separated list, as `ubuntu:GNOME`) names GNOME, whose
/// clipboard history extensions record every copy, `x-kde-passwordManagerHint` or not.
pub fn desktop_is_gnome(xdg_current_desktop: Option<&str>) -> bool {
    xdg_current_desktop
        .unwrap_or("")
        .split(':')
        .any(|d| d.eq_ignore_ascii_case("GNOME"))
}

/// What to offer on the clipboard, in order. `path` is the agent JPEG for a photo, otherwise
/// the original file. The images come first (only for a photo), then the file formats, then
/// the path as text.
pub fn clipboard_targets(
    kind: CaptureKind,
    path: &Path,
    png: Option<Vec<u8>>,
    jpeg: Option<Vec<u8>>,
) -> Vec<(&'static str, Vec<u8>)> {
    let mut out: Vec<(&'static str, Vec<u8>)> = Vec::new();
    if kind == CaptureKind::Photo {
        if let Some(png) = png {
            out.push(("image/png", png));
        }
        if let Some(jpeg) = jpeg {
            out.push(("image/jpeg", jpeg));
        }
    }
    let paths = [path];
    // A path that is not absolute has no file URL; offer no empty file formats then.
    let uris = uri_list(&paths);
    if !uris.is_empty() {
        out.push(("text/uri-list", uris.into_bytes()));
        out.push((
            "x-special/gnome-copied-files",
            gnome_copied_files(&paths).into_bytes(),
        ));
    }
    let text = path.to_string_lossy().into_owned().into_bytes();
    for name in ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"] {
        out.push((name, text.clone()));
    }
    out
}

/// A file on the clipboard (a recording): its URL for file managers and chat apps
/// (`text/uri-list`, `x-special/gnome-copied-files`), then its path as text.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn file_clipboard_targets(path: &Path) -> Vec<(&'static str, Vec<u8>)> {
    clipboard_targets(CaptureKind::Video, path, None, None)
}

/// The X11 window in front: its class and the name the phone shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X11Target {
    pub wm_class: String,
    pub name: String,
}

/// Whether SnapToCursor may send key presses on Wayland.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardStatus {
    Granted,
    NotAsked,
    Refused,
}

/// How starting the RemoteDesktop portal session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    /// The session started with keyboard access.
    Granted,
    /// The owner answered the dialog with no.
    Cancelled,
    /// No portal service on the bus, or none that offers RemoteDesktop.
    NoPortal,
    /// A saved token that no longer works: the portal failed it, or showed a dialog nobody
    /// answered in time. An ask that runs out of time counts here too.
    TokenRejected,
    /// A silent restore ran out of time before it could even ask for the session (a slow
    /// portal at login). Nothing is known about the token, so it is kept.
    TimedOut,
    /// A silent restore the portal could not serve right now: the screen is locked (GNOME
    /// answers "Session creation inhibited"), or a D-Bus call failed. The portal never said no
    /// to the token, so it is kept for the next paste.
    Unavailable,
}

/// The keyboard status a start outcome leaves. A rejected token is "not asked yet" (the caller
/// deletes the token file), so the next paste asks again instead of staying refused.
pub fn keyboard_status_from_start(result: StartOutcome) -> KeyboardStatus {
    match result {
        StartOutcome::Granted => KeyboardStatus::Granted,
        StartOutcome::Cancelled | StartOutcome::NoPortal => KeyboardStatus::Refused,
        StartOutcome::TokenRejected | StartOutcome::TimedOut | StartOutcome::Unavailable => {
            KeyboardStatus::NotAsked
        }
    }
}

/// How a portal call that sets up or starts the session failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalFailure {
    /// The portal answered the Start request with a no: the owner refused the dialog, or the
    /// portal failed the saved token.
    Refused,
    /// No portal offers RemoteDesktop.
    NoPortal,
    /// Anything else: a D-Bus error from the portal (GNOME's "Session creation inhibited" while
    /// the screen is locked), a broken connection. It says nothing about the token.
    Other,
}

/// The outcome of a failed portal call. For an ask every failure is a no (or no portal). For a
/// silent restore only a refused Start rejects the token; any other failure keeps it.
pub fn start_outcome_from_failure(failure: PortalFailure, silent: bool) -> StartOutcome {
    match (failure, silent) {
        (PortalFailure::Refused, true) => StartOutcome::TokenRejected,
        (_, true) => StartOutcome::Unavailable,
        (PortalFailure::NoPortal, false) => StartOutcome::NoPortal,
        (_, false) => StartOutcome::Cancelled,
    }
}

/// The session name Settings gets: `x11` or `wayland`; none without a graphical session.
pub fn session_label(session: SessionKind) -> Option<&'static str> {
    match session {
        SessionKind::X11 => Some("x11"),
        SessionKind::Wayland => Some("wayland"),
        SessionKind::None => None,
    }
}

/// How soon after a paste that only copied (and asked for keyboard access) a grant still
/// pastes that capture.
pub const PASTE_AFTER_GRANT: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a grant that came `since_paste` after a copied-only paste should press the paste
/// keys for that capture now: only within `window`, and only while no newer capture has been
/// delivered (`generation` counts deliveries; the clipboard holds the newest).
pub fn paste_after_grant(
    since_paste: std::time::Duration,
    window: std::time::Duration,
    generation_at_paste: u64,
    generation_now: u64,
) -> bool {
    since_paste <= window && generation_at_paste == generation_now
}

/// How long a paste waits for a silent restore of the saved token before it decides. GNOME
/// restores in 10 to 25 ms; this covers a paste right after unlock, while the restore the
/// unlock started is still running.
pub const PASTE_RESTORE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether the keyboard should be restored from the saved token: there is one, and access is
/// not live.
pub fn needs_restore(keyboard: KeyboardStatus, has_token: bool) -> bool {
    has_token && keyboard != KeyboardStatus::Granted
}

/// Whether a change of the lock state should restore the keyboard now: the screen was just
/// unlocked (a restore is never tried while locked, so the session may be missing).
pub fn restore_on_unlock(
    was_locked: bool,
    now_locked: bool,
    keyboard: KeyboardStatus,
    has_token: bool,
) -> bool {
    was_locked && !now_locked && needs_restore(keyboard, has_token)
}

/// Whether a Wayland paste should wait (up to `PASTE_RESTORE_WAIT`) for a silent restore
/// before deciding: access is not asked yet but a token is saved and the screen is unlocked,
/// so the restore after unlock (or at start) is due or under way. A refusal is final until
/// the owner asks again; a dry run never presses.
pub fn wait_for_restore(
    keyboard: KeyboardStatus,
    has_token: bool,
    locked: bool,
    dry_run: bool,
) -> bool {
    keyboard == KeyboardStatus::NotAsked && has_token && !locked && !dry_run
}

/// How a paste that only copied for want of keyboard access gets it for next time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardRecovery {
    /// Nothing to do: access was refused (or is live).
    Nothing,
    /// Restore silently from the saved token: no dialog.
    Restore,
    /// No token: ask the owner (the portal dialog).
    Ask,
}

/// What the paste path does after copying for want of keyboard access. Only a user with no
/// saved token sees the dialog.
pub fn keyboard_recovery(keyboard: KeyboardStatus, has_token: bool) -> KeyboardRecovery {
    match (keyboard, has_token) {
        (KeyboardStatus::NotAsked, true) => KeyboardRecovery::Restore,
        (KeyboardStatus::NotAsked, false) => KeyboardRecovery::Ask,
        _ => KeyboardRecovery::Nothing,
    }
}

/// What `paste` does after the clipboard is written.
#[derive(Debug, PartialEq, Eq)]
pub enum LinuxStep {
    /// Copy only, with this reason.
    Copy(CopyReason),
    /// Press the paste keys in the X11 window of this class.
    PressX11 { wm_class: String, name: String },
    /// Press the paste keys through the Wayland keyboard portal.
    PressWayland,
}

/// Pure paste decision. A locked screen comes first. X11 needs a window in front and no dry
/// run; Wayland needs no dry run and a granted keyboard. No graphical session only copies.
pub fn decide_paste(
    session: SessionKind,
    x11_target: Option<X11Target>,
    dry_run: bool,
    locked: bool,
    keyboard: KeyboardStatus,
) -> LinuxStep {
    if locked {
        return LinuxStep::Copy(CopyReason::Locked);
    }
    match session {
        SessionKind::X11 => match x11_target {
            Some(t) if !dry_run => LinuxStep::PressX11 {
                wm_class: t.wm_class,
                name: t.name,
            },
            _ => LinuxStep::Copy(CopyReason::NoTarget),
        },
        SessionKind::Wayland => {
            if dry_run {
                LinuxStep::Copy(CopyReason::NoTarget)
            } else if keyboard != KeyboardStatus::Granted {
                LinuxStep::Copy(CopyReason::NoKeyboard)
            } else {
                LinuxStep::PressWayland
            }
        }
        SessionKind::None => LinuxStep::Copy(CopyReason::NoTarget),
    }
}

/// An X11 keysym.
pub type Keysym = u32;
pub const SHIFT_L: Keysym = 0xffe1;
pub const CONTROL_L: Keysym = 0xffe3;
pub const ALT_L: Keysym = 0xffe9;
pub const KEY_V: Keysym = 0x0076;

/// Shift, Control, Meta, Alt, Super, Hyper (left and right; Caps and Shift Lock are not) and
/// ISO_Level3_Shift (AltGr).
pub fn is_modifier_keysym(k: Keysym) -> bool {
    matches!(k, 0xffe1..=0xffe4 | 0xffe7..=0xffee | 0xfe03)
}

/// The key events for one paste, as (keysym, pressed): release each modifier the owner still
/// holds (Alt or Super from Alt+Tab or a launcher would turn Ctrl+V into Ctrl+Alt+V), then the
/// paste modifiers down, `v` down and up, and the modifiers up in reverse.
pub fn x11_key_sequence(held: &[Keysym], key: PasteKey) -> Vec<(Keysym, bool)> {
    let mods: &[Keysym] = match key {
        PasteKey::Ctrl | PasteKey::Cmd => &[CONTROL_L],
        PasteKey::CtrlShift => &[CONTROL_L, SHIFT_L],
        PasteKey::Alt => &[ALT_L],
    };
    let mut out: Vec<(Keysym, bool)> = held.iter().map(|k| (*k, false)).collect();
    out.extend(mods.iter().map(|k| (*k, true)));
    out.push((KEY_V, true));
    out.push((KEY_V, false));
    out.extend(mods.iter().rev().map(|k| (*k, false)));
    out
}

/// The keys still held after `sent` (as (keysym, pressed) events): those pressed and not yet
/// released, last pressed first. A press cut short sends these releases, so no key stays down.
pub fn pending_releases(sent: &[(Keysym, bool)]) -> Vec<Keysym> {
    let mut down: Vec<Keysym> = Vec::new();
    for &(k, pressed) in sent {
        if pressed {
            down.push(k);
        } else if let Some(i) = down.iter().rposition(|d| *d == k) {
            down.remove(i);
        }
    }
    down.reverse();
    down
}

/// The portal object path that holds the pending requests of the D-Bus connection with this
/// unique name (`:1.219` is `/org/freedesktop/portal/desktop/request/1_219`).
pub fn portal_request_dir(unique_name: &str) -> String {
    let sender = unique_name.trim_start_matches(':').replace('.', "_");
    format!("/org/freedesktop/portal/desktop/request/{sender}")
}

/// The child node names an `Introspect` reply lists (`<node name="ashpd_x"/>`). The
/// interface and method entries (`<interface name=`) are not nodes.
pub fn introspect_child_nodes(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<node name=\"") {
        rest = &rest[i + "<node name=\"".len()..];
        let Some(end) = rest.find('"') else {
            break;
        };
        let name = &rest[..end];
        if !name.is_empty() && !name.contains('/') {
            out.push(name.to_string());
        }
        rest = &rest[end..];
    }
    out
}

/// Whether logind says the screen is locked: `LockedHint` true, or the session not `Active`.
/// Anything unknown is not locked.
pub fn is_locked(locked_hint: Option<bool>, active: Option<bool>) -> bool {
    locked_hint == Some(true) || active == Some(false)
}

/// The logind session to check for the lock screen: the user's display session when logind
/// names one (an empty or `/` path is none), else `fallback`.
pub fn lock_session_path(display: Option<&str>, fallback: String) -> String {
    match display {
        Some(p) if !p.is_empty() && p != "/" => p.to_string(),
        _ => fallback,
    }
}

/// The launch context xdg-desktop-portal files a remote-desktop grant under, from
/// `/proc/self/cgroup`. The portal reads the app id from the process's systemd unit
/// (`app-gnome-SnapToCursor-2088.scope` from the menu or autostart); a terminal or SSH session
/// gives none. A grant made in one context doesn't restore in another, and a failed silent
/// restore deletes the token, so each context keeps its own token file: otherwise starting
/// from a terminal would cost the autostart its grant. The key is the unit name without its
/// per-launch suffix, in file-name-safe characters; `None` outside an `app-` unit.
pub fn portal_launch_key(cgroup: &str) -> Option<String> {
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?;
    let unit = path.trim().rsplit('/').next()?;
    let name = unit.strip_prefix("app-")?;
    let name = match name.strip_suffix(".scope") {
        // app[-<launcher>]-<app id>-<random>.scope
        Some(scope) => scope.rsplit_once('-').map_or(scope, |(head, _)| head),
        // app[-<launcher>]-<app id>[@<random>].service
        None => {
            let service = name.strip_suffix(".service")?;
            service.split('@').next().unwrap_or(service)
        }
    };
    let key: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    (!key.is_empty()).then_some(key)
}

/// The token file for a launch context (see `portal_launch_key`): `portal-token` when there
/// is none, else `portal-token-<key>` beside it.
pub fn portal_token_file(base: &Path, key: Option<&str>) -> std::path::PathBuf {
    match key {
        None => base.to_path_buf(),
        Some(k) => {
            let name = base
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            base.with_file_name(format!("{name}-{k}"))
        }
    }
}

/// The parts of a `.desktop` file that name an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub startup_wm_class: Option<String>,
    pub file_stem: String,
}

/// The name the phone shows for the window class: the entry whose `StartupWMClass` is the class
/// (case-insensitive), else the entry whose file stem is, else the class itself.
pub fn display_name(wm_class: &str, entries: &[DesktopEntry]) -> String {
    let by_class = entries.iter().find(|e| {
        e.startup_wm_class
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(wm_class))
    });
    let found = by_class.or_else(|| {
        entries
            .iter()
            .find(|e| e.file_stem.eq_ignore_ascii_case(wm_class))
    });
    match found {
        Some(e) => e.name.clone(),
        None => wm_class.to_string(),
    }
}

/// The unlocalised `Name=` and `StartupWMClass=` of the `[Desktop Entry]` section. `None` when
/// there is no `Name=`.
pub fn parse_desktop_entry(text: &str, file_stem: &str) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let mut name = None;
    let mut class = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            name.get_or_insert_with(|| v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("StartupWMClass=") {
            class.get_or_insert_with(|| v.trim().to_string());
        }
    }
    let name = name.filter(|n| !n.is_empty())?;
    Some(DesktopEntry {
        name,
        startup_wm_class: class.filter(|c| !c.is_empty()),
        file_stem: file_stem.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::path::PathBuf;

    #[test]
    fn portal_launch_key_follows_the_systemd_unit() {
        let menu = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-SnapToCursor-2088.scope\n";
        assert_eq!(
            portal_launch_key(menu).as_deref(),
            Some("gnome-SnapToCursor")
        );
        let again = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-SnapToCursor-4471.scope";
        assert_eq!(portal_launch_key(again), portal_launch_key(menu));
        let kde = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-SnapToCursor@a1b2.service";
        assert_eq!(portal_launch_key(kde).as_deref(), Some("SnapToCursor"));
        let escaped = "0::/user.slice/user@1000.service/app.slice/app-gnome-snap\\x2dto-77.scope";
        assert_eq!(
            portal_launch_key(escaped).as_deref(),
            Some("gnome-snap_x2dto")
        );
        // A terminal tab or an SSH login: no app unit, no key.
        let terminal =
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/vte-spawn-0f3e.scope";
        assert_eq!(portal_launch_key(terminal), None);
        assert_eq!(
            portal_launch_key("0::/user.slice/user-1000.slice/session-3.scope"),
            None
        );
        assert_eq!(portal_launch_key(""), None);
        // cgroup v1 lines are ignored.
        assert_eq!(portal_launch_key("1:name=systemd:/app-x-1.scope"), None);
    }

    #[test]
    fn portal_token_file_per_launch_key() {
        let base = Path::new("/home/a/.local/share/SnapToCursor/portal-token");
        assert_eq!(portal_token_file(base, None), base);
        assert_eq!(
            portal_token_file(base, Some("gnome-SnapToCursor")),
            Path::new("/home/a/.local/share/SnapToCursor/portal-token-gnome-SnapToCursor")
        );
    }

    #[test]
    fn keyboard_status_from_start_error() {
        use KeyboardStatus::*;
        assert_eq!(keyboard_status_from_start(StartOutcome::Granted), Granted);
        assert_eq!(keyboard_status_from_start(StartOutcome::Cancelled), Refused);
        assert_eq!(keyboard_status_from_start(StartOutcome::NoPortal), Refused);
        // A dead token is not a refusal: the owner is asked again on the next paste.
        assert_eq!(
            keyboard_status_from_start(StartOutcome::TokenRejected),
            NotAsked
        );
        // A slow portal is not a verdict on the token: the file stays (see `establish`).
        assert_eq!(keyboard_status_from_start(StartOutcome::TimedOut), NotAsked);
        // Nor is a portal that can't serve a restore right now (the screen is locked).
        assert_eq!(
            keyboard_status_from_start(StartOutcome::Unavailable),
            NotAsked
        );
    }

    #[test]
    fn a_silent_restore_rejects_the_token_only_when_start_is_refused() {
        use PortalFailure::*;
        assert_eq!(
            start_outcome_from_failure(Refused, true),
            StartOutcome::TokenRejected
        );
        // "Session creation inhibited" on a locked screen, a missing portal: keep the token.
        assert_eq!(
            start_outcome_from_failure(Other, true),
            StartOutcome::Unavailable
        );
        assert_eq!(
            start_outcome_from_failure(NoPortal, true),
            StartOutcome::Unavailable
        );
    }

    #[test]
    fn an_ask_that_fails_is_a_no() {
        use PortalFailure::*;
        assert_eq!(
            start_outcome_from_failure(Refused, false),
            StartOutcome::Cancelled
        );
        assert_eq!(
            start_outcome_from_failure(Other, false),
            StartOutcome::Cancelled
        );
        assert_eq!(
            start_outcome_from_failure(NoPortal, false),
            StartOutcome::NoPortal
        );
    }

    #[test]
    fn session_label_names_the_display_server() {
        assert_eq!(session_label(SessionKind::X11), Some("x11"));
        assert_eq!(session_label(SessionKind::Wayland), Some("wayland"));
        assert_eq!(session_label(SessionKind::None), None);
    }

    #[test]
    fn pending_releases_lists_keys_still_down_last_first() {
        let full = x11_key_sequence(&[], PasteKey::CtrlShift);
        assert_eq!(pending_releases(&full), Vec::<Keysym>::new());
        // Cut after Ctrl, Shift and v went down.
        assert_eq!(
            pending_releases(&full[..3]),
            vec![KEY_V, SHIFT_L, CONTROL_L]
        );
        // Cut after v came up: only the modifiers.
        assert_eq!(pending_releases(&full[..4]), vec![SHIFT_L, CONTROL_L]);
        assert_eq!(pending_releases(&[]), Vec::<Keysym>::new());
    }

    #[test]
    fn portal_request_dir_escapes_the_unique_name() {
        assert_eq!(
            portal_request_dir(":1.219"),
            "/org/freedesktop/portal/desktop/request/1_219"
        );
    }

    #[test]
    fn introspect_child_nodes_lists_only_child_nodes() {
        let xml = r#"<!DOCTYPE node PUBLIC "x" "y">
<node>
  <interface name="org.freedesktop.DBus.Introspectable"/>
  <node name="ashpd_AbC123"/>
  <node name="ashpd_Zz"/>
</node>"#;
        assert_eq!(
            introspect_child_nodes(xml),
            vec!["ashpd_AbC123", "ashpd_Zz"]
        );
        assert!(introspect_child_nodes("<node></node>").is_empty());
    }

    #[test]
    fn a_quick_grant_pastes_the_waiting_capture_only_if_nothing_newer() {
        use std::time::Duration;
        let w = PASTE_AFTER_GRANT;
        assert!(paste_after_grant(Duration::from_secs(3), w, 4, 4));
        assert!(paste_after_grant(w, w, 4, 4));
        assert!(!paste_after_grant(w + Duration::from_millis(1), w, 4, 4));
        assert!(!paste_after_grant(Duration::from_secs(3), w, 4, 5));
    }

    #[test]
    fn x11_key_sequence_releases_held_alt_first() {
        assert_eq!(
            x11_key_sequence(&[0xffe9], PasteKey::Ctrl),
            vec![
                (0xffe9, false),
                (CONTROL_L, true),
                (KEY_V, true),
                (KEY_V, false),
                (CONTROL_L, false)
            ]
        );
    }

    #[test]
    fn x11_key_sequence_ctrl_shift() {
        assert_eq!(
            x11_key_sequence(&[], PasteKey::CtrlShift),
            vec![
                (CONTROL_L, true),
                (SHIFT_L, true),
                (KEY_V, true),
                (KEY_V, false),
                (SHIFT_L, false),
                (CONTROL_L, false)
            ]
        );
    }

    #[test]
    fn x11_key_sequence_releases_every_held_modifier() {
        let seq = x11_key_sequence(&[0xffeb, 0xffe9], PasteKey::Ctrl);
        assert_eq!(&seq[..2], &[(0xffeb, false), (0xffe9, false)]);
        assert_eq!(seq.len(), 6);
    }

    #[test]
    fn is_locked_needs_evidence() {
        assert!(!is_locked(None, None));
        assert!(!is_locked(Some(false), Some(true)));
        assert!(!is_locked(None, Some(true)));
        assert!(is_locked(Some(true), Some(true)));
        assert!(is_locked(Some(false), Some(false)));
        assert!(is_locked(Some(true), None));
        assert!(is_locked(None, Some(false)));
    }

    #[test]
    fn lock_session_path_prefers_the_display_session() {
        let fallback = || "/org/freedesktop/login1/session/_33".to_string();
        assert_eq!(
            lock_session_path(Some("/org/freedesktop/login1/session/_31"), fallback()),
            "/org/freedesktop/login1/session/_31"
        );
        assert_eq!(lock_session_path(Some("/"), fallback()), fallback());
        assert_eq!(lock_session_path(Some(""), fallback()), fallback());
        assert_eq!(lock_session_path(None, fallback()), fallback());
    }

    #[test]
    fn modifier_keysyms_are_recognised() {
        for k in [
            0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe7, 0xffe8, 0xffe9, 0xffea, 0xffeb, 0xffec, 0xfe03,
        ] {
            assert!(is_modifier_keysym(k), "{k:#x}");
        }
        assert!(!is_modifier_keysym(KEY_V));
    }

    #[test]
    fn session_kind_prefers_xdg_session_type() {
        assert_eq!(
            session_kind(Some("x11"), Some("wayland-0"), Some(":0")),
            SessionKind::X11
        );
        assert_eq!(
            session_kind(Some("tty"), Some("wayland-0"), None),
            SessionKind::Wayland
        );
        assert_eq!(session_kind(None, None, Some(":0")), SessionKind::X11);
        assert_eq!(session_kind(None, None, None), SessionKind::None);
    }

    #[test]
    fn terminal_photo_is_ctrl_and_files_are_ctrl_shift() {
        let none = HashMap::new();
        for class in TERMINAL_CLASSES {
            assert_eq!(paste_key(class, CaptureKind::Photo, &none), PasteKey::Ctrl);
            assert_eq!(
                paste_key(class, CaptureKind::Video, &none),
                PasteKey::CtrlShift
            );
            assert_eq!(
                paste_key(class, CaptureKind::File, &none),
                PasteKey::CtrlShift
            );
        }
        assert_eq!(
            paste_key("Alacritty", CaptureKind::File, &none),
            PasteKey::CtrlShift
        );
    }

    #[test]
    fn other_apps_use_ctrl() {
        assert_eq!(
            paste_key("Google-chrome", CaptureKind::Video, &HashMap::new()),
            PasteKey::Ctrl
        );
    }

    #[test]
    fn override_wins_and_cmd_means_ctrl() {
        let mut o = HashMap::new();
        o.insert("kitty".to_string(), PasteKey::Cmd);
        assert_eq!(paste_key("kitty", CaptureKind::Photo, &o), PasteKey::Ctrl);
        // An override wins for every kind, so kitty's file goes Ctrl too.
        assert_eq!(paste_key("Kitty", CaptureKind::File, &o), PasteKey::Ctrl);
        let mut o = HashMap::new();
        o.insert("code".to_string(), PasteKey::CtrlShift);
        assert_eq!(
            paste_key("Code", CaptureKind::File, &o),
            PasteKey::CtrlShift
        );
    }

    #[cfg(unix)]
    #[test]
    fn uri_list_percent_encodes() {
        let p = PathBuf::from("/home/a/My Pics/é.jpg");
        assert_eq!(
            uri_list(&[p.as_path()]),
            "file:///home/a/My%20Pics/%C3%A9.jpg\r\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn uri_list_has_a_line_per_path() {
        let a = PathBuf::from("/tmp/a.jpg");
        let b = PathBuf::from("/tmp/b.jpg");
        assert_eq!(
            uri_list(&[a.as_path(), b.as_path()]),
            "file:///tmp/a.jpg\r\nfile:///tmp/b.jpg\r\n"
        );
    }

    #[test]
    fn desktop_is_gnome_reads_xdg_current_desktop() {
        for gnome in [
            "GNOME",
            "ubuntu:GNOME",
            "GNOME-Classic:GNOME",
            "GNOME-Flashback:GNOME",
            "gnome",
        ] {
            assert!(desktop_is_gnome(Some(gnome)), "{gnome}");
        }
        for other in ["KDE", "X-Cinnamon", "XFCE", "GNOME-Flashback", ""] {
            assert!(!desktop_is_gnome(Some(other)), "{other}");
        }
        assert!(!desktop_is_gnome(None));
    }

    #[cfg(unix)]
    #[test]
    fn gnome_copied_files_has_copy_header() {
        let a = PathBuf::from("/tmp/a.jpg");
        assert_eq!(
            gnome_copied_files(&[a.as_path()]),
            "copy\nfile:///tmp/a.jpg"
        );
        let b = PathBuf::from("/tmp/b.jpg");
        assert_eq!(
            gnome_copied_files(&[a.as_path(), b.as_path()]),
            "copy\nfile:///tmp/a.jpg\nfile:///tmp/b.jpg"
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_clipboard_targets() {
        let p = PathBuf::from("/tmp/a b.webm");
        let t = super::file_clipboard_targets(&p);
        let get = |name: &str| t.iter().find(|(n, _)| *n == name).map(|(_, d)| d.clone());
        assert_eq!(
            get("text/uri-list").as_deref(),
            Some(&b"file:///tmp/a%20b.webm\r\n"[..])
        );
        assert_eq!(
            get("x-special/gnome-copied-files").as_deref(),
            Some(&b"copy\nfile:///tmp/a%20b.webm"[..])
        );
        for name in ["text/plain;charset=utf-8", "UTF8_STRING"] {
            assert_eq!(get(name).as_deref(), Some(&b"/tmp/a b.webm"[..]), "{name}");
        }
        assert!(t.iter().all(|(n, _)| !n.starts_with("image/")));
    }

    #[cfg(unix)]
    #[test]
    fn photo_targets_carry_image_and_path() {
        let p = PathBuf::from("/tmp/a.jpg");
        let t = clipboard_targets(CaptureKind::Photo, &p, Some(vec![1]), Some(vec![2]));
        let names: Vec<&str> = t.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "image/png",
                "image/jpeg",
                "text/uri-list",
                "x-special/gnome-copied-files",
                "text/plain;charset=utf-8",
                "UTF8_STRING",
                "text/plain",
            ]
        );
        let text = t.iter().find(|(n, _)| *n == "text/plain;charset=utf-8");
        assert_eq!(text.unwrap().1, b"/tmp/a.jpg");
    }

    #[cfg(unix)]
    #[test]
    fn video_targets_have_no_image() {
        let p = PathBuf::from("/tmp/a.mp4");
        let t = clipboard_targets(CaptureKind::Video, &p, Some(vec![1]), Some(vec![2]));
        assert!(t.iter().all(|(n, _)| !n.starts_with("image/")));
        assert_eq!(t.len(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_offers_no_empty_file_formats() {
        let p = PathBuf::from("rel/a.mp4");
        let t = clipboard_targets(CaptureKind::Video, &p, None, None);
        assert!(t.iter().all(|(_, d)| !d.is_empty()));
        assert!(t.iter().all(|(n, _)| *n != "text/uri-list"));
        assert!(t.iter().all(|(n, _)| *n != "x-special/gnome-copied-files"));
        assert_eq!(t.len(), 3);
    }

    fn x11() -> Option<X11Target> {
        Some(X11Target {
            wm_class: "kitty".into(),
            name: "kitty".into(),
        })
    }

    #[test]
    fn a_token_is_restored_only_when_access_is_not_live() {
        use KeyboardStatus::*;
        assert!(needs_restore(NotAsked, true));
        assert!(needs_restore(Refused, true));
        assert!(!needs_restore(Granted, true));
        assert!(!needs_restore(NotAsked, false));
    }

    #[test]
    fn unlocking_restores_the_keyboard() {
        use KeyboardStatus::*;
        assert!(restore_on_unlock(true, false, NotAsked, true));
        // Still locked, newly locked, or no change: nothing.
        assert!(!restore_on_unlock(true, true, NotAsked, true));
        assert!(!restore_on_unlock(false, true, NotAsked, true));
        assert!(!restore_on_unlock(false, false, NotAsked, true));
        // Live already, or no token to restore with.
        assert!(!restore_on_unlock(true, false, Granted, true));
        assert!(!restore_on_unlock(true, false, NotAsked, false));
    }

    #[test]
    fn a_paste_waits_for_a_restore_only_with_a_token_and_an_unlocked_screen() {
        use KeyboardStatus::*;
        assert!(wait_for_restore(NotAsked, true, false, false));
        assert!(!wait_for_restore(NotAsked, false, false, false));
        assert!(!wait_for_restore(NotAsked, true, true, false));
        assert!(!wait_for_restore(NotAsked, true, false, true));
        assert!(!wait_for_restore(Granted, true, false, false));
        assert!(!wait_for_restore(Refused, true, false, false));
    }

    #[test]
    fn only_a_user_without_a_token_is_asked() {
        use KeyboardStatus::*;
        assert_eq!(keyboard_recovery(NotAsked, false), KeyboardRecovery::Ask);
        assert_eq!(keyboard_recovery(NotAsked, true), KeyboardRecovery::Restore);
        assert_eq!(keyboard_recovery(Refused, true), KeyboardRecovery::Nothing);
        assert_eq!(keyboard_recovery(Refused, false), KeyboardRecovery::Nothing);
        assert_eq!(keyboard_recovery(Granted, true), KeyboardRecovery::Nothing);
    }

    #[test]
    fn decide_paste_orders_checks() {
        use KeyboardStatus::*;
        // Locked beats everything.
        assert_eq!(
            decide_paste(SessionKind::X11, x11(), false, true, Granted),
            LinuxStep::Copy(CopyReason::Locked)
        );
        assert_eq!(
            decide_paste(SessionKind::Wayland, None, false, true, Granted),
            LinuxStep::Copy(CopyReason::Locked)
        );
        // X11.
        assert_eq!(
            decide_paste(SessionKind::X11, None, false, false, Granted),
            LinuxStep::Copy(CopyReason::NoTarget)
        );
        assert_eq!(
            decide_paste(SessionKind::X11, x11(), true, false, Granted),
            LinuxStep::Copy(CopyReason::NoTarget)
        );
        assert_eq!(
            decide_paste(SessionKind::X11, x11(), false, false, NotAsked),
            LinuxStep::PressX11 {
                wm_class: "kitty".into(),
                name: "kitty".into()
            }
        );
        // Wayland.
        assert_eq!(
            decide_paste(SessionKind::Wayland, None, true, false, Granted),
            LinuxStep::Copy(CopyReason::NoTarget)
        );
        assert_eq!(
            decide_paste(SessionKind::Wayland, None, false, false, NotAsked),
            LinuxStep::Copy(CopyReason::NoKeyboard)
        );
        assert_eq!(
            decide_paste(SessionKind::Wayland, None, false, false, Refused),
            LinuxStep::Copy(CopyReason::NoKeyboard)
        );
        assert_eq!(
            decide_paste(SessionKind::Wayland, None, false, false, Granted),
            LinuxStep::PressWayland
        );
        // No session.
        assert_eq!(
            decide_paste(SessionKind::None, None, false, false, Granted),
            LinuxStep::Copy(CopyReason::NoTarget)
        );
    }

    fn entry(name: &str, class: Option<&str>, stem: &str) -> DesktopEntry {
        DesktopEntry {
            name: name.into(),
            startup_wm_class: class.map(Into::into),
            file_stem: stem.into(),
        }
    }

    #[test]
    fn display_name_matches_startup_wm_class_then_stem() {
        let entries = [
            entry("Google Chrome", Some("Google-chrome"), "google-chrome"),
            entry("Kitty Terminal", None, "kitty"),
        ];
        assert_eq!(display_name("google-chrome", &entries), "Google Chrome");
        assert_eq!(display_name("kitty", &entries), "Kitty Terminal");
        assert_eq!(display_name("unknown-app", &entries), "unknown-app");
    }

    #[test]
    fn parse_desktop_entry_ignores_localised_and_other_sections() {
        let text = "\
[Desktop Entry]
Name[de]=Quatsch
Name=Files
StartupWMClass=nautilus
[Desktop Action new-window]
Name=New Window
StartupWMClass=other
";
        let e = parse_desktop_entry(text, "org.gnome.Nautilus").unwrap();
        assert_eq!(e.name, "Files");
        assert_eq!(e.startup_wm_class.as_deref(), Some("nautilus"));
        assert_eq!(e.file_stem, "org.gnome.Nautilus");
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\n", "x").is_none());
    }
}
