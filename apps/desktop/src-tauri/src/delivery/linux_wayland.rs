//! Pasting on Wayland: the xdg RemoteDesktop portal presses Ctrl+V for us.
//!
//! One portal session lives for the whole run, owned by a single task (`WaylandKeyboard`), so
//! asks, key presses and restores never overlap. The owner grants keyboard access once; the
//! portal hands back a restore token, kept in `portal-token` (mode 0600), and the next run (or
//! login) restores the session without a dialog. GNOME shows the dialog again for a token it
//! no longer knows instead of rejecting it, so every portal call has a timeout and no paste
//! ever waits for a dialog:
//!
//! - at start, a saved token is restored silently, giving up after `RESTORE_TIMEOUT` (the
//!   session is closed, which dismisses the unseen dialog; the token file is deleted);
//! - with no token there is no dialog at start; only `ask` (the first paste, or the Settings
//!   button) may wait on one, for `ASK_TIMEOUT`;
//! - `press` gives up after `PRESS_TIMEOUT`, and a press nobody waits for any more is skipped,
//!   so a late Ctrl+V can never fire.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail};
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use tokio::sync::{mpsc, oneshot};

use super::linux_rules::{
    keyboard_status_from_start, x11_key_sequence, KeyboardStatus, StartOutcome,
};
use super::paste_keys::PasteKey;

/// How long a silent restore of a saved token may take. GNOME answers in 10 to 25 ms.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the owner has to answer the dialog.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a key press may take, from the call to the last key event.
const PRESS_TIMEOUT: Duration = Duration::from_secs(2);

enum Command {
    Ask(oneshot::Sender<KeyboardStatus>),
    Press(PasteKey, oneshot::Sender<anyhow::Result<()>>),
}

/// The Wayland keyboard: the handle other threads and tasks use.
pub struct WaylandKeyboard {
    status: Arc<Mutex<KeyboardStatus>>,
    tx: mpsc::UnboundedSender<Command>,
    asking: AtomicBool,
}

impl WaylandKeyboard {
    /// Starts the session task on the app's runtime. With a saved token it restores the
    /// session in the background; without one nothing is shown.
    pub fn start(token_file: PathBuf) -> Arc<WaylandKeyboard> {
        let (tx, rx) = mpsc::unbounded_channel();
        let status = Arc::new(Mutex::new(KeyboardStatus::NotAsked));
        tauri::async_runtime::spawn(run(token_file, rx, status.clone()));
        Arc::new(WaylandKeyboard {
            status,
            tx,
            asking: AtomicBool::new(false),
        })
    }

    pub fn status(&self) -> KeyboardStatus {
        *self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Shows the portal dialog (unless a saved token restores silently) and returns the new
    /// status. A dialog nobody answers within 60 s is closed and leaves `NotAsked`. A second
    /// call while one is waiting returns the current status.
    pub async fn ask(&self) -> KeyboardStatus {
        if self.asking.swap(true, Ordering::SeqCst) {
            return self.status();
        }
        let _done = ResetOnDrop(&self.asking);
        let (reply, answer) = oneshot::channel();
        if self.tx.send(Command::Ask(reply)).is_err() {
            return self.status();
        }
        answer.await.unwrap_or_else(|_| self.status())
    }

    /// `ask` without waiting: for the first paste and the Settings button.
    pub fn ask_in_background(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            me.ask().await;
        });
    }

    /// Presses the paste keys. Fails after 2 s, or at once when the keyboard is not allowed.
    pub async fn press(&self, key: PasteKey) -> anyhow::Result<()> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Command::Press(key, reply))
            .map_err(|_| anyhow!("the keyboard task has stopped"))?;
        match tokio::time::timeout(PRESS_TIMEOUT, answer).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => bail!("the keyboard task has stopped"),
            Err(_) => bail!("the keyboard portal did not answer in time"),
        }
    }
}

struct ResetOnDrop<'a>(&'a AtomicBool);

impl Drop for ResetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- the session task

/// A started portal session with keyboard access.
struct Live {
    portal: RemoteDesktop,
    session: Arc<Session<RemoteDesktop>>,
    /// Resolves when the portal closes the session underneath us. The watcher behind it never
    /// resolves otherwise (it waits forever if the signal can't be had), and ends with `Live`.
    closed: oneshot::Receiver<()>,
    watcher: tauri::async_runtime::JoinHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

impl Live {
    async fn close(self) {
        let _ = self.session.close().await;
    }

