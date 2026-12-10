//! The Language setting: `"system"` or a language tag, kept in `language.json` in the app's data
//! folder. Whether the tag still ships is decided by `i18n::resolve`, not here.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const SYSTEM: &str = "system";

#[derive(Serialize, Deserialize)]
struct File {
    language: String,
}

pub struct LanguageSetting {
    path: PathBuf,
    value: Mutex<String>,
}

impl LanguageSetting {
    /// Reads the file; a missing or unreadable one follows the system.
    pub fn load(path: &Path) -> Self {
        let value = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<File>(&s).ok())
            .map(|f| f.language)
            .unwrap_or_else(|| SYSTEM.to_string());
        LanguageSetting { path: path.to_path_buf(), value: Mutex::new(value) }
    }

    pub fn get(&self) -> String {
        self.value.lock().unwrap().clone()
    }

    pub fn set(&self, language: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = serde_json::to_string_pretty(&File { language: language.to_string() })?;
        std::fs::write(&self.path, body)?;
        *self.value.lock().unwrap() = language.to_string();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system_until_chosen_and_keeps_the_choice() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("language.json");
        let s = LanguageSetting::load(&path);
        assert_eq!(s.get(), "system");
        s.set("es").unwrap();
        assert_eq!(s.get(), "es");
        assert_eq!(LanguageSetting::load(&path).get(), "es");
    }

    #[test]
    fn unknown_saved_language_follows_system() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("language.json");
        std::fs::write(&path, "{\"language\": 5}").unwrap();
        assert_eq!(LanguageSetting::load(&path).get(), "system");
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(LanguageSetting::load(&path).get(), "system");
    }
}
