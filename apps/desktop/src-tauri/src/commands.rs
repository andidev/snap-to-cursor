//! Tauri commands behind the settings window.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::i18n::t;
use tauri_plugin_autostart::ManagerExt;

use crate::config::{Paths, Ports};
use crate::delivery::{
    DeliveryMode, DeliverySettings, DeliveryView, NotificationStatus, PermissionPane, Permissions,
};
use crate::hostname;
use crate::notify::NoNotifier;
use crate::pair_requests::{PairRequestView, PairRequests};
use crate::pairing::pairing_urls;
use crate::phone_name::{PhoneName, FALLBACK_NAME, MAX_NAME_CHARS};
use crate::phone_server::Presence;
use crate::phone_service::{PhoneService, PhoneServiceView};
use crate::phones::Phones;
use crate::queue::Queue;
use crate::screenshot::settings::{ScreenshotConfig, ScreenshotSettings};
use crate::screenshot::{CapturePermission, ScreenGrabber};
use crate::store::CaptureKind;
use crate::updates::{UpdateView, Updates};

/// Everything the settings window needs, shared as Tauri managed state.
pub struct SettingsState {
    pub paths: Paths,
    pub ports: Ports,
    pub phones: Arc<Phones>,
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
    /// The screenshot shortcut and settings; the app sets it (on every OS).
    pub screenshots: Option<Arc<Screenshots>>,
    /// The phone server, bound on demand; the app sets it.
    pub phone_service: Option<Arc<PhoneService>>,
    problems: Mutex<Vec<Problem>>,
}

impl SettingsState {
    pub fn new(
        paths: Paths,
        ports: Ports,
        phones: Arc<Phones>,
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
            paths.update_file.clone(),
        );
        SettingsState {
            paths,
            ports,
            phones,
            presence,
            delivery,
            permissions,
            pair_requests,
            phone_name: Arc::new(PhoneName::in_memory(FALLBACK_NAME)),
            queue: Queue::new(),
            updates,
            tray_missing: AtomicBool::new(false),
            screenshots: None,
            phone_service: None,
            problems: Mutex::new(Vec::new()),
        }
    }

    /// Record a startup failure (e.g. a port that could not be bound) for display in the window.
    pub fn add_problem(&self, problem: Problem) {
        self.problems.lock().unwrap().push(problem);
    }
}

/// Make sure the phone server is listening (a QR code is about to show). Failures are not
/// recorded as problems: a later retry may succeed, and the status shows the outcome.
pub(crate) fn start_phone(s: &SettingsState) -> Result<(), String> {
    match &s.phone_service {
        Some(service) => service.ensure_started(),
        None => Ok(()),
    }
}

/// What Settings says when another app holds the shortcut.
pub fn shortcut_in_use() -> String {
    t("error-shortcut-in-use", &[])
}

/// What Settings says about a shortcut that can't be a global shortcut.
pub fn invalid_shortcut() -> String {
    let platform = if cfg!(target_os = "macos") { "mac" } else { "other" };
    t("error-shortcut-invalid", &[("platform", platform.into())])
}

/// An accelerator as the Mac writes it, in the accelerator's own order: `CmdOrCtrl+Shift+1` is
/// `⌘⇧1`.
pub fn shortcut_symbols(accelerator: &str) -> String {
    accelerator
        .split('+')
        .map(|part| match part.trim().to_uppercase().as_str() {
            "CMDORCTRL" | "CMDORCONTROL" | "COMMANDORCONTROL" | "COMMANDORCTRL" | "CMD"
            | "COMMAND" | "SUPER" | "META" => "⌘".to_string(),
            "CTRL" | "CONTROL" => "⌃".to_string(),
            "ALT" | "OPTION" => "⌥".to_string(),
            "SHIFT" => "⇧".to_string(),
            _ => {
                let p = part.trim();
                p.strip_prefix("Key")
                    .or_else(|| p.strip_prefix("Digit"))
                    .unwrap_or(p)
                    .to_string()
            }
        })
        .collect()
}

/// The key with the Windows logo, as the PC's OS names it.
const SUPER_WORD: &str = if cfg!(target_os = "linux") { "Super" } else { "Win" };

