//! Tauri app shell: tray menu, single-instance, autostart, no Dock icon.

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{ActivationPolicy, AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use crate::config::{Paths, APP_NAME};

const SETTINGS_LABEL: &str = "settings";

/// Show the settings window, creating it on demand.
fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("index.html".into()))
        .title(format!("{APP_NAME} Settings"))
        .inner_size(480.0, 360.0)
        .build();
}

fn open_captures_folder(paths: &Paths) {
    let _ = std::fs::create_dir_all(&paths.captures_dir);
    let _ = std::process::Command::new("open").arg(&paths.captures_dir).spawn();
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

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_settings(app);
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .setup(|app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let paths = Paths::default_root().expect("HOME is not set");
            enable_autostart_on_first_run(app.handle(), &paths);

            let settings = MenuItemBuilder::with_id("settings", "Settings…").build(app)?;
            let captures = MenuItemBuilder::with_id("captures", "Open captures folder").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
            let menu = MenuBuilder::new(app)
                .items(&[&settings, &captures])
                .separator()
                .item(&quit)
                .build()?;

            let mut tray = TrayIconBuilder::new()
                .tooltip(APP_NAME)
                .menu(&menu)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "settings" => show_settings(app),
                    "captures" => open_captures_folder(&paths),
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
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
