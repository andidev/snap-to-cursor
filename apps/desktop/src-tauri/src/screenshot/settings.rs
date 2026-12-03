//! The screenshot feature's own settings (`screenshot.json`). They are independent of the
//! phone's delivery settings: a screenshot's "Goes to" never changes the phone's.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::delivery::write_atomic;

pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GoesTo {
    #[default]
    Clipboard,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotConfig {
    pub goes_to: GoesTo,
    pub shortcut: String,
}

impl Default for ScreenshotConfig {
    fn default() -> Self {
        ScreenshotConfig {
            goes_to: GoesTo::default(),
            shortcut: DEFAULT_SHORTCUT.to_string(),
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
        assert_eq!(c.shortcut, "CmdOrCtrl+Shift+2");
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
}
