//! Gives the keyboard back to SnapToCursor when a system prompt that came up over it closes.
//!
//! macOS shows its permission prompts (screen capture's "Allow", Microphone, ...) from
//! UserNotificationCenter. When one closes, macOS makes active the app that was in front before
//! SnapToCursor, not SnapToCursor: after allowing screen capture over the picker, Esc went to
//! that app and the first click only brought the picker forward; the same after the Microphone
//! prompt over the recording's ready control. Whichever window of ours had the keyboard when
//! the prompt came up gets it back.
//!
//! It also keeps the keyboard with the picker and the recording's ready control through ⌘Tab.
//! SnapToCursor is menu-bar only (Accessory) then, so macOS lets ⌘Tab switch to another app
//! behind the overlay, which covers the screen: nothing seemed to happen, but Esc and Enter went
//! to that app. macOS's own capture (`screencapture -i`, ⌘⇧4) keeps Esc through ⌘Tab too.
//! `NSApplicationPresentationDisableProcessSwitching` would stop ⌘Tab, but only for a Regular
//! app (tried on macOS 27), so a switch made from the keyboard is undone instead. A click on
//! another app (on a display the ready control doesn't cover) is left alone.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidDeactivateApplicationNotification,
};
use objc2_core_foundation::CFArray;
use objc2_core_graphics::{
    CGEventSource, CGEventSourceStateID, CGEventType, CGWindowListCopyWindowInfo,
    CGWindowListOption,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSNotification, NSNotificationName, NSNumber, NSString,
};

/// The process that shows the system's permission prompts.
const SYSTEM_PROMPTS: &str = "com.apple.UserNotificationCenter";

/// How long after a prompt goes to the background its window is looked for. One that closed is
/// gone within 50 ms (macOS 27); one left open for another app is still there. At the very
/// moment it goes, a closing prompt's window can still be listed.
const PROMPT_GONE_AFTER: Duration = Duration::from_millis(150);

/// How long after a switch away it is undone: at once, the app switched to took activation
/// back again and again (18 times in 0.4 s from ⌘Tab, macOS 27); once it settled, once.
const SWITCH_SETTLED_AFTER: Duration = Duration::from_millis(200);

/// How soon after a mouse press the app it clicked becomes active: within milliseconds.
const CLICK_ACTIVATES_WITHIN: Duration = Duration::from_millis(500);

/// A window of ours that should keep the keyboard while it is up: Esc and Enter are its only
/// way out, and it covers the screen.
pub struct Hold(AtomicBool);

impl Hold {
    const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    /// Up (`true`) or gone. Set gone before handing the keyboard on, so the hand-over isn't
    /// undone.
    pub fn set(&self, up: bool) {
        self.0.store(up, Ordering::Relaxed);
    }