/// An accelerator as Windows and Linux write it: `CmdOrCtrl+Shift+1` is `Ctrl+Shift+1`.
pub fn shortcut_words(accelerator: &str) -> String {
    accelerator
        .split('+')
        .map(|part| match part.trim().to_uppercase().as_str() {
            "CMDORCTRL" | "CMDORCONTROL" | "COMMANDORCONTROL" | "COMMANDORCTRL" | "CTRL"
            | "CONTROL" => "Ctrl".to_string(),
            "CMD" | "COMMAND" | "SUPER" | "META" => SUPER_WORD.to_string(),
            "ALT" | "OPTION" => "Alt".to_string(),
            "SHIFT" => "Shift".to_string(),
            _ => {
                let p = part.trim();
                p.strip_prefix("Key")
                    .or_else(|| p.strip_prefix("Digit"))
                    .unwrap_or(p)
                    .to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// An accelerator as this OS writes it: [`shortcut_symbols`] on the Mac, [`shortcut_words`]
/// on Windows and Linux.
pub fn shortcut_text(accelerator: &str) -> String {
    if cfg!(target_os = "macos") {
        shortcut_symbols(accelerator)
    } else {
        shortcut_words(accelerator)
    }
}

/// Something that went wrong at launch, for the menu and Settings. Kept as what happened, not
/// as text, so it is worded in the language in use whenever it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The phone server's port was taken.
    PhonePortInUse(u16),
    /// The agent (MCP) server's port was taken.
    AgentPortInUse(u16),
    /// Another app held this screenshot shortcut.
    ShortcutInUse(String),
}

impl Problem {
    /// The line, in the language in use.
    pub fn text(&self) -> String {
        self.text_in(&crate::i18n::current())
    }

    /// The line in language `tag`.
    pub fn text_in(&self, tag: &str) -> String {
        use crate::i18n::format_in;
        match self {
            Problem::PhonePortInUse(port) => {
                format_in(tag, "tray-port-in-use", &[("port", port.to_string().into())])
            }
            Problem::AgentPortInUse(port) => {
                format_in(tag, "tray-agent-port-in-use", &[("port", port.to_string().into())])
            }
            Problem::ShortcutInUse(accelerator) => format_in(
                tag,
                "problem-shortcut-in-use",
                &[("shortcut", shortcut_text(accelerator).into())],
            ),
        }
    }
}

/// The menu and Settings line for a shortcut another app held at launch.
pub fn shortcut_problem(accelerator: &str) -> String {
    Problem::ShortcutInUse(accelerator.into()).text()
}

/// Whether `accelerator` can be the screenshot shortcut: the global-shortcut plugin parses it,
/// and it holds ⌘, ⌃ or ⌥ (a bare key or Shift+key would take that key from every app).
pub fn validate_shortcut(accelerator: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{Modifiers, Shortcut};
    let parsed: Shortcut = accelerator
        .parse()
        .map_err(|_| invalid_shortcut())?;
    if parsed
        .mods
        .intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT)
    {
        Ok(())
    } else {
        Err(invalid_shortcut())
    }
}

/// Registers and unregisters the screenshot shortcut: the global-shortcut plugin in the app, a
/// fake in tests.
pub trait ShortcutRegistrar: Send + Sync {
    fn register(&self, accelerator: &str) -> Result<(), String>;
    fn unregister(&self, accelerator: &str);
    /// Why this desktop gives apps no global shortcut at all, if it gives none (Linux: Wayland
    /// desktops other than GNOME). Then no shortcut is "in use by another app".
    fn unavailable(&self) -> Option<String> {
        None
    }
}

/// The screenshot side of Settings: its settings, permission and the shortcut registered now.
pub struct Screenshots {
    /// macOS 14 or later.
    pub supported: bool,
    pub settings: Arc<ScreenshotSettings>,
    grabber: Arc<dyn ScreenGrabber>,
    registrar: Arc<dyn ShortcutRegistrar>,
    /// The accelerator registered now; `None` while none is (the saved one was taken).
    registered: Mutex<Option<String>>,
}

impl Screenshots {
    pub fn new(
        supported: bool,
        settings: Arc<ScreenshotSettings>,
        grabber: Arc<dyn ScreenGrabber>,
        registrar: Arc<dyn ShortcutRegistrar>,
    ) -> Screenshots {
        Screenshots {
            supported,
            settings,
            grabber,
            registrar,
            registered: Mutex::new(None),
        }
    }

    /// Registers the saved shortcut (at launch).
    pub fn register_saved(&self) -> Result<(), String> {
        let shortcut = self.settings.get().shortcut;
        let mut registered = self.registered.lock().unwrap();
        self.registrar.register(&shortcut)?;
        *registered = Some(shortcut);
        Ok(())
    }

    /// Why this desktop has no screenshot shortcut, if it has none.
    pub fn shortcut_unavailable(&self) -> Option<String> {
        self.registrar.unavailable()
    }

    /// Whether the saved shortcut is registered now.
    pub fn is_registered(&self) -> bool {
        self.registered.lock().unwrap().as_deref() == Some(self.settings.get().shortcut.as_str())
    }

    /// Makes `shortcut` the screenshot shortcut at once. An invalid one changes nothing; one that
    /// another app holds keeps the old one registered.
    pub fn change_shortcut(&self, shortcut: &str) -> Result<ScreenshotConfig, String> {
        if !self.supported {
            return Err(t("error-screenshots-need-macos-14", &[]));
        }
        validate_shortcut(shortcut)?;
        let mut registered = self.registered.lock().unwrap();
        if registered.as_deref() == Some(shortcut) {
            return Ok(self.settings.get());
        }
        let old = registered.take();
        if let Some(old) = &old {
            self.registrar.unregister(old);
        }
        let put_back = |registered: &mut Option<String>| {
            if let Some(old) = &old {
                if self.registrar.register(old).is_ok() {
                    *registered = Some(old.clone());
                }
            }
        };
        if self.registrar.register(shortcut).is_err() {
            put_back(&mut registered);
            return Err(shortcut_in_use());
        }
        match self.settings.set_shortcut(shortcut.to_string()) {
            Ok(cfg) => {
                *registered = Some(shortcut.to_string());
                Ok(cfg)
            }
            Err(e) => {
                self.registrar.unregister(shortcut);
                put_back(&mut registered);
                Err(t("error-save-shortcut", &[("error", e.to_string().into())]))
            }
        }
    }

    pub fn view(&self) -> ScreenshotsView {
        let cfg = self.settings.get();
        let shortcut_error = (self.supported && !self.is_registered()).then(|| {
            self.registrar
                .unavailable()
                .unwrap_or_else(shortcut_in_use)
        });
        ScreenshotsView {
            supported: self.supported,
            permission: if self.supported {
                self.grabber.permission()
            } else {
                CapturePermission::Unsupported
            },
            shortcut: cfg.shortcut,
            shortcut_error,
        }
    }
}

/// What Settings shows in its Screenshots group and the Screen Recording row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScreenshotsView {
    pub supported: bool,
    pub permission: CapturePermission,
    /// The accelerator, e.g. `CmdOrCtrl+Shift+1`.
    pub shortcut: String,
    /// The saved shortcut is not registered (another app holds it).
    pub shortcut_error: Option<String>,
}

impl ScreenshotsView {
    fn unsupported() -> ScreenshotsView {
        let cfg = ScreenshotConfig::default();
        ScreenshotsView {
            supported: false,
            permission: CapturePermission::Unsupported,
            shortcut: cfg.shortcut,
            shortcut_error: None,
        }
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
    /// The paired phones, for the list under the QR code.
    pub phones: Vec<crate::phones::PhoneView>,
    /// The old (0.5 and earlier) token still pairs phones: Settings offers Unpair all even
    /// while no phone is listed.
    pub legacy_live: bool,
    pub mcp_url: String,
    pub stdio_command: String,
    pub launch_at_login: bool,
    /// The app's own copies, for agents, go after N days; `None` keeps them.
    pub cleanup_days: Option<u32>,
    /// "Delete old captures after N days" in the save folder; `None` is off.
    pub saved_days: Option<u32>,
    /// "Show a card after each capture".
    pub capture_card: bool,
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
    pub screenshots: ScreenshotsView,
    /// Screen recording's settings and microphone permission; `get_status` fills it in
    /// (`None` before recording is set up).
    pub recording: Option<crate::recording::ui::RecordingView>,
    /// Whether the LAN phone server is listening yet (it starts when a phone is paired or the
    /// QR code is about to show).
    pub phone_server: PhoneServiceView,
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
        pairing_urls: pairing_urls(host, ip, s.ports.phone, &s.phones.secret()),
        phone_connected: s.presence.connected(),
        phones: s.phones.list(),
        legacy_live: s.phones.legacy_live(),
        mcp_url: format!("http://127.0.0.1:{}/mcp", s.ports.mcp),
        stdio_command: stdio_command.to_string(),
        launch_at_login,
        cleanup_days: s.delivery.get().cleanup_days,
        saved_days: s.delivery.get().saved_days,
        capture_card: s.delivery.get().card,
        problems: s.problems.lock().unwrap().iter().map(Problem::text).collect(),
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
        screenshots: s
            .screenshots
            .as_ref()
            .map_or_else(ScreenshotsView::unsupported, |shots| shots.view()),
        recording: None,
        phone_server: s
            .phone_service
            .as_ref()
            .map_or(PhoneServiceView::Off, |p| p.view()),
    }
}

/// Install the offered update and restart (asks first when an agent is waiting).
/// A window's Content-Security-Policy blocked something: log it, so a missing source shows up
/// in the app's output instead of as a blank image.
#[tauri::command]
pub fn report_csp_violation(directive: String, blocked: String) {
    let cut = |s: &str| s.chars().take(200).collect::<String>();
    eprintln!("csp: blocked {} ({})", cut(&blocked), cut(&directive));
}

#[tauri::command]
pub fn install_update(app: AppHandle, state: State<'_, Arc<SettingsState>>) -> Result<(), String> {
    let s = state.inner();
    crate::updates::start_install(app, s.updates.clone(), s.queue.clone());
    Ok(())
}

/// Check for an update now. Settings reads what it found from the next status poll.
/// Development builds never check.
#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    if !crate::updates::should_check(cfg!(debug_assertions)) {
        return Ok(());
    }
    let updates = state.inner().updates.clone();
    crate::updates::check_now(&app, &updates, crate::updates::Announce::Quiet).await;
    Ok(())
}

