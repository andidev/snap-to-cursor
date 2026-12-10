//! The screenshot feature's own settings (`screenshot.json`). They are independent of the
//! phone's delivery settings: a screenshot's "Goes to" never changes the phone's.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::delivery::write_atomic;

/// ⌘⇧2 on the Mac. Alt+Shift+2 on Windows and Linux: Alt is where ⌘ is on a Mac keyboard, so
/// the hand makes the same shape on both (and GNOME binds nothing to it).
#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+2";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GoesTo {
    #[default]
    Clipboard,
    Folder,
}

/// How the picker shows what would be taken: the rest shaded (Glow) or blurred (Frosted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickerStyle {
    #[default]
    Glow,
    Frosted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotConfig {
    pub goes_to: GoesTo,
    pub shortcut: String,
    pub picker_style: PickerStyle,
    /// The colour and size the editor's marks last had, for the next screenshot to start with.
    /// Kept as the editor names them (it checks them), so a name this version doesn't know
    /// never makes the whole file unreadable.
    pub mark_color: Option<String>,
    pub mark_size: Option<String>,
}

impl Default for ScreenshotConfig {
    fn default() -> Self {
        ScreenshotConfig {
            goes_to: GoesTo::default(),
            shortcut: DEFAULT_SHORTCUT.to_string(),
            picker_style: PickerStyle::default(),
            mark_color: None,
            mark_size: None,
        }
    }
}

pub struct ScreenshotSettings {
    cfg: Mutex<ScreenshotConfig>,
    tx: watch::Sender<ScreenshotConfig>,
    path: PathBuf,
}

impl ScreenshotSettings {
    pub fn load(path: &Path) -> Arc<ScreenshotSettings> {
        let cfg: ScreenshotConfig = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (tx, _rx) = watch::channel(cfg.clone());
        Arc::new(ScreenshotSettings {
            cfg: Mutex::new(cfg),
            tx,
            path: path.to_path_buf(),
        })
    }

    pub fn get(&self) -> ScreenshotConfig {
        self.cfg.lock().unwrap().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<ScreenshotConfig> {
        self.tx.subscribe()
    }

    pub fn set_goes_to(&self, goes_to: GoesTo) -> io::Result<ScreenshotConfig> {
        self.update(|c| c.goes_to = goes_to)
    }

    pub fn set_shortcut(&self, shortcut: String) -> io::Result<ScreenshotConfig> {
        self.update(|c| c.shortcut = shortcut)
    }

    pub fn set_picker_style(&self, style: PickerStyle) -> io::Result<ScreenshotConfig> {
        self.update(|c| c.picker_style = style)
    }

    pub fn set_mark_style(&self, color: String, size: String) -> io::Result<ScreenshotConfig> {
        self.update(|c| {
            c.mark_color = Some(color);
            c.mark_size = Some(size);
        })
    }

    fn update(&self, f: impl FnOnce(&mut ScreenshotConfig)) -> io::Result<ScreenshotConfig> {
        let mut guard = self.cfg.lock().unwrap();
        let mut next = guard.clone();
        f(&mut next);
        write_atomic(
            &self.path,
            &serde_json::to_vec_pretty(&next).map_err(io::Error::other)?,
        )?;
        *guard = next.clone();
        self.tx.send_replace(next.clone());
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_clipboard_and_cmd_shift_2() {
        let d = tempfile::tempdir().unwrap();
        let s = ScreenshotSettings::load(&d.path().join("screenshot.json"));
        let c = s.get();
        assert_eq!(c.goes_to, GoesTo::Clipboard);
        assert_eq!(c.shortcut, DEFAULT_SHORTCUT);
    }

    #[test]
    fn set_goes_to_persists_and_reloads() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("screenshot.json");
        let s = ScreenshotSettings::load(&f);
        let mut rx = s.subscribe();
        s.set_goes_to(GoesTo::Folder).unwrap();
        assert_eq!(rx.borrow_and_update().goes_to, GoesTo::Folder);
        s.set_shortcut("CmdOrCtrl+Shift+5".into()).unwrap();
        let again = ScreenshotSettings::load(&f).get();
        assert_eq!(again.goes_to, GoesTo::Folder);
        assert_eq!(again.shortcut, "CmdOrCtrl+Shift+5");
    }

    #[test]
    fn unknown_file_loads_defaults() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("screenshot.json");
        std::fs::write(&f, b"not json").unwrap();
        assert_eq!(
            ScreenshotSettings::load(&f).get(),
            ScreenshotConfig::default()
        );
        std::fs::write(&f, br#"{"goes_to":"folder"}"#).unwrap();
        let c = ScreenshotSettings::load(&f).get();
        assert_eq!(c.goes_to, GoesTo::Folder);
        assert_eq!(c.shortcut, DEFAULT_SHORTCUT);
    }

    #[test]
    fn mark_style_starts_unset_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("screenshot.json");
        let s = ScreenshotSettings::load(&f);
        assert_eq!((s.get().mark_color, s.get().mark_size), (None, None));
        s.set_mark_style("blue".into(), "l".into()).unwrap();
        let again = ScreenshotSettings::load(&f).get();
        assert_eq!(
            (again.mark_color.as_deref(), again.mark_size.as_deref()),
            (Some("blue"), Some("l"))
        );
    }

    #[test]
    fn picker_style_defaults_to_glow_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("screenshot.json");
        // A file written before the setting existed still loads, as Glow.
        std::fs::write(
            &f,
            br#"{"goes_to":"folder","shortcut":"CmdOrCtrl+Shift+2"}"#,
        )
        .unwrap();
        let s = ScreenshotSettings::load(&f);
        assert_eq!(s.get().picker_style, PickerStyle::Glow);
        assert_eq!(s.get().goes_to, GoesTo::Folder);
        let c = s.set_picker_style(PickerStyle::Frosted).unwrap();
        assert_eq!(c.picker_style, PickerStyle::Frosted);
        assert_eq!(
            ScreenshotSettings::load(&f).get().picker_style,
            PickerStyle::Frosted
        );
        assert_eq!(
            serde_json::to_value(PickerStyle::Frosted).unwrap(),
            serde_json::json!("frosted")
        );
    }
}
