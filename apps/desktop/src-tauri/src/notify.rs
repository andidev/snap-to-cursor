//! Desktop notifications, behind a trait so tests (and Windows later) can swap them.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

pub trait Notifier: Send + Sync {
    fn notify(&self, title: &str, body: &str);
}

/// macOS notifications via `tauri-plugin-notification`; the OS asks for
/// permission on first use.
pub struct TauriNotifier(pub AppHandle);

impl Notifier for TauriNotifier {
    fn notify(&self, title: &str, body: &str) {
        if let Err(e) = self
            .0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
        {
            eprintln!("notification failed: {e}");
        }
    }
}

/// Shows nothing; the placeholder until the app swaps in `TauriNotifier`.
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn notify(&self, _title: &str, _body: &str) {}
}
