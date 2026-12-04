//! Pasting on Wayland: the xdg RemoteDesktop portal presses Ctrl+V for us.
//!
//! One portal session lives for the whole run, owned by a single task (`WaylandKeyboard`), so
//! asks, key presses and restores never overlap. The owner grants keyboard access once; the
//! portal hands back a restore token, kept in `portal-token` (mode 0600; one per launch
//! context, see `portal_launch_key`), and the next run (or login) restores the session
//! without a dialog. GNOME shows the dialog again for a token it no longer knows instead of
//! rejecting it, so every portal call has a timeout and no paste ever waits for a dialog:
//!
//! - at start, a saved token is restored silently, giving up after `RESTORE_TIMEOUT` (the
//!   request is closed, which dismisses the unseen dialog, and the session with it; the token
//!   file is deleted). Only that, or a refused Start, deletes the token: any other failure
//!   (GNOME's "Session creation inhibited" on a locked screen, a D-Bus error) keeps it. While
//!   the screen is locked no restore is tried at all; when it unlocks (logind's `LockedHint`,
//!   watched in `linux.rs`) the session is restored at once, and a paste that finds access
//!   not live but a token saved waits briefly for that restore (`restore`) before deciding;
//! - with no token there is no dialog at start; only `ask` (the first paste without a token,
//!   or the Settings button) may wait on one, for `ASK_TIMEOUT`;
//! - `press` gives up after `PRESS_TIMEOUT`, and a press nobody waits for any more is skipped,
//!   so a late Ctrl+V can never fire.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use tokio::sync::{mpsc, oneshot};

use super::linux::screen_locked;
use super::linux_rules::{
    introspect_child_nodes, keyboard_status_from_start, needs_restore, pending_releases,
    portal_request_dir, start_outcome_from_failure, x11_key_sequence, KeyboardStatus,
    PortalFailure, StartOutcome,
};
use super::paste_keys::PasteKey;

/// How long a silent restore of a saved token may take. GNOME answers in 10 to 25 ms.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the owner has to answer the dialog.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a key press may take, from the call to the last key event.
const PRESS_TIMEOUT: Duration = Duration::from_secs(2);
/// How long one portal call (connect, create a session, select devices) may take. Portal
/// calls have no reply timeout of their own: a portal that is alive but stuck never answers.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// How long closing a session may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// How long a cut-off press may take to let go of the keys it pressed.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(500);
/// The longest an `ask` caller waits: the dialog, plus the portal calls around it.
const ASK_WAIT: Duration = Duration::from_secs(75);
/// The longest the restore after unlock waits for one try: the four bounded portal steps.
const UNLOCK_RESTORE_WAIT: Duration = Duration::from_secs(25);
/// Tries at the restore after unlock, and the pause between them: the portal may still refuse
/// a session for a moment after logind reports the unlock.
const UNLOCK_RESTORE_TRIES: u32 = 3;
const UNLOCK_RESTORE_GAP: Duration = Duration::from_secs(1);

enum Command {
    Ask(oneshot::Sender<KeyboardStatus>),
    /// A silent restore from the saved token, unless the session is live already. Commands run
    /// one at a time, so one queued behind a restore in flight reuses its session.
    Restore(oneshot::Sender<KeyboardStatus>),
    /// The key, the moment the caller gives up, and where to answer.
    Press(PasteKey, Instant, oneshot::Sender<anyhow::Result<()>>),
}

