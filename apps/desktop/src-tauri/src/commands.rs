//! Tauri commands behind the settings window.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::config::{Paths, Ports};
use crate::delivery::{
    DeliveryMode, DeliverySettings, DeliveryView, NotificationStatus, PermissionPane, Permissions,
};
use crate::hostname;
use crate::notify::NoNotifier;
use crate::pair_requests::{PairRequestView, PairRequests};
use crate::pairing::{pairing_urls, Pairing};
use crate::phone_name::{PhoneName, FALLBACK_NAME, MAX_NAME_CHARS};
use crate::phone_server::Presence;
use crate::queue::Queue;
use crate::store::CaptureKind;
use crate::updates::{UpdateView, Updates};

/// Everything the settings window needs, shared as Tauri managed state.
pub struct SettingsState {
    pub paths: Paths,
    pub ports: Ports,
    pub pairing: Arc<Pairing>,
    pub presence: Arc<Presence>,
    pub delivery: Arc<DeliverySettings>,
    pub permissions: Arc<dyn Permissions>,
    pub pair_requests: Arc<PairRequests>,
    /// This Mac's name on the phone; the app swaps in the one the phone server uses.
    pub phone_name: Arc<PhoneName>,
    /// The agents' requests; the app swaps in the one the phone and MCP servers share.
    pub queue: Arc<Queue>,
    /// Update checks; the app swaps in the one with real notifications.
    pub updates: Arc<Updates>,
    /// Linux: no tray host is running, so the menu's icon can't be seen. The app keeps it
    /// current as the host comes and goes.
    pub tray_missing: AtomicBool,
    problems: Mutex<Vec<String>>,
}

impl SettingsState {
    pub fn new(
        paths: Paths,
        ports: Ports,
        pairing: Arc<Pairing>,
        presence: Arc<Presence>,
        delivery: Arc<DeliverySettings>,
        permissions: Arc<dyn Permissions>,
        pair_requests: Arc<PairRequests>,
    ) -> SettingsState {
        let updates = Updates::new(
            env!("CARGO_PKG_VERSION"),
            paths.update_notified_file.clone(),
            Arc::new(NoNotifier),
            true,
        );
        SettingsState {
            paths,
            ports,
            pairing,
            presence,
            delivery,
            permissions,
            pair_requests,
            phone_name: Arc::new(PhoneName::in_memory(FALLBACK_NAME)),
            queue: Queue::new(),
            updates,
            tray_missing: AtomicBool::new(false),
            problems: Mutex::new(Vec::new()),
        }
    }

