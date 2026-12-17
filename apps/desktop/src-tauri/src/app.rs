//! Tauri app shell: tray menu, single-instance, autostart, no Dock icon on macOS.

use tauri::menu::{Menu, MenuBuilder, MenuItem, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::commands::{self, SettingsState};
use crate::config::{Paths, Ports, APP_NAME};
use crate::i18n::t;
use crate::delivery::{DeliverySettings, LatestCapture, PlatformDelivery, PlatformPermissions};
use crate::mcp_server::{self, McpDeps};
use crate::media::PlatformMedia;
use crate::pair_requests::PairRequests;
use crate::phone_name::PhoneName;
use crate::phone_server::{DeliveryDeps, PhoneState, Presence};
use crate::phone_service::PhoneService;
use crate::phones::Phones;
use crate::queue::Queue;
use crate::store::{CaptureKind, Store};
use crate::updates::{self, Phase, Updates};

const SETTINGS_LABEL: &str = "settings";
const PAIR_LABEL: &str = "pair";

/// How often the menu's phone status line is brought up to date.
const STATUS_POLL: std::time::Duration = std::time::Duration::from_secs(1);

/// The menu's status line: the menu cannot show the dot Settings has, so it says it in words.
fn phone_status_label(connected: bool) -> String {
    if connected {
        t("tray-phone-connected", &[])
    } else {
        t("tray-no-phone", &[])
    }
}

/// Each menu item with text that comes from `desktop.ftl`, and how to work that text out again.
type Relabel = Box<dyn Fn() -> String + Send + Sync>;
static TRAY_LABELS: std::sync::Mutex<Vec<(MenuItem<tauri::Wry>, Relabel)>> =
    std::sync::Mutex::new(Vec::new());

/// Remembers how `item` gets its text, for [`relabel_tray`]; returns it.
fn labelled(
    item: MenuItem<tauri::Wry>,
    text: impl Fn() -> String + Send + Sync + 'static,
) -> MenuItem<tauri::Wry> {
    TRAY_LABELS.lock().unwrap().push((item.clone(), Box::new(text)));
    item
}

/// A menu item whose text is the message `id`.
fn tray_item(app: &tauri::App, id: &str, message: &'static str) -> tauri::Result<MenuItem<tauri::Wry>> {
    let item = MenuItemBuilder::with_id(id, t(message, &[])).build(app)?;
    Ok(labelled(item, move || t(message, &[])))
}

/// Build the settings window, hidden until `show_window` shows it.
fn build_settings(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("index.html".into()))
        .title(t("window-settings", &[]))
        .inner_size(520.0, 760.0)
        .visible(false)
        .on_page_load(|w, p| {
            if p.event() == tauri::webview::PageLoadEvent::Finished {
                crate::perf_pids::page_loaded(w.label());
            }
        })
        .build()
}

/// The small "Connect a phone" window: only the pairing QR code, from the same page as Settings.
fn build_pair(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(app, PAIR_LABEL, WebviewUrl::App("index.html#pair".into()))
        .title(t("window-connect-phone", &[]))
        .inner_size(340.0, 540.0)
        .resizable(false)
        .minimizable(false)
        .maximizable(false)
        .visible(false)
        .build()
}

/// Whether a screenshot editor is open, for `sync_dock`.
static EDITOR_OPEN: AtomicBool = AtomicBool::new(false);
/// Whether a video editor is open, for `sync_dock`.
static VIDEO_EDITOR_OPEN: AtomicBool = AtomicBool::new(false);
/// Whether `sync_dock` last made the app a regular one (Dock icon, ⌘Tab).
#[cfg(target_os = "macos")]
static IN_DOCK: AtomicBool = AtomicBool::new(false);

/// macOS: SnapToCursor shows in the Dock and ⌘Tab while any of its windows is open (Settings,
/// Connect a Phone, a screenshot or video editor), and is a menu-bar-only app otherwise.
pub fn wants_dock(settings: bool, pair: bool, editor: bool, video_editor: bool) -> bool {
    settings || pair || editor || video_editor
}

/// Whether the app must take its place in ⌘Tab again after becoming a regular one. macOS
/// orders ⌘Tab by when each app was last made active, and an activation while the app was
/// menu-bar-only doesn't count: an app already active when it turns regular (the picker or
/// the recording controls had the keyboard) goes to the end of ⌘Tab, not right after the
/// app the owner switches to.
pub fn must_rejoin_app_switcher(was_in_dock: bool, in_dock: bool, active: bool) -> bool {
    !was_in_dock && in_dock && active
}

