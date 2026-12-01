//! Tauri commands behind the settings window.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::config::{Paths, Ports};
use crate::hostname;
use crate::pairing::{pairing_urls, Pairing};
use crate::phone_server::Presence;

/// Everything the settings window needs, shared as Tauri managed state.
pub struct SettingsState {
    pub paths: Paths,
    pub ports: Ports,
    pub pairing: Arc<Pairing>,
    pub presence: Arc<Presence>,
    problems: Mutex<Vec<String>>,
}

impl SettingsState {
    pub fn new(
        paths: Paths,
        ports: Ports,
        pairing: Arc<Pairing>,
        presence: Arc<Presence>,
    ) -> SettingsState {
        SettingsState {
            paths,
            ports,
            pairing,
            presence,
            problems: Mutex::new(Vec::new()),
        }
    }

    /// Record a startup failure (e.g. a port that could not be bound) for display in the window.
    pub fn add_problem(&self, message: String) {
        self.problems.lock().unwrap().push(message);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub pairing_urls: Vec<String>,
    pub phone_connected: bool,
    pub mcp_url: String,
    pub stdio_command: String,
    pub launch_at_login: bool,
    pub captures_dir: String,
    pub problems: Vec<String>,
}

pub(crate) fn build_status(
    s: &SettingsState,
    host: Option<&str>,
    ip: Option<IpAddr>,
    launch_at_login: bool,
    stdio_command: &str,
) -> Status {
    Status {
        pairing_urls: pairing_urls(host, ip, s.ports.phone, &s.pairing.token()),
        phone_connected: s.presence.connected(),
        mcp_url: format!("http://127.0.0.1:{}/mcp", s.ports.mcp),
        stdio_command: stdio_command.to_string(),
        launch_at_login,
        captures_dir: s.paths.captures_dir.to_string_lossy().into_owned(),
        problems: s.problems.lock().unwrap().clone(),
    }
}

/// Rotate the pairing token and return the new URLs.
fn revoke_urls(
    s: &SettingsState,
    host: Option<&str>,
    ip: Option<IpAddr>,
) -> std::io::Result<Vec<String>> {
    s.pairing.revoke()?;
    Ok(pairing_urls(host, ip, s.ports.phone, &s.pairing.token()))
}

#[tauri::command]
pub fn get_status(app: AppHandle, state: State<'_, Arc<SettingsState>>) -> Status {
    let host = hostname::local_host_name();
    let ip = hostname::lan_ipv4().map(IpAddr::V4);
    let launch = app.autolaunch().is_enabled().unwrap_or(false);
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    build_status(&state, host.as_deref(), ip, launch, &exe)
}

/// Unpair: what the settings window's `revoke_pairing` does (debug builds also reach it from `debug_hooks`).
pub(crate) fn revoke_with_lan_urls(s: &SettingsState) -> Result<Vec<String>, String> {
    let host = hostname::local_host_name();
    let ip = hostname::lan_ipv4().map(IpAddr::V4);
    revoke_urls(s, host.as_deref(), ip)
        .map_err(|e| format!("Could not create a new pairing code: {e}"))
}

#[tauri::command]
pub fn revoke_pairing(state: State<'_, Arc<SettingsState>>) -> Result<Vec<String>, String> {
    revoke_with_lan_urls(&state)
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    let result = if enabled {
        launch.enable()
    } else {
        launch.disable()
    };
    result.map_err(|e| format!("Could not change launch at login: {e}"))
}

#[tauri::command]
pub fn open_captures_folder(state: State<'_, Arc<SettingsState>>) {
    crate::app::open_captures_folder(&state.paths);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;
    use crate::phone_server::Presence;
    use std::sync::Arc;

    fn state(dir: &std::path::Path) -> SettingsState {
        let paths = Paths::under(dir);
        let pairing = Arc::new(Pairing::load_or_create(&paths.token_file).unwrap());
        SettingsState::new(
            paths,
            Ports {
                phone: 47800,
                mcp: 47801,
            },
            pairing,
            Arc::new(Presence::default()),
        )
    }

    #[test]
    fn status_contains_mcp_url_and_urls() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let token = s.pairing.token();
        let st = build_status(
            &s,
            Some("Mac"),
            Some("192.168.1.5".parse().unwrap()),
            true,
            "/Apps/snaptocursor",
        );
        assert_eq!(st.mcp_url, "http://127.0.0.1:47801/mcp");
        assert_eq!(
            st.pairing_urls,
            vec![
                format!("http://Mac.local:47800/?t={token}"),
                format!("http://192.168.1.5:47800/?t={token}")
            ]
        );
        assert!(!st.phone_connected);
        assert_eq!(st.stdio_command, "/Apps/snaptocursor");
        assert!(st.launch_at_login);
        assert_eq!(
            st.captures_dir,
            dir.path().join("captures").to_string_lossy()
        );
        assert!(st.problems.is_empty());
    }

    #[test]
    fn status_reports_problems() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        s.add_problem("Agent port 47801 is in use".into());
        let st = build_status(&s, None, None, false, "x");
        assert_eq!(st.problems, vec!["Agent port 47801 is in use"]);
    }

    #[test]
    fn revoke_returns_new_urls() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let old = s.pairing.token();
        let urls = revoke_urls(&s, Some("Mac"), None).unwrap();
        assert_ne!(s.pairing.token(), old);
        assert_eq!(
            urls,
            vec![format!("http://Mac.local:47800/?t={}", s.pairing.token())]
        );
    }
}
