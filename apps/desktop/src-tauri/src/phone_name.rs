//! The name this Mac goes by on the phone: the Home Screen label and the page header.
//! With one phone paired to several Macs, it is how the owner tells the installed apps apart.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Longest name the owner can set. The Home Screen shows about 12 characters of it.
pub const MAX_NAME_CHARS: usize = 30;

/// Used when the Mac reports no name at all.
/// "Mac" on macOS, "PC" on Windows.
pub const FALLBACK_NAME: &str = crate::platform::Platform::current().computer();

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    name: Option<String>,
}

pub struct PhoneName {
    /// What the Mac is called when the owner has set nothing.
    default: String,
    custom: Mutex<Option<String>>,
    /// `None`: kept in memory only (tests).
    path: Option<PathBuf>,
}

impl PhoneName {
    /// Reads the owner's name from `path`; `default` is used while none is set.
    pub fn load(path: &Path, default: String) -> PhoneName {
        let custom = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Stored>(&b).ok())
            .and_then(|s| s.name)
            .and_then(|n| clean(&n));
        PhoneName {
            default,
            custom: Mutex::new(custom),
            path: Some(path.to_path_buf()),
        }
    }

    pub fn in_memory(default: &str) -> PhoneName {
        PhoneName {
            default: default.to_string(),
            custom: Mutex::new(None),
            path: None,
        }
    }

    /// The name the phone shows: the owner's, else the Mac's.
    pub fn get(&self) -> String {
        self.custom
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| self.default.clone())
    }

    pub fn default_name(&self) -> &str {
        &self.default
    }

    /// The owner's own name, if they set one.
    pub fn custom(&self) -> Option<String> {
        self.custom.lock().unwrap().clone()
    }

    /// A blank name goes back to the Mac's own. Returns the name now in use.
    pub fn set(&self, name: &str) -> io::Result<String> {
        let next = clean(name);
        if next
            .as_ref()
            .is_some_and(|n| n.chars().count() > MAX_NAME_CHARS)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::i18n::t("error-name-too-long", &[("max", MAX_NAME_CHARS.to_string().into())]),
            ));
        }
        let mut guard = self.custom.lock().unwrap();
        if let Some(path) = &self.path {
            let bytes = serde_json::to_vec_pretty(&Stored { name: next.clone() })
                .map_err(io::Error::other)?;
            write_atomic(path, &bytes)?;
        }
        *guard = next;
        drop(guard);
        Ok(self.get())
    }
}

/// Trimmed, with runs of whitespace (newlines included) folded to one space; `None` when blank.
fn clean(name: &str) -> Option<String> {
    let folded = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!folded.is_empty()).then_some(folded)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// A short default from the Mac's names: "Anders’s MacBook Pro" becomes "MacBook Pro", so the
/// Home Screen label is the model rather than the owner's name, which every Mac shares.
/// Falls back to the Bonjour host name with dashes as spaces, then to "Mac" (or "PC").
pub fn default_name(computer_name: Option<&str>, local_host_name: Option<&str>) -> String {
    if let Some(n) = computer_name.and_then(clean) {
        return strip_owner(&n).to_string();
    }
    if let Some(n) = local_host_name.and_then(|h| clean(&h.replace('-', " "))) {
        return n;
    }
    FALLBACK_NAME.to_string()
}

/// Drops a leading "Name's " / "Name’s ", if something is left after it.
fn strip_owner(name: &str) -> &str {
    for mark in ["\u{2019}s ", "'s "] {
        if let Some(i) = name.find(mark) {
            let rest = name[i + mark.len()..].trim();
            if !rest.is_empty() {
                return rest;
            }
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_drops_the_owner() {
        assert_eq!(
            default_name(Some("Anders’s MacBook Pro"), None),
            "MacBook Pro"
        );
        assert_eq!(default_name(Some("Ana's iMac"), None), "iMac");
        assert_eq!(default_name(Some("Studio"), None), "Studio");
        assert_eq!(default_name(Some("Anders's "), None), "Anders's");
    }

    #[test]
    fn default_falls_back_to_host_then_mac() {
        assert_eq!(default_name(None, Some("Office-iMac")), "Office iMac");
        assert_eq!(default_name(Some("  "), None), FALLBACK_NAME);
        assert_eq!(default_name(None, None), FALLBACK_NAME);
    }

    #[test]
    fn set_trims_and_blank_resets() {
        let n = PhoneName::in_memory("MacBook Pro");
        assert_eq!(n.set("  Office \n iMac ").unwrap(), "Office iMac");
        assert_eq!(n.custom().as_deref(), Some("Office iMac"));
        assert_eq!(n.set("   ").unwrap(), "MacBook Pro");
        assert_eq!(n.custom(), None);
    }

    #[test]
    fn set_rejects_a_long_name() {
        let n = PhoneName::in_memory("Mac");
        assert!(n.set(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert_eq!(n.get(), "Mac");
        assert!(n.set(&"é".repeat(MAX_NAME_CHARS)).is_ok());
    }

    #[test]
    fn name_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("stc-name-{}", std::process::id()));
        let f = dir.join("phone-name.json");
        let _ = std::fs::remove_file(&f);
        PhoneName::load(&f, "Mac".into()).set("Laptop").unwrap();
        assert_eq!(PhoneName::load(&f, "Mac".into()).get(), "Laptop");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