/// Sets the activation policy from the windows open now. Without a Dock icon and a place in
/// ⌘Tab, every app the owner switches to lifts its windows above ours, and nothing can lift
/// ours back: they sink under everything. Main thread only.
pub fn sync_dock(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let visible = |label: &str| {
            app.get_webview_window(label)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false)
        };
        let dock = wants_dock(
            visible(SETTINGS_LABEL),
            visible(PAIR_LABEL),
            EDITOR_OPEN.load(Ordering::SeqCst),
            VIDEO_EDITOR_OPEN.load(Ordering::SeqCst),
        );
        let policy = if dock {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        if let Err(e) = app.set_activation_policy(policy) {
            eprintln!("could not set the activation policy: {e}");
            return;
        }
        let was_in_dock = IN_DOCK.swap(dock, Ordering::SeqCst);
        if must_rejoin_app_switcher(was_in_dock, dock, crate::platform::app_is_active()) {
            crate::platform::rejoin_app_switcher();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Whether a screenshot or video editor is open. Any thread.
pub fn editor_open() -> bool {
    EDITOR_OPEN.load(Ordering::SeqCst) || VIDEO_EDITOR_OPEN.load(Ordering::SeqCst)
}

/// Whether Settings or Connect a Phone shows (a closed one is hidden before it is destroyed).
pub fn settings_or_pair_open(app: &AppHandle) -> bool {
    [SETTINGS_LABEL, PAIR_LABEL].into_iter().any(|label| {
        app.get_webview_window(label)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
    })
}

/// A screenshot editor opened or closed. Main thread only.
pub fn set_editor_open(app: &AppHandle, open: bool) {
    EDITOR_OPEN.store(open, Ordering::SeqCst);
    sync_dock(app);
}

/// A video editor opened or closed. Main thread only.
pub fn set_video_editor_open(app: &AppHandle, open: bool) {
    VIDEO_EDITOR_OPEN.store(open, Ordering::SeqCst);
    sync_dock(app);
}

/// A click on the Dock icon: the editor first, then Settings, then Connect a Phone. Main
/// thread only.
#[cfg(target_os = "macos")]
fn bring_back(app: &AppHandle) {
    if crate::screenshot::ui::bring_editor_back(app) {
        return;
    }
    for label in [SETTINGS_LABEL, PAIR_LABEL] {
        if let Some(w) = app.get_webview_window(label) {
            if w.is_visible().unwrap_or(false) {
                let _ = w.unminimize();
                let _ = w.set_focus();
                return;
            }
        }
    }
}

/// Show a window and bring the app forward: as an Accessory (no Dock icon) app,
/// a window that is only shown opens behind whatever app is in front.
fn show_window(
    app: &AppHandle,
    label: &str,
    build: fn(&AppHandle) -> tauri::Result<tauri::WebviewWindow>,
) {
    let window = match app.get_webview_window(label) {
        Some(w) => w,
        None => {
            crate::perf_pids::building(label);
            match build(app) {
                Ok(w) => w,
                Err(_) => return,
            }
        }
    };
    let _ = window.unminimize();
    // GNOME Wayland (Mutter) ignores gtk_window_present on an already-mapped window that has
    // no activation token, so an open window stays behind. A newly mapped window does get
    // focus, so unmap it and map it again. The gap lets the compositor see the unmap; a
    // hide and show in one main-loop turn can be coalesced.
    #[cfg(target_os = "linux")]
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            let _ = window.show();
            let _ = window.set_focus();
        });
        return;
    }
    let _ = window.show();
    sync_dock(app);
    let _ = window.set_focus();
}

/// How long a closed Settings or Connect a Phone window stays hidden before it is destroyed.
const RETIRE_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

/// Destroys the window `label` after [`RETIRE_AFTER`], unless it was shown again meanwhile.
fn destroy_if_still_hidden(app: &AppHandle, label: &str) {
    let (app, label) = (app.clone(), label.to_owned());
    std::thread::spawn(move || {
        std::thread::sleep(RETIRE_AFTER);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = handle.get_webview_window(&label) {
                if !w.is_visible().unwrap_or(true) {
                    let _ = w.destroy();
                }
            }
        });
    });
}

fn show_settings(app: &AppHandle) {
    show_window(app, SETTINGS_LABEL, build_settings);
}

/// Linux: keep `tray_missing` in step with the desktop's tray host, off the main thread. At
/// start a missing host gets `TRAY_HOST_GRACE` to appear (the AppIndicator extension can come
/// up after the app at login); if it doesn't, Settings opens, since without a tray icon the
/// owner has no way in. A host that comes or goes later only updates what Settings shows.
#[cfg(target_os = "linux")]
fn watch_tray_host(app: AppHandle, state: Arc<SettingsState>) {
    use crate::platform::linux_rules::{tray_host_check, TrayHostCheck, TRAY_HOST_GRACE};
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Instant;

    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = crate::platform::watch_tray_host(|present| {
            let _ = tx.send(present);
        });
    });
    std::thread::spawn(move || {
        let mut present = false;
        let missing = loop {
            match tray_host_check(present, start.elapsed(), TRAY_HOST_GRACE) {
                TrayHostCheck::Present => break false,
                TrayHostCheck::Missing => break true,
                TrayHostCheck::Wait(left) => match rx.recv_timeout(left) {
                    Ok(now) => present = now,
                    Err(RecvTimeoutError::Timeout) => {}
                    // No session bus to ask: the icon can't be shown either.
                    Err(RecvTimeoutError::Disconnected) => break true,
                },
            }
        };
        state.tray_missing.store(missing, Ordering::Relaxed);
        if missing {
            show_settings(&app);
        }
        for present in rx {
            state.tray_missing.store(!present, Ordering::Relaxed);
        }
    });
}

/// A QR code is about to show: the phone server has to be listening for it. The window shows
/// the outcome.
fn start_phone(app: &AppHandle) {
    if let Some(s) = app.try_state::<Arc<commands::SettingsState>>() {
        let _ = commands::start_phone(&s);
    }
}

fn show_pair(app: &AppHandle) {
    start_phone(app);
    show_window(app, PAIR_LABEL, build_pair);
}

