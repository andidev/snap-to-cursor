//! macOS paste delivery: NSPasteboard, the frontmost app, Accessibility
//! trust and the paste keystroke (CGEvent), plus the notification permission.
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Context};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSBitmapImageRep, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeString,
    NSPasteboardTypeTIFF, NSWorkspace,
};
use objc2_core_foundation::CFDictionary;
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGSessionCopyCurrentDictionary,
};
use objc2_foundation::{NSBundle, NSData, NSDictionary, NSNumber, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationStatus, UNNotificationSettings, UNUserNotificationCenter,
};

use super::paste_keys::{load_overrides, paste_key, PasteKey};
use super::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, History,
    NotificationStatus, PasteInput, PermissionPane, Permissions,
};
use crate::config::BUNDLE_ID;
use crate::store::CaptureKind;

/// `kVK_ANSI_V`.
const KEY_V: u16 = 9;

const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const SCREEN_RECORDING_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const NOTIFICATIONS_URL: &str =
    "x-apple.systempreferences:com.apple.Notifications-Settings.extension";

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    // `Boolean` (an unsigned char), not Rust `bool`: any non-zero value is true.
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, NSNumber>) -> u8;
    static kAXTrustedCheckOptionPrompt: &'static NSString;
}

/// The Accessibility prompt is shown at most once per app run.
static PROMPTED: AtomicBool = AtomicBool::new(false);

/// One paste at a time, from the clipboard write through the keystroke, so two
/// captures can't interleave and paste the wrong clipboard.
static PASTE: Mutex<()> = Mutex::new(());

pub struct MacDelivery {
    overrides_file: PathBuf,
    dry_run: AtomicBool,
}

impl MacDelivery {
    pub fn new(overrides_file: PathBuf) -> Self {
        MacDelivery {
            overrides_file,
            dry_run: AtomicBool::new(false),
        }
    }

    /// Debug only: write the clipboard but never post a keystroke.
    #[cfg(debug_assertions)]
    pub fn set_dry_run(&self, on: bool) {
        self.dry_run.store(on, Ordering::SeqCst);
    }
}

fn copied(reason: CopyReason) -> DeliveryResult {
    DeliveryResult {
        mode: DeliveryMode::Paste,
        result: DeliveryOutcome::Copied,
        app: None,
        folder: None,
        message: None,
        reason: Some(reason),
        kind: None,
    }
}

impl Delivery for MacDelivery {
    fn copy(&self, cap: &PasteInput) -> Result<(), String> {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        write_clipboard(cap).map_err(|e| format!("{e:#}"))
    }

    fn paste(&self, cap: &PasteInput) -> DeliveryResult {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = write_clipboard(cap) {
            return DeliveryResult::failed_os(DeliveryMode::Paste, format!("{e:#}"));
        }
        let target = decide_target(frontmost_app(), BUNDLE_ID);
        let dry_run = self.dry_run.load(Ordering::SeqCst);
        let (bundle_id, name) = match decide_paste(target, dry_run, screen_locked, is_trusted) {
            PasteStep::Copy(reason) => return copied(reason),
            PasteStep::NeedTrust => {
                if !PROMPTED.swap(true, Ordering::SeqCst) {
                    MacPermissions.prompt_accessibility();
                }
                return copied(CopyReason::NotTrusted);
            }
            PasteStep::Post(target) => target,
        };
        let key = paste_key(&bundle_id, cap.kind, &load_overrides(&self.overrides_file));
        if let Err(e) = post_paste(key) {
            return DeliveryResult::failed_os(DeliveryMode::Paste, format!("{e:#}"));
        }
        DeliveryResult {
            mode: DeliveryMode::Paste,
            result: DeliveryOutcome::Pasted,
            app: Some(name),
            folder: None,
            message: None,
            reason: None,
            kind: None,
        }
    }
}

/// What `paste` does after the clipboard is written.
#[derive(Debug, PartialEq, Eq)]
pub enum PasteStep {
    /// Copy only, with this reason.
    Copy(CopyReason),
    /// Not trusted for Accessibility: prompt (once per run), copy only.
    NeedTrust,
    /// Post the paste keystroke into this (bundle id, name).
    Post((String, String)),
}

