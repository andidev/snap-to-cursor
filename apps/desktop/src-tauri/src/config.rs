use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "SnapToCursor";
pub const BUNDLE_ID: &str = "dev.andidev.snaptocursor";
pub const MCP_SERVER_NAME: &str = "snaptocursor";
pub const PHONE_PORT: u16 = 47800;
pub const MCP_PORT: u16 = 47801;
pub const MAX_UPLOAD_BYTES: u64 = 1_073_741_824;
pub const IMAGE_LONG_EDGE: u32 = 1568;
pub const DEFAULT_FRAMES: u32 = 6;
pub const DEFAULT_TIMEOUT_SECS: u64 = 300;
/// How long one `ffprobe`, `ffmpeg` or `heif-dec` run may take on Linux before it is killed.
pub const MEDIA_TOOL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
pub const PROGRESS_EVERY_SECS: u64 = 10;
pub const REQUEST_TTL_SECS: u64 = 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub captures_dir: PathBuf,
    /// The old shared pairing token; moved into `legacy_file` on the first run with per-phone
    /// keys.
    pub token_file: PathBuf,
    /// The secret a pairing QR code carries.
    pub secret_file: PathBuf,
    /// The paired phones and their keys.
    pub phones_file: PathBuf,
    /// The old token while it may still move phones over (one year).
    pub legacy_file: PathBuf,
    pub settings_file: PathBuf,
    pub delivery_file: PathBuf,
    pub screenshot_file: PathBuf,
    pub paste_keys_file: PathBuf,
    pub phone_name_file: PathBuf,
    /// Exists once a paired phone has connected; unpairing removes it.
    pub phone_seen_file: PathBuf,
    /// The last update version announced with a notification.
    pub update_notified_file: PathBuf,
    /// The update settings (`Install updates automatically`).
    pub update_file: PathBuf,
    /// The version that ran last, to say "Updated to X" once after an update.
    pub last_version_file: PathBuf,
    /// Windows and Linux: the version the menu's "What's New" item is for, until the next update.
    pub whats_new_file: PathBuf,
    /// Linux Wayland: the RemoteDesktop portal's restore token (mode 0600).
    pub portal_token_file: PathBuf,
    /// Linux: the ScreenCast portal's restore token for recording (mode 0600).
    pub screencast_token_file: PathBuf,
}

impl Paths {
    pub fn under(root: &Path) -> Paths {
        Paths {
            data_dir: root.to_path_buf(),
            captures_dir: root.join("captures"),
            token_file: root.join("pairing-token"),
            secret_file: root.join("pairing-secret"),
            phones_file: root.join("phones.json"),
            legacy_file: root.join("legacy.json"),
            settings_file: root.join("settings.json"),
            delivery_file: root.join("delivery.json"),
            screenshot_file: root.join("screenshot.json"),
            paste_keys_file: root.join("paste-keys.json"),
            phone_name_file: root.join("phone-name.json"),
            phone_seen_file: root.join("phone-seen"),
            update_notified_file: root.join("update-notified"),
            update_file: root.join("updates.json"),
            last_version_file: root.join("last-version"),
            whats_new_file: root.join("whats-new"),
            portal_token_file: root.join("portal-token"),
            screencast_token_file: root.join("screencast-token"),
        }
    }

    /// `~/Library/Application Support/SnapToCursor` on macOS,
    /// `%LOCALAPPDATA%\dev.andidev.snaptocursor` on Windows (the installer puts the app itself in
    /// `%LOCALAPPDATA%\SnapToCursor`). A debug build adds `-dev`, so development and e2e runs
    /// never touch the owner's pairing or captures.
    pub fn default_root() -> Option<Paths> {
        let base: PathBuf = crate::platform::data_base()?;
        Some(Paths::under(
            &base.join(data_dir_name(cfg!(debug_assertions))),
        ))
    }
}

/// The app's data folder name: `SnapToCursor` on macOS, the bundle id on Windows (where the
/// uninstaller's "delete the application data" removes it), with `-dev` for a debug build.
pub fn data_dir_name(debug: bool) -> String {
    let name = if cfg!(target_os = "windows") {
        BUNDLE_ID
    } else {
        APP_NAME
    };
    if debug {
        format!("{name}-dev")
    } else {
        name.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub phone: u16,
    pub mcp: u16,
}

impl Ports {
    /// Reads optional `{"phone_port": n, "mcp_port": n}`; falls back to defaults.
    pub fn load(settings_file: &Path) -> Ports {
        let value: serde_json::Value = std::fs::read_to_string(settings_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null);
        let port = |key: &str, default: u16| {
            value
                .get(key)
                .and_then(|v| v.as_u64())
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(default)
        };
        Ports {
            phone: port("phone_port", PHONE_PORT),
            mcp: port("mcp_port", MCP_PORT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn debug_builds_use_their_own_data_folder() {
        let root = Paths::default_root().unwrap().data_dir;
        assert_eq!(
            root.file_name().unwrap().to_string_lossy(),
            data_dir_name(cfg!(debug_assertions))
        );
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("-dev")
                == cfg!(debug_assertions)
        );
    }

    #[test]
    fn data_dir_name_marks_debug_builds() {
        let release = if cfg!(target_os = "windows") {
            "dev.andidev.snaptocursor"
        } else {
            "SnapToCursor"
        };
        assert_eq!(data_dir_name(false), release);
        assert_eq!(data_dir_name(true), format!("{release}-dev"));
    }

    #[test]
    fn paths_under_root_layout() {
        let p = Paths::under(Path::new("/tmp/x"));
        assert_eq!(p.data_dir, Path::new("/tmp/x"));
        assert_eq!(p.captures_dir, Path::new("/tmp/x/captures"));
        assert_eq!(p.token_file, Path::new("/tmp/x/pairing-token"));
        assert_eq!(p.secret_file, Path::new("/tmp/x/pairing-secret"));
        assert_eq!(p.phones_file, Path::new("/tmp/x/phones.json"));
        assert_eq!(p.legacy_file, Path::new("/tmp/x/legacy.json"));
        assert_eq!(p.settings_file, Path::new("/tmp/x/settings.json"));
        assert_eq!(p.update_file, Path::new("/tmp/x/updates.json"));
        assert_eq!(p.last_version_file, Path::new("/tmp/x/last-version"));
        assert_eq!(p.whats_new_file, Path::new("/tmp/x/whats-new"));
        assert_eq!(p.portal_token_file, Path::new("/tmp/x/portal-token"));
        assert_eq!(p.screencast_token_file, Path::new("/tmp/x/screencast-token"));
    }

    #[test]
    fn ports_default_and_override() {
        let dir = std::env::temp_dir().join(format!("stc-ports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.json");
        let _ = std::fs::remove_file(&f);
        let d = Ports::load(&f);
        assert_eq!((d.phone, d.mcp), (47800, 47801));
        std::fs::write(&f, r#"{"phone_port":5000}"#).unwrap();
        let o = Ports::load(&f);
        assert_eq!((o.phone, o.mcp), (5000, 47801));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