/// The Wayland keyboard: the handle other threads and tasks use.
pub struct WaylandKeyboard {
    token_file: PathBuf,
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
        tauri::async_runtime::spawn(run(token_file.clone(), rx, status.clone()));
        Arc::new(WaylandKeyboard {
            token_file,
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
        // The task bounds every call, but the guard must reset even if it is wedged.
        match tokio::time::timeout(ASK_WAIT, answer).await {
            Ok(Ok(status)) => status,
            _ => self.status(),
        }
    }

    /// Whether a restore token is saved.
    pub fn has_token(&self) -> bool {
        read_token(&self.token_file).is_some()
    }

    /// Restores the session silently from the saved token (no dialog; a token the portal no
    /// longer knows is deleted) unless it is live, and returns the status. Waits at most
    /// `wait`; a restore already running is waited for rather than started again.
    pub async fn restore(&self, wait: Duration) -> KeyboardStatus {
        let (reply, answer) = oneshot::channel();
        if self.tx.send(Command::Restore(reply)).is_err() {
            return self.status();
        }
        match tokio::time::timeout(wait, answer).await {
            Ok(Ok(status)) => status,
            _ => self.status(),
        }
    }

    /// After the screen unlocks: restores in the background, a few tries apart, until access
    /// is live or the token is gone.
    pub fn restore_after_unlock(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            for attempt in 0..UNLOCK_RESTORE_TRIES {
                if attempt > 0 {
                    tokio::time::sleep(UNLOCK_RESTORE_GAP).await;
                }
                if !needs_restore(me.status(), me.has_token()) {
                    return;
                }
                me.restore(UNLOCK_RESTORE_WAIT).await;
            }
        });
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
        let deadline = Instant::now() + PRESS_TIMEOUT;
        self.tx
            .send(Command::Press(key, deadline, reply))
            .map_err(|_| anyhow!("the keyboard task has stopped"))?;
        match tokio::time::timeout_at(deadline.into(), answer).await {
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

/// Closes a session, giving up after `CLOSE_TIMEOUT`.
async fn close_session(session: &Session<RemoteDesktop>) {
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, session.close()).await;
}

const PORTAL: &str = "org.freedesktop.portal.Desktop";

/// Closes every request this connection still has pending at the portal
/// (`org.freedesktop.portal.Request.Close`). Closing the session does not take down a Start
/// dialog nobody answered on GNOME; closing its request does. This connection only ever has
/// the one start in flight, so whatever is listed is it. Bounded; failures are ignored.
async fn dismiss_requests(conn: &zbus6::Connection) {
    async fn work(conn: &zbus6::Connection) -> Option<()> {
        let dir = portal_request_dir(conn.unique_name()?.as_str());
        let reply = conn
            .call_method(
                Some(PORTAL),
                dir.as_str(),
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .await
            .ok()?;
        let xml: String = reply.body().deserialize().ok()?;
        for node in introspect_child_nodes(&xml) {
            let path = format!("{dir}/{node}");
            let _ = conn
                .call_method(
                    Some(PORTAL),
                    path.as_str(),
                    Some("org.freedesktop.portal.Request"),
                    "Close",
                    &(),
                )
                .await;
        }
        Some(())
    }
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, work(conn)).await;
}

/// How a press ended.
enum Pressed {
    Done,
    /// The caller stopped waiting before the keys went out: the portal is not at fault.
    CallerGone,
    /// The portal failed or ran past the deadline: the session is no good.
    Failed(anyhow::Error),
}

impl Live {
    async fn close(self) {
        close_session(&self.session).await;
    }

    async fn notify(&self, keysym: u32, pressed: bool) -> Result<(), ashpd::Error> {
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        self.portal
            .notify_keyboard_keysym(&self.session, keysym as i32, state, Default::default())
            .await
    }