    async fn press(&self, key: PasteKey) -> anyhow::Result<()> {
        for (keysym, pressed) in x11_key_sequence(&[], key) {
            let state = if pressed {
                KeyState::Pressed
            } else {
                KeyState::Released
            };
            self.portal
                .notify_keyboard_keysym(&self.session, keysym as i32, state, Default::default())
                .await?;
        }
        Ok(())
    }
}

fn set_status(status: &Mutex<KeyboardStatus>, to: KeyboardStatus) {
    *status.lock().unwrap_or_else(|e| e.into_inner()) = to;
}

async fn run(
    token_file: PathBuf,
    mut commands: mpsc::UnboundedReceiver<Command>,
    status: Arc<Mutex<KeyboardStatus>>,
) {
    let mut live: Option<Live> = None;
    if read_token(&token_file).is_some() {
        live = establish(&token_file, RESTORE_TIMEOUT, true, &status).await;
    }
    loop {
        let command = tokio::select! {
            command = commands.recv() => match command {
                Some(c) => c,
                None => break,
            },
            () = session_closed(&mut live) => {
                // The portal ended the session (the grant was revoked, or the portal
                // restarted): one silent restore before reporting "not asked".
                set_status(&status, KeyboardStatus::NotAsked);
                live = establish(&token_file, RESTORE_TIMEOUT, true, &status).await;
                continue;
            }
        };
        match command {
            Command::Ask(reply) => {
                if live.is_none() {
                    live = establish(&token_file, ASK_TIMEOUT, false, &status).await;
                }
                let _ = reply.send(*status.lock().unwrap_or_else(|e| e.into_inner()));
            }
            Command::Press(key, reply) => {
                // The caller gave up: pressing now would paste at a random later moment.
                if reply.is_closed() {
                    continue;
                }
                let Some(session) = live.as_ref() else {
                    let _ = reply.send(Err(anyhow!("keyboard access has not been allowed")));
                    continue;
                };
                let result = match tokio::time::timeout(PRESS_TIMEOUT, session.press(key)).await {
                    Ok(r) => r,
                    Err(_) => Err(anyhow!("the keyboard portal did not answer in time")),
                };
                let failed = result.is_err();
                let _ = reply.send(result);
                if failed {
                    if let Some(dead) = live.take() {
                        dead.close().await;
                    }
                    set_status(&status, KeyboardStatus::NotAsked);
                    live = establish(&token_file, RESTORE_TIMEOUT, true, &status).await;
                }
            }
        }
    }
    if let Some(l) = live {
        l.close().await;
    }
}

/// Resolves when the live session is closed by the portal; never without one.
async fn session_closed(live: &mut Option<Live>) {
    match live {
        // A closed channel only means the watcher was aborted, which can't happen here.
        Some(l) => {
            let _ = (&mut l.closed).await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Starts a session with the saved token (if any) and records the result: the status, and the
/// token file (saved on a grant, deleted for a rejected token). `silent` means a restore: an
/// error is then a rejected token rather than a refusal.
async fn establish(
    token_file: &Path,
    wait: Duration,
    silent: bool,
    status: &Mutex<KeyboardStatus>,
) -> Option<Live> {
    if silent && read_token(token_file).is_none() {
        return None;
    }
    let (outcome, live, token) = connect(read_token(token_file), wait, silent).await;
    set_status(status, keyboard_status_from_start(outcome));
    match outcome {
        StartOutcome::Granted => {
            if let Some(token) = token {
                if let Err(e) = write_token(token_file, &token) {
                    eprintln!("could not save the keyboard token: {e}");
                }
            }
        }
        StartOutcome::TokenRejected => delete_token(token_file),
        StartOutcome::Cancelled | StartOutcome::NoPortal => {}
    }
    live
}

/// One try at a session. Returns how it went, the session, and the token to keep.
async fn connect(
    token: Option<String>,
    wait: Duration,
    silent: bool,
) -> (StartOutcome, Option<Live>, Option<String>) {
    let failed = |e: &ashpd::Error| {
        if silent {
            return StartOutcome::TokenRejected;
        }
        match e {
            ashpd::Error::PortalNotFound(_) => StartOutcome::NoPortal,
            _ => StartOutcome::Cancelled,
        }
    };
    let Ok(portal) = RemoteDesktop::new().await else {
        return (StartOutcome::NoPortal, None, None);
    };
    let session = match portal.create_session(Default::default()).await {
        Ok(s) => s,
        Err(e) => return (failed(&e), None, None),
    };
    let options = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token.as_deref());
    if let Err(e) = portal.select_devices(&session, options).await {
        let _ = session.close().await;
        return (failed(&e), None, None);
    }
    let started = tokio::time::timeout(wait, async {
        portal
            .start(&session, None, Default::default())
            .await?
            .response()
    })
    .await;
    let selected = match started {
        Ok(Ok(selected)) => selected,
        Ok(Err(e)) => {
            let _ = session.close().await;
            return (failed(&e), None, None);
        }
        Err(_elapsed) => {
            // Closing the session dismisses a dialog nobody is looking at.
            let _ = session.close().await;
            return (StartOutcome::TokenRejected, None, None);
        }
    };
    if !selected.devices().contains(DeviceType::KEYBOARD) {
        let _ = session.close().await;
        return (StartOutcome::Cancelled, None, None);
    }
    let token = selected.restore_token().map(str::to_owned);
    let session = Arc::new(session);
    let (closed_tx, closed) = oneshot::channel();
    let watched = session.clone();
    let watcher = tauri::async_runtime::spawn(async move {
        if let Ok(mut signal) = watched.receive_closed().await {
            if signal.next().await.is_some() {
                let _ = closed_tx.send(());
            }
        }
        // Without the signal a dead session shows up as a failed press instead.
        std::future::pending::<()>().await;
    });
    (
        StartOutcome::Granted,
        Some(Live {
            portal,
            session,
            closed,
            watcher,
        }),
        token,
    )
}

// ---------------------------------------------------------------- the token file

fn read_token(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let token = text.trim();
    (!token.is_empty()).then(|| token.to_string())
}

/// Writes the token with mode 0600: it restores keyboard access without a dialog.
fn write_token(path: &Path, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if read_token(path).as_deref() == Some(token) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("part");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    // `mode` only applies to a new file; a leftover `.part` may have other permissions.
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(token.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

fn delete_token(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn token_round_trips_with_owner_only_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub/portal-token");
        assert_eq!(read_token(&file), None);
        write_token(&file, "abc123").unwrap();
        assert_eq!(read_token(&file).as_deref(), Some("abc123"));
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        write_token(&file, "def456").unwrap();
        assert_eq!(read_token(&file).as_deref(), Some("def456"));
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn a_blank_or_deleted_token_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("portal-token");
        std::fs::write(&file, "  \n").unwrap();
        assert_eq!(read_token(&file), None);
        write_token(&file, "t").unwrap();
        delete_token(&file);
        assert_eq!(read_token(&file), None);
        delete_token(&file);
    }
}
