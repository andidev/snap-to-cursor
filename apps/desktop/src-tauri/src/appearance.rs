//! Light or dark: the picker's toolbar, the recording pill and the editors follow the system,
//! or the owner's choice in Settings. The pages read it as `prefers-color-scheme`, which follows
//! the app's theme (`AppHandle::set_theme`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, Theme};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// The app theme it asks for; `None` follows the system.
    pub fn theme(self) -> Option<Theme> {
        match self {
            Appearance::System => None,
            Appearance::Light => Some(Theme::Light),
            Appearance::Dark => Some(Theme::Dark),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    appearance: Appearance,
}

/// The choice, kept in `appearance.json` in the app's data folder.
pub struct AppearanceSetting {
    path: PathBuf,
    value: Mutex<Appearance>,
}

impl AppearanceSetting {
    /// Reads the file; a missing or unreadable one follows the system.
    pub fn load(path: &Path) -> Self {
        let value = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<File>(&s).ok())
            .map(|f| f.appearance)
            .unwrap_or_default();
        AppearanceSetting {
            path: path.to_path_buf(),
            value: Mutex::new(value),
        }
    }

    pub fn get(&self) -> Appearance {
        *self.value.lock().unwrap()
    }

    pub fn set(&self, a: Appearance) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = serde_json::to_string_pretty(&File { appearance: a })?;
        std::fs::write(&self.path, body)?;
        *self.value.lock().unwrap() = a;
        Ok(())
    }
}

/// Makes every window light, dark, or follow the system.
pub fn apply<R: Runtime>(app: &AppHandle<R>, a: Appearance) {
    app.set_theme(a.theme());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system_until_chosen_and_keeps_the_choice() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("appearance.json");
        let s = AppearanceSetting::load(&path);
        assert_eq!(s.get(), Appearance::System);
        assert_eq!(s.get().theme(), None);
        s.set(Appearance::Dark).unwrap();
        assert_eq!(AppearanceSetting::load(&path).get(), Appearance::Dark);
        assert_eq!(Appearance::Light.theme(), Some(Theme::Light));
    }

    #[test]
    fn an_unreadable_file_follows_the_system() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("appearance.json");
        std::fs::write(&path, "{\"appearance\":\"sepia\"}").unwrap();
        assert_eq!(AppearanceSetting::load(&path).get(), Appearance::System);
    }
}