    /// The paste keys, each event bounded by what is left of `deadline`. Stops as soon as the
    /// caller is gone or the deadline passes. Keys already pressed are then released (best
    /// effort, briefly) so Ctrl is never left held.
    async fn press(
        &self,
        key: PasteKey,
        deadline: Instant,
        caller: &oneshot::Sender<anyhow::Result<()>>,
    ) -> Pressed {
        let mut sent: Vec<(u32, bool)> = Vec::new();
        let mut outcome = Pressed::Done;
        for (keysym, pressed) in x11_key_sequence(&[], key) {
            if caller.is_closed() {
                outcome = Pressed::CallerGone;
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                outcome = Pressed::Failed(anyhow!("the keyboard portal did not answer in time"));
                break;
            }
            // Counted as sent even if it times out: it may have landed.
            sent.push((keysym, pressed));
            match tokio::time::timeout(left, self.notify(keysym, pressed)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    outcome = Pressed::Failed(e.into());
                    break;
                }
                Err(_) => {
                    outcome =
                        Pressed::Failed(anyhow!("the keyboard portal did not answer in time"));
                    break;
                }
            }
        }
        if !matches!(outcome, Pressed::Done) {
            for keysym in pending_releases(&sent) {
                let _ = tokio::time::timeout(RELEASE_TIMEOUT, self.notify(keysym, false)).await;
            }
        }
        outcome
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
            Command::Restore(reply) => {
                // Nobody waits any more (a paste that gave up): nothing to restore for.
                if reply.is_closed() {
                    continue;
                }
                if live.is_none() {
                    live = establish(&token_file, RESTORE_TIMEOUT, true, &status).await;
                }
                let _ = reply.send(*status.lock().unwrap_or_else(|e| e.into_inner()));
            }
            Command::Press(key, deadline, reply) => {
                // The caller gave up: pressing now would paste at a random later moment.
                if reply.is_closed() || Instant::now() >= deadline {
                    continue;
                }
                let Some(session) = live.as_ref() else {
                    let _ = reply.send(Err(anyhow!("keyboard access has not been allowed")));
                    continue;
                };
                match session.press(key, deadline, &reply).await {
                    Pressed::Done => {
                        let _ = reply.send(Ok(()));
                    }
                    Pressed::CallerGone => {}
                    Pressed::Failed(e) => {
                        let _ = reply.send(Err(e));
                        // Status first: closing a stuck portal is bounded, but never gates it.
                        set_status(&status, KeyboardStatus::NotAsked);
                        if let Some(dead) = live.take() {
                            dead.close().await;
                        }
                        live = establish(&token_file, RESTORE_TIMEOUT, true, &status).await;
                    }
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
/// token file (saved on a grant, deleted for a rejected token). `silent` means a restore: a
/// refused Start is then a rejected token rather than a refusal. A restore is not tried while
/// the screen is locked (GNOME refuses to create the session then); the token is kept.
async fn establish(
    token_file: &Path,
    wait: Duration,
    silent: bool,
    status: &Mutex<KeyboardStatus>,
) -> Option<Live> {
    if silent && read_token(token_file).is_none() {
        return None;
    }
    if silent && locked_now().await {
        set_status(
            status,
            keyboard_status_from_start(StartOutcome::Unavailable),
        );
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
        // A slow or unavailable portal says nothing about the token: keep it for the next
        // paste or restore.
        StartOutcome::Cancelled
        | StartOutcome::NoPortal
        | StartOutcome::TimedOut
        | StartOutcome::Unavailable => {}
    }
    live
}

/// Whether the screen is locked, asked off the async runtime (logind is a blocking call).
async fn locked_now() -> bool {
    tauri::async_runtime::spawn_blocking(screen_locked)
        .await
        .unwrap_or(false)
}

/// How a portal call failed. Only an answer to the Start request (`at_start`) can be a
/// refusal: a `Response` error there is the portal saying no. Errors from creating the
/// session or selecting devices, and D-Bus errors anywhere, are not about the token.
fn portal_failure(e: &ashpd::Error, at_start: bool) -> PortalFailure {
    match e {
        ashpd::Error::Response(_) if at_start => PortalFailure::Refused,
        ashpd::Error::PortalNotFound(_) => PortalFailure::NoPortal,
        _ => PortalFailure::Other,
    }
}

/// What a setup call (create session, select devices) that never answered counts as: for a
/// silent restore a slow portal (the token is kept); for an ask, as before, a no.
fn setup_timed_out(silent: bool) -> StartOutcome {
    if silent {
        StartOutcome::TimedOut
    } else {
        StartOutcome::Cancelled
    }
}

/// One try at a session. Returns how it went, the session, and the token to keep.
async fn connect(
    token: Option<String>,
    wait: Duration,
    silent: bool,
) -> (StartOutcome, Option<Live>, Option<String>) {
    let failed = |e: &ashpd::Error, at_start: bool| {
        if silent {
            eprintln!("keyboard restore failed: {e}");
        }
        start_outcome_from_failure(portal_failure(e, at_start), silent)
    };
    // A silent restore at login may meet a portal that is still starting: it gets longer, and
    // running out of time there keeps the token. An ask keeps the short limit, where a portal
    // that never answers is as good as none.
    let setup = if silent {
        RESTORE_TIMEOUT
    } else {
        CALL_TIMEOUT
    };
    // Our own connection (not ashpd's shared one), so the pending request can be closed on it.
    let opened = tokio::time::timeout(setup, async {
        let conn = zbus6::Connection::session().await.ok()?;
        let portal = RemoteDesktop::with_connection(conn.clone()).await.ok()?;
        Some((conn, portal))
    })
    .await;
    let (conn, portal) = match opened {
        Ok(Some(opened)) => opened,
        // An error (no such service, no owner for the name) is a real "no portal" for an ask.
        // A silent restore at login may just be early (the portal not up yet): it keeps the
        // token and stays NotAsked, so the next paste tries again.
        Ok(None) => {
            return (
                start_outcome_from_failure(PortalFailure::NoPortal, silent),
                None,
                None,
            )
        }
        Err(_) if silent => return (StartOutcome::TimedOut, None, None),
        Err(_) => return (StartOutcome::NoPortal, None, None),
    };
    let session = match tokio::time::timeout(setup, portal.create_session(Default::default())).await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return (failed(&e, false), None, None),
        Err(_) => return (setup_timed_out(silent), None, None),
    };
    let options = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token.as_deref());
    match tokio::time::timeout(setup, portal.select_devices(&session, options)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            close_session(&session).await;
            return (failed(&e, false), None, None);
        }
        Err(_) => {
            close_session(&session).await;
            return (setup_timed_out(silent), None, None);
        }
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
            close_session(&session).await;
            return (failed(&e, true), None, None);
        }
        Err(_elapsed) => {
            // Close the request to dismiss a dialog nobody is looking at (the session close
            // alone leaves it on screen).
            dismiss_requests(&conn).await;
            close_session(&session).await;
            return (StartOutcome::TokenRejected, None, None);
        }
    };
    if !selected.devices().contains(DeviceType::KEYBOARD) {
        close_session(&session).await;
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
    // Appended, not `with_extension`: a dotted launch key must not share another's temp file.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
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
