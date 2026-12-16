//! macOS notifications through `UNUserNotificationCenter`, the same center `notification_status`
//! reads. `tauri-plugin-notification` posts through the deprecated `NSUserNotificationCenter`,
//! and once the modern center has been touched the system silently denies every legacy post.
//! [`install_delegate`] opens a clicked notification's link and shows banners while a
//! SnapToCursor window is in front.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{available, define_class, msg_send, MainThreadOnly, MainThreadMarker};
use objc2_foundation::{NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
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
        post(title, body, None);
    }

    fn notify_link(&self, title: &str, body: &str, url: &str) {
        post(title, body, Some(url));
    }
}

fn post(title: &str, body: &str, url: Option<&str>) {
    let (title, body, url) = (title.to_string(), body.to_string(), url.map(str::to_string));
    // Off the caller's thread: the status read and the permission ask block.
    std::thread::spawn(move || {
        if !in_app_bundle() {
            eprintln!("notification (no bundle): {title}");
            return;
        }
        match send_checked(&next_identifier(), &title, &body, url.as_deref()) {
            Ok(true) => {}
            Ok(false) => eprintln!("notification dropped (not allowed): {title}"),
            Err(e) => eprintln!("notification refused: {e}"),
        }
    });
}

/// The key in a notification's `userInfo` holding the link to open when it's clicked.
const URL_KEY: &str = "url";

/// A notification's `userInfo` carrying `url`.
fn user_info(url: &str) -> Retained<NSDictionary> {
    let key = NSString::from_str(URL_KEY);
    let value = NSString::from_str(url);
    let dict = NSDictionary::from_slices(&[&*key], &[&*value]);
    // SAFETY: an NSDictionary<NSString, NSString> is an NSDictionary of objects.
    unsafe { Retained::cast_unchecked(dict) }
}

/// The link a notification's `userInfo` carries, if any.
fn url_in(info: &NSDictionary) -> Option<String> {
    let key = NSString::from_str(URL_KEY);
    let value = info.objectForKey(&key)?;
    value.downcast_ref::<NSString>().map(|s| s.to_string())
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; there are no ivars.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnapToCursorNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Show the banner even while a SnapToCursor window is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            let options = if available!(macos = 11.0) {
                UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound
            } else {
                #[allow(deprecated)]
                let alert = UNNotificationPresentationOptions::Alert;
                alert | UNNotificationPresentationOptions::Sound
            };
            completion.call((options,));
        }

        /// A click: open the notification's link, if it has one.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            let info = response.notification().request().content().userInfo();
            if let Some(url) = url_in(&info) {
                crate::platform::open_url(&url);
            }
            completion.call(());
        }
    }
);

/// Becomes the notification center's delegate, once, at startup on the main thread. The
/// center holds its delegate weakly, so the delegate lives for the rest of the app's life.
pub fn install_delegate(mtm: MainThreadMarker) {
    if !in_app_bundle() {
        return;
    }
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // Kept for the app's life: the center doesn't retain it.
    std::mem::forget(delegate);
}

/// Checks the permission (asking if not yet asked), then posts. `Ok(false)` when the owner
/// hasn't allowed notifications.
fn send_checked(id: &str, title: &str, body: &str, url: Option<&str>) -> Result<bool, String> {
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
    add_request(id, title, body, url).map(|()| true)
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
fn add_request(id: &str, title: &str, body: &str, url: Option<&str>) -> Result<(), String> {
    autoreleasepool(|_| {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        if let Some(url) = url {
            // SAFETY: a dictionary of property-list strings, as `userInfo` requires.
            unsafe { content.setUserInfo(&user_info(url)) };
        }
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
    fn a_link_rides_in_user_info() {
        let info = user_info("https://example.com/x");
        assert_eq!(url_in(&info).as_deref(), Some("https://example.com/x"));
        assert_eq!(url_in(&NSDictionary::new()), None);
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
        assert_eq!(send_checked(&id, "SnapToCursor test", "hand test", None), Ok(true));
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