/// Open a new GitHub issue on the bug report form, with the version and system filled in.
#[tauri::command]
pub fn report_issue() {
    crate::report_issue::open();
}

/// Open a new GitHub issue on the feature request form.
#[tauri::command]
pub fn request_feature() {
    crate::report_issue::open_feature_request();
}

/// Unpair all: a new pairing secret, no phones; returns the new URLs.
fn revoke_urls(
    s: &SettingsState,
    host: Option<&str>,
    ip: Option<IpAddr>,
) -> std::io::Result<Vec<String>> {
    s.phones.unpair_all()?;
    s.presence.forget();
    Ok(pairing_urls(host, ip, s.ports.phone, &s.phones.secret()))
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
        status.recording = crate::recording::ui::settings_view(&app);
        status.network_public = hostname::lan_ipv4()
            .and_then(crate::platform::network_is_public)
            .unwrap_or(false);
        status
    })
    .await
    .map_err(|e| t("error-read-status", &[("error", e.to_string().into())]))
}

/// Unpair: what the settings window's `revoke_pairing` does (debug builds also reach it from `debug_hooks`).
pub(crate) fn revoke_with_lan_urls(s: &SettingsState) -> Result<Vec<String>, String> {
    let host = hostname::local_host_name();
    let ip = hostname::lan_ipv4().map(IpAddr::V4);
    revoke_urls(s, host.as_deref(), ip)
        .map_err(|e| t("error-new-pairing-code", &[("error", e.to_string().into())]))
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
        Err(t("error-pair-request-closed", &[]))
    }
}

/// Start the phone server: Settings calls it when the QR code is about to show.
#[tauri::command]
pub fn start_phone_server(state: State<'_, Arc<SettingsState>>) -> Result<(), String> {
    start_phone(&state)
}

/// Remove one phone: it stops working and the QR code changes. A secret that could not be
/// written is an error, but the phone is gone all the same.
pub(crate) fn remove_phone_by_id(s: &SettingsState, id: &str) -> Result<(), String> {
    s.phones
        .remove(id)
        .map(|_| ())
        .map_err(|e| t("error-remove-phone", &[("error", e.to_string().into())]))
}

#[tauri::command]
pub fn remove_phone(state: State<'_, Arc<SettingsState>>, id: String) -> Result<(), String> {
    remove_phone_by_id(&state, &id)
}

