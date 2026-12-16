//! Desktop notifications, behind a trait so tests (and Windows later) can swap them.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

pub trait Notifier: Send + Sync {
    fn notify(&self, title: &str, body: &str);

    /// A notification that opens `url` when clicked. Platforms without click handling show it
    /// as a plain notification.
    fn notify_link(&self, title: &str, body: &str, _url: &str) {
        self.notify(title, body);
    }
}

/// The app's notifier: `UNUserNotificationCenter` on macOS (the plugin posts through the
/// deprecated center, which the system denies once the modern one is in use), the plugin
/// elsewhere.
pub fn app_notifier(app: &AppHandle) -> std::sync::Arc<dyn Notifier> {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        std::sync::Arc::new(crate::notify_macos::MacNotifier::new())
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::sync::Arc::new(TauriNotifier(app.clone()))
    }
}

/// Notifications via `tauri-plugin-notification` (Windows and Linux).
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

/// The owner's notification title when an agent asks for a capture and no phone is connected,
/// in the app's language. (Owner text: the agent's own messages stay English in `mcp_server`.)
pub fn agent_waiting_title(kind: crate::store::CaptureKind) -> String {
    agent_waiting_title_in(&crate::i18n::current(), kind)
}

fn agent_waiting_title_in(tag: &str, kind: crate::store::CaptureKind) -> String {
    use crate::store::CaptureKind;
    let id = match kind {
        CaptureKind::Photo => "notify-agent-asks-photo",
        CaptureKind::Video => "notify-agent-asks-video",
        CaptureKind::File => "notify-agent-asks-file",
        // Agents never request screenshots or screen recordings.
        CaptureKind::Screenshot => "notify-agent-asks-screenshot",
        CaptureKind::Recording => "notify-agent-asks-recording",
    };
    crate::i18n::format_in(tag, id, &[])
}

/// The owner's notification when a phone pairs (by QR, Ask to pair or moving over): title and
/// body, naming the phone by `label`.
pub fn phone_paired(label: &str) -> (String, String) {
    phone_paired_in(&crate::i18n::current(), label)
}

fn phone_paired_in(tag: &str, label: &str) -> (String, String) {
    let computer = if cfg!(target_os = "macos") {
        "mac"
    } else {
        "pc"
    };
    (
        crate::i18n::format_in(tag, "notify-phone-paired-title", &[]),
        crate::i18n::format_in(
            tag,
            "notify-phone-paired-body",
            &[("label", label.into()), ("computer", computer.into())],
        ),
    )
}

#[cfg(test)]
mod phone_paired_tests {
    use super::*;

    #[test]
    fn phone_paired_names_the_phone() {
        let (title, body) = phone_paired_in("en", "iPhone \u{b7} Safari");
        assert_eq!(title, "New phone paired");
        let computer = if cfg!(target_os = "macos") {
            "Mac"
        } else {
            "PC"
        };
        assert_eq!(
            body,
            format!(
                "iPhone \u{b7} Safari can now send to this {computer}. Not you? Remove it in Settings."
            )
        );
        let (_, sv) = phone_paired_in("sv", "iPhone \u{b7} Safari");
        assert!(
            sv.starts_with("iPhone \u{b7} Safari ") && !sv.contains("Settings"),
            "{sv}"
        );
    }
}

#[cfg(test)]
mod agent_waiting_tests {
    use super::*;
    use crate::store::CaptureKind;

    #[test]
    fn agent_waiting_title_is_in_the_owners_language() {
        assert_eq!(agent_waiting_title_in("en", CaptureKind::Photo), "An agent is asking for a photo");
        assert_eq!(agent_waiting_title_in("en", CaptureKind::Recording), "An agent is asking for a screen recording");
        let pseudo = agent_waiting_title_in(crate::i18n::PSEUDO, CaptureKind::Video);
        assert!(pseudo.starts_with('⟦') && !pseudo.contains("video"), "{pseudo}");
    }
}