    fn up(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The screenshot picker's overlays.
pub static PICKER: Hold = Hold::new();
/// The recording's ready control (and its countdown).
pub static READY: Hold = Hold::new();

/// What the watch makes of a change.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lost {
    /// The system prompt that took the keyboard from us went to the background.
    PromptGone,
    /// Another app (not a system prompt) became active while we were.
    Switched,
}

/// An app becoming active or going to the background (a bundle id; `None` without one).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change<'a> {
    Activated(Option<&'a str>),
    Deactivated(Option<&'a str>),
}

/// Follows which app is active, to tell when a system prompt that took the keyboard from us
/// closes.
#[derive(Debug, Default)]
struct Watch {
    /// We are the active app.
    active: bool,
    /// A system prompt took the keyboard from us and hasn't closed yet.
    lost_to_prompt: bool,
    /// An app switch took the keyboard from us and we aren't active again yet.
    switched_away: bool,
}

impl Watch {
    /// Takes in one change (`own`: our bundle id). [`Lost::PromptGone`] when the prompt that
    /// took the keyboard from us goes to the background: closed, so we take the keyboard back,
    /// unless it is still on screen ([`left_open`](Self::left_open)). [`Lost::Switched`] when
    /// another app takes it from us, and again each time an app becomes active after that, until
    /// we are active again ([`click`](Self::click) ends it sooner).
    #[must_use]
    fn change(&mut self, own: &str, change: Change) -> Option<Lost> {
        match change {
            Change::Activated(id) if id == Some(own) => {
                self.active = true;
                self.lost_to_prompt = false;
                self.switched_away = false;
                None
            }
            Change::Activated(id) => {
                let was_active = std::mem::replace(&mut self.active, false);
                if id == Some(SYSTEM_PROMPTS) {
                    // The prompt's own watch takes over.
                    self.lost_to_prompt |= was_active;
                    self.switched_away = false;
                    None
                } else if was_active || self.switched_away {
                    self.switched_away = true;
                    Some(Lost::Switched)
                } else {
                    None
                }
            }
            Change::Deactivated(id) if id == Some(own) => {
                self.active = false;
                None
            }
            Change::Deactivated(id) => (id == Some(SYSTEM_PROMPTS)
                && std::mem::take(&mut self.lost_to_prompt))
            .then_some(Lost::PromptGone),
        }
    }

    /// The switch was a click on another app: the owner meant it, so it isn't undone.
    fn click(&mut self) {
        self.switched_away = false;
    }

    /// The prompt went to the background still on screen: the owner clicked another app, which
    /// keeps the keyboard. The prompt is still ours: once answered, the keyboard comes back.
    fn left_open(&mut self) {
        self.lost_to_prompt = true;
    }
}

/// The app a workspace notification is about.
fn app_of(note: NonNull<NSNotification>) -> Option<Retained<NSRunningApplication>> {
    // SAFETY: AppKit passes a live notification; workspace notifications carry the
    // NSRunningApplication under NSWorkspaceApplicationKey.
    unsafe {
        note.as_ref()
            .userInfo()
            .and_then(|info| info.objectForKey(NSWorkspaceApplicationKey))
            .and_then(|app| app.downcast::<NSRunningApplication>().ok())
    }
}

/// Whether process `pid` has a window on screen. Needs no permission: only the owners are read.
fn has_window_on_screen(pid: i32) -> bool {
    let Some(list) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) else {
        return false;
    };
    // SAFETY: CFArray and NSArray are toll-free bridged, and the list holds a dictionary per
    // window.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*(&*list as *const CFArray).cast() };
    let owner = NSString::from_str("kCGWindowOwnerPID");
    list.iter().any(|w| {
        w.objectForKey(&owner)
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .is_some_and(|n| n.intValue() == pid)
    })
}

/// Whether a mouse button went down just now: a switch away was a click on another app, not
/// ⌘Tab or ⌘Space. Key presses can't tell: the app switcher's ⌘Tab often isn't counted as one
/// (seen with synthetic input, macOS 27), and a mouse press always is. Needs no permission.
fn clicked_just_now() -> bool {
    let since = |t| {
        CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::CombinedSessionState, t)
    };
    let click = [
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
    ]
    .into_iter()
    .map(since)
    .fold(f64::INFINITY, f64::min);
    click < CLICK_ACTIVATES_WITHIN.as_secs_f64()
}

/// Makes SnapToCursor the active app again; macOS gives the keyboard to the window that had it.
/// `why` goes to the log.
fn take_keyboard_back(why: &str) {
    if let Some(mtm) = MainThreadMarker::new() {
        eprintln!("{why}; taking the keyboard back");
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    }
}

/// Main-thread state carried through the main dispatch queue.
struct MainOnly<T>(T);
// SAFETY: only ever sent to `DispatchQueue::main()`, whose work runs on the main thread, where
// the value was made.
unsafe impl<T> Send for MainOnly<T> {}

impl<T> MainOnly<T> {
    /// The value, on the main thread. A method, so a closure takes the whole wrapper (and its
    /// `Send`) rather than just the field.
    fn into_inner(self) -> T {
        self.0
    }
}