    /// Record a startup failure (e.g. a port that could not be bound) for display in the window.
    pub fn add_problem(&self, message: String) {
        self.problems.lock().unwrap().push(message);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionsView {
    pub accessibility: bool,
    pub notifications: NotificationStatus,
    /// Linux Wayland: whether the app may press keys through the desktop. `None` elsewhere.
    pub keyboard: Option<crate::delivery::linux_rules::KeyboardStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub pairing_urls: Vec<String>,
    pub phone_connected: bool,
    pub mcp_url: String,
    pub stdio_command: String,
    pub launch_at_login: bool,
    /// "Delete old captures after N days"; `None` is off.
    pub cleanup_days: Option<u32>,
    pub problems: Vec<String>,
    pub delivery: DeliveryView,
    pub permissions: PermissionsView,
    /// A phone asking to be paired, waiting for Allow or Deny.
    pub pair_request: Option<PairRequestView>,
    pub phone_name: PhoneNameView,
    /// A paired phone has connected before: it can be opened from the Home Screen.
    pub phone_seen: bool,
    /// The oldest request an agent is waiting on, for the "an agent wants a photo" banner.
    pub agent_request: Option<AgentRequestView>,
    /// This version, and a newer one when there is one.
    pub update: UpdateView,
    /// Which wording Settings uses ("Mac" and Finder, or "PC" and File Explorer).
    pub platform: crate::platform::Platform,
    /// Windows: the Wi-Fi the QR code's address is on is set to Public, where Windows Firewall
    /// blocks phones. Always false on macOS.
    pub network_public: bool,
    /// Linux: the desktop shows no tray icons (stock GNOME), so Settings says so. Always false
    /// elsewhere.
    pub tray_missing: bool,
    /// Linux: `x11` or `wayland`. `None` elsewhere, and without a graphical session.
    pub session: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentRequestView {
    pub kind: CaptureKind,
    pub prompt: String,
}

/// What Settings shows of the phone name: the one in use, and the Mac's own as the placeholder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhoneNameView {
    pub name: String,
    /// `None` while the Mac's own name is used.
    pub custom: Option<String>,
    pub default: String,
    pub max_chars: usize,
}

impl From<&PhoneName> for PhoneNameView {
    fn from(n: &PhoneName) -> PhoneNameView {
        PhoneNameView {
            name: n.get(),
            custom: n.custom(),
            default: n.default_name().to_string(),
            max_chars: MAX_NAME_CHARS,
        }
    }
}

pub(crate) fn build_status(
    s: &SettingsState,
    host: Option<&str>,
    ip: Option<IpAddr>,
    launch_at_login: bool,
    stdio_command: &str,
) -> Status {
    Status {
        pairing_urls: pairing_urls(host, ip, s.ports.phone, &s.pairing.token()),
        phone_connected: s.presence.connected(),
        mcp_url: format!("http://127.0.0.1:{}/mcp", s.ports.mcp),
        stdio_command: stdio_command.to_string(),
        launch_at_login,
        cleanup_days: s.delivery.get().cleanup_days,
        problems: s.problems.lock().unwrap().clone(),
        delivery: DeliveryView::from(&s.delivery.get()),
        permissions: PermissionsView {
            accessibility: s.permissions.accessibility(),
            notifications: s.permissions.notifications(),
            keyboard: s.permissions.keyboard(),
        },
        pair_request: s.pair_requests.pending(),
        phone_name: PhoneNameView::from(s.phone_name.as_ref()),
        phone_seen: s.presence.seen_before(),
        // `pending` is newest first; the banner names the one that has waited longest.
        agent_request: s.queue.pending().pop().map(|r| AgentRequestView {
            kind: r.kind,
            prompt: r.prompt,
        }),
        update: s.updates.view(),
        platform: crate::platform::Platform::current(),
        network_public: false,
        tray_missing: s.tray_missing.load(Ordering::Relaxed),
        #[cfg(target_os = "linux")]
        session: crate::delivery::linux::current_session_label(),
        #[cfg(not(target_os = "linux"))]
        session: None,
    }
}

/// Install the offered update and restart (asks first when an agent is waiting).
#[tauri::command]
pub fn install_update(app: AppHandle, state: State<'_, Arc<SettingsState>>) -> Result<(), String> {
    let s = state.inner();
    crate::updates::start_install(app, s.updates.clone(), s.queue.clone());
    Ok(())
}

/// Rotate the pairing token and return the new URLs.
fn revoke_urls(
    s: &SettingsState,
    host: Option<&str>,
    ip: Option<IpAddr>,
) -> std::io::Result<Vec<String>> {
    s.pairing.revoke()?;
    s.presence.forget();
    Ok(pairing_urls(host, ip, s.ports.phone, &s.pairing.token()))
}

/// Async so it never runs on the main thread: the notification check blocks for up to 2 s and
/// the hostname lookup spawns `scutil`, so the work goes to a blocking thread.
#[tauri::command]
pub async fn get_status(
    app: AppHandle,
    state: State<'_, Arc<SettingsState>>,
) -> Result<Status, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let host = hostname::local_host_name();
        let ip = hostname::lan_ipv4().map(IpAddr::V4);
        let launch = app.autolaunch().is_enabled().unwrap_or(false);
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut status = build_status(&state, host.as_deref(), ip, launch, &exe);
        status.network_public = hostname::lan_ipv4()
            .and_then(crate::platform::network_is_public)
            .unwrap_or(false);
        status
    })
    .await
    .map_err(|e| format!("Could not read status: {e}"))
}

