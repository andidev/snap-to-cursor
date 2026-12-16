//! Updates: check GitHub for a newer release. With "Install updates automatically" on, fetch
//! it in the background and hold it ready to restart into; otherwise tell the owner once per
//! version and install only when they click.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use futures_util::future::BoxFuture;
use crate::i18n::t;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::sync::watch;
use url::Url;

use crate::busy::{blocks, Busy, Moment};
use crate::notify::Notifier;
use crate::queue::Queue;
use crate::quiet::{is_quiet, slept, wake_still_on, WAKE_WINDOW};

/// `latest` only resolves to published releases, so drafts never reach users.
pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/andidev/snap-to-cursor/releases/latest/download/latest.json";
/// Replaces the endpoint, to prove an update against drafts before publishing. Safe in
/// release builds: every update is still verified against the public key in tauri.conf.json.
pub const OVERRIDE_ENV: &str = "SNAPTOCURSOR_UPDATE_URL";
/// The question before restarting while an agent waits for a capture.
pub fn confirm_text() -> String {
    t("update-confirm-text", &[])
}

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
/// How often the loop looks at the clock, and for a quiet moment to restart into a ready
/// update. Sleep timers stop while the Mac sleeps, so the schedule is kept in wall-clock time
/// and only this short tick is a timer.
const TICK: Duration = Duration::from_secs(60);
/// How often the loop reads the time asleep to see a wake (`quiet::slept`), and tries the
/// wake moment while it lasts, while an update waits to restart by itself. Reads nothing else.
const PROBE: Duration = Duration::from_secs(5);
/// The same, with nothing waiting to restart: often enough to check on waking.
const SLOW_PROBE: Duration = TICK;
/// On waking, check only when the last check is older than this.
const WAKE_STALE: Duration = Duration::from_secs(60 * 60);
/// How long after the app starts an update that became ready can still restart as at launch.
const LAUNCH_WINDOW: Duration = Duration::from_secs(5 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
/// A stalled download gives up, so the menu can't stay on "Downloading update…".
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// When to check next: 6 hours after a check that worked, an hour after one that failed.
pub fn next_check(succeeded: bool, now: SystemTime) -> SystemTime {
    now + if succeeded { CHECK_EVERY } else { RETRY_AFTER }
}

/// Whether the loop should check now: when the next check is due, or when the computer has
/// just woken (`woke`, see `quiet::slept`) and the last check is over an hour old.
pub fn should_check_now(
    now: SystemTime,
    due: SystemTime,
    woke: bool,
    checked_at: Option<SystemTime>,
) -> bool {
    if now >= due {
        return true;
    }
    let stale = checked_at.is_none_or(|c| now.duration_since(c).unwrap_or_default() > WAKE_STALE);
    woke && stale
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    Found(String),
    UpToDate,
    Failed(String),
}

/// Whether finding a new version sends the notification. A check the owner asked for answers
/// in its own dialog or in Settings, so it finds quietly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Announce {
    Notify,
    Quiet,
}

/// The background schedule and what the last check found, for Settings.
struct Schedule {
    due: SystemTime,
    checked_at: Option<SystemTime>,
    check_failed: bool,
}

/// Runs `fut`, giving up after `limit` with the error `timed_out`.
pub async fn with_timeout<T>(
    limit: Duration,
    timed_out: String,
    fut: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(limit, fut).await.unwrap_or_else(|_| Err(timed_out))
}

/// The update endpoint: the override when it is an http(s) URL, else the default.
pub fn endpoint(override_value: Option<&str>) -> Url {
    let default = || Url::parse(DEFAULT_ENDPOINT).expect("DEFAULT_ENDPOINT is a URL");
    match override_value {
        None => default(),
        Some(raw) => match Url::parse(raw) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => url,
            _ => {
                eprintln!("ignoring {OVERRIDE_ENV}={raw:?}: not an http(s) URL");
                default()
            }
        },
    }
}

/// Debug and e2e builds never check, so a dev build can't offer to replace itself.
pub fn should_check(debug_build: bool) -> bool {
    !debug_build
}

/// Restarting would drop a request an agent is waiting on, so ask first.
pub fn needs_confirm(pending_requests: usize) -> bool {
    pending_requests > 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Available { version: String },
    Downloading { version: String },
    /// Fetched and waiting to restart into: on disk on the Mac and in an AppImage, the
    /// installer's bytes in memory on Windows.
    Ready { version: String },
}

/// Where the app's menu lives, as the update notification names it.
/// Which menu the announcement points to: SnapToCursor's own on Linux, the menu bar's elsewhere.
const MENU: &str = if cfg!(target_os = "linux") { "linux" } else { "menubar" };
/// The English the announcement uses for [`MENU`], for tests.
#[cfg(all(test, target_os = "linux"))]
const MENU_NAME: &str = "SnapToCursor\u{2019}s menu";
#[cfg(all(test, not(target_os = "linux")))]
const MENU_NAME: &str = "the menu bar menu";

/// Whether this install can replace itself. A Linux package install can't (the package
/// manager owns it): there the update opens the release page instead.
pub fn self_update_supported() -> bool {
    #[cfg(target_os = "linux")]
    return crate::platform::linux_rules::self_update_allowed(
        std::env::var_os("APPIMAGE").as_deref(),
    );
    #[cfg(not(target_os = "linux"))]
    true
}

/// The menu item for a phase: its text and whether it can be clicked.
pub fn menu_label(phase: &Phase, self_update: bool) -> Option<(String, bool)> {
    match phase {
        Phase::Idle => None,
        Phase::Available { version } if self_update => {
            Some((t("update-menu-install", &[("version", version.as_str().into())]), true))
        }
        Phase::Available { version } => {
            Some((t("update-menu-get", &[("version", version.as_str().into())]), true))
        }
        Phase::Downloading { .. } => Some((t("update-menu-downloading", &[]), false)),
        Phase::Ready { version } => {
            Some((t("update-menu-restart", &[("version", version.as_str().into())]), true))
        }
    }
}

/// The notification for a newly found version: its title and text.
pub fn announcement(version: &str, self_update: bool) -> (String, String) {
    let args = [("version", version.into()), ("menu", MENU.into())];
    let text = if self_update {
        t("update-announce-install", &args)
    } else {
        t("update-announce-get", &args)
    };
    (t("update-available-title", &args), text)
}

/// Whether `current` is newer than `last`, the version that ran before. No `last` (a first
/// install) or one that isn't a version: no.
pub fn updated_from(last: Option<&str>, current: &str) -> bool {
    let (Some(last), Ok(current)) = (last, semver::Version::parse(current.trim())) else {
        return false;
    };
    semver::Version::parse(last.trim()).is_ok_and(|last| current > last)
}

/// The release page for `version`, with its notes.
pub fn release_notes_url(version: &str) -> String {
    format!("https://github.com/andidev/snap-to-cursor/releases/tag/v{version}")
}

/// The "Updated to X" notification: its title and text. The Mac's is clicked to open the
/// release notes; elsewhere the text points to the menu's "What's New" item.
pub fn updated_notice(version: &str) -> (String, String) {
    let args = [("version", version.into()), ("menu", MENU.into())];
    let text = if cfg!(target_os = "macos") {
        t("update-updated-text-mac", &args)
    } else {
        t("update-updated-text-menu", &args)
    };
    (t("update-updated-title", &args), text)
}

/// The "What's New in X" menu item's text (Windows and Linux).
pub fn whats_new_text(version: &str) -> String {
    t("update-whats-new", &[("version", version.into())])
}

/// Whether the "What's New" item stays in the menu in `phase`: until the next update is
/// ready or installing.
pub fn keeps_whats_new(phase: &Phase) -> bool {
    matches!(phase, Phase::Idle | Phase::Available { .. })
}

/// At launch (Windows and Linux): the version the "What's New" item is for, if any. A launch
/// that just announced `announced` remembers it in `marker`, so the item survives restarts
/// until [`forget_whats_new`].
pub fn whats_new_at_launch(marker: &Path, announced: Option<&str>, current: &str) -> Option<String> {
    if let Some(version) = announced {
        if let Err(e) = std::fs::write(marker, version) {
            eprintln!("couldn't remember the What's New version: {e}");
        }
    }
    let remembered = std::fs::read_to_string(marker).ok()?;
    (remembered.trim() == current).then(|| current.to_string())
}

/// The next update is on its way: the "What's New" item goes for good.
pub fn forget_whats_new(marker: &Path) {
    match std::fs::remove_file(marker) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("couldn't forget the What's New version: {e}")
        }
        _ => {}
    }
}

/// At launch: say "Updated to X" once if this version is newer than the one that ran last,
/// and remember this one. Returns the version announced.
pub fn note_launch(last_version_file: &Path, current: &str, notifier: &dyn Notifier) -> Option<String> {
    let last = std::fs::read_to_string(last_version_file).ok();
    let updated = updated_from(last.as_deref(), current);
    if updated {
        let (title, text) = updated_notice(current);
        notifier.notify_link(&title, &text, &release_notes_url(current));
    }
    let written = last_version_file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(last_version_file, current));
    if let Err(e) = written {
        eprintln!("couldn't remember the version that ran: {e}");
    }
    updated.then(|| current.to_string())
}

/// The update settings, saved as `updates.json`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateConfig {
    /// Download a new version in the background and install it at a quiet moment.
    pub auto_install: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        UpdateConfig { auto_install: true }
    }
}

impl UpdateConfig {
    /// A missing or broken file gives the default.
    pub fn load(path: &Path) -> UpdateConfig {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        crate::delivery::write_atomic(path, &bytes).map_err(|e| e.to_string())
    }
}