/// Something needs the owner to pair or open the phone (a phone asking to pair, an agent asking
/// with no phone connected): bring Settings forward if it is already on screen, since it shows
/// the same thing, and the small Connect a Phone window otherwise.
fn show_pairing(app: &AppHandle) {
    start_phone(app);
    let settings_on_screen = app
        .get_webview_window(SETTINGS_LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if settings_on_screen {
        show_settings(app);
    } else {
        show_pair(app);
    }
}

/// `show_pairing` from any thread: windows are only touched on the main thread.
fn show_pairing_hook(app: &AppHandle) -> Arc<dyn Fn() + Send + Sync> {
    let handle = app.clone();
    Arc::new(move || {
        let h = handle.clone();
        let _ = handle.run_on_main_thread(move || show_pairing(&h));
    })
}

/// Show the save folder in Finder or File Explorer: the custom folder, or Downloads when none
/// is chosen. The app's own capture store stays out of sight.
pub(crate) fn open_save_folder(delivery: &DeliverySettings) {
    if let Some(dir) = delivery.get().folder.or_else(downloads_dir) {
        crate::platform::reveal(&dir);
    }
}

/// Enable launch-at-login once, on first run of a release build; later user choices are respected.
fn enable_autostart_on_first_run(app: &AppHandle, paths: &Paths) {
    // Debug builds must never register themselves as a login item.
    if cfg!(debug_assertions) {
        return;
    }
    let marker = paths.data_dir.join(".autostart-initialized");
    if marker.exists() {
        return;
    }
    if app.autolaunch().enable().is_ok() {
        let _ = std::fs::create_dir_all(&paths.data_dir);
        let _ = std::fs::write(&marker, b"");
    }
}

/// Bind the MCP server on loopback only and serve it in the background. Debug builds also
/// serve the e2e hooks (`debug_hooks`) on this loopback listener.
fn start_mcp_server(
    port: u16,
    deps: McpDeps,
    settings: Arc<SettingsState>,
    delivery: Arc<DeliverySettings>,
    mac_delivery: Arc<PlatformDelivery>,
) -> std::io::Result<()> {
    let listener = std::net::TcpListener::bind(mcp_server::local_addr(port))?;
    listener.set_nonblocking(true)?;
    let router = mcp_server::router(deps, port);
    #[cfg(debug_assertions)]
    let router = router.merge(crate::debug_hooks::router(settings, delivery, mac_delivery));
    #[cfg(not(debug_assertions))]
    let _ = (settings, delivery, mac_delivery);
    tauri::async_runtime::spawn(async move {
        match tokio::net::TcpListener::from_std(listener) {
            Ok(l) => {
                if let Err(e) = axum::serve(l, router).await {
                    eprintln!("MCP server stopped: {e}");
                }
            }
            Err(e) => eprintln!("MCP server failed to start: {e}"),
        }
    });
    Ok(())
}

/// The owner's Downloads folder: where "Save to folder" saves until a custom folder is chosen.
fn downloads_dir() -> Option<std::path::PathBuf> {
    crate::platform::downloads_dir()
}

pub fn run() {
    #[cfg(target_os = "linux")]
    crate::screenshot::leave_app_scope();
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(
            crate::screenshot::ui::SCHEME,
            crate::screenshot::ui::serve_frozen,
        )
        .register_asynchronous_uri_scheme_protocol(
            crate::recording::serve::SCHEME,
            crate::recording::serve::serve_rec,
        )
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // GNOME's screenshot shortcut on Wayland runs `snaptocursor --screenshot`, which
            // reaches the running app here (see `screenshot::linux_shortcut`).
            #[cfg(target_os = "linux")]
            if _args.iter().any(|a| a == crate::screenshot::SCREENSHOT_ARG) {
                crate::screenshot::ui::take_screenshot(app);
                return;
            }
            // Its record shortcut runs `snaptocursor --record` the same way.
            #[cfg(target_os = "linux")]
            if _args.iter().any(|a| a == crate::screenshot::RECORD_ARG) {
                crate::recording::ui::record_shortcut_pressed(app);
                return;
            }
            // Windows' Open With starts a second instance with the image as an argument.
            #[cfg(target_os = "windows")]
            if let Some(path) =
                crate::screenshot::open::image_in_args(&_args, std::path::Path::new(&_cwd))
            {
                crate::screenshot::ui::open_image(app, path, true);
                return;
            }
            show_settings(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            commands::report_csp_violation,
            commands::get_status,
            commands::revoke_pairing,
            commands::remove_phone,
            commands::start_phone_server,
            commands::answer_pair_request,
            commands::set_launch_at_login,
            commands::get_appearance,
            commands::set_appearance,
            commands::get_language,
            commands::set_language,
            commands::open_save_folder,
            commands::set_cleanup_days,
            commands::set_saved_days,
            commands::set_capture_card,
            commands::set_auto_update,
            commands::set_phone_name,
            commands::set_delivery_mode,
            commands::choose_delivery_folder,
            commands::reset_delivery_folder,
            commands::open_permission_settings,
            commands::install_update,
            commands::check_for_updates,
            commands::report_issue,
            commands::request_feature,
            commands::set_screenshot_shortcut,
            commands::set_recording_shortcut,
            commands::set_recording_format,
            commands::set_recording_countdown,
            commands::set_recording_start,
            commands::set_recording_computer_audio,
            commands::set_recording_show_clicks,
            commands::set_recording_mic_device,
            crate::screenshot::ui::picker_hover,
            crate::screenshot::ui::picker_key_elsewhere,
            crate::screenshot::ui::picker_current,
            crate::screenshot::ui::picker_log,
            crate::screenshot::ui::picker_finish,
            crate::screenshot::ui::picker_cancel,
            crate::screenshot::ui::picker_set_mode,
            crate::screenshot::ui::screenshot_current,
            crate::screenshot::ui::screenshot_done,
            crate::screenshot::ui::screenshot_done_unmarked,
            crate::screenshot::ui::screenshot_copy_live,
            crate::screenshot::ui::screenshot_discard,
            crate::screenshot::ui::set_screenshot_mark_style,
            crate::recording::ui::recording_ready,
            crate::recording::ui::recording_record,
            crate::recording::ui::recording_cancel_countdown,
            crate::recording::ui::recording_stop,
            crate::recording::ui::recording_pause,
            crate::recording::ui::recording_resume,
            crate::recording::ui::recording_discard,
            crate::recording::ui::recording_restart,
            crate::recording::ui::recording_confirm,
            crate::recording::ui::recording_state,
            crate::recording::ui::recording_editor_init,
            crate::recording::ui::recording_editor_sidecars,
            crate::recording::ui::recording_editor_audio,
            crate::recording::ui::recording_set_trim,
            crate::recording::ui::recording_set_muted,
            crate::recording::ui::recording_esc,
            crate::recording::ui::recording_done,
            crate::recording::ui::recording_toggle_mic,
            crate::recording::ui::recording_toggle_mic_mute,
            crate::recording::ui::recording_toggle_computer_audio_mute,
            crate::recording::ui::recording_pill_drag,
            crate::recording::ui::recording_toggle_clicks,
            crate::recording::ui::recording_toggle_computer_audio,
            crate::recording::ui::recording_open_mic_settings,
            crate::card::ui::card_list,
            crate::card::ui::card_close,
            crate::card::ui::card_expire,
            crate::card::ui::card_cursor,
            crate::card::ui::card_open,
            crate::card::ui::card_act,
        ])
        .setup(|app| {
            crate::perf_pids::start(app.handle());
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            // Before anything posts: notification clicks open their link, and banners show
            // while a SnapToCursor window is in front.
            #[cfg(target_os = "macos")]
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                crate::notify_macos::install_delegate(mtm);
            }
            let paths = Paths::default_root().expect("no per-user data folder");
            // Before anything writes there: no data folder means a new install.
            let new_install = !paths.data_dir.exists();
            enable_autostart_on_first_run(app.handle(), &paths);
            // The owner's language, before the menu or any window has text.
            let language = Arc::new(crate::i18n::setting::LanguageSetting::load(
                &paths.data_dir.join("language.json"),
            ));
            crate::i18n::set_current(&crate::i18n::resolve_now(&language.get()));
            app.manage(language);

            let phone_status = MenuItemBuilder::with_id("phone-status", phone_status_label(false))
                .enabled(false)
                .build(app)?;
            let connect = tray_item(app, "connect-phone", "tray-connect-phone")?;
            let settings = tray_item(app, "settings", "tray-settings")?;
            // Relabelled to "Checking…" while a check runs.
            let check_updates = labelled(
                MenuItemBuilder::with_id("check-updates", crate::updates::check_item_text()).build(app)?,
                crate::updates::check_item_text,
            );
            let save_folder = tray_item(app, "save-folder", "tray-open-save-folder")?;
            let test_request = tray_item(app, "test-request", "tray-send-test-request")?;
            let report_issue = tray_item(app, "report-issue", "tray-report-issue")?;
            let request_feature = tray_item(app, "request-feature", "tray-request-feature")?;
            let quit = tray_item(app, "quit", "tray-quit")?;
            let ports = Ports::load(&paths.settings_file);
            // The screenshot and record shortcuts' defaults swapped: move old ones, once.
            crate::recording::settings::swap_old_default_shortcuts(&paths.data_dir);
            // One screenshot settings for the session, the menu and Settings.
            let screenshot_settings =
                crate::screenshot::settings::ScreenshotSettings::load(&paths.screenshot_file);
            let mut menu = MenuBuilder::new(app).items(&[&phone_status, &connect]);
            // "Take Screenshot", showing the shortcut (macOS 14+ only).
            let take_screenshot = if crate::screenshot::supported() {
                let item = take_screenshot_item(app.handle(), &screenshot_settings.get().shortcut)?;
                // Record Screen and Edit Last Capture come in around it (`recording::tray`).
                menu = menu.separator().item(&item);
                Some(item)
            } else {
                None
            };
            let mut menu = menu
                .separator()
                .items(&[
                    &settings,
                    &check_updates,
                    &save_folder,
                    &test_request,
                    &report_issue,
                    &request_feature,
                ]);
            let phones = Arc::new(Phones::load_or_create(&paths.data_dir)?);
            // One queue and presence for the whole app, shared by the phone and MCP servers.
            let queue = Queue::new();
            tauri::async_runtime::spawn(queue.clone().run_expiry());
            let presence = Arc::new(Presence::remembering(paths.phone_seen_file.clone()));
            // Keep the menu's status line current. Presence goes stale on a timer, so it is
            // polled; the text only changes when the state does.
            let status_presence = presence.clone();
            let label_presence = presence.clone();
            labelled(phone_status.clone(), move || phone_status_label(label_presence.connected()));
            tauri::async_runtime::spawn(async move {
                let mut shown = false;
                let mut tick = tokio::time::interval(STATUS_POLL);
                loop {
                    tick.tick().await;
                    let connected = status_presence.connected();
                    if connected != shown
                        && phone_status.set_text(phone_status_label(connected)).is_ok()
                    {
                        shown = connected;
                    }
                }
            });
            // The same `DeliverySettings` serves the phone, the MCP side and the Settings window.
            crate::delivery::saved_list::init(paths.data_dir.join("saved-files.tsv"));
            // Light, dark, or the system's, before any window shows.
            let appearance = Arc::new(crate::appearance::AppearanceSetting::load(
                &paths.data_dir.join("appearance.json"),
            ));
            crate::appearance::apply(app.handle(), appearance.get());
            app.manage(appearance);
            let delivery = DeliverySettings::load(&paths.delivery_file);
            if new_install && !cfg!(debug_assertions) {
                delivery.first_run_folder(crate::platform::pictures_dir());
            }
            tauri::async_runtime::spawn(crate::cleanup::run(
                paths.captures_dir.clone(),
                crate::platform::downloads_dir(),
                delivery.clone(),
            ));
            // WebKitGTK's `<video>` can't play `rec://`: the editor plays over loopback HTTP.
            #[cfg(target_os = "linux")]
            if let Err(e) = crate::recording::serve::start_loopback(
                paths.captures_dir.clone(),
                cfg!(debug_assertions)
                    .then(|| app.config().build.dev_url.as_ref())
                    .flatten()
                    .map(|u| u.origin().ascii_serialization()),
            ) {
                eprintln!("recording: the editor's video server did not start: {e}");
            }
            let pair_requests = Arc::new(PairRequests::default());
            // One name for the phone page and Settings; the Mac's own name until the owner sets one.
            let phone_name = Arc::new(PhoneName::load(
                &paths.phone_name_file,
                crate::phone_name::default_name(
                    crate::hostname::computer_name().as_deref(),
                    crate::hostname::local_host_name().as_deref(),
                ),
            ));
            // Linux Wayland: one portal keyboard for paste and the Settings row. It restores a
            // saved grant in the background and shows no dialog at start.
            #[cfg(target_os = "linux")]
            let keyboard = crate::delivery::linux::start_keyboard(paths.portal_token_file.clone());
            #[cfg(target_os = "linux")]
            let permissions = Arc::new(PlatformPermissions::new(keyboard.clone()));
            #[cfg(not(target_os = "linux"))]
            let permissions = Arc::new(PlatformPermissions);
            let mut settings_state = SettingsState::new(
                paths.clone(),
                ports,
                phones.clone(),
                presence.clone(),
                delivery.clone(),
                permissions,
                pair_requests.clone(),
            );
            settings_state.phone_name = phone_name.clone();
            settings_state.queue = queue.clone();
            // When the app started, for the update's launch moment (`updates::run`).
            let started = std::time::Instant::now();
            let app_updates = Updates::new(
                env!("CARGO_PKG_VERSION"),
                paths.update_notified_file.clone(),
                crate::notify::app_notifier(app.handle()),
                updates::self_update_supported(),
                paths.update_file.clone(),
            );
            // "Updated to X", once, on the first launch of a newer version. Release builds
            // only: debug and e2e builds neither announce nor rewrite `last-version`.
            let updated_to = if updates::should_check(cfg!(debug_assertions)) {
                updates::note_launch(
                    &paths.last_version_file,
                    env!("CARGO_PKG_VERSION"),
                    &*crate::notify::app_notifier(app.handle()),
                )
            } else {
                None
            };
            settings_state.updates = app_updates.clone();
            let tray_queue = queue.clone();
            let notifier = crate::notify::app_notifier(app.handle());
            // One latest-capture slot: the phone server sets it, the MCP tool reads it.
            let latest = Arc::new(LatestCapture::default());
            // ⌘⇧1 (macOS 14+ and Windows): pick, mark up, then copy or save. Screenshots become the
            // latest capture; they save to the phone's save folder but never change its setting.
            let grabber = crate::screenshot::platform_grabber();
            // Launched by Windows' Open With: the image opens once screenshots are set up.
            #[cfg(target_os = "windows")]
            if let Some(path) = std::env::current_dir().ok().and_then(|cwd| {
                crate::screenshot::open::image_in_args(std::env::args_os(), &cwd)
            }) {
                crate::screenshot::ui::open_image(app.handle(), path, true);
            }
            crate::screenshot::ui::setup(
                app.handle(),
                crate::screenshot::session::Session::new(
                    grabber.clone(),
                    crate::screenshot::platform_clipboard(),
                    Arc::new(Store::new(paths.captures_dir.clone())),
                    screenshot_settings.clone(),
                    delivery.clone(),
                    latest.clone(),
                    downloads_dir(),
                )
                .with_notifier(crate::notify::app_notifier(app.handle()))
                .with_reporter(Arc::new(crate::card::ui::AppReporter(app.handle().clone()))),
            );
            // A system prompt (screen capture's Allow, Microphone) closing over one of our
            // windows gives the keyboard back to it, not to the app from before.
            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                crate::macos_prompts::watch(move || {
                    handle.webview_windows().iter().any(|(l, w)| {
                        !crate::card::ui::is_card(l) && w.is_visible().unwrap_or(false)
                    })
                });
            }
            // ⌘⇧2 (macOS 15+): record the screen. After screenshots, whose shortcut plugin it
            // shares; its controls exist before any recording starts.
            crate::recording::ui::setup(
                app.handle(),
                &paths.data_dir,
                Arc::new(Store::new(paths.captures_dir.clone())),
                latest.clone(),
                delivery.clone(),
            );
            // Started by the shortcut while the app wasn't running: take the screenshot now.
            #[cfg(target_os = "linux")]
            if std::env::args().any(|a| a == crate::screenshot::SCREENSHOT_ARG) {
                crate::screenshot::ui::take_screenshot(app.handle());
            }
            // Or by the record shortcut: open the picker in Video mode.
            #[cfg(target_os = "linux")]
            if std::env::args().any(|a| a == crate::screenshot::RECORD_ARG) {
                crate::recording::ui::record_shortcut_pressed(app.handle());
            }
            let screenshots = Arc::new(commands::Screenshots::new(
                crate::screenshot::supported(),
                screenshot_settings.clone(),
                grabber,
                crate::screenshot::ui::registrar(app.handle()),
            ));
            // Another app holding the shortcut is shown like a taken port.
            let mut shortcut_warning = None;
            if screenshots.supported {
                if let Err(e) = screenshots.register_saved() {
                    let shortcut = screenshot_settings.get().shortcut;
                    eprintln!("screenshot: could not register {shortcut}: {e}");
                }
                // A desktop with no global shortcuts (Linux: Wayland other than GNOME) isn't
                // another app holding it: Settings says why, and the menu has Take Screenshot.
                if !screenshots.is_registered() && screenshots.shortcut_unavailable().is_none() {
                    let shortcut = screenshot_settings.get().shortcut;
                    let problem = commands::Problem::ShortcutInUse(shortcut);
                    settings_state.add_problem(problem.clone());
                    let separator = PredefinedMenuItem::separator(app)?;
                    let warning = MenuItemBuilder::with_id("shortcut-in-use", problem.text())
                        .enabled(false)
                        .build(app)?;
                    let warning = labelled(warning, move || problem.text());
                    menu = menu.item(&separator).item(&warning);
                    shortcut_warning = Some((separator, warning));
                }
            }
            settings_state.screenshots = Some(screenshots.clone());
            let mut mcp_deps = McpDeps::new(
                queue.clone(),
                Arc::new(PlatformMedia),
                presence.clone(),
                notifier,
                latest.clone(),
            );
            // An agent asking with no phone connected: show the QR code to scan.
            mcp_deps.on_no_phone = show_pairing_hook(app.handle());
            mcp_deps.captures_dir = Some(paths.captures_dir.clone());
            // The concrete handle is kept for the debug dry-run hook; the phone server only
            // sees the `Delivery` trait.
            #[cfg(target_os = "linux")]
            let mac_delivery = Arc::new(
                PlatformDelivery::new(paths.paste_keys_file.clone()).with_keyboard(keyboard),
            );
            #[cfg(not(target_os = "linux"))]
            let mac_delivery = Arc::new(PlatformDelivery::new(paths.paste_keys_file.clone()));
            // The corner card after each capture (or a notification, with it turned off). Its
            // window is built hidden now, so a recording started later leaves it out.
            let cards = crate::card::ui::CardReporter::new(
                app.handle().clone(),
                delivery.clone(),
                crate::notify::app_notifier(app.handle()),
                mac_delivery.clone(),
            );
            if let Some(actions) = crate::recording::ui::card_actions(app.handle()) {
                cards.add_actions(actions);
            }
            if let Some(actions) = crate::screenshot::ui::card_actions(app.handle()) {
                cards.add_actions(actions);
            }
            app.manage(cards.clone());
            crate::card::ui::build_window(app.handle());
            let delivery_deps = DeliveryDeps {
                delivery: delivery.clone(),
                deliverer: mac_delivery.clone(),
                latest,
                media: Arc::new(PlatformMedia),
                downloads_dir: downloads_dir(),
            };
            let mut phone_state = PhoneState::new(
                Arc::new(Store::new(paths.captures_dir.clone())),
                phones,
                queue,
                presence,
                delivery_deps,
            );
            phone_state.pair_requests = pair_requests;
            phone_state.phone_name = phone_name;
            // A phone asking to pair: bring the window that shows the request forward.
            phone_state.on_pair_request = show_pairing_hook(app.handle());
            // Every new pairing tells the owner, so one they didn't make shows at once.
            let pair_notifier = crate::notify::app_notifier(app.handle());
            phone_state.on_phone_paired = Arc::new(move |label: &str| {
                let (title, body) = crate::notify::phone_paired(label);
                pair_notifier.notify(&title, &body);
            });
            // Phone captures report to the card, and aren't pasted while a recording is on.
            phone_state.reporter = Arc::new(crate::card::ui::AppReporter(app.handle().clone()));
            let handle = app.handle().clone();
            phone_state.recording_busy =
                Arc::new(move || crate::recording::ui::holds_paste(&handle));
            let handle = app.handle().clone();
            phone_state.before_paste =
                Arc::new(move || crate::card::ui::hand_back_for_paste(&handle));
            cards.add_actions(phone_state.card_actions());
            // Started with the phone server (the first bind), not at launch.
            let on_first_start: Box<dyn FnOnce() + Send> = Box::new(|| {
                // Android can't resolve a Windows PC's `.local` name through Windows' own mDNS
                // responder (see `crate::mdns`), so SnapToCursor answers those lookups itself.
                #[cfg(target_os = "windows")]
                if let Some(host) = crate::hostname::local_host_name() {
                    crate::platform::start_mdns_responder(
                        host,
                        crate::platform::ResponderScope::OneShotOnly,
                    );
                }
                // Linux: Avahi answers for the name where it runs (the default on most desktops);
                // without it SnapToCursor answers every lookup itself.
                #[cfg(target_os = "linux")]
                if !crate::platform::avahi_running() {
                    if let Some(host) = crate::hostname::local_host_name() {
                        crate::platform::start_mdns_responder(
                            host,
                            crate::platform::ResponderScope::All,
                        );
                    }
                }
            });
            let phone_service = PhoneService::new(phone_state, ports.phone, on_first_start);
            settings_state.phone_service = Some(phone_service.clone());
            let settings_state = Arc::new(settings_state);
            // Stock GNOME shows no tray icons: Settings says so, and opens (watched below).
            #[cfg(target_os = "linux")]
            let tray_state = settings_state.clone();
            // Bound at launch only for a phone that has connected before; everyone else binds
            // when a QR code opens (`commands::start_phone`).
            if settings_state.presence.seen_before() && phone_service.ensure_started().is_err() {
                let port = ports.phone;
                let label = t("tray-port-in-use", &[("port", port.to_string().into())]);
                settings_state.add_problem(commands::Problem::PhonePortInUse(port));
                let warning = MenuItemBuilder::with_id("port-in-use", label)
                    .enabled(false)
                    .build(app)?;
                let warning =
                    labelled(warning, move || t("tray-port-in-use", &[("port", port.to_string().into())]));
                menu = menu.separator().item(&warning);
            }
            if let Err(e) = start_mcp_server(
                ports.mcp,
                mcp_deps,
                settings_state.clone(),
                delivery,
                mac_delivery,
            ) {
                eprintln!("MCP server could not bind port {}: {e}", ports.mcp);
                let port = ports.mcp;
                let label = t("tray-agent-port-in-use", &[("port", port.to_string().into())]);
                settings_state.add_problem(commands::Problem::AgentPortInUse(port));
                let warning = MenuItemBuilder::with_id("mcp-port-in-use", label)
                    .enabled(false)
                    .build(app)?;
                let warning = labelled(warning, move || {
                    t("tray-agent-port-in-use", &[("port", port.to_string().into())])
                });
                menu = menu.separator().item(&warning);
            }
            let tray_delivery = settings_state.delivery.clone();
            let tray_updates = app_updates.clone();
            let install_queue = settings_state.queue.clone();
            updates::manage_installer(app.handle(), install_queue.clone());
            app.manage(settings_state);
            let menu = menu.separator().item(&quit).build()?;
            // The Mac's notification opens the release notes; elsewhere the menu does.
            #[cfg(not(target_os = "macos"))]
            if updates::should_check(cfg!(debug_assertions)) {
                if let Some(version) = updates::whats_new_at_launch(
                    &paths.whats_new_file,
                    updated_to.as_deref(),
                    env!("CARGO_PKG_VERSION"),
                ) {
                    show_whats_new_until_next_update(
                        app.handle(),
                        &menu,
                        &app_updates,
                        version,
                        paths.whats_new_file.clone(),
                    )?;
                }
            }
            #[cfg(target_os = "macos")]
            let _ = updated_to;
            keep_update_item_in_step(app.handle(), &menu, &app_updates)?;
            if let Some(item) = take_screenshot {
                crate::recording::ui::install_menu(app.handle(), &menu);
                keep_screenshot_item_in_step(&menu, item, shortcut_warning, &screenshots);
                app.manage(EditorMenuItem {
                    menu: menu.clone(),
                    item: labelled(
                        MenuItemBuilder::with_id(SHOW_EDITOR_ID, t("tray-show-screenshot-editor", &[]))
                            .build(app)?,
                        || t("tray-show-screenshot-editor", &[]),
                    ),
                    shown: AtomicBool::new(false),
                });
            }
            if updates::should_check(cfg!(debug_assertions)) {
                tauri::async_runtime::spawn(updates::run(app.handle().clone(), app_updates, started));
            }

            let mut tray = TrayIconBuilder::with_id(crate::recording::ui::TRAY_ID)
                .tooltip(APP_NAME)
                .menu(&menu)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "connect-phone" => show_pair(app),
                    "settings" => show_settings(app),
                    "take-screenshot" => crate::screenshot::ui::take_screenshot_from_menu(app),
                    id if crate::recording::ui::is_menu_id(id) => {
                        crate::recording::ui::on_menu(app, id)
                    }
                    SHOW_EDITOR_ID => {
                        crate::screenshot::ui::bring_editor_back(app);
                    }
                    "save-folder" => open_save_folder(&tray_delivery),
                    "test-request" => {
                        tray_queue.create(
                            CaptureKind::Photo,
                            t("tray-test-request-text", &[]),
                            None,
                            1,
                        );
                    }
                    "update" => updates::start_install(
                        app.clone(),
                        tray_updates.clone(),
                        install_queue.clone(),
                    ),
                    "whats-new" => crate::platform::open_url(&updates::release_notes_url(
                        env!("CARGO_PKG_VERSION"),
                    )),
                    "check-updates" => updates::check_from_menu(
                        app.clone(),
                        tray_updates.clone(),
                        install_queue.clone(),
                        check_updates.clone(),
                    ),
                    "report-issue" => crate::report_issue::open(),
                    "request-feature" => crate::report_issue::open_feature_request(),
                    "quit" => app.exit(0),
                    _ => {}
                });
            // A template image: macOS draws it black or white to match the menu bar.
            // 36 px for the 18 pt menu bar on Retina screens.
            #[cfg(target_os = "macos")]
            {
                let tray_icon =
                    tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;
                tray = tray.icon_templated(tray_icon);
            }
            // Windows has no template icons: the app's colour icon, which reads on light and
            // dark taskbars alike.
            #[cfg(target_os = "windows")]
            {
                let tray_icon =
                    tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;
                tray = tray.icon(tray_icon);
            }
            // Linux: the same colour icon until the tray gets its own treatment.
            #[cfg(target_os = "linux")]
            {
                let tray_icon =
                    tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;
                tray = tray.icon(tray_icon);
            }
            tray.build(app)?;
            // Settings and Connect a Phone are built when first opened (about 130 ms to load
            // on an M1), not at launch: hidden, they held ~50 MB for nothing (docs/perf). A
            // window shown for a phone or an agent is built on the main thread
            // (`show_pairing_hook`), as the editors are.
            // Without a tray icon the owner has no way in: open Settings.
            #[cfg(target_os = "linux")]
            watch_tray_host(app.handle().clone(), tray_state);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing hides the window, then destroys it a moment later: a hidden page kept its
            // last frame and its web process (~50 MB for Settings, docs/perf). The next open
            // builds it again. Destroying a web view still on screen crashed WebKit (see the
            // screenshot editor's `destroy_later`), hence the hide first.
            if window.label() == SETTINGS_LABEL || window.label() == PAIR_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                    sync_dock(window.app_handle());
                    destroy_if_still_hidden(window.app_handle(), window.label());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error building tauri app")
        .run(|app, event| match event {
            // Menu-bar app: keep running when the settings window closes.
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            // Quit, or a restart for an update: a screenshot being edited is discarded.
            tauri::RunEvent::Exit => crate::screenshot::ui::discard_on_exit(app),
            // Finder's Open With: the first image opens in the screenshot editor.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                let image = urls
                    .iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .find(|p| crate::screenshot::open::is_editable_image(p));
                if let Some(path) = image {
                    crate::screenshot::ui::open_image(app, path, true);
                }
            }
            // A click on the Dock icon, which shows only while one of our windows is open.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => bring_back(app),
            _ => {}
        });
}