/// Pure paste decision. Order: no target, then dry-run (which never reads
/// trust, so debug e2e never shows the Accessibility prompt), then a locked
/// screen (a keystroke would be lost), then trust.
pub fn decide_paste(
    target: Option<(String, String)>,
    dry_run: bool,
    locked: impl FnOnce() -> bool,
    trusted: impl FnOnce() -> bool,
) -> PasteStep {
    let Some(target) = target else {
        return PasteStep::Copy(CopyReason::NoTarget);
    };
    if dry_run {
        return PasteStep::Copy(CopyReason::NoTarget);
    }
    if locked() {
        return PasteStep::Copy(CopyReason::Locked);
    }
    if !trusted() {
        return PasteStep::NeedTrust;
    }
    PasteStep::Post(target)
}

/// `None` when there is no front app or the front app is SnapToCursor itself.
pub fn decide_target(
    front: Option<(String, String)>,
    own_bundle: &str,
) -> Option<(String, String)> {
    front.filter(|(id, _)| id != own_bundle)
}

/// Bundle id and localized name of the frontmost app.
pub fn frontmost_app() -> Option<(String, String)> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let id = app.bundleIdentifier()?.to_string();
        let name = app
            .localizedName()
            .map(|n| n.to_string())
            .unwrap_or_else(|| id.clone());
        Some((id, name))
    })
}

fn absolute(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

fn file_url_string(p: &Path) -> anyhow::Result<objc2::rc::Retained<NSString>> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
    url.absoluteString()
        .ok_or_else(|| anyhow!("no file URL for {}", p.display()))
}

/// Photo: `public.jpeg` + `public.tiff` from `agent_jpeg`, plus its file URL.
/// Video or file: the file URL of `original`, plus its absolute path as plain text.
pub fn write_clipboard(input: &PasteInput) -> anyhow::Result<()> {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        match input.kind {
            CaptureKind::Photo => {
                let jpg = absolute(
                    input
                        .agent_jpeg
                        .as_deref()
                        .ok_or_else(|| anyhow!("photo has no JPEG to copy"))?,
                );
                let bytes =
                    std::fs::read(&jpg).with_context(|| format!("reading {}", jpg.display()))?;
                let jpeg = NSData::with_bytes(&bytes);
                let tiff = NSBitmapImageRep::imageRepWithData(&jpeg)
                    .and_then(|rep| rep.TIFFRepresentation())
                    .ok_or_else(|| anyhow!("could not convert the photo for the clipboard"))?;
                let url = file_url_string(&jpg)?;
                pb.clearContents();
                let ok = pb.setData_forType(Some(&jpeg), &NSString::from_str("public.jpeg"))
                    && pb.setData_forType(Some(&tiff), unsafe { NSPasteboardTypeTIFF })
                    && pb.setString_forType(&url, unsafe { NSPasteboardTypeFileURL });
                anyhow::ensure!(ok, "could not write the photo to the clipboard");
            }
            CaptureKind::Screenshot => {
                anyhow::bail!("screenshots are copied by the screenshot session")
            }
            CaptureKind::Recording => {
                anyhow::bail!("recordings are copied by the recording session")
            }
            CaptureKind::Video | CaptureKind::File => {
                let what = if input.kind == CaptureKind::File {
                    "file"
                } else {
                    "video"
                };
                let path = absolute(&input.original);
                let url = file_url_string(&path)?;
                let text = NSString::from_str(&path.to_string_lossy());
                pb.clearContents();
                let ok = pb.setString_forType(&url, unsafe { NSPasteboardTypeFileURL })
                    && pb.setString_forType(&text, unsafe { NSPasteboardTypeString });
                anyhow::ensure!(ok, "could not write the {what} to the clipboard");
            }
        }
        Ok(())
    })
}

/// The file [`write_file_clipboard`] put on the clipboard last, and the pasteboard's change
/// count right after: an unchanged count means the clipboard still holds it.
/// The nspasteboard.org marker clipboard history apps (Maccy, Raycast, Alfred, Paste) read to
/// leave a write out.
pub const TRANSIENT_TYPE: &str = "org.nspasteboard.TransientType";