/// What Settings shows.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UpdateView {
    pub current: String,
    pub available: Option<String>,
    pub downloading: bool,
    /// `available` is fetched and installs on a restart.
    pub ready: bool,
    /// False for a Linux package install: Settings offers the download page, not an install.
    pub self_update: bool,
    /// "Install updates automatically": always false for a package install.
    pub auto_install: bool,
    /// A check is running.
    pub checking: bool,
    /// When the last check ran, in unix seconds; none before the first.
    pub checked_at: Option<u64>,
    /// The last check couldn't reach the update server.
    pub check_failed: bool,
}

pub struct Updates {
    current: String,
    /// The last version announced with a notification, so a restart doesn't repeat it.
    notified_file: PathBuf,
    notifier: Arc<dyn Notifier>,
    phase: watch::Sender<Phase>,
    /// Serializes `found` so two checks can't both announce the same version.
    announce: Mutex<()>,
    /// Set while an install runs, so a second click (menu and Settings) can't start another.
    installing: AtomicBool,
    /// True while `auto_fetch_with` runs (cleared after its install guard), so a click
    /// meanwhile waits for it instead of being dropped.
    auto_fetching: watch::Sender<bool>,
    /// See `self_update_supported`.
    self_update: bool,
    config_file: PathBuf,
    config: Mutex<UpdateConfig>,
    /// Held while a check runs, so the menu, Settings and the schedule never check at once.
    check: tokio::sync::Mutex<()>,
    schedule: Mutex<Schedule>,
}

/// Held while an install runs; dropping it lets the next one start.
pub struct InstallGuard<'a>(&'a AtomicBool);

impl Drop for InstallGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Updates {
    pub fn new(
        current: &str,
        notified_file: PathBuf,
        notifier: Arc<dyn Notifier>,
        self_update: bool,
        config_file: PathBuf,
    ) -> Arc<Updates> {
        let config = Mutex::new(UpdateConfig::load(&config_file));
        Arc::new(Updates {
            current: current.to_string(),
            notified_file,
            notifier,
            phase: watch::Sender::new(Phase::Idle),
            announce: Mutex::new(()),
            installing: AtomicBool::new(false),
            auto_fetching: watch::Sender::new(false),
            self_update,
            config_file,
            config,
            check: tokio::sync::Mutex::new(()),
            schedule: Mutex::new(Schedule {
                due: SystemTime::UNIX_EPOCH,
                checked_at: None,
                check_failed: false,
            }),
        })
    }

    pub fn self_update(&self) -> bool {
        self.self_update
    }

    /// The setting, false where the app can't update itself.
    pub fn auto_install(&self) -> bool {
        self.self_update && self.config.lock().unwrap().auto_install
    }

    pub fn set_auto_install(&self, on: bool) -> Result<(), String> {
        let mut config = self.config.lock().unwrap();
        let next = UpdateConfig { auto_install: on };
        next.save(&self.config_file)?;
        *config = next;
        Ok(())
    }

    /// None while another install runs.
    pub fn try_start_install(&self) -> Option<InstallGuard<'_>> {
        self.installing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| InstallGuard(&self.installing))
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn phase(&self) -> Phase {
        self.phase.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Phase> {
        self.phase.subscribe()
    }

    pub fn view(&self) -> UpdateView {
        let (available, downloading, ready) = match self.phase() {
            Phase::Idle => (None, false, false),
            Phase::Available { version } => (Some(version), false, false),
            Phase::Downloading { version } => (Some(version), true, false),
            Phase::Ready { version } => (Some(version), false, true),
        };
        let schedule = self.schedule.lock().unwrap();
        UpdateView {
            current: self.current.clone(),
            available,
            downloading,
            ready,
            self_update: self.self_update,
            auto_install: self.auto_install(),
            checking: self.checking(),
            checked_at: schedule
                .checked_at
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
            check_failed: schedule.check_failed,
        }
    }

    /// Waits for any running check, then holds the check until the guard drops.
    pub async fn lock_check(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.check.lock().await
    }

    pub fn checking(&self) -> bool {
        self.check.try_lock().is_err()
    }

    /// When the background loop checks next.
    pub fn due(&self) -> SystemTime {
        self.schedule.lock().unwrap().due
    }

    pub fn checked_at(&self) -> Option<SystemTime> {
        self.schedule.lock().unwrap().checked_at
    }

    /// Apply a check's result: offer or take back the update, note when it ran and whether it
    /// failed, and move the next scheduled check on from now.
    pub fn record(
        &self,
        result: Result<Option<String>, String>,
        announce: Announce,
        now: SystemTime,
    ) -> CheckOutcome {
        {
            let mut schedule = self.schedule.lock().unwrap();
            schedule.due = next_check(result.is_ok(), now);
            schedule.checked_at = Some(now);
            schedule.check_failed = result.is_err();
        }
        match result {
            Ok(Some(version)) => {
                self.found_with(&version, announce);
                CheckOutcome::Found(version)
            }
            Ok(None) => {
                self.none_available();
                CheckOutcome::UpToDate
            }
            Err(e) => {
                self.check_failed(&e);
                CheckOutcome::Failed(e)
            }
        }
    }

    /// A newer version exists: offer it, and notify once per version across restarts.
    pub fn found(&self, version: &str) {
        self.found_with(version, Announce::Notify);
    }

    /// As `found`; `Announce::Quiet` offers it and marks it announced without notifying.
    /// With "Install updates automatically" on it only offers it: `auto_fetch_with` then
    /// marks it announced once fetched, or announces it when the app can't replace itself.
    pub fn found_with(&self, version: &str, announce: Announce) {
        self.offer(version, (!self.auto_install()).then_some(announce));
    }

    /// Offer `version`; with `announce`, notify (or only mark it announced) once per version.
    /// A version already ready stays ready; a different one is offered in its place.
    fn offer(&self, version: &str, announce: Option<Announce>) {
        let _guard = self.announce.lock().unwrap();
        match self.phase() {
            Phase::Downloading { .. } => return,
            Phase::Ready { version: ready } if ready == version => {}
            _ => {
                self.phase.send_replace(Phase::Available { version: version.to_string() });
            }
        }
        let Some(announce) = announce else {
            return;
        };
        let announced = std::fs::read_to_string(&self.notified_file).unwrap_or_default();
        if announced.trim() == version {
            return;
        }
        if announce == Announce::Notify {
            let (title, text) = announcement(version, self.self_update);
            self.notifier.notify(&title, &text);
        }
        if let Err(e) = std::fs::write(&self.notified_file, version) {
            eprintln!("could not save {}: {e}", self.notified_file.display());
        }
    }

    /// Offline or GitHub down: try again at the next check.
    pub fn check_failed(&self, err: &str) {
        eprintln!("update check failed: {err}");
    }

    pub fn downloading(&self) {
        let version = match self.phase() {
            Phase::Available { version } | Phase::Downloading { version } => version,
            Phase::Idle | Phase::Ready { .. } => return,
        };
        self.phase.send_replace(Phase::Downloading { version });
    }

    /// `version` is fetched: hold it ready, marked announced so turning the setting off later
    /// doesn't announce it.
    fn fetched(&self, version: &str) {
        self.phase.send_replace(Phase::Ready { version: version.to_string() });
        self.offer(version, Some(Announce::Quiet));
    }

    /// An automatic fetch failed: offer `version` again, silently; the next check retries.
    fn fetch_failed(&self, version: &str, err: &str) {
        eprintln!("update download failed: {err}");
        self.phase.send_replace(Phase::Available { version: version.to_string() });
    }

    /// A check found nothing newer: take back an offer, unless it's being installed.
    pub fn none_available(&self) {
        if matches!(self.phase(), Phase::Available { .. }) {
            self.phase.send_replace(Phase::Idle);
        }
    }

    pub fn stop_downloading(&self) {
        if matches!(self.phase(), Phase::Downloading { .. }) {
            self.phase.send_replace(Phase::Idle);
        }
    }

    /// The offered release was taken back while installing.
    pub fn withdrawn(&self) {
        self.stop_downloading();
        self.notifier.notify(&t("update-failed-title", &[]), &t("update-gone", &[]));
    }

    /// Downloaded, but the owner chose not to restart now.
    pub fn installed_for_next_launch(&self, version: &str) {
        self.stop_downloading();
        self.notifier.notify(
            &t("update-installed-title", &[("version", version.into())]),
            &t("update-installed-text", &[]),
        );
    }

    /// Restarting into the ready version failed (Windows: the installer, whose bytes are gone
    /// now): offer it again, so the next check fetches it again and a click installs it. Tell
    /// the owner only when they clicked.
    fn apply_failed(&self, err: &str, tell_owner: bool) {
        eprintln!("update failed: {err}");
        if let Phase::Ready { version } = self.phase() {
            self.phase.send_replace(Phase::Available { version });
        }
        if tell_owner {
            self.notifier.notify(&t("update-failed-title", &[]), err);
        }
    }

    pub fn install_failed(&self, err: &str) {
        eprintln!("update failed: {err}");
        if let Phase::Downloading { version } = self.phase() {
            self.phase.send_replace(Phase::Available { version });
        }
        self.notifier.notify(&t("update-failed-title", &[]), err);
    }
}

fn configured_endpoint() -> Url {
    endpoint(std::env::var(OVERRIDE_ENV).ok().as_deref())
}

async fn check_once(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let updater = app
        .updater_builder()
        .endpoints(vec![configured_endpoint()])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    with_timeout(CHECK_TIMEOUT, t("update-check-timed-out", &[]), async {
        updater.check().await.map_err(|e| e.to_string())
    })
    .await
}

/// Wait for any running check, ask the update server, and apply the result.
async fn check_and_record(app: &AppHandle, updates: &Updates, announce: Announce) -> CheckOutcome {
    let _checking = updates.lock_check().await;
    let result = check_once(app).await.map(|update| update.map(|u| u.version));
    updates.record(result, announce, SystemTime::now())
}