/// Watches for system prompts closing over SnapToCursor, for the app's lifetime, and makes it
/// active again when one does while `has_window()` (a window of ours is on screen): macOS then
/// gives the keyboard back to the window that had it. Also undoes a switch to another app made
/// from the keyboard while the [`PICKER`] or the [`READY`] control is up. Main thread only.
pub fn watch(has_window: impl Fn() -> bool + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(own) = NSRunningApplication::currentApplication()
        .bundleIdentifier()
        .map(|id| id.to_string())
    else {
        return; // Not a bundle (a dev binary): nothing to match our own changes by.
    };
    let watch = Rc::new(RefCell::new(Watch {
        active: NSApplication::sharedApplication(mtm).isActive(),
        lost_to_prompt: false,
        switched_away: false,
    }));
    let has_window: Rc<dyn Fn() -> bool> = Rc::new(has_window);
    // Bumped on every activation, so only the last activation of a burst is undone.
    let switches = Rc::new(std::cell::Cell::new(0u64));
    let observe = |name: &NSNotificationName, activated: bool| {
        let (watch, has_window, own) = (watch.clone(), has_window.clone(), own.clone());
        let switches = switches.clone();
        let block = block2::RcBlock::new(move |note: NonNull<NSNotification>| {
            let Some(app) = app_of(note) else {
                return;
            };
            let bundle = app.bundleIdentifier().map(|id| id.to_string());
            let change = if activated {
                Change::Activated(bundle.as_deref())
            } else {
                Change::Deactivated(bundle.as_deref())
            };
            if activated {
                switches.set(switches.get() + 1);
            }
            let lost = watch.borrow_mut().change(&own, change);
            if lost == Some(Lost::Switched) {
                if clicked_just_now() {
                    watch.borrow_mut().click();
                    return;
                }
                let (n, later) = (switches.get(), MainOnly(switches.clone()));
                let when =
                    DispatchTime::try_from(SWITCH_SETTLED_AFTER).unwrap_or(DispatchTime::NOW);
                let _ = DispatchQueue::main().after(when, move || {
                    let switches = later.into_inner();
                    let still_away = MainThreadMarker::new()
                        .is_some_and(|mtm| !NSApplication::sharedApplication(mtm).isActive());
                    if switches.get() == n && still_away && (PICKER.up() || READY.up()) {
                        take_keyboard_back("switched away from the picker");
                    }
                });
                return;
            }
            if lost != Some(Lost::PromptGone) {
                return;
            }
            // The prompt went to the background: closed, or left open for another app.
            let pid = app.processIdentifier();
            let later = MainOnly((watch.clone(), has_window.clone()));
            let when = DispatchTime::try_from(PROMPT_GONE_AFTER).unwrap_or(DispatchTime::NOW);
            let _ = DispatchQueue::main().after(when, move || {
                let (watch, has_window) = later.into_inner();
                if has_window_on_screen(pid) {
                    watch.borrow_mut().left_open();
                } else if has_window() {
                    take_keyboard_back("a system prompt over SnapToCursor closed");
                }
            });
        });
        // SAFETY: on the main thread; with no queue the block runs where the notification is
        // posted, the main thread for workspace notifications.
        let observer = unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        // Observed for as long as the app runs.
        std::mem::forget(observer);
    };
    // SAFETY: AppKit's notification names, valid for the process's lifetime.
    unsafe {
        observe(NSWorkspaceDidActivateApplicationNotification, true);
        observe(NSWorkspaceDidDeactivateApplicationNotification, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "dev.andidev.snaptocursor";
    const OTHER: &str = "com.anthropic.claudefordesktop";

    /// Whether each change gives the keyboard back after a prompt.
    fn run(w: &mut Watch, changes: &[Change]) -> Vec<bool> {
        changes
            .iter()
            .map(|&c| w.change(OWN, c) == Some(Lost::PromptGone))
            .collect()
    }

    fn prompt_gone(w: &mut Watch, c: Change) -> bool {
        w.change(OWN, c) == Some(Lost::PromptGone)
    }

    #[test]
    fn a_prompt_over_us_gives_the_keyboard_back_when_it_closes() {
        // As logged on macOS 27 for screen capture's Allow over the picker: ⌘⇧1, the prompt,
        // then Allow, after which macOS made the app from before ⌘⇧1 active.
        let mut w = Watch::default();
        let took_back = run(
            &mut w,
            &[
                Change::Activated(Some(OWN)),
                Change::Deactivated(Some(OTHER)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Deactivated(Some(OWN)),
                Change::Activated(Some(OTHER)),
                Change::Deactivated(Some(SYSTEM_PROMPTS)),
            ],
        );
        assert_eq!(took_back, [false, false, false, false, false, true]);
    }

    #[test]
    fn a_prompt_over_another_app_is_left_alone() {
        let mut w = Watch::default();
        let took_back = run(
            &mut w,
            &[
                Change::Activated(Some(OTHER)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Deactivated(Some(OTHER)),
                Change::Activated(Some(OTHER)),
                Change::Deactivated(Some(SYSTEM_PROMPTS)),
            ],
        );
        assert!(took_back.iter().all(|t| !t));
    }

    #[test]
    fn once_we_are_active_again_a_later_prompt_closing_is_not_ours() {
        let mut w = Watch::default();
        let _ = run(
            &mut w,
            &[
                Change::Activated(Some(OWN)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Deactivated(Some(OWN)),
                // We became active again before the prompt went (a click on our window).
                Change::Activated(Some(OWN)),
            ],
        );
        assert!(!prompt_gone(
            &mut w,
            Change::Deactivated(Some(SYSTEM_PROMPTS))
        ));
        // The next time we leave for another app and a prompt shows over that, it isn't ours.
        let took_back = run(
            &mut w,
            &[
                Change::Activated(Some(OTHER)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Deactivated(Some(SYSTEM_PROMPTS)),
            ],
        );
        assert!(took_back.iter().all(|t| !t));
    }

    #[test]
    fn a_prompt_left_open_for_another_app_brings_the_keyboard_back_once_answered() {
        let mut w = Watch::default();
        let _ = run(
            &mut w,
            &[
                Change::Activated(Some(OWN)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Deactivated(Some(OWN)),
                // The owner clicks another app; the prompt stays on screen behind it.
                Change::Activated(Some(OTHER)),
            ],
        );
        assert!(prompt_gone(
            &mut w,
            Change::Deactivated(Some(SYSTEM_PROMPTS))
        ));
        w.left_open();
        // Later they answer it: it comes forward, closes, and the keyboard comes back to us.
        assert!(!prompt_gone(
            &mut w,
            Change::Activated(Some(SYSTEM_PROMPTS))
        ));
        assert!(prompt_gone(
            &mut w,
            Change::Deactivated(Some(SYSTEM_PROMPTS))
        ));
    }

    #[test]
    fn the_keyboard_comes_back_once_per_prompt() {
        let mut w = Watch::default();
        let _ = run(
            &mut w,
            &[
                Change::Activated(Some(OWN)),
                Change::Activated(Some(SYSTEM_PROMPTS)),
                Change::Activated(Some(OTHER)),
            ],
        );
        assert!(prompt_gone(
            &mut w,
            Change::Deactivated(Some(SYSTEM_PROMPTS))
        ));
        assert!(!prompt_gone(
            &mut w,
            Change::Deactivated(Some(SYSTEM_PROMPTS))
        ));
    }

    #[test]
    fn another_app_taking_the_keyboard_from_us_is_a_switch() {
        // ⌘Tab with the picker up, as logged on macOS 27: the app switched to is active before
        // we hear we went to the background.
        let mut w = Watch::default();
        assert_eq!(w.change(OWN, Change::Activated(Some(OWN))), None);
        assert_eq!(
            w.change(OWN, Change::Activated(Some(OTHER))),
            Some(Lost::Switched)
        );
        assert_eq!(w.change(OWN, Change::Deactivated(Some(OWN))), None);
        // An app becoming active again before we take the keyboard back (the switch settling)
        // is still the same switch: it is undone once things settle.
        assert_eq!(
            w.change(OWN, Change::Activated(Some(OTHER))),
            Some(Lost::Switched)
        );
        // Taken back, a second ⌘Tab is a switch again.
        assert_eq!(w.change(OWN, Change::Activated(Some(OWN))), None);
        assert_eq!(
            w.change(OWN, Change::Activated(Some(OTHER))),
            Some(Lost::Switched)
        );
    }

    #[test]
    fn a_system_prompt_over_us_is_not_a_switch() {
        let mut w = Watch::default();
        let _ = w.change(OWN, Change::Activated(Some(OWN)));
        assert_eq!(w.change(OWN, Change::Activated(Some(SYSTEM_PROMPTS))), None);
        // Nor is the app macOS makes active when the prompt closes.
        assert_eq!(w.change(OWN, Change::Activated(Some(OTHER))), None);
    }

    #[test]
    fn a_click_on_another_app_ends_the_switch() {
        let mut w = Watch::default();
        let _ = w.change(OWN, Change::Activated(Some(OWN)));
        assert_eq!(
            w.change(OWN, Change::Activated(Some(OTHER))),
            Some(Lost::Switched)
        );
        w.click();
        assert_eq!(
            w.change(OWN, Change::Activated(Some("com.apple.Safari"))),
            None
        );
    }

    #[test]
    fn a_system_prompt_during_a_switch_ends_it() {
        let mut w = Watch::default();
        let _ = w.change(OWN, Change::Activated(Some(OWN)));
        let _ = w.change(OWN, Change::Activated(Some(OTHER)));
        assert_eq!(w.change(OWN, Change::Activated(Some(SYSTEM_PROMPTS))), None);
        assert_eq!(w.change(OWN, Change::Activated(Some(OTHER))), None);
    }

    #[test]
    fn apps_switching_while_we_are_in_the_background_are_not_ours() {
        let mut w = Watch::default();
        assert_eq!(w.change(OWN, Change::Activated(Some(OTHER))), None);
        assert_eq!(
            w.change(OWN, Change::Activated(Some("com.apple.Safari"))),
            None
        );
    }
}
