//! The screenshot and record shortcuts on Linux. On GNOME, on Wayland and X11 alike, the app
//! keeps its own entries among GNOME's custom keyboard shortcuts (Settings → Keyboard → Custom
//! Shortcuts) that run `snaptocursor --screenshot` and `snaptocursor --record`; that command
//! reaches the running app through the single-instance plugin's D-Bus service, or starts it.
//! Wayland lets no app grab keys and GNOME 46 has no GlobalShortcuts portal. On other X11
//! desktops the global-shortcut plugin grabs the keys. Elsewhere on Wayland there is no
//! shortcut: the tray menu's Take Screenshot and Record Screen still work, and Settings says so.

use std::process::Command;

use super::linux_rules::{self as rules, GnomeBinding, RECORD_BINDING, SCREENSHOT_BINDING};
use crate::delivery::linux_rules::SessionKind;

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST_KEY: &str = "custom-keybindings";

pub use super::linux_rules::Route;

pub fn route() -> Route {
    let session = super::linux_grab::session();
    rules::shortcut_route(session, session != SessionKind::None && gnome())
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

/// The same, for the record shortcut.
pub const NO_RECORD_SHORTCUT_HERE: &str =
    "This desktop gives apps no global shortcuts. Use Record Screen in the menu, or add a keyboard shortcut in your desktop's settings that runs: snaptocursor --record";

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

/// Makes `accelerator` take a screenshot, through GNOME's custom shortcuts. Fails when GNOME
/// can't bind it or another custom shortcut has it.
pub fn register_gnome(accelerator: &str, identifier: &str) -> Result<(), String> {
    register_binding(SCREENSHOT_BINDING, accelerator, identifier)
}

/// Makes `accelerator` the record shortcut, through GNOME's custom shortcuts. Fails as
/// [`register_gnome`] does (the screenshot shortcut counts as another custom shortcut).
pub fn register_gnome_record(accelerator: &str, identifier: &str) -> Result<(), String> {
    register_binding(RECORD_BINDING, accelerator, identifier)
}

fn register_binding(b: GnomeBinding, accelerator: &str, identifier: &str) -> Result<(), String> {
    let binding = rules::gnome_binding(accelerator)
        .ok_or_else(|| format!("GNOME can't bind {accelerator}"))?;
    let mut paths = custom_paths()?;
    for path in paths.iter().filter(|p| *p != b.path) {
        let theirs = gsettings(&["get", &binding_schema(path), "binding"]).unwrap_or_default();
        if rules::same_binding(&rules::parse_string(&theirs), &binding) {
            return Err(format!("{accelerator} is another custom shortcut's"));
        }
    }
    let (bus, object) = rules::single_instance_bus(identifier);
    let command = rules::gnome_command(&launcher(), &bus, &object, b.arg);
    let schema = binding_schema(b.path);
    gsettings(&["set", &schema, "name", &rules::gvariant_string(b.name)])?;
    gsettings(&["set", &schema, "command", &rules::gvariant_string(&command)])?;
    gsettings(&["set", &schema, "binding", &rules::gvariant_string(&binding)])?;
    if !paths.iter().any(|p| p == b.path) {
        paths.push(b.path.to_string());
        gsettings(&["set", MEDIA_KEYS, LIST_KEY, &rules::format_string_list(&paths)])?;
    }
    eprintln!("shortcut: GNOME custom shortcut {binding} set for {}", b.arg);
    Ok(())
}

/// Removes the app's GNOME screenshot shortcut.
pub fn unregister_gnome() {
    unregister_binding(SCREENSHOT_BINDING);
}

/// Removes the app's GNOME record shortcut.
pub fn unregister_gnome_record() {
    unregister_binding(RECORD_BINDING);
}

fn unregister_binding(b: GnomeBinding) {
    let result = (|| {
        let paths = custom_paths()?;
        if paths.iter().any(|p| p == b.path) {
            let rest: Vec<String> = paths.into_iter().filter(|p| p != b.path).collect();
            gsettings(&["set", MEDIA_KEYS, LIST_KEY, &rules::format_string_list(&rest)])?;
        }
        let schema = binding_schema(b.path);
        for key in ["name", "command", "binding"] {
            gsettings(&["reset", &schema, key])?;
        }
        Ok::<(), String>(())
    })();
    if let Err(e) = result {
        eprintln!("shortcut: could not remove the GNOME custom shortcut for {}: {e}", b.arg);
    }
}