/// Whether a check's outcome starts an automatic fetch.
fn fetches_after(outcome: &CheckOutcome, updates: &Updates) -> bool {
    matches!(outcome, CheckOutcome::Found(_)) && updates.auto_install()
}

/// Check now: wait for any running check, ask the update server, and apply the result.
/// With "Install updates automatically" on, a version found starts fetching in the background.
pub async fn check_now(app: &AppHandle, updates: &Arc<Updates>, announce: Announce) -> CheckOutcome {
    let outcome = check_and_record(app, updates, announce).await;
    if fetches_after(&outcome, updates) {
        if let Some(host) = installer(app) {
            let updates = updates.clone();
            tauri::async_runtime::spawn(async move { auto_fetch_with(&updates, &*host).await });
        }
    }
    outcome
}

/// What the quiet-moment restart reads from the computer, so tests can stand in for it.
pub trait QuietHost: Send + Sync {
    /// Time since the last keyboard or mouse input; `None` when it can't be read. May block.
    fn idle(&self) -> Option<Duration>;
    /// What is under way now. May block for a few hundred ms.
    fn busy(&self) -> Busy;
    /// Monotonic time since the app started.
    fn since_start(&self) -> Duration;
}

/// The quiet moment a tick tries: the launch, once, while the app is young; else idle. The
/// wake moment is tried by the loop's probe instead.
pub fn pick_moment(launch_tried: bool, since_start: Duration) -> Moment {
    if !launch_tried && since_start < LAUNCH_WINDOW {
        Moment::Launch
    } else {
        Moment::Idle
    }
}

/// Whether there is a fetched update to restart into by itself.
fn ready_to_restart(updates: &Updates) -> bool {
    updates.auto_install() && matches!(updates.phase(), Phase::Ready { .. })
}

/// Restart into the ready update if `moment` is quiet and nothing is under way. Never asks:
/// an agent waiting counts as busy. Busy is read right before the restart, then idle again, so
/// a shortcut or a keypress a moment earlier wins. Blocks while it reads idle time and busy
/// signals: call it off the main thread. True when it restarted (on Windows: started the installer).
pub fn try_quiet_restart(
    updates: &Updates,
    quiet: &dyn QuietHost,
    host: &dyn InstallHost,
    moment: Moment,
    since_wake: Option<Duration>,
) -> bool {
    ready_to_restart(updates) && restart_if_quiet(updates, quiet.idle(), quiet, host, moment, since_wake)
}

/// `try_quiet_restart` with the idle time already read.
fn restart_if_quiet(
    updates: &Updates,
    idle: Option<Duration>,
    quiet: &dyn QuietHost,
    host: &dyn InstallHost,
    moment: Moment,
    since_wake: Option<Duration>,
) -> bool {
    if !is_quiet(moment, idle, quiet.since_start(), since_wake) {
        return false;
    }
    // Taken after the idle read, so a click is kept out only while busy is read.
    let Some(_installing) = updates.try_start_install() else {
        return false;
    };
    if !ready_to_restart(updates) || blocks(&quiet.busy(), moment) {
        return false;
    }
    // Reading busy can take a while: input meanwhile wins too.
    if !is_quiet(moment, quiet.idle(), quiet.since_start(), since_wake) {
        return false;
    }
    match host.apply_and_restart() {
        Ok(()) => true,
        Err(e) => {
            updates.apply_failed(&e, false);
            false
        }
    }
}

/// How long the loop sleeps between probes: [`PROBE`] while an update waits to restart by
/// itself, else [`SLOW_PROBE`].
fn probe_every(updates: &Updates) -> Duration {
    if ready_to_restart(updates) {
        PROBE
    } else {
        SLOW_PROBE
    }
}

/// The app's [`QuietHost`]: the system's idle time and [`crate::busy::gather`].
struct TauriQuietHost {
    app: AppHandle,
    started: Instant,
}

impl QuietHost for TauriQuietHost {
    fn idle(&self) -> Option<Duration> {
        crate::platform::idle_seconds().map(Duration::from_secs)
    }

    fn busy(&self) -> Busy {
        crate::busy::gather(&self.app)
    }

    fn since_start(&self) -> Duration {
        self.started.elapsed()
    }
}

/// Check shortly after launch, then every 6 hours by the clock (an hour after a failure),
/// and when the computer wakes if the last check is over an hour old. With "Install updates
/// automatically" on, fetch what a check finds, then restart into it at a quiet moment:
/// launch or idle (tried each [`TICK`]), or wake (tried each [`PROBE`] while it lasts).
/// `started` is when the app started.
pub async fn run(app: AppHandle, updates: Arc<Updates>, started: Instant) {
    let quiet: Arc<dyn QuietHost> = Arc::new(TauriQuietHost { app: app.clone(), started });
    tokio::time::sleep(FIRST_CHECK_DELAY).await;
    let mut asleep_before = crate::platform::time_asleep();
    // `None` so the first pass is a tick.
    let mut last_tick: Option<Instant> = None;
    // When the last sleep was seen, while its wake moment may still come.
    let mut woke_at: Option<Instant> = None;
    let mut launch_tried = false;
    loop {
        let now = SystemTime::now();
        let asleep = crate::platform::time_asleep();
        let woke = slept(asleep_before, asleep);
        asleep_before = asleep;
        if woke {
            woke_at = Some(Instant::now());
        }
        let tick = woke || last_tick.is_none_or(|t| t.elapsed() >= TICK);
        if tick {
            last_tick = Some(Instant::now());
            if should_check_now(now, updates.due(), woke, updates.checked_at()) {
                let outcome = check_and_record(&app, &updates, Announce::Notify).await;
                if fetches_after(&outcome, &updates) {
                    if let Some(host) = installer(&app) {
                        auto_fetch_with(&updates, &*host).await;
                    }
                }
            }
        }
        woke_at = woke_at.filter(|at| at.elapsed() <= WAKE_WINDOW);
        let host = installer(&app).filter(|_| ready_to_restart(&updates));
        if let (Some(host), Some(at)) = (host.clone(), woke_at) {
            let (updates, quiet) = (updates.clone(), quiet.clone());
            // Off the async workers, since idle and busy reads block; awaited, so one idle read
            // never starts while another is still out.
            let still_on = tauri::async_runtime::spawn_blocking(move || {
                let since_wake = at.elapsed();
                let idle = quiet.idle();
                if !wake_still_on(since_wake, idle) {
                    return false;
                }
                restart_if_quiet(&updates, idle, &*quiet, &*host, Moment::Wake, Some(since_wake));
                true
            })
            .await
            .unwrap_or(false);
            if !still_on {
                woke_at = None;
            }
        } else if let (Some(host), true) = (host, tick) {
            let moment = pick_moment(launch_tried, quiet.since_start());
            launch_tried |= moment == Moment::Launch;
            let (updates, quiet) = (updates.clone(), quiet.clone());
            let _ = tauri::async_runtime::spawn_blocking(move || {
                try_quiet_restart(&updates, &*quiet, &*host, moment, None)
            })
            .await;
        }
        tokio::time::sleep(probe_every(&updates)).await;
    }
}

/// What `install_with` needs from the app, so tests can stand in for it.
pub trait InstallHost: Send + Sync {
    /// The ids of the requests agents are waiting on.
    fn waiting_requests(&self) -> Vec<String>;
    /// Asks [`confirm_text`]; true to go ahead.
    fn confirm(&self) -> BoxFuture<'_, bool>;
    /// The newest version, kept for `download`.
    fn check(&self) -> BoxFuture<'_, Result<Option<String>, String>>;
    /// Downloads and installs the version `check` returned.
    fn download(&self) -> BoxFuture<'_, Result<(), String>>;
    fn restart(&self);
    /// Whether this install may be replaced without asking for a password.
    fn can_replace_self(&self) -> bool;
    /// Fetches the version `check` returned so a restart installs it.
    fn fetch(&self) -> BoxFuture<'_, Result<(), String>>;
    /// Restarts into the fetched version; returns only when that failed.
    fn apply_and_restart(&self) -> Result<(), String>;
}

/// Fetch the offered version in the background and hold it `Ready`, without a word to the
/// owner: a failure is logged and retried at the next check. An install the app can't replace
/// by itself is announced instead, for today's click.
pub async fn auto_fetch_with(updates: &Updates, host: &dyn InstallHost) {
    let Some(installing) = updates.try_start_install() else {
        return;
    };
    // Fields drop in order: the install guard first, then the flag a waiting click watches.
    let _held = (installing, AutoFetching::start(updates));
    let Phase::Available { version: offered } = updates.phase() else {
        return;
    };
    if !updates.auto_install() {
        // Turned off since the check: today's offer, announced once per version.
        return updates.found_with(&offered, Announce::Notify);
    }
    if !host.can_replace_self() {
        return updates.offer(&offered, Some(Announce::Notify));
    }
    updates.downloading();
    let version = match host.check().await {
        // Something newer than the offer: `check` kept it, so fetch that.
        Ok(Some(latest)) => latest,
        Ok(None) => return updates.stop_downloading(),
        Err(e) => return updates.fetch_failed(&offered, &e),
    };
    match host.fetch().await {
        Ok(()) => updates.fetched(&version),
        Err(e) => updates.fetch_failed(&version, &e),
    }
}

/// Marks an automatic fetch as running until dropped.
struct AutoFetching<'a>(&'a Updates);

impl<'a> AutoFetching<'a> {
    fn start(updates: &'a Updates) -> AutoFetching<'a> {
        updates.auto_fetching.send_replace(true);
        AutoFetching(updates)
    }
}

impl Drop for AutoFetching<'_> {
    fn drop(&mut self) {
        self.0.auto_fetching.send_replace(false);
    }
}

