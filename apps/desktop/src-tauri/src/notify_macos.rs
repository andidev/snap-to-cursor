//! macOS notifications through `UNUserNotificationCenter`, the same center `notification_status`
//! reads. `tauri-plugin-notification` posts through the deprecated `NSUserNotificationCenter`,
//! and once the modern center has been touched the system silently denies every legacy post.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNUserNotificationCenter,
};

use crate::delivery::macos::{in_app_bundle, notification_status};
use crate::delivery::NotificationStatus;
use crate::notify::Notifier;

/// What to do with a post, given the permission the system reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Post {
    /// Not asked yet: ask, then send if allowed.
    Ask,
    Send,
    Drop,
}

pub fn post_decision(status: NotificationStatus) -> Post {
    match status {
        NotificationStatus::NotDetermined => Post::Ask,
        NotificationStatus::Granted => Post::Send,
        NotificationStatus::Denied => Post::Drop,
    }
}

/// How long the owner has to answer the system's permission prompt.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);

/// Serializes the permission ask so two first posts don't ask twice.
static ASK: Mutex<()> = Mutex::new(());

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_identifier() -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("snaptocursor-{now}-{n}")
}

pub struct MacNotifier;

impl MacNotifier {
    pub fn new() -> Self {
        MacNotifier
    }
}

impl Default for MacNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier for MacNotifier {
    fn notify(&self, title: &str, body: &str) {
        let (title, body) = (title.to_string(), body.to_string());
        // Off the caller's thread: the status read and the permission ask block.
        std::thread::spawn(move || {
            if !in_app_bundle() {
                eprintln!("notification (no bundle): {title}");
                return;
            }
            match send_checked(&next_identifier(), &title, &body) {
                Ok(true) => {}
                Ok(false) => eprintln!("notification dropped (not allowed): {title}"),
                Err(e) => eprintln!("notification refused: {e}"),
            }
        });
    }
}

/// Checks the permission (asking if not yet asked), then posts. `Ok(false)` when the owner
/// hasn't allowed notifications.
fn send_checked(id: &str, title: &str, body: &str) -> Result<bool, String> {
    let _guard = ASK.lock().unwrap_or_else(|e| e.into_inner());
    let allowed = match post_decision(notification_status()) {
        Post::Drop => false,
        Post::Send => true,
        Post::Ask => ask_permission()?,
    };
    drop(_guard);
    if !allowed {
        return Ok(false);
    }
    add_request(id, title, body).map(|()| true)
}

fn ask_permission() -> Result<bool, String> {
    autoreleasepool(|_| {
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |granted: Bool, err: *mut NSError| {
            let result = match unsafe { err.as_ref() } {
                Some(e) => Err(e.localizedDescription().to_string()),
                None => Ok(granted.as_bool()),
            };
            let _ = tx.send(result);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &block,
            );
        rx.recv_timeout(ASK_TIMEOUT)
            .unwrap_or_else(|_| Err(format!("no answer within {} s", ASK_TIMEOUT.as_secs())))
    })
}

/// Adds the request and waits for the system's verdict on it.
fn add_request(id: &str, title: &str, body: &str) -> Result<(), String> {
    autoreleasepool(|_| {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(id),
            &content,
            None,
        );
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |err: *mut NSError| {
            let result = match unsafe { err.as_ref() } {
                Some(e) => Err(e.localizedDescription().to_string()),
                None => Ok(()),
            };
            let _ = tx.send(result);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&block));
        rx.recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| Err("no answer from the notification center".into()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSArray;
    use objc2_user_notifications::UNNotification;
    use std::ptr::NonNull;

    #[test]
    fn asks_once_then_sends_or_drops() {
        assert_eq!(post_decision(NotificationStatus::NotDetermined), Post::Ask);
        assert_eq!(post_decision(NotificationStatus::Granted), Post::Send);
        assert_eq!(post_decision(NotificationStatus::Denied), Post::Drop);
    }

    #[test]
    fn identifiers_are_unique() {
        assert_ne!(next_identifier(), next_identifier());
    }

    /// Hand test, from a bundled dev build with notifications allowed for it (run the test
    /// binary inside the app bundle, as the other ignored Mac tests do):
    /// `cargo test --lib notify_macos::tests::posts_after_the_status_check -- --ignored`.
    /// The status is read first (the combination that broke the plugin's legacy posts), then
    /// the post goes through the notifier's own path and must show up as delivered.
    #[test]
    #[ignore = "needs a bundled app and notification permission"]
    fn posts_after_the_status_check() {
        assert_eq!(notification_status(), NotificationStatus::Granted);
        let id = next_identifier();
        assert_eq!(send_checked(&id, "SnapToCursor test", "hand test"), Ok(true));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let (tx, rx) = mpsc::channel();
            let block = RcBlock::new(move |list: NonNull<NSArray<UNNotification>>| {
                let ids: Vec<String> = unsafe { list.as_ref() }
                    .iter()
                    .map(|n| n.request().identifier().to_string())
                    .collect();
                let _ = tx.send(ids);
            });
            UNUserNotificationCenter::currentNotificationCenter()
                .getDeliveredNotificationsWithCompletionHandler(&block);
            let ids = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
            if ids.contains(&id) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "not delivered: {ids:?}");
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