#[tauri::command]
pub fn revoke_pairing(state: State<'_, Arc<SettingsState>>) -> Result<Vec<String>, String> {
    revoke_with_lan_urls(&state)
}

#[tauri::command]
pub fn get_appearance(
    state: State<'_, Arc<crate::appearance::AppearanceSetting>>,
) -> crate::appearance::Appearance {
    state.get()
}

/// Light, dark, or follow the system: saved, and every window follows at once.
#[tauri::command]
pub fn set_appearance(
    app: AppHandle,
    state: State<'_, Arc<crate::appearance::AppearanceSetting>>,
    appearance: crate::appearance::Appearance,
) -> Result<(), String> {
    state
        .set(appearance)
        .map_err(|e| t("error-save-appearance", &[("error", e.to_string().into())]))?;
    crate::appearance::apply(&app, appearance);
    Ok(())
}

/// The Language setting, the language in use, what System would pick (the OS's language,
/// which the System choice names whatever is chosen), and the choices.
#[derive(serde::Serialize)]
pub struct LanguageInfo {
    setting: String,
    resolved: String,
    system: String,
    available: Vec<crate::i18n::LanguageName>,
}

fn language_info(setting: String) -> LanguageInfo {
    LanguageInfo {
        resolved: crate::i18n::resolve_now(&setting),
        system: crate::i18n::resolve_now(crate::i18n::setting::SYSTEM),
        available: crate::i18n::available(cfg!(debug_assertions)),
        setting,
    }
}

#[tauri::command]
pub fn get_language(state: State<'_, Arc<crate::i18n::setting::LanguageSetting>>) -> LanguageInfo {
    language_info(state.get())
}

/// `"system"` or a language tag: saved, and the menu and every window follow at once.
#[tauri::command]
pub fn set_language(
    app: AppHandle,
    state: State<'_, Arc<crate::i18n::setting::LanguageSetting>>,
    language: String,
) -> Result<LanguageInfo, String> {
    if !crate::i18n::is_choice(&language, cfg!(debug_assertions)) {
        return Err(crate::i18n::t("error-unknown-language", &[("language", language.into())]));
    }
    state.set(&language).map_err(|e| e.to_string())?;
    let info = language_info(language);
    crate::i18n::set_current(&info.resolved);
    let _ = tauri::Emitter::emit(&app, "language-changed", &info.resolved);
    crate::app::relabel_tray(&app);
    Ok(info)
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    let result = if enabled {
        launch.enable()
    } else {
        launch.disable()
    };
    result.map_err(|e| t("error-launch-at-login", &[("error", e.to_string().into())]))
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
        _ => t("error-save-name", &[("error", e.to_string().into())]),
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
        .map_err(|e| t("error-save-cleanup", &[("error", e.to_string().into())]))
}

/// "Show a card after each capture". Off, the cards on screen go, and notifications come back.
#[tauri::command]
pub fn set_capture_card(
    app: AppHandle,
    state: State<'_, Arc<SettingsState>>,
    on: bool,
) -> Result<bool, String> {
    let on = state
        .delivery
        .set_card(on)
        .map(|c| c.card)
        .map_err(|e| t("error-save-setting", &[("error", e.to_string().into())]))?;
    if !on {
        crate::card::ui::turned_off(&app);
    }
    Ok(on)
}

/// "Install updates automatically".
#[tauri::command]
pub fn set_auto_update(state: State<'_, Arc<SettingsState>>, on: bool) -> Result<bool, String> {
    state
        .updates
        .set_auto_install(on)
        .map_err(|e| t("error-save-setting", &[("error", e.into())]))?;
    Ok(state.updates.auto_install())
}

/// "Delete old captures" from the save folder: `None` turns it off, otherwise 1 to 365 days.
#[tauri::command]
pub fn set_saved_days(
    state: State<'_, Arc<SettingsState>>,
    days: Option<u32>,
) -> Result<Option<u32>, String> {
    state
        .delivery
        .set_saved_days(days)
        .map(|c| c.saved_days)
        .map_err(|e| t("error-save-cleanup", &[("error", e.to_string().into())]))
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
        .map_err(|e| t("error-save-delivery-mode", &[("error", e.to_string().into())]))
}

/// A picked folder becomes the save folder for every capture. Paste at cursor is kept.
pub(crate) fn apply_chosen_folder(
    delivery: &DeliverySettings,
    path: std::path::PathBuf,
) -> std::io::Result<DeliveryView> {
    delivery
        .set_folder(Some(path))
        .map(|c| DeliveryView::from(&c))
}

/// Forget the custom folder, so "Save to folder" goes to Downloads again. The mode is kept.
#[tauri::command]
pub fn reset_delivery_folder(state: State<'_, Arc<SettingsState>>) -> Result<DeliveryView, String> {
    state
        .delivery
        .set_folder(None)
        .map(|c| DeliveryView::from(&c))
        .map_err(|e| t("error-save-folder", &[("error", e.to_string().into())]))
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
            .map_err(|e| t("error-use-folder", &[("error", e.to_string().into())]))?;
        apply_chosen_folder(&state.delivery, path)
            .map(|v| v.folder_name)
            .map_err(|e| t("error-save-folder", &[("error", e.to_string().into())]))
    })
    .await
    .map_err(|e| t("error-choose-folder", &[("error", e.to_string().into())]))?
}

/// A recorded shortcut becomes the screenshot shortcut at once; the launch's "in use" problem
/// goes once one is registered.
pub(crate) fn apply_screenshot_shortcut(
    s: &SettingsState,
    shortcut: &str,
) -> Result<ScreenshotConfig, String> {
    let shots = s
        .screenshots
        .as_ref()
        .ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    let cfg = shots.change_shortcut(shortcut)?;
    s.problems
        .lock()
        .unwrap()
        .retain(|p| !matches!(p, Problem::ShortcutInUse(_)));
    Ok(cfg)
}

