//! Updates: check GitHub for a newer release, tell the owner once per version, and
//! install only when they click.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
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
pub const CONFIRM_TEXT: &str = "An agent is waiting for a capture. Update and restart anyway?";

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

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

/// The menu bar item for a phase: its text and whether it can be clicked.
pub fn menu_label(phase: &Phase) -> Option<(String, bool)> {
    match phase {
        Phase::Idle => None,
        Phase::Available { version } => {
            Some((format!("Update to {version}\u{2026} (restarts SnapToCursor)"), true))
        }
        Phase::Downloading { .. } => Some(("Downloading update\u{2026}".into(), false)),
    }
}

/// What Settings shows.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UpdateView {
    pub current: String,
    pub available: Option<String>,
    pub downloading: bool,
}

pub struct Updates {
    current: String,
    /// The last version announced with a notification, so a restart doesn't repeat it.
    notified_file: PathBuf,
    notifier: Arc<dyn Notifier>,
    phase: watch::Sender<Phase>,
    /// Serializes `found` so two checks can't both announce the same version.
    announce: Mutex<()>,
}

impl Updates {
    pub fn new(current: &str, notified_file: PathBuf, notifier: Arc<dyn Notifier>) -> Arc<Updates> {
        Arc::new(Updates {
            current: current.to_string(),
            notified_file,
            notifier,
            phase: watch::Sender::new(Phase::Idle),
            announce: Mutex::new(()),
        })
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
        UpdateView { current: self.current.clone(), available, downloading }
    }

    /// A newer version exists: offer it, and notify once per version across restarts.
    pub fn found(&self, version: &str) {
        let _guard = self.announce.lock().unwrap();
        if matches!(self.phase(), Phase::Downloading { .. }) {
            return;
        }
        self.phase.send_replace(Phase::Available { version: version.to_string() });
        let announced = std::fs::read_to_string(&self.notified_file).unwrap_or_default();
        if announced.trim() == version {
            return;
        }
        self.notifier.notify(
            &format!("SnapToCursor {version} is available"),
            &format!("Choose \u{201c}Update to {version}\u{2026}\u{201d} in the menu bar menu to install it."),
        );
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

    pub fn install_failed(&self, err: &str) {
        eprintln!("update failed: {err}");
        if let Phase::Downloading { version } = self.phase() {
            self.phase.send_replace(Phase::Available { version });
        }
        self.notifier.notify("SnapToCursor couldn't update", err);
    }
}

fn configured_endpoint() -> Url {
    endpoint(std::env::var(OVERRIDE_ENV).ok().as_deref())
}

async fn check_once(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    app.updater_builder()
        .endpoints(vec![configured_endpoint()])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())
}

/// Check shortly after launch, then every 24 hours.
pub async fn run(app: AppHandle, updates: Arc<Updates>) {
    tokio::time::sleep(FIRST_CHECK_DELAY).await;
    loop {
        match check_once(&app).await {
            Ok(Some(update)) => updates.found(&update.version),
            Ok(None) => {}
            Err(e) => updates.check_failed(&e),
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

/// Install the offered update and restart. Asks first when an agent is waiting.
pub async fn install(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>) {
    if !matches!(updates.phase(), Phase::Available { .. }) {
        return;
    }
    if needs_confirm(queue.pending().len()) {
        let dialog_app = app.clone();
        let go = tauri::async_runtime::spawn_blocking(move || {
            use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
            dialog_app
                .dialog()
                .message(CONFIRM_TEXT)
                .title("Update SnapToCursor")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Update and Restart".into(),
                    "Cancel".into(),
                ))
                .blocking_show()
        })
        .await
        .unwrap_or(false);
        if !go {
            return;
        }
    }
    updates.downloading();
    let update = match check_once(&app).await {
        Ok(Some(update)) => update,
        Ok(None) => return updates.install_failed("The update is no longer available."),
        Err(e) => return updates.install_failed(&e),
    };
    match update.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => app.restart(),
        Err(e) => updates.install_failed(&e.to_string()),
    }
}

#[cfg(test)]
mod tests {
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
        Updates::new("0.1.0", dir.path().join("update-notified"), notifier.clone())
    }

    #[test]
    fn menu_shows_available_and_downloading() {
        assert_eq!(
            menu_label(&Phase::Available { version: "0.2.0".into() }),
            Some(("Update to 0.2.0\u{2026} (restarts SnapToCursor)".into(), true))
        );
        assert_eq!(
            menu_label(&Phase::Downloading { version: "0.2.0".into() }),
            Some(("Downloading update\u{2026}".into(), false))
        );
        assert_eq!(menu_label(&Phase::Idle), None);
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
                "Choose \u{201c}Update to 0.2.0\u{2026}\u{201d} in the menu bar menu to install it."
                    .to_string()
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
            CONFIRM_TEXT,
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
            UpdateView { current: "0.1.0".into(), available: None, downloading: false }
        );
        u.found("0.2.0");
        assert_eq!(
            u.view(),
            UpdateView {
                current: "0.1.0".into(),
                available: Some("0.2.0".into()),
                downloading: false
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
}
