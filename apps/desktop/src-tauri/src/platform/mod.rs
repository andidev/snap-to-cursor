//! Per-OS paths, names and shell actions. macOS keeps what 0.1.0 did (`macos.rs`); Windows
//! lives in `windows.rs`, Linux in `linux.rs` (its pure rules in `linux_rules.rs`). Each backend provides:
//!
//! - `data_base()`: the per-user folder the app's data folder sits in.
//! - `downloads_dir()`: where captures are saved when no save folder is set (older installs).
//! - `pictures_dir()`: holds a new install's save folder, `SnapToCursor`.
//! - `reveal(dir)`: show a folder in Finder or File Explorer.
//! - `open_url(url)`: open a web page in the default browser.
//! - `launch_app()`: start the app from the stdio shim.
//! - `local_host_name()`, `computer_name()`: the computer's network and display names.
//! - `own_ipv6_prefixes()`: the computer's IPv6 addresses and prefix lengths.
//! - `drop_unacked_after(stream, secs)`: drop a connection whose data goes unacknowledged.
//! - `quarantine(path)`: mark a received file as downloaded.
//!
//! `idle_seconds()` (time since the last keyboard or mouse input) lives in `idle.rs`, and
//! `time_asleep()` (time spent asleep since boot) in `asleep.rs`, one body per system.

mod asleep;
mod idle;
#[cfg(unix)]
mod ifaddrs;
pub use asleep::time_asleep;
pub use idle::idle_seconds;
pub mod linux_rules;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;
#[cfg(any(windows, target_os = "linux"))]
mod mdns_responder;
#[cfg(any(windows, target_os = "linux"))]
pub use mdns_responder::{start_mdns_responder, ResponderScope};

/// What a platform calls the computer in owner-facing text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    pub const fn current() -> Platform {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Mac
        }
    }

    /// What owner- and agent-facing text calls the computer: "Mac" or "PC".
    pub const fn computer(self) -> &'static str {
        match self {
            Platform::Mac => "Mac",
            Platform::Windows | Platform::Linux => "PC",
        }
    }
}

/// The `Zone.Identifier` stream Windows reads to know a file came from another computer
/// (zone 3, the internet zone), as a browser download carries. SmartScreen and Office check it
/// before the file opens.
pub fn zone_identifier_text() -> &'static str {
    "[ZoneTransfer]\r\nZoneId=3\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_identifier_is_the_internet_zone_with_crlf() {
        let text = zone_identifier_text();
        assert!(text.starts_with("[ZoneTransfer]\r\n"));
        assert!(text.contains("\r\nZoneId=3\r\n"));
        assert!(!text.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn current_platform_matches_the_build() {
        let expected = if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Mac
        };
        assert_eq!(Platform::current(), expected);
        assert_eq!(
            serde_json::to_string(&Platform::Windows).unwrap(),
            "\"windows\""
        );
        assert_eq!(Platform::Mac.computer(), "Mac");
        assert_eq!(Platform::Windows.computer(), "PC");
        assert_eq!(
            serde_json::to_string(&Platform::Linux).unwrap(),
            "\"linux\""
        );
        assert_eq!(Platform::Linux.computer(), "PC");
    }
}