/// Async: registering waits on the main thread, so it must not run there.
#[tauri::command]
pub async fn set_screenshot_shortcut(
    state: State<'_, Arc<SettingsState>>,
    shortcut: String,
) -> Result<ScreenshotConfig, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || apply_screenshot_shortcut(&state, &shortcut))
        .await
        .map_err(|e| e.to_string())?
}

/// Settings' Screen recordings shortcut. Async: registering waits on the main thread.
#[tauri::command]
pub async fn set_recording_shortcut(app: AppHandle, shortcut: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::recording::ui::change_shortcut(&app, &shortcut).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn set_recording_format(
    app: AppHandle,
    format: crate::recording::model::Format,
) -> Result<(), String> {
    crate::recording::ui::update_settings(&app, |c| c.format = format).map(|_| ())
}

/// The countdown's length: 3, 5 or 10 seconds; anything else is saved as 3.
#[tauri::command]
pub fn set_recording_countdown(app: AppHandle, seconds: u8) -> Result<(), String> {
    crate::recording::ui::update_settings(&app, |c| c.countdown_s = seconds).map(|_| ())
}

/// When the recording starts after the pick: now, after the countdown, or on a key (Settings,
/// and the picker's toolbar in Video mode).
#[tauri::command]
pub fn set_recording_start(
    app: AppHandle,
    start: crate::recording::settings::StartMode,
) -> Result<(), String> {
    crate::recording::ui::update_settings(&app, |c| c.start = start).map(|_| ())
}

#[tauri::command]
pub fn set_recording_computer_audio(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::recording::ui::update_settings(&app, |c| c.computer_audio = enabled).map(|_| ())
}

#[tauri::command]
pub fn set_recording_show_clicks(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::recording::ui::update_settings(&app, |c| c.show_clicks = enabled).map(|_| ())
}

/// Settings' Microphone: a device id, or `null` for off. Also the device the ready control's
/// Mic restores. Async: the first device asks the system for microphone access.
#[tauri::command]
pub async fn set_recording_mic_device(
    app: AppHandle,
    device: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::recording::ui::set_mic_device(&app, device).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn open_permission_settings(state: State<'_, Arc<SettingsState>>, which: PermissionPane) {
    open_permission_pane(&state, which);
}

/// Opens a permission's pane in System Settings. macOS lists an app under Screen Recording or
/// Accessibility only once it has asked for access, so while one is off it is asked for first
/// (Screen Recording only where screenshots are supported).
fn open_permission_pane(s: &SettingsState, which: PermissionPane) {
    if which == PermissionPane::Accessibility && !s.permissions.accessibility() {
        s.permissions.prompt_accessibility();
    }
    if which == PermissionPane::ScreenRecording {
        if let Some(shots) = s.screenshots.as_ref().filter(|shots| shots.supported) {
            if shots.grabber.permission() == CapturePermission::Denied {
                shots.grabber.request_permission();
            }
        }
    }
    s.permissions.open_settings(which);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;
    use crate::delivery::DeliverySettings;
    use crate::phone_server::Presence;
    use crate::screenshot::settings::DEFAULT_SHORTCUT;
    use crate::screenshot::CapturePermission;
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
        let phones = Arc::new(Phones::load_or_create(dir).unwrap());
        SettingsState::new(
            paths,
            Ports {
                phone: 47800,
                mcp: 47801,
            },
            phones,
            Arc::new(Presence::default()),
            DeliverySettings::load(&dir.join("delivery.json")),
            Arc::new(FakePermissions),
            Arc::new(PairRequests::default()),
        )
    }

    #[test]
    fn status_says_off_until_started() {
        use crate::phone_service::PhoneServiceView;
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        assert_eq!(
            build_status(&s, None, None, false, "x").phone_server,
            PhoneServiceView::Off
        );
        s.phone_service = Some(crate::phone_service::tests::service_on_free_port());
        assert_eq!(
            build_status(&s, None, None, false, "x").phone_server,
            PhoneServiceView::Off
        );
        start_phone(&s).unwrap();
        assert_eq!(
            build_status(&s, None, None, false, "x").phone_server,
            PhoneServiceView::On
        );
    }

    #[test]
    fn unpairing_leaves_the_server_running() {
        use crate::phone_service::PhoneServiceView;
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        s.phone_service = Some(crate::phone_service::tests::service_on_free_port());
        start_phone(&s).unwrap();
        revoke_urls(&s, Some("Mac"), None).unwrap();
        assert_eq!(
            build_status(&s, None, None, false, "x").phone_server,
            PhoneServiceView::On
        );
    }

    #[test]
    fn start_phone_without_a_service_is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert!(start_phone(&s).is_ok());
    }

    #[test]
    fn start_phone_starts_the_service() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        let svc = crate::phone_service::tests::service_on_free_port();
        s.phone_service = Some(svc.clone());
        assert_eq!(svc.view(), crate::phone_service::PhoneServiceView::Off);
        start_phone(&s).unwrap();
        assert_eq!(svc.view(), crate::phone_service::PhoneServiceView::On);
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
        let req = s.pair_requests
            .create("iPhone".into(), std::net::Ipv4Addr::LOCALHOST.into(), [7; 32])
            .unwrap();
        let shown = build_status(&s, None, None, false, "x")
            .pair_request
            .unwrap();
        assert_eq!(shown.code, req.code);
        assert!(s.pair_requests.answer(&req.code, true));
        assert_eq!(build_status(&s, None, None, false, "x").pair_request, None);
    }

    #[test]
    fn choosing_a_folder_keeps_paste_at_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        assert_eq!(s.delivery.get().mode, DeliveryMode::Paste);
        let v = apply_chosen_folder(&s.delivery, dir.path().join("Receipts")).unwrap();
        assert_eq!(v.mode, DeliveryMode::Paste);
        assert_eq!(v.folder_name.as_deref(), Some("Receipts"));
        let v = DeliveryView::from(&s.delivery.set_folder(None).unwrap());
        assert_eq!((v.mode, v.folder_name), (DeliveryMode::Paste, None));
    }

    #[test]
    fn a_new_install_saves_into_pictures_and_an_old_one_keeps_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        let new = crate::delivery::DeliverySettings::load(&dir.path().join("new/delivery.json"));
        new.first_run_folder(Some(pictures.clone()));
        assert_eq!(new.get().folder, Some(pictures.join("SnapToCursor")));
        assert!(pictures.join("SnapToCursor").is_dir());
        // Saved settings (Downloads, no folder): left as they are.
        let old_file = dir.path().join("old/delivery.json");
        std::fs::create_dir_all(old_file.parent().unwrap()).unwrap();
        std::fs::write(&old_file, br#"{"mode":"folder"}"#).unwrap();
        let old = crate::delivery::DeliverySettings::load(&old_file);
        old.first_run_folder(Some(pictures.clone()));
        assert_eq!(old.get().folder, None);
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
    fn status_says_whether_the_old_token_is_still_accepted() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pairing-token"), "old").unwrap();
        let s = state(dir.path());
        let st = build_status(&s, None, None, false, "x");
        assert!(st.phones.is_empty());
        assert!(st.legacy_live, "Unpair all stays reachable");
        let v = serde_json::to_value(&st).unwrap();
        assert_eq!(v["legacy_live"], true);
        assert!(!v.to_string().contains("\"old\""), "the token never leaves");
        s.phones.unpair_all().unwrap();
        assert!(!build_status(&s, None, None, false, "x").legacy_live);
    }

    #[test]
    fn a_fresh_install_has_no_live_old_token() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!build_status(&state(dir.path()), None, None, false, "x").legacy_live);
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
        let secret = s.phones.secret();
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
                format!("http://Mac.local:47800/#p={secret}"),
                format!("http://192.168.1.5:47800/#p={secret}")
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
    fn problems_are_worded_in_the_language_asked() {
        let p = Problem::AgentPortInUse(47801);
        assert_eq!(p.text_in("en"), "Agent port 47801 is in use — change it in settings.json");
        assert!(p.text_in(crate::i18n::PSEUDO).starts_with('⟦'));
        assert_eq!(
            Problem::ShortcutInUse(DEFAULT_SHORTCUT.into()).text_in("en"),
            format!("Screenshot shortcut {DEFAULT_SHORTCUT_TEXT} is in use by another app")
        );
    }

    #[test]
    fn status_reports_problems() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        s.add_problem(Problem::AgentPortInUse(47801));
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.problems, vec!["Agent port 47801 is in use — change it in settings.json"]);
    }

    #[test]
    fn revoke_returns_new_urls() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let old = s.phones.secret();
        s.phones.add([1; 32], "iPhone · Safari".into(), false).unwrap();
        let urls = revoke_urls(&s, Some("Mac"), None).unwrap();
        assert_ne!(s.phones.secret(), old);
        assert!(s.phones.list().is_empty());
        assert_eq!(
            urls,
            vec![format!("http://Mac.local:47800/#p={}", s.phones.secret())]
        );
    }

    #[test]
    fn remove_phone_removes_and_rotates_the_secret() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let a = s.phones.add([1; 32], "iPhone".into(), false).unwrap();
        let b = s.phones.add([2; 32], "Pixel".into(), false).unwrap();
        let old = s.phones.secret();
        assert_eq!(build_status(&s, None, None, false, "x").phones.len(), 2);
        remove_phone_by_id(&s, &a.id).unwrap();
        assert_ne!(s.phones.secret(), old);
        let left = build_status(&s, None, None, false, "x").phones;
        assert_eq!(left.iter().map(|p| p.id.clone()).collect::<Vec<_>>(), vec![b.id]);
        // Already gone: nothing to do, no error.
        remove_phone_by_id(&s, &a.id).unwrap();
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
    fn status_without_screenshots_says_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let v = build_status(&s, None, None, false, "x").screenshots;
        assert!(!v.supported);
        assert_eq!(v.permission, CapturePermission::Unsupported);
        assert_eq!(v.shortcut, DEFAULT_SHORTCUT);
    }

    #[test]
    fn shortcuts_show_as_mac_symbols() {
        assert_eq!(shortcut_symbols("CmdOrCtrl+Shift+1"), "⌘⇧1");
        assert_eq!(shortcut_symbols("Ctrl+Alt+KeyA"), "⌃⌥A");
        assert_eq!(shortcut_symbols("Cmd+Digit5"), "⌘5");
        assert_eq!(shortcut_symbols("Super+F5"), "⌘F5");
        assert_eq!(
            shortcut_problem(DEFAULT_SHORTCUT),
            format!(
                "Screenshot shortcut {} is in use by another app",
                DEFAULT_SHORTCUT_TEXT
            )
        );
    }

    /// The default shortcut as this OS writes it.
    const DEFAULT_SHORTCUT_TEXT: &str = if cfg!(target_os = "macos") {
        "⌘⇧1"
    } else {
        "Alt+Shift+1"
    };

    #[test]
    fn shortcuts_show_as_windows_words() {
        assert_eq!(shortcut_words("CmdOrCtrl+Shift+1"), "Ctrl+Shift+1");
        assert_eq!(shortcut_words("Ctrl+Alt+KeyA"), "Ctrl+Alt+A");
        assert_eq!(
            shortcut_words("Super+Digit5"),
            if cfg!(target_os = "linux") { "Super+5" } else { "Win+5" }
        );
        assert_eq!(shortcut_words("Alt+F5"), "Alt+F5");
    }

    /// The global-shortcut plugin, faked: `taken` are held by other apps.
    #[derive(Default)]
    struct FakeRegistrar {
        none_here: Option<String>,
        taken: Mutex<Vec<String>>,
        registered: Mutex<Vec<String>>,
        calls: Mutex<Vec<String>>,
    }
    impl ShortcutRegistrar for FakeRegistrar {
        fn unavailable(&self) -> Option<String> {
            self.none_here.clone()
        }
        fn register(&self, accelerator: &str) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("register {accelerator}"));
            if let Some(why) = &self.none_here {
                return Err(why.clone());
            }
            if self.taken.lock().unwrap().iter().any(|t| t == accelerator) {
                return Err("already registered".into());
            }
            self.registered.lock().unwrap().push(accelerator.into());
            Ok(())
        }
        fn unregister(&self, accelerator: &str) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("unregister {accelerator}"));
            self.registered.lock().unwrap().retain(|r| r != accelerator);
        }
    }

    struct FakeGrabber(CapturePermission);
    impl crate::screenshot::ScreenGrabber for FakeGrabber {
        fn permission(&self) -> CapturePermission {
            self.0
        }
        fn request_permission(&self) {}
        fn grab(&self) -> anyhow::Result<crate::screenshot::Frozen> {
            anyhow::bail!("not in tests")
        }
    }

    fn with_screenshots(
        dir: &std::path::Path,
        taken: &[&str],
    ) -> (SettingsState, Arc<Screenshots>, Arc<FakeRegistrar>) {
        let mut s = state(dir);
        let registrar = Arc::new(FakeRegistrar::default());
        *registrar.taken.lock().unwrap() = taken.iter().map(|t| t.to_string()).collect();
        let shots = Arc::new(Screenshots::new(
            true,
            ScreenshotSettings::load(&dir.join("screenshot.json")),
            Arc::new(FakeGrabber(CapturePermission::Denied)),
            registrar.clone(),
        ));
        s.screenshots = Some(shots.clone());
        (s, shots, registrar)
    }

    #[test]
    fn status_shows_the_screenshot_settings() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, _) = with_screenshots(dir.path(), &[]);
        shots.register_saved().unwrap();
        let v = build_status(&s, None, None, false, "x").screenshots;
        assert!(v.supported);
        assert_eq!(v.permission, CapturePermission::Denied);
        assert_eq!(v.shortcut, DEFAULT_SHORTCUT);
        assert_eq!(v.shortcut_error, None);
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["permission"], "denied");
    }

    /// Logs what a permission button does, in order.
    #[derive(Default)]
    struct PaneLog(Mutex<Vec<String>>);
    /// The log, and whether Accessibility is allowed.
    struct LoggingPermissions(Arc<PaneLog>, bool);
    impl Permissions for LoggingPermissions {
        fn accessibility(&self) -> bool {
            self.1
        }
        fn notifications(&self) -> NotificationStatus {
            NotificationStatus::Denied
        }
        fn prompt_accessibility(&self) {
            self.0 .0.lock().unwrap().push("prompt".into());
        }
        fn open_settings(&self, which: PermissionPane) {
            self.0 .0.lock().unwrap().push(format!("open {which:?}"));
        }
    }
    struct LoggingGrabber(CapturePermission, Arc<PaneLog>);
    impl crate::screenshot::ScreenGrabber for LoggingGrabber {
        fn permission(&self) -> CapturePermission {
            self.0
        }
        fn request_permission(&self) {
            self.1 .0.lock().unwrap().push("request".into());
        }
        fn grab(&self) -> anyhow::Result<crate::screenshot::Frozen> {
            anyhow::bail!("not in tests")
        }
    }

    fn pane_log(
        supported: bool,
        permission: CapturePermission,
        which: PermissionPane,
    ) -> Vec<String> {
        pane_log_trusted(supported, permission, which, true)
    }

    fn pane_log_trusted(
        supported: bool,
        permission: CapturePermission,
        which: PermissionPane,
        trusted: bool,
    ) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let log = Arc::new(PaneLog::default());
        let mut s = state(dir.path());
        s.permissions = Arc::new(LoggingPermissions(log.clone(), trusted));
        s.screenshots = Some(Arc::new(Screenshots::new(
            supported,
            ScreenshotSettings::load(&dir.path().join("screenshot.json")),
            Arc::new(LoggingGrabber(permission, log.clone())),
            Arc::new(FakeRegistrar::default()),
        )));
        open_permission_pane(&s, which);
        let v = log.0.lock().unwrap().clone();
        v
    }

    #[test]
    fn screen_recording_button_asks_for_access_before_opening_the_pane() {
        use CapturePermission::*;
        use PermissionPane::*;
        // macOS lists the app under Screen Recording only after it asked.
        assert_eq!(
            pane_log(true, Denied, ScreenRecording),
            ["request", "open ScreenRecording"]
        );
        // Already granted, unsupported OS, or another pane: no request.
        assert_eq!(
            pane_log(true, Granted, ScreenRecording),
            ["open ScreenRecording"]
        );
        assert_eq!(
            pane_log(false, Denied, ScreenRecording),
            ["open ScreenRecording"]
        );
        assert_eq!(
            pane_log(true, Unsupported, ScreenRecording),
            ["open ScreenRecording"]
        );
        assert_eq!(
            pane_log(true, Denied, Accessibility),
            ["open Accessibility"]
        );
    }

    #[test]
    fn accessibility_button_asks_before_opening_the_pane_until_allowed() {
        use CapturePermission::*;
        use PermissionPane::*;
        // macOS lists the app under Accessibility only after it asked, and its own prompt
        // explains what to do there.
        assert_eq!(
            pane_log_trusted(true, Granted, Accessibility, false),
            ["prompt", "open Accessibility"]
        );
        assert_eq!(
            pane_log_trusted(true, Granted, Accessibility, true),
            ["open Accessibility"]
        );
        // Other panes never prompt for Accessibility.
        assert_eq!(
            pane_log_trusted(true, Granted, Notifications, false),
            ["open Notifications"]
        );
    }

    #[test]
    fn taken_shortcut_keeps_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, reg) = with_screenshots(dir.path(), &["CmdOrCtrl+Shift+5"]);
        shots.register_saved().unwrap();
        let err = apply_screenshot_shortcut(&s, "CmdOrCtrl+Shift+5").unwrap_err();
        assert_eq!(err, "That shortcut is in use by another app.");
        assert_eq!(*reg.registered.lock().unwrap(), vec![DEFAULT_SHORTCUT]);
        assert_eq!(shots.settings.get().shortcut, DEFAULT_SHORTCUT);
        let v = build_status(&s, None, None, false, "x").screenshots;
        assert_eq!(v.shortcut, DEFAULT_SHORTCUT);
        assert_eq!(v.shortcut_error, None);
    }

    #[test]
    fn a_new_shortcut_replaces_the_old_one_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, reg) = with_screenshots(dir.path(), &[]);
        shots.register_saved().unwrap();
        let c = apply_screenshot_shortcut(&s, "CmdOrCtrl+Shift+5").unwrap();
        assert_eq!(c.shortcut, "CmdOrCtrl+Shift+5");
        assert_eq!(*reg.registered.lock().unwrap(), vec!["CmdOrCtrl+Shift+5"]);
        assert_eq!(
            ScreenshotSettings::load(&dir.path().join("screenshot.json"))
                .get()
                .shortcut,
            "CmdOrCtrl+Shift+5"
        );
        assert!(shots.is_registered());
    }

    #[test]
    fn an_invalid_shortcut_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, reg) = with_screenshots(dir.path(), &[]);
        shots.register_saved().unwrap();
        reg.calls.lock().unwrap().clear();
        for bad in [
            "",
            "nonsense",
            "CmdOrCtrl+Shift",
            "Cmd+Nope",
            "2",
            "Shift+1",
        ] {
            let err = apply_screenshot_shortcut(&s, bad).unwrap_err();
            assert_eq!(err, invalid_shortcut(), "{bad:?}");
        }
        assert!(reg.calls.lock().unwrap().is_empty());
        assert_eq!(*reg.registered.lock().unwrap(), vec![DEFAULT_SHORTCUT]);
        assert_eq!(shots.settings.get().shortcut, DEFAULT_SHORTCUT);
    }

    #[test]
    fn a_desktop_without_shortcuts_says_so_instead_of_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(dir.path());
        let registrar = Arc::new(FakeRegistrar {
            none_here: Some("This desktop gives apps no global shortcuts.".into()),
            ..Default::default()
        });
        let shots = Arc::new(Screenshots::new(
            true,
            ScreenshotSettings::load(&dir.path().join("screenshot.json")),
            Arc::new(FakeGrabber(CapturePermission::Denied)),
            registrar,
        ));
        s.screenshots = Some(shots.clone());
        assert!(shots.register_saved().is_err());
        assert_eq!(
            shots.shortcut_unavailable().as_deref(),
            Some("This desktop gives apps no global shortcuts.")
        );
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(
            st.screenshots.shortcut_error.as_deref(),
            Some("This desktop gives apps no global shortcuts.")
        );
        assert!(st.problems.is_empty());
    }

    #[test]
    fn a_shortcut_taken_at_launch_is_reported_until_another_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, reg) = with_screenshots(dir.path(), &[DEFAULT_SHORTCUT]);
        assert!(shots.register_saved().is_err());
        s.add_problem(Problem::ShortcutInUse(DEFAULT_SHORTCUT.into()));
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(
            st.screenshots.shortcut_error.as_deref(),
            Some("That shortcut is in use by another app.")
        );
        assert_eq!(
            st.problems,
            vec![format!(
                "Screenshot shortcut {DEFAULT_SHORTCUT_TEXT} is in use by another app"
            )]
        );
        // Nothing was registered, so nothing is unregistered.
        apply_screenshot_shortcut(&s, "CmdOrCtrl+Shift+6").unwrap();
        assert!(!reg
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.starts_with("unregister")));
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.screenshots.shortcut_error, None);
        assert!(st.problems.is_empty());
    }

    #[test]
    fn choosing_the_same_shortcut_again_retries_it() {
        let dir = tempfile::tempdir().unwrap();
        let (s, shots, reg) = with_screenshots(dir.path(), &[DEFAULT_SHORTCUT]);
        assert!(shots.register_saved().is_err());
        reg.taken.lock().unwrap().clear();
        apply_screenshot_shortcut(&s, DEFAULT_SHORTCUT).unwrap();
        assert_eq!(*reg.registered.lock().unwrap(), vec![DEFAULT_SHORTCUT]);
        // Already registered: nothing to do.
        reg.calls.lock().unwrap().clear();
        apply_screenshot_shortcut(&s, DEFAULT_SHORTCUT).unwrap();
        assert!(reg.calls.lock().unwrap().is_empty());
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