/// The owner clicked the update (menu, Settings or the check's dialog). A click during an
/// automatic fetch waits for it, then restarts into what it fetched, or installs as today
/// when the fetch didn't finish.
pub async fn install_clicked_with(updates: &Updates, host: &dyn InstallHost) {
    let mut fetching = updates.auto_fetching.subscribe();
    let _ = fetching.wait_for(|running| !*running).await;
    if matches!(updates.phase(), Phase::Ready { .. }) {
        restart_ready_with(updates, host).await;
    } else {
        install_with(updates, host).await;
    }
}

/// Restart into the fetched version. Asks first when an agent is waiting.
pub async fn restart_ready_with(updates: &Updates, host: &dyn InstallHost) {
    let Some(_installing) = updates.try_start_install() else {
        return;
    };
    if !matches!(updates.phase(), Phase::Ready { .. }) {
        return;
    }
    if needs_confirm(host.waiting_requests().len()) && !host.confirm().await {
        return;
    }
    if let Err(e) = host.apply_and_restart() {
        updates.apply_failed(&e, true);
    }
}

/// The `.app` a macOS binary runs from: `<bundle>.app/Contents/MacOS/<binary>`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let shaped = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    shaped.then(|| app.to_path_buf())
}

/// Whether the bundle of `exe` can be swapped for a new one without an admin password: both
/// the `.app` and the folder holding it are writable.
#[cfg(target_os = "macos")]
pub fn can_replace_bundle(exe: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let writable = |path: &Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            // SAFETY: a valid NUL-terminated path; `access` only reads it.
            .is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0)
    };
    bundle_of(exe).is_some_and(|app| writable(&app) && app.parent().is_some_and(writable))
}

/// Install the offered update and restart. Asks first when an agent is waiting, and again
/// before the restart only for a request that arrived during the download.
pub async fn install_with(updates: &Updates, host: &dyn InstallHost) {
    let Some(_installing) = updates.try_start_install() else {
        return;
    };
    let Phase::Available { version: offered } = updates.phase() else {
        return;
    };
    // The requests the owner agreed to drop by updating, so a request still waiting after
    // the download isn't asked about twice.
    let agreed = host.waiting_requests();
    if needs_confirm(agreed.len()) && !host.confirm().await {
        return;
    }
    updates.downloading();
    match host.check().await {
        Ok(Some(latest)) if latest == offered => {}
        Ok(Some(latest)) => {
            // Something newer came out since the offer: offer that instead of
            // installing a version the menu didn't name.
            updates.stop_downloading();
            return updates.found(&latest);
        }
        Ok(None) => return updates.withdrawn(),
        Err(e) => return updates.install_failed(&e),
    }
    if let Err(e) = host.download().await {
        return updates.install_failed(&e);
    }
    let arrived = host.waiting_requests().into_iter().filter(|id| !agreed.contains(id)).count();
    if needs_confirm(arrived) && !host.confirm().await {
        // Off Windows the new version is on disk now: with the setting on, hold it ready, so
        // a quiet moment or the menu restarts into it.
        if updates.auto_install() && !cfg!(windows) {
            return updates.fetched(&offered);
        }
        return updates.installed_for_next_launch(&offered);
    }
    host.restart();
}

/// The app's one install host, kept in Tauri's state so a version fetched in the background
/// is still there when the owner (or a quiet moment) restarts into it.
pub struct TauriInstallHost {
    app: AppHandle,
    queue: Arc<Queue>,
    update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// Windows: the fetched update and its installer's bytes, installed on restart.
    #[cfg(windows)]
    ready: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
}

impl TauriInstallHost {
    fn new(app: AppHandle, queue: Arc<Queue>) -> TauriInstallHost {
        TauriInstallHost {
            app,
            queue,
            update: Mutex::new(None),
            #[cfg(windows)]
            ready: Mutex::new(None),
        }
    }

    fn take_update(&self) -> Result<tauri_plugin_updater::Update, String> {
        self.update.lock().unwrap().take().ok_or_else(|| t("update-not-checked", &[]))
    }
}

/// Keep the app's install host, for `check_now` and the menu's install.
pub fn manage_installer(app: &AppHandle, queue: Arc<Queue>) {
    use tauri::Manager;
    app.manage(Arc::new(TauriInstallHost::new(app.clone(), queue)));
}

fn installer(app: &AppHandle) -> Option<Arc<TauriInstallHost>> {
    use tauri::Manager;
    app.try_state::<Arc<TauriInstallHost>>().map(|s| s.inner().clone())
}

impl InstallHost for TauriInstallHost {
    fn waiting_requests(&self) -> Vec<String> {
        self.queue.pending().into_iter().map(|r| r.id).collect()
    }

    fn confirm(&self) -> BoxFuture<'_, bool> {
        let app = self.app.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
                app.dialog()
                    .message(confirm_text())
                    .title(t("update-confirm-title", &[]))
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        t("update-and-restart", &[]),
                        t("dialog-cancel", &[]),
                    ))
                    .blocking_show()
            })
            .await
            .unwrap_or(false)
        })
    }

    fn check(&self) -> BoxFuture<'_, Result<Option<String>, String>> {
        Box::pin(async move {
            let update = check_once(&self.app).await?;
            let version = update.as_ref().map(|u| u.version.clone());
            *self.update.lock().unwrap() = update;
            Ok(version)
        })
    }

    fn download(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let update = self.take_update()?;
            with_timeout(DOWNLOAD_TIMEOUT, t("update-download-timed-out", &[]), async {
                update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
            })
            .await
        })
    }

    fn restart(&self) {
        // On the main thread `restart` skips `RunEvent::Exit`: discard an open editor here.
        crate::screenshot::ui::discard_on_exit(&self.app);
        self.app.restart();
    }

    fn can_replace_self(&self) -> bool {
        #[cfg(target_os = "macos")]
        return std::env::current_exe().is_ok_and(|exe| can_replace_bundle(&exe));
        #[cfg(not(target_os = "macos"))]
        true
    }

    fn fetch(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let update = self.take_update()?;
            with_timeout(DOWNLOAD_TIMEOUT, t("update-download-timed-out", &[]), async {
                // Windows: keep the installer, since installing quits the app.
                #[cfg(windows)]
                {
                    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
                    *self.ready.lock().unwrap() = Some((update, bytes));
                    Ok(())
                }
                // Mac and AppImage: put the new version in place; the restart starts it.
                #[cfg(not(windows))]
                update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
            })
            .await
        })
    }

    fn apply_and_restart(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            let Some((update, bytes)) = self.ready.lock().unwrap().take() else {
                return Err(t("update-not-checked", &[]));
            };
            // Installing quits the app without `RunEvent::Exit`: discard an open editor here.
            crate::screenshot::ui::discard_on_exit(&self.app);
            // The installer reopens the app; `install` only returns on failure.
            update.install(bytes).map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            self.restart();
            Ok(())
        }
    }
}

/// The menu's "Check for Updates…" item, and its text while a check runs.
/// Whether a check started from the menu is running, so a relabel keeps "Checking…".
static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The "Check for Updates…" item's text now: "Checking…" while a menu check runs.
pub fn check_item_text() -> String {
    if CHECKING.load(std::sync::atomic::Ordering::SeqCst) {
        checking_menu_text()
    } else {
        check_menu_text()
    }
}

pub fn check_menu_text() -> String {
    t("tray-check-updates", &[])
}
pub fn checking_menu_text() -> String {
    t("tray-checking-updates", &[])
}

/// The dialog a check from the menu ends with: its title, its text, and the label of the
/// button that installs (none when there is nothing to install).
pub fn result_dialog(
    outcome: &CheckOutcome,
    current: &str,
    self_update: bool,
) -> (String, String, Option<String>) {
    match outcome {
        CheckOutcome::Found(version) => {
            let (text, action) = if self_update {
                (
                    t("update-found-install", &[("current", current.into())]),
                    t("update-and-restart", &[]),
                )
            } else {
                (
                    t("update-found-get", &[("current", current.into())]),
                    t("update-get-version", &[("version", version.as_str().into())]),
                )
            };
            let title = t("update-available-title", &[("version", version.as_str().into())]);
            (title, text, Some(action))
        }
        CheckOutcome::UpToDate => (
            t("update-up-to-date-title", &[]),
            t("update-up-to-date-text", &[("current", current.into())]),
            None,
        ),
        CheckOutcome::Failed(e) => (t("update-check-failed-title", &[]), e.clone(), None),
    }
}

/// "Check for Updates…" in the menu: check now, then say what was found in a dialog, and
/// install when the owner chooses to. Development builds never check.
pub fn check_from_menu(
    app: AppHandle,
    updates: Arc<Updates>,
    queue: Arc<Queue>,
    item: tauri::menu::MenuItem<tauri::Wry>,
) {
    tauri::async_runtime::spawn(async move {
        CHECKING.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = item.set_text(checking_menu_text());
        let _ = item.set_enabled(false);
        let outcome = if should_check(cfg!(debug_assertions)) {
            check_now(&app, &updates, Announce::Quiet).await
        } else {
            CheckOutcome::Failed(t("update-checks-off-dev", &[]))
        };
        CHECKING.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = item.set_text(check_menu_text());
        let _ = item.set_enabled(true);
        let (title, text, action) = result_dialog(&outcome, updates.current(), updates.self_update());
        let dialog_app = app.clone();
        let chose_action = tauri::async_runtime::spawn_blocking(move || {
            use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
            let dialog = dialog_app.dialog().message(text).title(title);
            match action {
                Some(action) => dialog
                    .kind(MessageDialogKind::Info)
                    .buttons(MessageDialogButtons::OkCancelCustom(action, t("dialog-later", &[])))
                    .blocking_show(),
                None => {
                    let kind = if matches!(outcome, CheckOutcome::Failed(_)) {
                        MessageDialogKind::Warning
                    } else {
                        MessageDialogKind::Info
                    };
                    dialog.kind(kind).buttons(MessageDialogButtons::Ok).blocking_show();
                    false
                }
            }
        })
        .await
        .unwrap_or(false);
        if chose_action {
            start_install(app, updates, queue);
        }
    });
}