static LAST_FILE: Mutex<Option<(PathBuf, isize)>> = Mutex::new(None);

/// A finished file for ⌘V: its file URL plus its absolute path as plain text, which Finder,
/// Slack and terminals accept.
pub fn write_file_clipboard(path: &Path, history: History) -> anyhow::Result<()> {
    autoreleasepool(|_| {
        let path = absolute(path);
        anyhow::ensure!(path.is_file(), "{} is not a file", path.display());
        let url = file_url_string(&path)?;
        let text = NSString::from_str(&path.to_string_lossy());
        let pb = NSPasteboard::generalPasteboard();
        let mut last = LAST_FILE.lock().unwrap_or_else(|e| e.into_inner());
        *last = None;
        pb.clearContents();
        let ok = pb.setString_forType(&url, unsafe { NSPasteboardTypeFileURL })
            && pb.setString_forType(&text, unsafe { NSPasteboardTypeString })
            && (history == History::Record
                || pb.setData_forType(
                    Some(&NSData::new()),
                    &NSString::from_str(TRANSIENT_TYPE),
                ));
        anyhow::ensure!(ok, "could not write the file to the clipboard");
        *last = Some((path, pb.changeCount()));
        Ok(())
    })
}

/// Empties the clipboard if it still holds `path` as [`write_file_clipboard`] put it there
/// (nothing else was copied since); else leaves it alone.
pub fn clear_file_clipboard(path: &Path) -> anyhow::Result<()> {
    autoreleasepool(|_| {
        let path = absolute(path);
        let pb = NSPasteboard::generalPasteboard();
        let mut last = LAST_FILE.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&(path, pb.changeCount())) {
            pb.clearContents();
            *last = None;
        }
        Ok(())
    })
}

/// Locked when `CGSSessionScreenIsLocked` is true or `kCGSSessionOnConsoleKey`
/// is false (fast user switching, or asleep at the login window). A missing key
/// says nothing either way.
pub fn session_locked(screen_is_locked: Option<bool>, on_console: Option<bool>) -> bool {
    screen_is_locked == Some(true) || on_console == Some(false)
}

/// Reads the current session dictionary. No dictionary (no GUI session) counts
/// as unlocked: the keystroke path then fails or no-ops as before.
fn screen_locked() -> bool {
    autoreleasepool(|_| {
        let Some(dict) = CGSessionCopyCurrentDictionary() else {
            return false;
        };
        // CFDictionary is toll-free bridged to NSDictionary.
        let dict: &NSDictionary<NSString, AnyObject> =
            unsafe { &*(&*dict as *const CFDictionary).cast() };
        let flag = |key: &str| {
            dict.objectForKey(&NSString::from_str(key))
                .and_then(|v| v.downcast::<NSNumber>().ok())
                .map(|n| n.boolValue())
        };
        session_locked(
            flag("CGSSessionScreenIsLocked"),
            flag("kCGSSessionOnConsoleKey"),
        )
    })
}

fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Key-down and key-up for V with the paste modifier, to the HID event tap.
fn post_paste(key: PasteKey) -> anyhow::Result<()> {
    let flags = match key {
        PasteKey::Cmd => CGEventFlags::MaskCommand,
        PasteKey::Ctrl | PasteKey::CtrlShift => CGEventFlags::MaskControl,
        PasteKey::Alt => CGEventFlags::MaskAlternate,
    };
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(source.as_deref(), KEY_V, down)
            .ok_or_else(|| anyhow!("could not create the paste keystroke"))?;
        CGEvent::set_flags(Some(&ev), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
    }
    Ok(())
}

pub struct MacPermissions;

impl Permissions for MacPermissions {
    fn accessibility(&self) -> bool {
        is_trusted()
    }

    fn notifications(&self) -> NotificationStatus {
        notification_status()
    }

    fn prompt_accessibility(&self) {
        let key: &NSString = unsafe { kAXTrustedCheckOptionPrompt };
        let yes = NSNumber::new_bool(true);
        let opts = NSDictionary::from_slices(&[key], &[&*yes]);
        unsafe { AXIsProcessTrustedWithOptions(&*opts) };
    }

