//! Updates: check GitHub for a newer release, tell the owner once per version, and
//! install only when they click.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use crate::i18n::t;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::sync::watch;
use url::Url;

use crate::notify::Notifier;
use crate::queue::Queue;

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
/// How often the loop looks at the clock. Sleep timers stop while the Mac sleeps, so the
/// schedule is kept in wall-clock time and only this short tick is a timer.
const TICK: Duration = Duration::from_secs(10 * 60);
/// A tick this much later than the last one means the computer slept in between.
const WAKE_GAP: Duration = Duration::from_secs(15 * 60);
/// On waking, check only when the last check is older than this.
const WAKE_STALE: Duration = Duration::from_secs(60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
/// A stalled download gives up, so the menu can't stay on "Downloading update…".
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// When to check next: 6 hours after a check that worked, an hour after one that failed.
pub fn next_check(succeeded: bool, now: SystemTime) -> SystemTime {
    now + if succeeded { CHECK_EVERY } else { RETRY_AFTER }
}

/// Whether the loop should check on this tick: when the next check is due, or when the
/// computer has just woken (the last tick is long past) and the last check is over an hour old.
pub fn should_check_now(
    now: SystemTime,
    due: SystemTime,
    last_tick: SystemTime,
    checked_at: Option<SystemTime>,
) -> bool {
    if now >= due {
        return true;
    }
    let woke = now.duration_since(last_tick).unwrap_or_default() > WAKE_GAP;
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
        let (available, downloading) = match self.phase() {
            Phase::Idle => (None, false),
            Phase::Available { version } => (Some(version), false),
            Phase::Downloading { version } => (Some(version), true),
        };
        let schedule = self.schedule.lock().unwrap();
        UpdateView {
            current: self.current.clone(),
            available,
            downloading,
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
    pub fn found_with(&self, version: &str, announce: Announce) {
        let _guard = self.announce.lock().unwrap();
        if matches!(self.phase(), Phase::Downloading { .. }) {
            return;
        }
        self.phase.send_replace(Phase::Available { version: version.to_string() });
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
            Phase::Idle => return,
        };
        self.phase.send_replace(Phase::Downloading { version });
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

/// Check now: wait for any running check, ask the update server, and apply the result.
pub async fn check_now(app: &AppHandle, updates: &Updates, announce: Announce) -> CheckOutcome {
    let _checking = updates.lock_check().await;
    let result = check_once(app).await.map(|update| update.map(|u| u.version));
    updates.record(result, announce, SystemTime::now())
}

/// Check shortly after launch, then every 6 hours by the clock (an hour after a failure),
/// and when the computer wakes if the last check is over an hour old.
pub async fn run(app: AppHandle, updates: Arc<Updates>) {
    tokio::time::sleep(FIRST_CHECK_DELAY).await;
    let mut last_tick = SystemTime::now();
    loop {
        let now = SystemTime::now();
        if should_check_now(now, updates.due(), last_tick, updates.checked_at()) {
            check_now(&app, &updates, Announce::Notify).await;
        }
        last_tick = SystemTime::now();
        tokio::time::sleep(TICK).await;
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
        return updates.installed_for_next_launch(&offered);
    }
    host.restart();
}

struct TauriInstallHost {
    app: AppHandle,
    queue: Arc<Queue>,
    update: Mutex<Option<tauri_plugin_updater::Update>>,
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
            let update = self.update.lock().unwrap().take().ok_or_else(|| t("update-not-checked", &[]))?;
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

/// Begin installing the offered update in the background. A `.deb` install can't replace
/// itself (the package manager owns it), so on Linux outside an AppImage this opens the
/// releases page instead and downloads nothing.
pub fn start_install(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>) {
    #[cfg(target_os = "linux")]
    if !updates.self_update() {
        crate::platform::open_url(RELEASES_PAGE);
        return;
    }
    tauri::async_runtime::spawn(install(app, updates, queue));
}

pub async fn install(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>) {
    let host = TauriInstallHost { app, queue, update: Mutex::new(None) };
    install_with(&updates, &host).await;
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

    fn updates(dir: &tempfile::TempDir, notifier: &Arc<FakeNotifier>) -> Arc<Updates> {
        Updates::new("0.1.0", dir.path().join("update-notified"), notifier.clone(), true, dir.path().join("updates.json"))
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
        let u = updates(&dir, &notifier);
        assert!(u.auto_install() && u.view().auto_install);
        u.set_auto_install(false).unwrap();
        assert!(!u.view().auto_install);
        assert!(!updates(&dir, &notifier).auto_install());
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
                self_update: true,
                auto_install: true,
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
                self_update: true,
                auto_install: true,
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
            }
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
        let tick = Duration::from_secs(600);
        let due = t0 + h(6);
        // An ordinary tick, not yet due.
        assert!(!should_check_now(t0 + h(1), due, t0 + h(1) - tick, Some(t0)));
        // Due.
        assert!(should_check_now(t0 + h(6), due, t0 + h(6) - tick, Some(t0)));
        // Woke after 3 h asleep, the last check 3 h old.
        assert!(should_check_now(t0 + h(3), due, t0, Some(t0)));
        // Woke after 40 min asleep, the last check 40 min old.
        assert!(!should_check_now(t0 + Duration::from_secs(2400), due, t0, Some(t0)));
        // Woke before any check had run.
        assert!(should_check_now(t0 + h(1), due, t0, None));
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
}