const SHOW_EDITOR_ID: &str = "show-screenshot-editor";

/// Sets every menu item's text and every open window's title again, in the language now in
/// use. Off the main thread: the setters marshal to it and wait.
pub fn relabel_tray(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        for (item, text) in TRAY_LABELS.lock().unwrap().iter() {
            let _ = item.set_text(text());
        }
        crate::recording::ui::relabel(&app);
        for (label, window) in app.webview_windows() {
            if let Some(id) = window_title_id(&label) {
                let _ = window.set_title(&t(id, &[]));
            }
        }
    });
}

/// The message for a window's title, by the window's label; `None` for windows whose title
/// isn't translated (or isn't shown).
fn window_title_id(label: &str) -> Option<&'static str> {
    match label {
        SETTINGS_LABEL => Some("window-settings"),
        PAIR_LABEL => Some("window-connect-phone"),
        l if l.starts_with("screenshot-editor-") => Some("window-screenshot-editor"),
        l if l.starts_with("recording-editor-") => Some("window-recording-editor"),
        _ => None,
    }
}

/// The menu's "Show Screenshot Editor", which is in the menu only while an editor is open.
struct EditorMenuItem {
    menu: Menu<tauri::Wry>,
    item: MenuItem<tauri::Wry>,
    shown: AtomicBool,
}