/// Where an install that can't replace itself sends the owner for the new version.
#[cfg(target_os = "linux")]
const RELEASES_PAGE: &str = "https://github.com/andidev/snap-to-cursor/releases/latest";

/// Begin installing the offered update in the background, or restart into one already
/// fetched. A `.deb` install can't replace itself (the package manager owns it), so on Linux
/// outside an AppImage this opens the releases page instead and downloads nothing.
pub fn start_install(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>) {
    #[cfg(target_os = "linux")]
    if !updates.self_update() {
        crate::platform::open_url(RELEASES_PAGE);
        return;
    }
    tauri::async_runtime::spawn(install(app, updates, queue));
}

pub async fn install(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>) {
    let host = installer(&app).unwrap_or_else(|| Arc::new(TauriInstallHost::new(app, queue)));
    install_clicked_with(&updates, &*host).await;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_check_item_keeps_saying_checking_while_a_check_runs() {
        CHECKING.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(check_item_text(), checking_menu_text());
        CHECKING.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(check_item_text(), check_menu_text());
    }

    use super::*;
    use crate::notify::Notifier;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct FakeNotifier(Mutex<Vec<(String, String)>>);

    impl Notifier for FakeNotifier {
        fn notify(&self, title: &str, body: &str) {
            self.0.lock().unwrap().push((title.into(), body.into()));
        }
    }

    impl FakeNotifier {
        fn sent(&self) -> Vec<(String, String)> {
            self.0.lock().unwrap().clone()
        }
    }

    /// With "Install updates automatically" off: today's behaviour.
    fn updates(dir: &tempfile::TempDir, notifier: &Arc<FakeNotifier>) -> Arc<Updates> {
        with_auto(dir, notifier, false)
    }

    fn with_auto(dir: &tempfile::TempDir, notifier: &Arc<FakeNotifier>, on: bool) -> Arc<Updates> {
        let config = dir.path().join("updates.json");
        UpdateConfig { auto_install: on }.save(&config).unwrap();
        Updates::new("0.1.0", dir.path().join("update-notified"), notifier.clone(), true, config)
    }

    #[test]
    fn updated_only_when_newer() {
        assert!(!updated_from(None, "0.7.0"));
        assert!(updated_from(Some("0.6.0"), "0.7.0"));
        assert!(!updated_from(Some("0.7.0"), "0.7.0"));
        assert!(!updated_from(Some("0.8.0"), "0.7.0"));
        assert!(!updated_from(Some("junk"), "0.7.0"));
    }

    #[test]
    fn note_launch_announces_once_and_remembers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("last-version");
        let notifier = FakeNotifier::default();
        // A first install: nothing to announce, but the version is remembered.
        assert_eq!(note_launch(&file, "0.7.0", &notifier), None);
        assert!(notifier.sent().is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "0.7.0");
        std::fs::write(&file, "0.6.0").unwrap();
        assert_eq!(note_launch(&file, "0.7.0", &notifier).as_deref(), Some("0.7.0"));
        let sent = notifier.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "Updated to 0.7.0");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "0.7.0");
        assert_eq!(note_launch(&file, "0.7.0", &notifier), None);
        assert_eq!(notifier.sent().len(), 1);
    }

    #[test]
    fn whats_new_survives_a_restart_until_the_next_update() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("whats-new");
        // Nothing announced, no marker: no item.
        assert_eq!(whats_new_at_launch(&marker, None, "0.7.0"), None);
        // The launch that announced 0.7.0, then a second launch of the same version.
        assert_eq!(whats_new_at_launch(&marker, Some("0.7.0"), "0.7.0").as_deref(), Some("0.7.0"));
        assert_eq!(whats_new_at_launch(&marker, None, "0.7.0").as_deref(), Some("0.7.0"));
        // The next update reaches Ready: the item goes for good.
        forget_whats_new(&marker);
        assert_eq!(whats_new_at_launch(&marker, None, "0.7.0"), None);
        // A marker for another version (a downgrade) shows nothing.
        std::fs::write(&marker, "0.6.0").unwrap();
        assert_eq!(whats_new_at_launch(&marker, None, "0.7.0"), None);
    }

    #[test]
    fn release_notes_link() {
        assert_eq!(
            release_notes_url("0.7.0"),
            "https://github.com/andidev/snap-to-cursor/releases/tag/v0.7.0"
        );
    }

    #[test]
    fn whats_new_stays_until_the_next_update() {
        assert!(keeps_whats_new(&Phase::Idle));
        assert!(keeps_whats_new(&Phase::Available { version: "0.8.0".into() }));
        assert!(!keeps_whats_new(&Phase::Downloading { version: "0.8.0".into() }));
        assert!(!keeps_whats_new(&Phase::Ready { version: "0.8.0".into() }));
    }

    #[test]
    fn updated_notice_names_the_version() {
        let (title, text) = updated_notice("0.7.0");
        assert_eq!(title, "Updated to 0.7.0");
        if cfg!(target_os = "macos") {
            assert_eq!(text, "See what's new");
        } else {
            assert_eq!(text, format!("See what's new from {MENU_NAME}."));
        }
        assert_eq!(whats_new_text("0.7.0"), "What's New in 0.7.0");
    }

    #[test]
    fn menu_shows_available_and_downloading() {
        assert_eq!(
            menu_label(&Phase::Available { version: "0.2.0".into() }, true),
            Some(("Update to 0.2.0\u{2026} (restarts SnapToCursor)".into(), true))
        );
        assert_eq!(
            menu_label(&Phase::Downloading { version: "0.2.0".into() }, true),
            Some(("Downloading update\u{2026}".into(), false))
        );
        assert_eq!(menu_label(&Phase::Idle, true), None);
    }

    #[test]
    fn a_package_install_offers_the_download_page() {
        assert_eq!(
            menu_label(&Phase::Available { version: "0.2.0".into() }, false),
            Some(("Get 0.2.0\u{2026} (opens the download page)".into(), true))
        );
        assert_eq!(
            announcement("0.2.0", false),
            (
                "SnapToCursor 0.2.0 is available".to_string(),
                format!("Choose \u{201c}Get 0.2.0\u{2026}\u{201d} in {MENU_NAME} to download it.")
            )
        );
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = Updates::new("0.1.0", dir.path().join("n"), notifier.clone(), false, dir.path().join("updates.json"));
        assert!(!u.view().self_update);
    }

    #[test]
    fn update_config_defaults_on_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("updates.json");
        assert!(UpdateConfig::load(&path).auto_install);
        UpdateConfig { auto_install: false }.save(&path).unwrap();
        assert!(!UpdateConfig::load(&path).auto_install);
        std::fs::write(&path, "not json").unwrap();
        assert!(UpdateConfig::load(&path).auto_install);
    }

    #[test]
    fn the_setting_is_saved_and_read_back_by_a_new_updates() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let new = || Updates::new("0.1.0", dir.path().join("n"), notifier.clone(), true, dir.path().join("updates.json"));
        let u = new();
        assert!(u.auto_install() && u.view().auto_install);
        u.set_auto_install(false).unwrap();
        assert!(!u.view().auto_install);
        assert!(!new().auto_install());
    }

    #[test]
    fn auto_install_is_off_for_a_package_install() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = Updates::new("0.1.0", dir.path().join("n"), notifier, false, dir.path().join("updates.json"));
        assert!(!u.auto_install());
        assert!(!u.view().auto_install);
    }

    #[test]
    fn announces_each_version_once_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        updates(&dir, &notifier).found("0.2.0");
        assert_eq!(
            notifier.sent(),
            vec![(
                "SnapToCursor 0.2.0 is available".to_string(),
                format!("Choose \u{201c}Update to 0.2.0\u{2026}\u{201d} in {MENU_NAME} to install it.")
            )]
        );
        // The app restarts: a new `Updates` reads what was announced from the file.
        let again = updates(&dir, &notifier);
        again.found("0.2.0");
        assert_eq!(notifier.sent().len(), 1);
        assert_eq!(again.phase(), Phase::Available { version: "0.2.0".into() });
        again.found("0.3.0");
        assert_eq!(notifier.sent().len(), 2);
    }

    #[test]
    fn failed_check_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &notifier);
        u.check_failed("offline");
        assert_eq!(u.phase(), Phase::Idle);
        assert!(notifier.sent().is_empty());
    }

    #[test]
    fn failed_install_offers_the_update_again() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &notifier);
        u.found("0.2.0");
        u.downloading();
        assert_eq!(u.phase(), Phase::Downloading { version: "0.2.0".into() });
        u.install_failed("network");
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert_eq!(
            notifier.sent().last().unwrap(),
            &("SnapToCursor couldn't update".to_string(), "network".to_string())
        );
    }

    #[test]
    fn install_asks_first_when_an_agent_waits() {
        assert!(needs_confirm(1));
        assert!(!needs_confirm(0));
        assert_eq!(
            confirm_text(),
            "An agent is waiting for a capture. Update and restart anyway?"
        );
    }

    #[test]
    fn debug_builds_do_not_check() {
        assert!(!should_check(true));
        assert!(should_check(false));
    }

    #[test]
    fn bad_override_falls_back() {
        assert_eq!(endpoint(None).as_str(), DEFAULT_ENDPOINT);
        assert_eq!(
            endpoint(Some("http://127.0.0.1:8765/latest.json")).as_str(),
            "http://127.0.0.1:8765/latest.json"
        );
        assert_eq!(endpoint(Some("not a url")).as_str(), DEFAULT_ENDPOINT);
        assert_eq!(endpoint(Some("file:///tmp/latest.json")).as_str(), DEFAULT_ENDPOINT);
        assert_eq!(OVERRIDE_ENV, "SNAPTOCURSOR_UPDATE_URL");
    }

    #[test]
    fn view_reports_current_and_available() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &notifier);
        assert_eq!(
            u.view(),
            UpdateView {
                current: "0.1.0".into(),
                available: None,
                downloading: false,
                ready: false,
                self_update: true,
                auto_install: false,
                checking: false,
                checked_at: None,
                check_failed: false,
            }
        );
        u.found("0.2.0");
        assert_eq!(
            u.view(),
            UpdateView {
                current: "0.1.0".into(),
                available: Some("0.2.0".into()),
                downloading: false,
                ready: false,
                self_update: true,
                auto_install: false,
                checking: false,
                checked_at: None,
                check_failed: false,
            }
        );
    }

    #[test]
    fn subscribers_see_phase_changes() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &notifier);
        let mut rx = u.subscribe();
        u.found("0.2.0");
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), Phase::Available { version: "0.2.0".into() });
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_request_times_out() {
        let stalled = std::future::pending::<Result<(), String>>();
        let result = with_timeout(Duration::from_secs(60), "The update check timed out.".into(), stalled).await;
        assert_eq!(result, Err("The update check timed out.".to_string()));
    }

    #[test]
    fn checks_daily_by_the_clock_and_retries_failures_within_the_hour() {
        let now = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(next_check(true, now), now + Duration::from_secs(6 * 60 * 60));
        assert_eq!(next_check(false, now), now + Duration::from_secs(60 * 60));
    }

    #[test]
    fn only_one_install_runs_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &notifier);
        let first = u.try_start_install();
        assert!(first.is_some());
        assert!(u.try_start_install().is_none());
        drop(first);
        assert!(u.try_start_install().is_some());
    }

    /// Stands in for the app in `install_with`: answers come from the fields.
    struct FakeHost {
        /// Waiting request ids, one list per call (the last repeats).
        pending: Mutex<Vec<Vec<String>>>,
        /// Answers to the confirm dialog, in order.
        answers: Mutex<Vec<bool>>,
        asked: AtomicUsize,
        check: Result<Option<String>, String>,
        downloaded: AtomicBool,
        restarted: AtomicBool,
        /// Whether the app may replace itself on disk.
        replaceable: bool,
        /// What each `fetch` returns, in order (the last repeats).
        fetch_results: Mutex<Vec<Result<(), String>>>,
        /// The version each `fetch` fetched.
        fetched: Mutex<Vec<String>>,
        applied: AtomicBool,
        /// What `apply_and_restart` returns.
        apply_result: Result<(), String>,
        /// When set, `fetch` waits for it.
        gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    }

    impl FakeHost {
        fn new(pending: Vec<Vec<&str>>, answers: Vec<bool>, check: Result<Option<&str>, &str>) -> FakeHost {
            FakeHost {
                pending: Mutex::new(
                    pending.into_iter().map(|ids| ids.into_iter().map(String::from).collect()).collect(),
                ),
                answers: Mutex::new(answers),
                asked: AtomicUsize::new(0),
                check: check.map(|v| v.map(String::from)).map_err(String::from),
                downloaded: AtomicBool::new(false),
                restarted: AtomicBool::new(false),
                replaceable: true,
                fetch_results: Mutex::new(vec![Ok(())]),
                fetched: Mutex::new(vec![]),
                applied: AtomicBool::new(false),
                apply_result: Ok(()),
                gate: Mutex::new(None),
            }
        }

        /// No agent waits, and the update server offers `version`.
        fn offering(version: &str) -> FakeHost {
            FakeHost::new(vec![vec![]], vec![], Ok(Some(version)))
        }

        fn fetched(&self) -> Vec<String> {
            self.fetched.lock().unwrap().clone()
        }
    }

    impl InstallHost for FakeHost {
        fn waiting_requests(&self) -> Vec<String> {
            let mut p = self.pending.lock().unwrap();
            if p.len() > 1 { p.remove(0) } else { p[0].clone() }
        }
        fn confirm(&self) -> BoxFuture<'_, bool> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let answer = self.answers.lock().unwrap().remove(0);
            Box::pin(async move { answer })
        }
        fn check(&self) -> BoxFuture<'_, Result<Option<String>, String>> {
            let result = self.check.clone();
            Box::pin(async move { result })
        }
        fn download(&self) -> BoxFuture<'_, Result<(), String>> {
            self.downloaded.store(true, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
        fn restart(&self) {
            self.restarted.store(true, Ordering::SeqCst);
        }
        fn can_replace_self(&self) -> bool {
            self.replaceable
        }
        fn fetch(&self) -> BoxFuture<'_, Result<(), String>> {
            let mut results = self.fetch_results.lock().unwrap();
            let result = if results.len() > 1 { results.remove(0) } else { results[0].clone() };
            if result.is_ok() {
                if let Ok(Some(v)) = &self.check {
                    self.fetched.lock().unwrap().push(v.clone());
                }
            }
            let gate = self.gate.lock().unwrap().take();
            Box::pin(async move {
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                result
            })
        }
        fn apply_and_restart(&self) -> Result<(), String> {
            self.applied.store(true, Ordering::SeqCst);
            self.apply_result.clone()
        }
    }

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn offered(dir: &tempfile::TempDir, notifier: &Arc<FakeNotifier>) -> Arc<Updates> {
        let u = updates(dir, notifier);
        u.found("0.2.0");
        u
    }

    #[tokio::test]
    async fn installs_and_restarts_without_asking_when_no_agent_waits() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let host = FakeHost::new(vec![vec![]], vec![], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(host.asked.load(Ordering::SeqCst), 0);
        assert!(host.downloaded.load(Ordering::SeqCst));
        assert!(host.restarted.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn cancel_leaves_the_offer_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let sent_before = notifier.sent().len();
        let host = FakeHost::new(vec![vec!["a"]], vec![false], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert!(!host.downloaded.load(Ordering::SeqCst));
        assert!(!host.restarted.load(Ordering::SeqCst));
        assert_eq!(notifier.sent().len(), sent_before);
    }

    #[tokio::test]
    async fn asks_again_before_restarting_when_an_agent_started_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        // Nobody waits when Update is clicked; a request arrives during the download.
        let host = FakeHost::new(vec![vec![], vec!["a"]], vec![false], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(host.asked.load(Ordering::SeqCst), 1);
        assert!(host.downloaded.load(Ordering::SeqCst));
        assert!(!host.restarted.load(Ordering::SeqCst));
        assert_eq!(u.phase(), Phase::Idle);
        assert_eq!(
            notifier.sent().last().unwrap(),
            &(
                "SnapToCursor 0.2.0 is installed".to_string(),
                "It starts the next time SnapToCursor opens.".to_string()
            )
        );
    }

    #[tokio::test]
    async fn a_withdrawn_update_is_no_longer_offered() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let host = FakeHost::new(vec![vec![]], vec![], Ok(None));
        install_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Idle);
        assert!(!host.downloaded.load(Ordering::SeqCst));
        assert_eq!(
            notifier.sent().last().unwrap(),
            &(
                "SnapToCursor couldn't update".to_string(),
                "The update is no longer available.".to_string()
            )
        );
    }

    #[tokio::test]
    async fn a_newer_version_is_offered_instead_of_installed() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let host = FakeHost::new(vec![vec![]], vec![], Ok(Some("0.3.0")));
        install_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Available { version: "0.3.0".into() });
        assert!(!host.downloaded.load(Ordering::SeqCst));
        assert_eq!(notifier.sent().last().unwrap().0, "SnapToCursor 0.3.0 is available");
    }

    #[test]
    fn a_check_with_nothing_newer_clears_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        u.none_available();
        assert_eq!(u.phase(), Phase::Idle);
        u.found("0.2.0");
        u.downloading();
        u.none_available();
        assert_eq!(u.phase(), Phase::Downloading { version: "0.2.0".into() });
    }

    #[tokio::test]
    async fn asks_once_when_the_same_request_still_waits_after_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let host = FakeHost::new(vec![vec!["a"]], vec![true], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(host.asked.load(Ordering::SeqCst), 1);
        assert!(host.restarted.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn asks_again_when_another_request_arrives_during_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let notifier = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &notifier);
        let host = FakeHost::new(vec![vec!["a"], vec!["a", "b"]], vec![true, false], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(host.asked.load(Ordering::SeqCst), 2);
        assert!(!host.restarted.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_declined_restart_after_the_download_waits_for_a_quiet_moment() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = FakeHost::new(vec![vec!["a"], vec!["a", "b"]], vec![true, false], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert!(!host.restarted.load(Ordering::SeqCst));
        if cfg!(windows) {
            // The installer ran with the download: nothing is left to restart into.
            assert_eq!(u.phase(), Phase::Idle);
        } else {
            // On disk already: the quiet moment, or the menu, restarts into it.
            assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
            assert!(n.sent().is_empty());
            let quiet = FakeQuiet::new(7200, Busy::default(), 3600);
            assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (true, true));
        }
    }

    #[tokio::test]
    async fn a_declined_restart_with_the_setting_off_installs_for_next_launch() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = offered(&dir, &n);
        let sent_before = n.sent().len();
        let host = FakeHost::new(vec![vec!["a"], vec!["a", "b"]], vec![true, false], Ok(Some("0.2.0")));
        install_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Idle);
        assert_eq!(n.sent().len(), sent_before + 1);
    }

    #[test]
    fn record_sets_schedule_and_view() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &n);
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(u.view().checked_at, None);
        assert_eq!(u.record(Ok(None), Announce::Notify, t), CheckOutcome::UpToDate);
        assert_eq!(u.due(), t + Duration::from_secs(6 * 3600));
        assert_eq!(u.view().checked_at, Some(1_000_000));
        assert!(!u.view().check_failed);
        assert_eq!(
            u.record(Err("offline".into()), Announce::Notify, t),
            CheckOutcome::Failed("offline".into())
        );
        assert_eq!(u.due(), t + Duration::from_secs(3600));
        assert!(u.view().check_failed);
        assert_eq!(
            u.record(Ok(Some("0.2.0".into())), Announce::Notify, t),
            CheckOutcome::Found("0.2.0".into())
        );
        assert_eq!(u.view().available.as_deref(), Some("0.2.0"));
        assert!(!u.view().check_failed);
    }

    #[test]
    fn a_quiet_find_marks_the_version_announced() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &n);
        u.found_with("0.2.0", Announce::Quiet);
        assert!(n.sent().is_empty());
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        u.found_with("0.2.0", Announce::Notify);
        assert!(n.sent().is_empty());
    }

    #[test]
    fn record_up_to_date_keeps_a_download() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &n);
        u.found("0.2.0");
        u.downloading();
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(u.record(Ok(None), Announce::Quiet, t), CheckOutcome::UpToDate);
        assert_eq!(u.phase(), Phase::Downloading { version: "0.2.0".into() });
    }

    #[test]
    fn checks_on_wake_only_when_stale() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let h = |n: u64| Duration::from_secs(n * 3600);
        let due = t0 + h(6);
        // An ordinary tick, not yet due.
        assert!(!should_check_now(t0 + h(1), due, false, Some(t0)));
        // Due.
        assert!(should_check_now(t0 + h(6), due, false, Some(t0)));
        // Woke with the last check 3 h old.
        assert!(should_check_now(t0 + h(3), due, true, Some(t0)));
        // Woke with the last check 40 min old.
        assert!(!should_check_now(t0 + Duration::from_secs(2400), due, true, Some(t0)));
        // Woke before any check had run.
        assert!(should_check_now(t0 + h(1), due, true, None));
    }

    #[tokio::test]
    async fn a_manual_check_waits_for_a_running_one() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &n);
        assert!(!u.checking());
        let first = u.lock_check().await;
        assert!(u.checking());
        let u2 = u.clone();
        let second = tokio::spawn(async move {
            let _g = u2.lock_check().await;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!second.is_finished());
        drop(first);
        second.await.unwrap();
        assert!(!u.checking());
    }

    #[test]
    fn result_dialog_texts() {
        assert_eq!(
            result_dialog(&CheckOutcome::Found("0.4.0".into()), "0.3.0", true),
            (
                "SnapToCursor 0.4.0 is available".to_string(),
                "You have 0.3.0. Updating restarts SnapToCursor.".to_string(),
                Some("Update and Restart".to_string())
            )
        );
        assert_eq!(
            result_dialog(&CheckOutcome::Found("0.4.0".into()), "0.3.0", false).2,
            Some("Get 0.4.0".to_string())
        );
        assert_eq!(
            result_dialog(&CheckOutcome::UpToDate, "0.4.0", true),
            (
                "You\u{2019}re up to date".to_string(),
                "SnapToCursor 0.4.0 is the latest version.".to_string(),
                None
            )
        );
        assert_eq!(
            result_dialog(&CheckOutcome::Failed("timed out".into()), "0.4.0", true),
            ("Couldn\u{2019}t check for updates".to_string(), "timed out".to_string(), None)
        );
    }
    #[tokio::test]
    async fn auto_on_fetches_silently_and_waits() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = FakeHost::offering("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        assert_eq!(host.fetched(), vec!["0.2.0".to_string()]);
        assert!(n.sent().is_empty());
        assert!(!host.restarted.load(Ordering::SeqCst));
        assert!(!host.applied.load(Ordering::SeqCst));
        let view = u.view();
        assert_eq!((view.available.as_deref(), view.downloading, view.ready), (Some("0.2.0"), false, true));
        // A later check that finds the same version keeps it ready and fetches nothing more.
        u.found("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        assert_eq!(host.fetched().len(), 1);
        // Nothing newer: still ready.
        u.none_available();
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        // Turning the setting off later doesn't announce what was fetched.
        u.set_auto_install(false).unwrap();
        u.found("0.2.0");
        assert!(n.sent().is_empty());
    }

    #[tokio::test]
    async fn auto_off_announces_as_today() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = updates(&dir, &n);
        u.found("0.2.0");
        let host = FakeHost::offering("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(n.sent().len(), 1);
        assert_eq!(n.sent()[0].0, "SnapToCursor 0.2.0 is available");
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert!(host.fetched().is_empty());
        assert!(!host.downloaded.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn turning_auto_off_before_the_fetch_starts_announces_instead() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        assert!(n.sent().is_empty());
        u.set_auto_install(false).unwrap();
        let host = FakeHost::offering("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert!(host.fetched().is_empty());
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert_eq!(n.sent().len(), 1);
        assert_eq!(n.sent()[0].0, "SnapToCursor 0.2.0 is available");
    }

    #[tokio::test]
    async fn a_click_during_an_automatic_fetch_restarts_once_it_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = Arc::new(FakeHost::offering("0.2.0"));
        let (release, gate) = tokio::sync::oneshot::channel();
        *host.gate.lock().unwrap() = Some(gate);
        let fetch = tokio::spawn({
            let (u, host) = (u.clone(), host.clone());
            async move { auto_fetch_with(&u, &*host).await }
        });
        tokio::task::yield_now().await;
        assert_eq!(u.phase(), Phase::Downloading { version: "0.2.0".into() });
        let click = tokio::spawn({
            let (u, host) = (u.clone(), host.clone());
            async move { install_clicked_with(&u, &*host).await }
        });
        tokio::task::yield_now().await;
        assert!(!host.applied.load(Ordering::SeqCst));
        release.send(()).unwrap();
        fetch.await.unwrap();
        click.await.unwrap();
        assert!(host.applied.load(Ordering::SeqCst));
        assert!(!host.downloaded.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_click_during_a_failed_automatic_fetch_installs_as_today() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = Arc::new(FakeHost::offering("0.2.0"));
        *host.fetch_results.lock().unwrap() = vec![Err("network".into())];
        let (release, gate) = tokio::sync::oneshot::channel();
        *host.gate.lock().unwrap() = Some(gate);
        let fetch = tokio::spawn({
            let (u, host) = (u.clone(), host.clone());
            async move { auto_fetch_with(&u, &*host).await }
        });
        tokio::task::yield_now().await;
        let click = tokio::spawn({
            let (u, host) = (u.clone(), host.clone());
            async move { install_clicked_with(&u, &*host).await }
        });
        tokio::task::yield_now().await;
        release.send(()).unwrap();
        fetch.await.unwrap();
        click.await.unwrap();
        assert!(host.downloaded.load(Ordering::SeqCst));
        assert!(host.restarted.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_failed_fetch_is_silent_and_retried() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = FakeHost::offering("0.2.0");
        *host.fetch_results.lock().unwrap() = vec![Err("network".into()), Ok(())];
        auto_fetch_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert!(n.sent().is_empty());
        assert!(host.fetched().is_empty());
        // The next check tries again.
        u.found("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(host.fetched(), vec!["0.2.0".to_string()]);
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        assert!(n.sent().is_empty());
    }

    #[tokio::test]
    async fn an_install_it_cant_write_falls_back_to_the_click() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let mut host = FakeHost::offering("0.2.0");
        host.replaceable = false;
        auto_fetch_with(&u, &host).await;
        assert_eq!(n.sent().len(), 1);
        assert_eq!(n.sent()[0].0, "SnapToCursor 0.2.0 is available");
        assert!(host.fetched().is_empty());
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        // The next check doesn't announce it again.
        u.found("0.2.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(n.sent().len(), 1);
    }

    #[tokio::test]
    async fn a_newer_release_replaces_the_ready_one() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        auto_fetch_with(&u, &FakeHost::offering("0.2.0")).await;
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        u.found("0.3.0");
        assert_eq!(u.phase(), Phase::Available { version: "0.3.0".into() });
        let host = FakeHost::offering("0.3.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(host.fetched(), vec!["0.3.0".to_string()]);
        assert_eq!(u.phase(), Phase::Ready { version: "0.3.0".into() });
        assert!(n.sent().is_empty());
    }

    #[tokio::test]
    async fn a_release_newer_than_the_found_one_is_fetched_instead() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        let host = FakeHost::offering("0.3.0");
        auto_fetch_with(&u, &host).await;
        assert_eq!(host.fetched(), vec!["0.3.0".to_string()]);
        assert_eq!(u.phase(), Phase::Ready { version: "0.3.0".into() });
    }

    #[test]
    fn the_menu_offers_restart_when_ready() {
        assert_eq!(
            menu_label(&Phase::Ready { version: "0.2.0".into() }, true),
            Some(("Restart to Update to 0.2.0".into(), true))
        );
    }

    #[tokio::test]
    async fn clicking_ready_restarts_after_confirming_a_waiting_agent() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        u.found("0.2.0");
        auto_fetch_with(&u, &FakeHost::offering("0.2.0")).await;
        let declined = FakeHost::new(vec![vec!["a"]], vec![false], Ok(Some("0.2.0")));
        restart_ready_with(&u, &declined).await;
        assert_eq!(declined.asked.load(Ordering::SeqCst), 1);
        assert!(!declined.applied.load(Ordering::SeqCst));
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        let accepted = FakeHost::new(vec![vec!["a"]], vec![true], Ok(Some("0.2.0")));
        restart_ready_with(&u, &accepted).await;
        assert!(accepted.applied.load(Ordering::SeqCst));
        assert!(!accepted.downloaded.load(Ordering::SeqCst));
        let nobody = FakeHost::offering("0.2.0");
        restart_ready_with(&u, &nobody).await;
        assert_eq!(nobody.asked.load(Ordering::SeqCst), 0);
        assert!(nobody.applied.load(Ordering::SeqCst));
    }

    #[test]
    fn finds_the_app_bundle_of_the_running_binary() {
        let exe = Path::new("/Applications/SnapToCursor.app/Contents/MacOS/snap-to-cursor");
        assert_eq!(bundle_of(exe), Some(PathBuf::from("/Applications/SnapToCursor.app")));
        assert_eq!(bundle_of(Path::new("/usr/local/bin/snap-to-cursor")), None);
        assert_eq!(bundle_of(Path::new("/tmp/X.app/Contents/Resources/bin")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_in_a_folder_it_cant_write_cant_replace_itself() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Apps");
        let macos = folder.join("SnapToCursor.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let exe = macos.join("snap-to-cursor");
        std::fs::write(&exe, "").unwrap();
        assert!(can_replace_bundle(&exe));
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        assert!(!can_replace_bundle(&exe));
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let app = folder.join("SnapToCursor.app");
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o555)).unwrap();
        assert!(!can_replace_bundle(&exe));
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!can_replace_bundle(Path::new("/usr/local/bin/snap-to-cursor")));
    }

    /// Stands in for the computer in `try_quiet_restart`: idle time, busy signals and uptime.
    struct FakeQuiet {
        /// What each `idle` read returns, in order (the last repeats).
        idle: Mutex<Vec<Option<Duration>>>,
        busy: Busy,
        since_start: Duration,
        /// How many times `busy` was read.
        busy_reads: AtomicUsize,
    }

    impl FakeQuiet {
        fn new(idle: u64, busy: Busy, since_start: u64) -> FakeQuiet {
            FakeQuiet {
                idle: Mutex::new(vec![Some(Duration::from_secs(idle))]),
                busy,
                since_start: Duration::from_secs(since_start),
                busy_reads: AtomicUsize::new(0),
            }
        }
    }

    impl QuietHost for FakeQuiet {
        fn idle(&self) -> Option<Duration> {
            let mut reads = self.idle.lock().unwrap();
            if reads.len() > 1 { reads.remove(0) } else { reads[0] }
        }
        fn busy(&self) -> Busy {
            self.busy_reads.fetch_add(1, Ordering::SeqCst);
            self.busy
        }
        fn since_start(&self) -> Duration {
            self.since_start
        }
    }

    /// "Install updates automatically" on, with 0.2.0 fetched and ready.
    fn ready(dir: &tempfile::TempDir, notifier: &Arc<FakeNotifier>) -> Arc<Updates> {
        let u = with_auto(dir, notifier, true);
        u.found("0.2.0");
        u.fetched("0.2.0");
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        u
    }

    fn quiet_restart(u: &Updates, quiet: &FakeQuiet, moment: Moment, since_wake: Option<u64>) -> (bool, bool) {
        let host = FakeHost::offering("0.2.0");
        let restarted =
            try_quiet_restart(u, quiet, &host, moment, since_wake.map(Duration::from_secs));
        (restarted, host.applied.load(Ordering::SeqCst))
    }

    #[test]
    fn restarts_at_launch_before_any_input() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let quiet = FakeQuiet::new(40, Busy::default(), 40);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Launch, None), (true, true));
        assert!(n.sent().is_empty());
    }

    #[test]
    fn waits_when_typing_after_login() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let quiet = FakeQuiet::new(3, Busy::default(), 40);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Launch, None), (false, false));
    }

    #[test]
    fn restarts_after_ten_idle_minutes_even_with_settings_open() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let busy = Busy { window: true, ..Busy::default() };
        let quiet = FakeQuiet::new(601, busy, 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (true, true));
        // The same open window keeps a launch or a wake waiting.
        let quiet = FakeQuiet::new(601, busy, 60);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Launch, None), (false, false));
        assert_eq!(quiet_restart(&u, &quiet, Moment::Wake, Some(30)), (false, false));
    }

    #[test]
    fn restarts_on_wake_before_any_input() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let quiet = FakeQuiet::new(31, Busy::default(), 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Wake, Some(30)), (true, true));
        let typed = FakeQuiet::new(3, Busy::default(), 3600);
        assert_eq!(quiet_restart(&u, &typed, Moment::Wake, Some(30)), (false, false));
    }

    #[test]
    fn never_restarts_while_busy() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let each: [fn(&mut Busy); 8] = [
            |b| b.recording = true,
            |b| b.picker = true,
            |b| b.editor = true,
            |b| b.export = true,
            |b| b.agent_waiting = true,
            |b| b.phone_upload = true,
            |b| b.pairing = true,
            |b| b.window = true,
        ];
        for (i, set) in each.iter().enumerate() {
            let mut busy = Busy::default();
            set(&mut busy);
            // Quiet by every moment's measure.
            let quiet = FakeQuiet::new(7200, busy, 60);
            assert_eq!(quiet_restart(&u, &quiet, Moment::Launch, None), (false, false), "field {i}");
            assert_eq!(quiet_restart(&u, &quiet, Moment::Wake, Some(30)), (false, false), "field {i}");
            // An open window is forgotten after a long idle; nothing else is.
            let idle = quiet_restart(&u, &quiet, Moment::Idle, None);
            assert_eq!(idle, if busy.window { (true, true) } else { (false, false) }, "field {i}");
        }
    }

    #[test]
    fn a_shortcut_in_the_last_second_wins() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        // Quiet until the owner presses a shortcut: busy is read right before the restart, and
        // only once, so the picker it opened wins.
        let quiet = FakeQuiet::new(7200, Busy { picker: true, ..Busy::default() }, 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (false, false));
        assert_eq!(quiet.busy_reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn input_while_busy_is_read_keeps_the_restart_out() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        for (moment, since_wake) in [(Moment::Idle, None), (Moment::Launch, None), (Moment::Wake, Some(30))] {
            // Quiet at the first read; a key pressed while busy was read.
            let quiet = FakeQuiet::new(7200, Busy::default(), 60);
            *quiet.idle.lock().unwrap() = vec![Some(Duration::from_secs(7200)), Some(Duration::ZERO)];
            assert_eq!(quiet_restart(&u, &quiet, moment, since_wake), (false, false), "{moment:?}");
            assert_eq!(quiet.busy_reads.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn probes_often_only_while_an_update_waits_to_restart() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        assert_eq!(probe_every(&u), SLOW_PROBE);
        u.found("0.2.0");
        assert_eq!(probe_every(&u), SLOW_PROBE);
        u.fetched("0.2.0");
        assert_eq!(probe_every(&u), PROBE);
        u.set_auto_install(false).unwrap();
        assert_eq!(probe_every(&u), SLOW_PROBE);
    }

    #[test]
    fn turning_the_setting_off_stops_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        u.set_auto_install(false).unwrap();
        let quiet = FakeQuiet::new(7200, Busy::default(), 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (false, false));
        assert_eq!(quiet.busy_reads.load(Ordering::SeqCst), 0);
        // The fetched version is still offered by a click.
        assert_eq!(
            menu_label(&u.phase(), true),
            Some(("Restart to Update to 0.2.0".to_string(), true))
        );
    }

    #[test]
    fn nothing_ready_nothing_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = with_auto(&dir, &n, true);
        let quiet = FakeQuiet::new(7200, Busy::default(), 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (false, false));
        u.found("0.2.0");
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (false, false));
    }

    #[test]
    fn a_click_already_restarting_keeps_the_quiet_moment_out() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let click = u.try_start_install();
        assert!(click.is_some());
        let quiet = FakeQuiet::new(7200, Busy::default(), 3600);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (false, false));
        drop(click);
        assert_eq!(quiet_restart(&u, &quiet, Moment::Idle, None), (true, true));
    }

    #[tokio::test]
    async fn a_failed_install_at_a_quiet_moment_fetches_again_silently() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let host = FakeHost { apply_result: Err("installer failed".into()), ..FakeHost::offering("0.2.0") };
        let quiet = FakeQuiet::new(7200, Busy::default(), 3600);
        assert!(!try_quiet_restart(&u, &quiet, &host, Moment::Idle, None));
        assert!(host.applied.load(Ordering::SeqCst));
        assert!(n.sent().is_empty());
        // Offered again, so the next check's fetch gets the installer again.
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        let again = FakeHost::offering("0.2.0");
        auto_fetch_with(&u, &again).await;
        assert_eq!(u.phase(), Phase::Ready { version: "0.2.0".into() });
        assert!(try_quiet_restart(&u, &quiet, &again, Moment::Idle, None));
    }

    #[tokio::test]
    async fn a_failed_install_on_a_click_says_so_and_offers_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(FakeNotifier::default());
        let u = ready(&dir, &n);
        let host = FakeHost { apply_result: Err("installer failed".into()), ..FakeHost::offering("0.2.0") };
        restart_ready_with(&u, &host).await;
        assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
        assert_eq!(
            n.sent(),
            vec![("SnapToCursor couldn't update".to_string(), "installer failed".to_string())]
        );
    }

    #[test]
    fn picks_launch_once_then_idle() {
        let min = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(pick_moment(false, min(1)), Moment::Launch);
        assert_eq!(pick_moment(true, min(1)), Moment::Idle);
        assert_eq!(pick_moment(false, min(5)), Moment::Idle);
    }
}
