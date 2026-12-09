//! Gives the keyboard back to SnapToCursor when a system prompt that came up over it closes.
//!
//! macOS shows its permission prompts (screen capture's "Allow", Microphone, ...) from
//! UserNotificationCenter. When one closes, macOS makes active the app that was in front before
//! SnapToCursor, not SnapToCursor: after allowing screen capture over the picker, Esc went to
//! that app and the first click only brought the picker forward; the same after the Microphone
//! prompt over the recording's ready control. Whichever window of ours had the keyboard when
//! the prompt came up gets it back.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;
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
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{
    NSArray, NSDictionary, NSNotification, NSNotificationName, NSNumber, NSString,
};

/// The process that shows the system's permission prompts.
const SYSTEM_PROMPTS: &str = "com.apple.UserNotificationCenter";

/// How long after a prompt goes to the background its window is looked for. One that closed is
/// gone within 50 ms (macOS 27); one left open for another app is still there. At the very
/// moment it goes, a closing prompt's window can still be listed.
const PROMPT_GONE_AFTER: Duration = Duration::from_millis(150);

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
}

impl Watch {
    /// Takes in one change (`own`: our bundle id). True when the prompt that took the keyboard
    /// from us goes to the background: closed, so we take the keyboard back, unless it is still
    /// on screen ([`left_open`](Self::left_open)).
    #[must_use]
    fn change(&mut self, own: &str, change: Change) -> bool {
        match change {
            Change::Activated(id) if id == Some(own) => {
                self.active = true;
                self.lost_to_prompt = false;
                false
            }
            Change::Activated(id) => {
                if self.active && id == Some(SYSTEM_PROMPTS) {
                    self.lost_to_prompt = true;
                }
                self.active = false;
                false
            }
            Change::Deactivated(id) if id == Some(own) => {
                self.active = false;
                false
            }
            Change::Deactivated(id) => {
                id == Some(SYSTEM_PROMPTS) && std::mem::take(&mut self.lost_to_prompt)
            }
        }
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

/// Makes SnapToCursor the active app again; macOS gives the keyboard to the window that had it.
fn take_keyboard_back() {
    if let Some(mtm) = MainThreadMarker::new() {
        eprintln!("a system prompt over SnapToCursor closed; taking the keyboard back");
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
/// gives the keyboard back to the window that had it. Main thread only.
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
    }));
    let has_window: Rc<dyn Fn() -> bool> = Rc::new(has_window);
    let observe = |name: &NSNotificationName, activated: bool| {
        let (watch, has_window, own) = (watch.clone(), has_window.clone(), own.clone());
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
            if !watch.borrow_mut().change(&own, change) {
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
                    take_keyboard_back();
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

    fn run(w: &mut Watch, changes: &[Change]) -> Vec<bool> {
        changes.iter().map(|&c| w.change(OWN, c)).collect()
    }

    #[test]
    fn a_prompt_over_us_gives_the_keyboard_back_when_it_closes() {
        // As logged on macOS 27 for screen capture's Allow over the picker: ⌘⇧2, the prompt,
        // then Allow, after which macOS made the app from before ⌘⇧2 active.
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
        assert!(!w.change(OWN, Change::Deactivated(Some(SYSTEM_PROMPTS))));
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
        assert!(w.change(OWN, Change::Deactivated(Some(SYSTEM_PROMPTS))));
        w.left_open();
        // Later they answer it: it comes forward, closes, and the keyboard comes back to us.
        assert!(!w.change(OWN, Change::Activated(Some(SYSTEM_PROMPTS))));
        assert!(w.change(OWN, Change::Deactivated(Some(SYSTEM_PROMPTS))));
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
        assert!(w.change(OWN, Change::Deactivated(Some(SYSTEM_PROMPTS))));
        assert!(!w.change(OWN, Change::Deactivated(Some(SYSTEM_PROMPTS))));
    }
}