/// Puts "Show Screenshot Editor" in the menu, just below "Take Screenshot", or takes it out.
pub fn show_editor_menu_item(app: &AppHandle, show: bool) {
    let Some(entry) = app.try_state::<EditorMenuItem>() else {
        return;
    };
    if entry.shown.swap(show, Ordering::SeqCst) == show {
        return;
    }
    if show {
        // "Update to …" may sit above it, so its place is looked up now.
        let at = entry
            .menu
            .items()
            .ok()
            .and_then(|items| items.iter().position(|i| i.id() == "take-screenshot"))
            .map_or(0, |i| i + 1);
        let _ = entry.menu.insert(&entry.item, at);
    } else {
        let _ = entry.menu.remove(&entry.item);
    }
}

/// The menu's "Take Screenshot", with the shortcut as its accelerator. A shortcut the menu
/// can't show leaves the item without one.
fn take_screenshot_item(app: &AppHandle, shortcut: &str) -> tauri::Result<MenuItem<tauri::Wry>> {
    const ID: &str = "take-screenshot";
    let text = t("tray-take-screenshot", &[]);
    let item = MenuItemBuilder::with_id(ID, &text)
        .accelerator(shortcut)
        .build(app)
        .or_else(|_| MenuItemBuilder::with_id(ID, &text).build(app))?;
    Ok(labelled(item, || t("tray-take-screenshot", &[])))
}