/// Unpair: what the settings window's `revoke_pairing` does (debug builds also reach it from `debug_hooks`).
pub(crate) fn revoke_with_lan_urls(s: &SettingsState) -> Result<Vec<String>, String> {
    let host = hostname::local_host_name();
    let ip = hostname::lan_ipv4().map(IpAddr::V4);
    revoke_urls(s, host.as_deref(), ip)
        .map_err(|e| format!("Could not create a new pairing code: {e}"))
}

/// Allow or deny the phone asking to pair. `code` is the one Settings showed, so a request
/// that replaced it in the meantime is never answered by mistake.
#[tauri::command]
pub fn answer_pair_request(
    state: State<'_, Arc<SettingsState>>,
    code: String,
    allow: bool,
) -> Result<(), String> {
    if state.pair_requests.answer(&code, allow) {
        Ok(())
    } else {
        Err("That pairing request is no longer open. Ask again from the phone.".into())
    }
}

#[tauri::command]
pub fn revoke_pairing(state: State<'_, Arc<SettingsState>>) -> Result<Vec<String>, String> {
    revoke_with_lan_urls(&state)
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    let result = if enabled {
        launch.enable()
    } else {
        launch.disable()
    };
    result.map_err(|e| format!("Could not change launch at login: {e}"))
}

#[tauri::command]
pub fn open_save_folder(state: State<'_, Arc<SettingsState>>) {
    crate::app::open_save_folder(&state.delivery);
}

/// The name this Mac goes by on the phone. Blank goes back to the Mac's own name.
#[tauri::command]
pub fn set_phone_name(
    state: State<'_, Arc<SettingsState>>,
    name: String,
) -> Result<PhoneNameView, String> {
    apply_phone_name(&state, &name)
}

pub(crate) fn apply_phone_name(s: &SettingsState, name: &str) -> Result<PhoneNameView, String> {
    s.phone_name.set(name).map_err(|e| match e.kind() {
        std::io::ErrorKind::InvalidInput => e.to_string(),
        _ => format!("Could not save the name: {e}"),
    })?;
    Ok(PhoneNameView::from(s.phone_name.as_ref()))
}

/// "Delete old captures": `None` turns it off, otherwise 1 to 365 days.
#[tauri::command]
pub fn set_cleanup_days(
    state: State<'_, Arc<SettingsState>>,
    days: Option<u32>,
) -> Result<Option<u32>, String> {
    state
        .delivery
        .set_cleanup_days(days)
        .map(|c| c.cleanup_days)
        .map_err(|e| format!("Could not save the cleanup setting: {e}"))
}

#[tauri::command]
pub fn set_delivery_mode(
    state: State<'_, Arc<SettingsState>>,
    mode: DeliveryMode,
) -> Result<DeliveryView, String> {
    state
        .delivery
        .set_mode(mode)
        .map(|c| DeliveryView::from(&c))
        .map_err(|e| format!("Could not save the delivery mode: {e}"))
}

/// A picked folder becomes the custom folder, and the mode switches to it.
pub(crate) fn apply_chosen_folder(
    delivery: &DeliverySettings,
    path: std::path::PathBuf,
) -> std::io::Result<DeliveryView> {
    delivery.set_folder(Some(path))?;
    delivery
        .set_mode(DeliveryMode::Folder)
        .map(|c| DeliveryView::from(&c))
}

/// Forget the custom folder, so "Save to folder" goes to Downloads again. The mode is kept.
#[tauri::command]
pub fn reset_delivery_folder(state: State<'_, Arc<SettingsState>>) -> Result<DeliveryView, String> {
    state
        .delivery
        .set_folder(None)
        .map(|c| DeliveryView::from(&c))
        .map_err(|e| format!("Could not save the folder: {e}"))
}

