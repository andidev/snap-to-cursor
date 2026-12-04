//! The screenshot shortcut on Linux. On X11 the global-shortcut plugin grabs the keys. Wayland
//! lets no app grab keys, and GNOME 46 has no GlobalShortcuts portal, so on GNOME the app keeps
//! its own entry among GNOME's custom keyboard shortcuts (Settings → Keyboard → Custom
//! Shortcuts) that runs `snaptocursor --screenshot`; that command reaches the running app
//! through the single-instance plugin's D-Bus service. Elsewhere on Wayland there is no
//! shortcut: the tray menu's Take Screenshot still works, and Settings says so.

use std::process::Command;

use super::linux_rules::{self as rules, GNOME_BINDING_NAME, GNOME_BINDING_PATH};
use crate::delivery::linux_rules::SessionKind;

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST_KEY: &str = "custom-keybindings";

/// How the shortcut is registered here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// X11: the global-shortcut plugin.
    Plugin,
    /// GNOME on Wayland: a GNOME custom keyboard shortcut.
    Gnome,
    /// Another Wayland desktop: none.
    None,
}

pub fn route() -> Route {
    match super::linux_grab::session() {
        SessionKind::X11 => Route::Plugin,
        SessionKind::Wayland if gnome() => Route::Gnome,
        _ => Route::None,
    }
}

/// GNOME, with its media-keys settings (where custom shortcuts live) installed.
fn gnome() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("GNOME"))
        && gsettings(&["list-keys", MEDIA_KEYS]).is_ok()
}

/// What Settings says on a Wayland desktop that isn't GNOME.
pub const NO_SHORTCUT_HERE: &str =
    "This desktop gives apps no global shortcuts. Use Take Screenshot in the menu, or add a keyboard shortcut in your desktop's settings that runs: snaptocursor --screenshot";

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings")
        .args(args)
        .output()
        .map_err(|e| format!("could not run gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The schema id of one custom shortcut.
fn binding_schema(path: &str) -> String {
    format!("{MEDIA_KEYS}.custom-keybinding:{path}")
}

fn custom_paths() -> Result<Vec<String>, String> {
    Ok(rules::parse_string_list(&gsettings(&["get", MEDIA_KEYS, LIST_KEY])?))
}

/// The program GNOME should start when the app isn't running: the AppImage itself (its
/// executable lives in a mount that changes every launch), else this executable.
fn launcher() -> String {
    std::env::var("APPIMAGE")
        .ok()
        .filter(|p| !p.is_empty())
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "snaptocursor".into())
}

/// Makes `accelerator` run a screenshot, through GNOME's custom shortcuts. Fails when GNOME
/// can't bind it or another custom shortcut has it.
pub fn register_gnome(accelerator: &str, identifier: &str) -> Result<(), String> {
    let binding = rules::gnome_binding(accelerator)
        .ok_or_else(|| format!("GNOME can't bind {accelerator}"))?;
    let mut paths = custom_paths()?;
    for path in paths.iter().filter(|p| *p != GNOME_BINDING_PATH) {
        let theirs = gsettings(&["get", &binding_schema(path), "binding"]).unwrap_or_default();
        if rules::same_binding(&rules::parse_string(&theirs), &binding) {
            return Err(format!("{accelerator} is another custom shortcut's"));
        }
    }
    let (bus, object) = rules::single_instance_bus(identifier);
    let command = rules::gnome_command(&launcher(), &bus, &object);
    let schema = binding_schema(GNOME_BINDING_PATH);
    gsettings(&["set", &schema, "name", &rules::gvariant_string(GNOME_BINDING_NAME)])?;
    gsettings(&["set", &schema, "command", &rules::gvariant_string(&command)])?;
    gsettings(&["set", &schema, "binding", &rules::gvariant_string(&binding)])?;
    if !paths.iter().any(|p| p == GNOME_BINDING_PATH) {
        paths.push(GNOME_BINDING_PATH.to_string());
        gsettings(&["set", MEDIA_KEYS, LIST_KEY, &rules::format_string_list(&paths)])?;
    }
    eprintln!("screenshot: GNOME custom shortcut {binding} set");
    Ok(())
}

/// Removes the app's GNOME custom shortcut.
pub fn unregister_gnome() {
    let result = (|| {
        let paths = custom_paths()?;
        if paths.iter().any(|p| p == GNOME_BINDING_PATH) {
            let rest: Vec<String> = paths
                .into_iter()
                .filter(|p| p != GNOME_BINDING_PATH)
                .collect();
            gsettings(&["set", MEDIA_KEYS, LIST_KEY, &rules::format_string_list(&rest)])?;
        }
        let schema = binding_schema(GNOME_BINDING_PATH);
        for key in ["name", "command", "binding"] {
            gsettings(&["reset", &schema, key])?;
        }
        Ok::<(), String>(())
    })();
    if let Err(e) = result {
        eprintln!("screenshot: could not remove the GNOME custom shortcut: {e}");
    }
}