/// A shortcut changed in Settings: show it on "Take Screenshot", and drop the launch's "in
/// use" line once a shortcut is registered.
fn keep_screenshot_item_in_step(
    menu: &Menu<tauri::Wry>,
    item: MenuItem<tauri::Wry>,
    mut warning: Option<(PredefinedMenuItem<tauri::Wry>, MenuItem<tauri::Wry>)>,
    screenshots: &Arc<commands::Screenshots>,
) {
    let menu = menu.clone();
    let screenshots = screenshots.clone();
    let mut changes = screenshots.settings.subscribe();
    tauri::async_runtime::spawn(async move {
        let mut shown = changes.borrow_and_update().shortcut.clone();
        while changes.changed().await.is_ok() {
            let shortcut = changes.borrow_and_update().shortcut.clone();
            if shortcut != shown {
                // Tauri already drops an accelerator muda can't parse; if setting it still
                // fails, the item shows none rather than the old shortcut.
                if let Err(e) = item.set_accelerator(Some(shortcut.as_str())) {
                    eprintln!("screenshot: the menu can't show {shortcut}: {e}");
                    let _ = item.set_accelerator(None::<&str>);
                }
                shown = shortcut;
            }
            if screenshots.is_registered() {
                if let Some((separator, line)) = warning.take() {
                    let _ = menu.remove(&line);
                    let _ = menu.remove(&separator);
                }
            }
        }
    });
}

