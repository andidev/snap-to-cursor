//! Tauri app shell: tray menu, single-instance, autostart, no Dock icon.

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{ActivationPolicy, AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use std::path::PathBuf;
use std::sync::Arc;

use crate::commands::{self, SettingsState};
use crate::config::{Paths, Ports, APP_NAME};
use crate::delivery::macos::{MacDelivery, MacPermissions};
use crate::delivery::{DeliverySettings, LatestCapture};
use crate::mcp_server::{self, McpDeps};
use crate::media::macos::MacMedia;
use crate::notify::TauriNotifier;
use crate::pair_requests::PairRequests;
use crate::pairing::Pairing;
use crate::phone_name::PhoneName;
use crate::phone_server::{self, DeliveryDeps, PhoneState, Presence};
use crate::queue::Queue;
use crate::store::{CaptureKind, Store};

const SETTINGS_LABEL: &str = "settings";

/// Build the settings window hidden, so its page is loaded before the owner first asks for it.
fn build_settings(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("index.html".into()))
        .title(format!("{APP_NAME} Settings"))
        .inner_size(520.0, 760.0)
        .visible(false)
        .build()
}

/// Show the settings window and bring the app forward: as an Accessory (no Dock icon) app,
/// a window that is only shown opens behind whatever app is in front.
fn show_settings(app: &AppHandle) {
    let window = match app.get_webview_window(SETTINGS_LABEL) {
        Some(w) => w,
        None => match build_settings(app) {
            Ok(w) => w,
            Err(_) => return,
        },
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Show the save folder in Finder: the custom folder, or Downloads when none is chosen.
/// The app's own capture store stays out of sight.
pub(crate) fn open_save_folder(delivery: &DeliverySettings) {
    if let Some(dir) = delivery.get().folder.or_else(downloads_dir) {
        let _ = std::process::Command::new("open").arg(dir).spawn();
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

/// Bind the phone server on all interfaces, IPv4 and IPv6, and serve it in the background.
fn start_phone_server(
    paths: &Paths,
    port: u16,
    pairing: Arc<Pairing>,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    deps: DeliveryDeps,
    configure: impl FnOnce(&mut PhoneState),
) -> std::io::Result<()> {
    let listeners = phone_server::bind_phone_listeners(port)?;
    for l in &listeners {
        l.set_nonblocking(true)?;
    }
    let mut state = PhoneState::new(
        Arc::new(Store::new(paths.captures_dir.clone())),
        pairing,
        queue,
        presence,
        deps,
    );
    configure(&mut state);
    for listener in listeners {
        let state = state.clone();
        tauri::async_runtime::spawn(async move {
            match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => {
                    if let Err(e) = phone_server::serve(l, state).await {
                        eprintln!("phone server stopped: {e}");
                    }
                }
                Err(e) => eprintln!("phone server failed to start: {e}"),
            }
        });
    }
    Ok(())
}

/// Bind the MCP server on loopback only and serve it in the background. Debug builds also
/// serve the e2e hooks (`debug_hooks`) on this loopback listener.
fn start_mcp_server(
    port: u16,
    deps: McpDeps,
    settings: Arc<SettingsState>,
    delivery: Arc<DeliverySettings>,
    mac_delivery: Arc<MacDelivery>,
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

/// The owner's `~/Downloads`: where "Save to folder" saves until a custom folder is chosen.
fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Downloads"))
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_settings(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::revoke_pairing,
            commands::answer_pair_request,
            commands::set_launch_at_login,
            commands::open_save_folder,
            commands::set_cleanup_days,
            commands::set_phone_name,
            commands::set_delivery_mode,
            commands::choose_delivery_folder,
            commands::reset_delivery_folder,
            commands::open_permission_settings,
        ])
        .setup(|app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let paths = Paths::default_root().expect("HOME is not set");
            enable_autostart_on_first_run(app.handle(), &paths);

            let settings = MenuItemBuilder::with_id("settings", "Settings…").build(app)?;
            let save_folder =
                MenuItemBuilder::with_id("save-folder", "Open save folder").build(app)?;
            let test_request =
                MenuItemBuilder::with_id("test-request", "Send test request").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
            let ports = Ports::load(&paths.settings_file);
            let mut menu = MenuBuilder::new(app).items(&[&settings, &save_folder, &test_request]);
            let pairing = Arc::new(Pairing::load_or_create(&paths.token_file)?);
            // One queue and presence for the whole app, shared by the phone and MCP servers.
            let queue = Queue::new();
            tauri::async_runtime::spawn(queue.clone().run_expiry());
            let presence = Arc::new(Presence::default());
            // The same `DeliverySettings` serves the phone, the MCP side and the Settings window.
            let delivery = DeliverySettings::load(&paths.delivery_file);
            tauri::async_runtime::spawn(crate::cleanup::run(
                paths.captures_dir.clone(),
                delivery.clone(),
            ));
            let pair_requests = Arc::new(PairRequests::default());
            // One name for the phone page and Settings; the Mac's own name until the owner sets one.
            let phone_name = Arc::new(PhoneName::load(
                &paths.phone_name_file,
                crate::phone_name::default_name(
                    crate::hostname::computer_name().as_deref(),
                    crate::hostname::local_host_name().as_deref(),
                ),
            ));
            let mut settings_state = SettingsState::new(
                paths.clone(),
                ports,
                pairing.clone(),
                presence.clone(),
                delivery.clone(),
                Arc::new(MacPermissions),
                pair_requests.clone(),
            );
            settings_state.phone_name = phone_name.clone();
            let settings_state = Arc::new(settings_state);
            let tray_queue = queue.clone();
            let notifier = Arc::new(TauriNotifier(app.handle().clone()));
            // One latest-capture slot: the phone server sets it, the MCP tool reads it.
            let latest = Arc::new(LatestCapture::default());
            let mcp_deps = McpDeps::new(
                queue.clone(),
                Arc::new(MacMedia),
                presence.clone(),
                notifier,
                latest.clone(),
            );
            // The concrete handle is kept for the debug dry-run hook; the phone server only
            // sees the `Delivery` trait.
            let mac_delivery = Arc::new(MacDelivery::new(paths.paste_keys_file.clone()));
            let delivery_deps = DeliveryDeps {
                delivery: delivery.clone(),
                deliverer: mac_delivery.clone(),
                latest,
                media: Arc::new(MacMedia),
                downloads_dir: downloads_dir(),
            };
            if let Err(e) = start_phone_server(
                &paths,
                ports.phone,
                pairing,
                queue,
                presence,
                delivery_deps,
                |state| {
                    state.pair_requests = pair_requests;
                    state.phone_name = phone_name;
                    // A phone asking to pair: bring Settings forward to allow or deny it.
                    let handle = app.handle().clone();
                    state.on_pair_request = Arc::new(move || {
                        let h = handle.clone();
                        let _ = handle.run_on_main_thread(move || show_settings(&h));
                    });
                },
            ) {
                eprintln!("phone server could not bind port {}: {e}", ports.phone);
                let label = format!(
                    "Port {} is in use \u{2014} change it in settings.json",
                    ports.phone
                );
                settings_state.add_problem(label.clone());
                let warning = MenuItemBuilder::with_id("port-in-use", label)
                    .enabled(false)
                    .build(app)?;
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
                let label = format!(
                    "Agent port {} is in use \u{2014} change it in settings.json",
                    ports.mcp
                );
                settings_state.add_problem(label.clone());
                let warning = MenuItemBuilder::with_id("mcp-port-in-use", label)
                    .enabled(false)
                    .build(app)?;
                menu = menu.separator().item(&warning);
            }
            let tray_delivery = settings_state.delivery.clone();
            app.manage(settings_state);
            let menu = menu.separator().item(&quit).build()?;

            let mut tray = TrayIconBuilder::new()
                .tooltip(APP_NAME)
                .menu(&menu)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "settings" => show_settings(app),
                    "save-folder" => open_save_folder(&tray_delivery),
                    "test-request" => {
                        tray_queue.create(
                            CaptureKind::Photo,
                            "Test: take any photo".into(),
                            None,
                            1,
                        );
                    }
                    "quit" => app.exit(0),
                    _ => {}
                });
            // A template image: macOS draws it black or white to match the menu bar.
            // 36 px for the 18 pt menu bar on Retina screens.
            let tray_icon =
                tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;
            tray = tray.icon_templated(tray_icon);
            tray.build(app)?;
            // Preload the settings page so the first open is instant.
            let _ = build_settings(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the settings window only hides it, so it stays loaded for the next open.
            if window.label() == SETTINGS_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error building tauri app")
        .run(|_app, event| {
            // Menu-bar app: keep running when the settings window closes.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