/// Pick a folder with the native dialog and make it the custom folder. Returns its display
/// name, or `None` when the dialog was cancelled.
#[tauri::command]
pub async fn choose_delivery_folder(
    app: AppHandle,
    state: State<'_, Arc<SettingsState>>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|e| format!("Could not use that folder: {e}"))?;
        apply_chosen_folder(&state.delivery, path)
            .map(|v| v.folder_name)
            .map_err(|e| format!("Could not save the folder: {e}"))
    })
    .await
    .map_err(|e| format!("Could not choose a folder: {e}"))?
}

#[tauri::command]
pub fn open_permission_settings(state: State<'_, Arc<SettingsState>>, which: PermissionPane) {
    state.permissions.open_settings(which);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;
    use crate::delivery::DeliverySettings;
    use crate::phone_server::Presence;
    use std::sync::Arc;

    struct FakePermissions;
    impl Permissions for FakePermissions {
        fn accessibility(&self) -> bool {
            false
        }
        fn notifications(&self) -> NotificationStatus {
            NotificationStatus::Denied
        }
        fn prompt_accessibility(&self) {}
        fn open_settings(&self, _which: PermissionPane) {}
    }

    fn state(dir: &std::path::Path) -> SettingsState {
        let paths = Paths::under(dir);
        let pairing = Arc::new(Pairing::load_or_create(&paths.token_file).unwrap());
        SettingsState::new(
            paths,
            Ports {
                phone: 47800,
                mcp: 47801,
            },
            pairing,
            Arc::new(Presence::default()),
            DeliverySettings::load(&dir.join("delivery.json")),
            Arc::new(FakePermissions),
            Arc::new(PairRequests::default()),
        )
    }

    #[test]
    fn status_shows_the_phone_name_and_setting_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        s.phone_name = Arc::new(PhoneName::in_memory("MacBook Pro"));
        let v = build_status(&s, None, None, false, "x").phone_name;
        assert_eq!(
            (v.name.as_str(), v.custom.as_deref()),
            ("MacBook Pro", None)
        );
        let v = apply_phone_name(&s, " Office ").unwrap();
        assert_eq!(
            (v.name.as_str(), v.custom.as_deref()),
            ("Office", Some("Office"))
        );
        assert_eq!(v.default, "MacBook Pro");
        let err = apply_phone_name(&s, &"x".repeat(MAX_NAME_CHARS + 1)).unwrap_err();
        assert!(err.contains("30 characters"), "{err}");
        assert_eq!(apply_phone_name(&s, "").unwrap().custom, None);
    }

    #[test]
    fn status_shows_the_open_pair_request() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert_eq!(build_status(&s, None, None, false, "x").pair_request, None);
        let req = s.pair_requests.create("iPhone".into());
        let shown = build_status(&s, None, None, false, "x")
            .pair_request
            .unwrap();
        assert_eq!(shown.code, req.code);
        assert!(s.pair_requests.answer(&req.code, true));
        assert_eq!(build_status(&s, None, None, false, "x").pair_request, None);
    }

    #[test]
    fn choosing_a_folder_switches_to_folder_mode() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert_eq!(s.delivery.get().mode, DeliveryMode::Paste);
        let v = apply_chosen_folder(&s.delivery, dir.path().join("Receipts")).unwrap();
        assert_eq!(v.mode, DeliveryMode::Folder);
        assert_eq!(v.folder_name.as_deref(), Some("Receipts"));
        assert_eq!(s.delivery.get().mode, DeliveryMode::Folder);
    }

    #[test]
    fn clearing_the_folder_keeps_save_to_folder_mode() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        apply_chosen_folder(&s.delivery, dir.path().join("Receipts")).unwrap();
        let v = DeliveryView::from(&s.delivery.set_folder(None).unwrap());
        assert_eq!(v.mode, DeliveryMode::Folder);
        assert_eq!(v.folder_name, None);
    }

    #[test]
    fn status_includes_delivery_and_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        s.delivery.set_mode(DeliveryMode::Folder).unwrap();
        s.delivery
            .set_folder(Some(dir.path().join("Receipts")))
            .unwrap();
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.delivery.mode, DeliveryMode::Folder);
        assert_eq!(st.delivery.folder_name.as_deref(), Some("Receipts"));
        assert!(!st.permissions.accessibility);
        assert_eq!(st.permissions.notifications, NotificationStatus::Denied);
    }

    #[test]
    fn status_serializes_the_keyboard_and_session_as_snake_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut st = build_status(&state(dir.path()), None, None, false, "x");
        // The fake has no keyboard, like macOS and Windows.
        let v = serde_json::to_value(&st).unwrap();
        assert!(v["permissions"]["keyboard"].is_null());
        st.permissions.keyboard = Some(crate::delivery::linux_rules::KeyboardStatus::NotAsked);
        st.session = Some("wayland");
        let v = serde_json::to_value(&st).unwrap();
        assert_eq!(v["permissions"]["keyboard"], "not_asked");
        assert_eq!(v["session"], "wayland");
    }

    #[test]
    fn status_contains_mcp_url_and_urls() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let token = s.pairing.token();
        let st = build_status(
            &s,
            Some("Mac"),
            Some("192.168.1.5".parse().unwrap()),
            true,
            "/Apps/snaptocursor",
        );
        assert_eq!(st.mcp_url, "http://127.0.0.1:47801/mcp");
        assert_eq!(
            st.pairing_urls,
            vec![
                format!("http://Mac.local:47800/?t={token}"),
                format!("http://192.168.1.5:47800/?t={token}")
            ]
        );
        assert!(!st.phone_connected);
        assert_eq!(st.stdio_command, "/Apps/snaptocursor");
        assert!(st.launch_at_login);
        assert_eq!(st.cleanup_days, Some(7));
        assert!(st.problems.is_empty());
    }

    #[test]
    fn status_reports_update_view() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.update.current, env!("CARGO_PKG_VERSION"));
        assert_eq!(st.update.available, None);
        s.updates.found("9.9.9");
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.update.available.as_deref(), Some("9.9.9"));
    }

    #[test]
    fn status_reports_a_missing_tray_only_when_the_app_found_none() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert!(!build_status(&s, None, None, false, "x").tray_missing);
        s.tray_missing.store(true, Ordering::Relaxed);
        assert!(build_status(&s, None, None, false, "x").tray_missing);
        // A host that appears later clears it.
        s.tray_missing.store(false, Ordering::Relaxed);
        assert!(!build_status(&s, None, None, false, "x").tray_missing);
    }

    #[test]
    fn status_reports_problems() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        s.add_problem("Agent port 47801 is in use".into());
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.problems, vec!["Agent port 47801 is in use"]);
    }

    #[test]
    fn revoke_returns_new_urls() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let old = s.pairing.token();
        let urls = revoke_urls(&s, Some("Mac"), None).unwrap();
        assert_ne!(s.pairing.token(), old);
        assert_eq!(
            urls,
            vec![format!("http://Mac.local:47800/?t={}", s.pairing.token())]
        );
    }

    #[test]
    fn status_names_the_longest_waiting_agent_request() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert_eq!(build_status(&s, None, None, false, "x").agent_request, None);
        s.queue.create(CaptureKind::Photo, "first".into(), None, 1);
        s.queue.create(CaptureKind::Video, "second".into(), None, 1);
        assert_eq!(
            build_status(&s, None, None, false, "x").agent_request,
            Some(AgentRequestView {
                kind: CaptureKind::Photo,
                prompt: "first".into()
            })
        );
    }

    #[test]
    fn unpairing_forgets_the_phone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        let seen = dir.path().join("phone-seen");
        std::fs::write(&seen, b"").unwrap();
        s.presence = Arc::new(Presence::remembering(seen.clone()));
        assert!(build_status(&s, None, None, false, "x").phone_seen);
        revoke_urls(&s, Some("Mac"), None).unwrap();
        assert!(!build_status(&s, None, None, false, "x").phone_seen);
        assert!(!seen.exists());
    }
}