    fn open_settings(&self, which: PermissionPane) {
        let url = match which {
            PermissionPane::Accessibility => ACCESSIBILITY_URL,
            PermissionPane::Notifications => NOTIFICATIONS_URL,
            PermissionPane::ScreenRecording => SCREEN_RECORDING_URL,
            // macOS has no Public/Private network setting.
            PermissionPane::Network => return,
        };
        if let Err(e) = std::process::Command::new("open").arg(url).status() {
            eprintln!("open settings: {e}");
        }
    }
}

/// Whether this process runs from a `.app` bundle. UNUserNotificationCenter aborts in a binary
/// without one (cargo test, an unbundled dev run). The bundle's path is checked, not its
/// identifier: after the first notification an unbundled run reports a borrowed identifier,
/// and the call would abort.
pub fn in_app_bundle() -> bool {
    NSBundle::mainBundle()
        .bundlePath()
        .to_string()
        .ends_with(".app")
}

pub(crate) fn notification_status() -> NotificationStatus {
    autoreleasepool(|_| {
        // Report NotDetermined where the center can't be used.
        if !in_app_bundle() {
            return NotificationStatus::NotDetermined;
        }
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            let _ = tx.send(status);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&block);
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(UNAuthorizationStatus::Denied) => NotificationStatus::Denied,
            Ok(UNAuthorizationStatus::NotDetermined) | Err(_) => NotificationStatus::NotDetermined,
            Ok(_) => NotificationStatus::Granted,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delivery::PasteInput;
    use crate::store::CaptureKind;
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;
    use std::sync::Mutex;

    /// The general pasteboard is process-global: serialize the ignored tests.
    static CLIPBOARD: Mutex<()> = Mutex::new(());

    fn pair(id: &str, name: &str) -> Option<(String, String)> {
        Some((id.to_string(), name.to_string()))
    }

    #[test]
    fn paste_skips_self() {
        assert_eq!(
            decide_target(pair("dev.andidev.snaptocursor", "SnapToCursor"), BUNDLE_ID),
            None
        );
    }

    #[test]
    fn paste_none_front() {
        assert_eq!(decide_target(None, BUNDLE_ID), None);
    }

    #[test]
    fn paste_other_app_target() {
        assert_eq!(
            decide_target(pair("com.apple.Terminal", "Terminal"), BUNDLE_ID),
            pair("com.apple.Terminal", "Terminal")
        );
    }

    fn unlocked() -> bool {
        false
    }

    #[test]
    fn dry_run_skips_trust_check() {
        let step = decide_paste(
            pair("com.apple.Terminal", "Terminal"),
            true,
            || panic!("dry-run must not read the lock state"),
            || panic!("dry-run must not read Accessibility trust"),
        );
        assert_eq!(step, PasteStep::Copy(CopyReason::NoTarget));
    }

    #[test]
    fn untrusted_needs_trust() {
        let step = decide_paste(
            pair("com.apple.Terminal", "Terminal"),
            false,
            unlocked,
            || false,
        );
        assert_eq!(step, PasteStep::NeedTrust);
    }

    #[test]
    fn trusted_posts_into_target() {
        let step = decide_paste(
            pair("com.apple.Terminal", "Terminal"),
            false,
            unlocked,
            || true,
        );
        assert_eq!(
            step,
            PasteStep::Post(pair("com.apple.Terminal", "Terminal").unwrap())
        );
    }

    #[test]
    fn no_target_copies_without_trust_check() {
        let step = decide_paste(
            None,
            false,
            || panic!("no target must not read the lock state"),
            || panic!("no target must not read trust"),
        );
        assert_eq!(step, PasteStep::Copy(CopyReason::NoTarget));
    }

    #[test]
    fn locked_copies_without_trust_check() {
        let step = decide_paste(
            pair("com.apple.Terminal", "Terminal"),
            false,
            || true,
            || panic!("a locked Mac must not read trust"),
        );
        assert_eq!(step, PasteStep::Copy(CopyReason::Locked));
    }

    #[test]
    fn session_locked_rules() {
        // (CGSSessionScreenIsLocked, kCGSSessionOnConsoleKey) -> locked
        assert!(session_locked(Some(true), Some(true)));
        assert!(session_locked(None, Some(false)));
        assert!(session_locked(Some(false), Some(false)));
        assert!(!session_locked(Some(false), Some(true)));
        assert!(!session_locked(None, Some(true)));
        assert!(!session_locked(None, None));
    }

    #[test]
    fn screen_locked_reads_the_session() {
        // Read-only; the answer depends on the Mac's state, so only check it runs.
        let _ = screen_locked();
    }

    #[test]
    fn locked_reason_serializes_as_locked() {
        assert_eq!(
            serde_json::to_string(&CopyReason::Locked).unwrap(),
            "\"locked\""
        );
    }

    #[test]
    fn notifications_unbundled_not_determined() {
        // The test binary has no bundle id; this must not touch
        // UNUserNotificationCenter (which would abort the process).
        assert_eq!(
            MacPermissions.notifications(),
            NotificationStatus::NotDetermined
        );
    }

    fn pasteboard_types() -> Vec<String> {
        NSPasteboard::generalPasteboard()
            .types()
            .map(|a| a.iter().map(|t| t.to_string()).collect())
            .unwrap_or_default()
    }

    #[test]
    #[ignore = "overwrites the Mac clipboard"]
    fn clipboard_photo_round_trip() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let jpg = d.path().join("agent.jpg");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30]))
            .save(&jpg)
            .unwrap();
        let input = PasteInput {
            kind: CaptureKind::Photo,
            original: d.path().join("original.heic"),
            agent_jpeg: Some(jpg.clone()),
            file_name: None,
        };
        write_clipboard(&input).unwrap();
        let types = pasteboard_types();
        for t in ["public.jpeg", "public.tiff", "public.file-url"] {
            assert!(types.iter().any(|x| x == t), "missing {t} in {types:?}");
        }
        let url = NSPasteboard::generalPasteboard()
            .stringForType(&NSString::from_str("public.file-url"))
            .unwrap()
            .to_string();
        assert!(
            url.starts_with("file://") && url.ends_with("agent.jpg"),
            "{url}"
        );
    }

    #[test]
    #[ignore = "overwrites the Mac clipboard"]
    fn clipboard_video_has_path_text() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let mov = d.path().join("clip.mov");
        std::fs::write(&mov, b"not really a movie").unwrap();
        let input = PasteInput {
            kind: CaptureKind::Video,
            original: mov.clone(),
            agent_jpeg: None,
            file_name: None,
        };
        write_clipboard(&input).unwrap();
        let types = pasteboard_types();
        assert!(types.iter().any(|x| x == "public.file-url"), "{types:?}");
        let text = NSPasteboard::generalPasteboard()
            .stringForType(&NSString::from_str("public.utf8-plain-text"))
            .unwrap()
            .to_string();
        assert_eq!(text, mov.canonicalize().unwrap().display().to_string());
    }

    /// The clipboard gives up a file only while it still holds it: never what was copied since.
    #[test]
    #[ignore = "overwrites the Mac clipboard"]
    fn clear_file_clipboard_only_clears_its_own_file() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let (take, other) = (d.path().join("take.mov"), d.path().join("other.mov"));
        std::fs::write(&take, b"take").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let pb = NSPasteboard::generalPasteboard();
        let text = || {
            pb.stringForType(unsafe { NSPasteboardTypeString })
                .map(|s| s.to_string())
        };
        write_file_clipboard(&take, History::Skip).unwrap();
        let transient = || {
            pb.dataForType(&NSString::from_str(
                TRANSIENT_TYPE,
            ))
            .is_some()
        };
        assert!(transient());
        // Another file: left alone.
        clear_file_clipboard(&other).unwrap();
        assert!(text().is_some());
        clear_file_clipboard(&take).unwrap();
        assert_eq!(text(), None);
        // Something copied since: left alone.
        write_file_clipboard(&take, History::Record).unwrap();
        assert!(!transient());
        pb.clearContents();
        pb.setString_forType(&NSString::from_str("copied since"), unsafe {
            NSPasteboardTypeString
        });
        clear_file_clipboard(&take).unwrap();
        assert_eq!(text().as_deref(), Some("copied since"));
    }
}