/// Show "Update to …" at the top of the menu while an update is offered, and keep its text
/// and enabled state in step with the update's phase.
fn keep_update_item_in_step(
    app: &AppHandle,
    menu: &Menu<tauri::Wry>,
    updates: &Arc<Updates>,
) -> tauri::Result<()> {
    let item: MenuItem<tauri::Wry> = MenuItemBuilder::with_id("update", "update").build(app)?;
    let label_phases = updates.subscribe();
    let label_self_update = updates.self_update();
    let item = labelled(item, move || {
        updates::menu_label(&label_phases.borrow(), label_self_update)
            .map(|(text, _)| text)
            .unwrap_or_default()
    });
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = menu.clone();
    let mut phases = updates.subscribe();
    let self_update = updates.self_update();
    tauri::async_runtime::spawn(async move {
        let mut shown = false;
        loop {
            let phase: Phase = phases.borrow_and_update().clone();
            match updates::menu_label(&phase, self_update) {
                Some((text, enabled)) => {
                    let _ = item.set_text(text);
                    let _ = item.set_enabled(enabled);
                    if !shown {
                        shown = menu.insert(&item, 0).is_ok() && menu.insert(&separator, 1).is_ok();
                    }
                }
                None if shown => {
                    let _ = menu.remove(&item);
                    let _ = menu.remove(&separator);
                    shown = false;
                }
                None => {}
            }
            if phases.changed().await.is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// "What's New in X" after "Check for Updates…", from the launch that said "Updated to X"
/// (and every launch of X after it) until the next update is ready or installing; then
/// `marker` goes too (Windows and Linux).
#[cfg(not(target_os = "macos"))]
fn show_whats_new_until_next_update(
    app: &AppHandle,
    menu: &Menu<tauri::Wry>,
    updates: &Arc<Updates>,
    version: String,
    marker: std::path::PathBuf,
) -> tauri::Result<()> {
    let label_version = version.clone();
    let item: MenuItem<tauri::Wry> =
        MenuItemBuilder::with_id("whats-new", updates::whats_new_text(&version)).build(app)?;
    let item = labelled(item, move || updates::whats_new_text(&label_version));
    let after_check = menu
        .items()?
        .iter()
        .position(|i| i.id() == "check-updates")
        .map_or(0, |i| i + 1);
    menu.insert(&item, after_check)?;
    let menu = menu.clone();
    let mut phases = updates.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            if !updates::keeps_whats_new(&phases.borrow_and_update()) {
                let _ = menu.remove(&item);
                updates::forget_whats_new(&marker);
                break;
            }
            if phases.changed().await.is_err() {
                break;
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn open_windows_get_their_title_again() {
        assert_eq!(super::window_title_id("settings"), Some("window-settings"));
        assert_eq!(super::window_title_id("pair"), Some("window-connect-phone"));
        assert_eq!(super::window_title_id("screenshot-editor-3"), Some("window-screenshot-editor"));
        assert_eq!(super::window_title_id("recording-editor-1"), Some("window-recording-editor"));
        assert_eq!(super::window_title_id("recording-pill"), None);
    }

    #[test]
    fn every_translated_window_title_is_relabelled() {
        let sources = [
            include_str!("app.rs"),
            include_str!("screenshot/ui.rs"),
            include_str!("recording/ui.rs"),
        ];
        let mapping = include_str!("app.rs")
            .split("fn window_title_id")
            .nth(1)
            .unwrap_or("");
        for src in sources {
            for part in src.split(".title(t(\"").skip(1) {
                let id = part.split('"').next().unwrap();
                assert!(mapping.contains(&format!("\"{id}\"")), "{id} is not in window_title_id");
            }
        }
    }


    #[test]
    fn in_the_dock_while_any_window_is_open() {
        assert!(!wants_dock(false, false, false, false));
        assert!(wants_dock(true, false, false, false));
        assert!(wants_dock(false, true, false, false));
        assert!(wants_dock(false, false, true, false));
        assert!(wants_dock(false, false, false, true));
        // Closing the editor keeps the Dock icon while Settings is still open.
        assert!(wants_dock(true, false, false, false));
    }

    #[test]
    fn rejoins_app_switcher_only_when_turning_regular_while_active() {
        // The picker had the keyboard when the editor opened: ⌘Tab would put us last.
        assert!(must_rejoin_app_switcher(false, true, true));
        // Not active yet: the window's own activation comes next and counts.
        assert!(!must_rejoin_app_switcher(false, true, false));
        // Already regular, or going back to the menu bar.
        assert!(!must_rejoin_app_switcher(true, true, true));
        assert!(!must_rejoin_app_switcher(true, false, true));
    }

    use super::*;

    #[test]
    fn status_line_says_whether_a_phone_is_connected() {
        assert_eq!(phone_status_label(true), "Phone connected");
        assert_eq!(phone_status_label(false), "No phone connected");
    }
}
