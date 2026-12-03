//! Which paste keystroke to send for a given frontmost app.

use crate::store::CaptureKind;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PasteKey {
    Cmd,
    Ctrl,
    /// Windows only: Alt+V, which Claude Code in a Windows terminal reads an image on.
    Alt,
    /// Linux only: Ctrl+Shift+V, the paste shortcut of most terminals.
    CtrlShift,
}

/// Terminals where a photo is pasted with Ctrl+V (the terminal then hands the
/// image to the running agent). Everything else, and every video, uses Cmd+V.
const CTRL_PHOTO_TERMINALS: [&str; 8] = [
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.Warp-Stable",
    "net.kovidgoyal.kitty",
    "com.github.wez.wezterm",
    "org.alacritty",
    "co.zeit.hyper",
];

pub fn paste_key(
    bundle_id: &str,
    kind: CaptureKind,
    overrides: &HashMap<String, PasteKey>,
) -> PasteKey {
    if kind != CaptureKind::Photo {
        return PasteKey::Cmd;
    }
    if let Some(k) = overrides.get(bundle_id) {
        return *k;
    }
    if CTRL_PHOTO_TERMINALS.contains(&bundle_id) {
        PasteKey::Ctrl
    } else {
        PasteKey::Cmd
    }
}

/// `paste-keys.json`: `{"<bundle id>": "cmd"|"ctrl"}`. Missing or bad file
/// gives an empty map.
pub fn load_overrides(path: &Path) -> HashMap<String, PasteKey> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMINALS: [&str; 8] = [
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty",
        "dev.warp.Warp-Stable",
        "net.kovidgoyal.kitty",
        "com.github.wez.wezterm",
        "org.alacritty",
        "co.zeit.hyper",
    ];

    #[test]
    fn paste_key_terminal_photo_is_ctrl() {
        for id in TERMINALS {
            assert_eq!(
                paste_key(id, CaptureKind::Photo, &HashMap::new()),
                PasteKey::Ctrl,
                "{id}"
            );
        }
    }

    #[test]
    fn paste_key_video_is_cmd_everywhere() {
        for id in TERMINALS {
            assert_eq!(
                paste_key(id, CaptureKind::Video, &HashMap::new()),
                PasteKey::Cmd,
                "{id}"
            );
        }
    }

    #[test]
    fn file_always_uses_cmd() {
        let mut o = HashMap::new();
        o.insert("com.apple.Terminal".to_string(), PasteKey::Ctrl);
        assert_eq!(
            paste_key("com.apple.Terminal", CaptureKind::File, &o),
            PasteKey::Cmd
        );
    }

    #[test]
    fn paste_key_other_app_is_cmd() {
        assert_eq!(
            paste_key("com.apple.Notes", CaptureKind::Photo, &HashMap::new()),
            PasteKey::Cmd
        );
    }

    #[test]
    fn paste_key_override_wins() {
        let mut o = HashMap::new();
        o.insert("com.apple.Terminal".to_string(), PasteKey::Cmd);
        o.insert("com.apple.Notes".to_string(), PasteKey::Ctrl);
        assert_eq!(
            paste_key("com.apple.Terminal", CaptureKind::Photo, &o),
            PasteKey::Cmd
        );
        assert_eq!(
            paste_key("com.apple.Notes", CaptureKind::Photo, &o),
            PasteKey::Ctrl
        );
    }

    #[test]
    fn load_overrides_missing_or_bad_is_empty() {
        let d = tempfile::tempdir().unwrap();
        assert!(load_overrides(&d.path().join("nope.json")).is_empty());
        let p = d.path().join("bad.json");
        std::fs::write(&p, "{{{").unwrap();
        assert!(load_overrides(&p).is_empty());
        std::fs::write(&p, r#"{"a.b":"ctrl"}"#).unwrap();
        assert_eq!(load_overrides(&p).get("a.b"), Some(&PasteKey::Ctrl));
    }

    #[test]
    fn paste_keys_json_accepts_ctrlshift() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("k.json");
        std::fs::write(&p, r#"{"x":"ctrlshift"}"#).unwrap();
        assert_eq!(load_overrides(&p).get("x"), Some(&PasteKey::CtrlShift));
    }
}
