//! AppKit details of the picker overlays: above everything, on every Space, exactly over
//! one display; and giving the keyboard back to the previous app when they hide.

use std::collections::HashMap;
use std::ffi::c_void;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSCursor, NSScreen, NSWindow, NSWindowCollectionBehavior};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};

use super::Rect;

/// `NSScreenSaverWindowLevel` (`kCGScreenSaverWindowLevel`): above the menu bar and the Dock.
const SCREEN_SAVER_LEVEL: isize = 1000;

/// A frame in global points (main display's top-left origin, y down) as AppKit's screen
/// coordinates (main display's bottom-left origin, y up).
fn cocoa_frame(frame: Rect, main_height: f64) -> CGRect {
    CGRect::new(
        CGPoint::new(frame.x, main_height - (frame.y + frame.h)),
        CGSize::new(frame.w, frame.h),
    )
}

/// How many points at the bottom of a screen the Dock takes: its visible frame's bottom edge
/// above its frame's (AppKit's y goes up). 0 with the Dock at the side, or hidden.
fn bottom_inset(frame: CGRect, visible: CGRect) -> f64 {
    (visible.origin.y - frame.origin.y).max(0.)
}

/// Whether AppKit's `screen` is the display at `frame` (both in AppKit's coordinates).
fn same_frame(a: CGRect, b: CGRect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.5
        && (a.origin.y - b.origin.y).abs() < 0.5
        && (a.size.width - b.size.width).abs() < 0.5
        && (a.size.height - b.size.height).abs() < 0.5
}

/// The Dock's bottom inset on each display (see [`bottom_inset`]), from AppKit's screens'
/// visible frames, so the picker's toolbar sits above the Dock as ⌘⇧5's does. Displays AppKit
/// doesn't list are left out. Main thread only.
pub fn bottom_insets(displays: &[(u32, Rect)]) -> HashMap<u32, f64> {
    let Some(mtm) = MainThreadMarker::new() else {
        return HashMap::new();
    };
    let main_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    let screens = NSScreen::screens(mtm);
    displays
        .iter()
        .filter_map(|&(id, frame)| {
            let want = cocoa_frame(frame, main_height);
            screens
                .iter()
                .find(|s| same_frame(s.frame(), want))
                .map(|s| (id, bottom_inset(s.frame(), s.visibleFrame())))
        })
        .collect()
}

/// Puts the overlay at the screen-saver level on every Space (full-screen apps included),
/// without a shadow, exactly over `frame` (the display grown by the overlay's margin). Main
/// thread only.
///
/// # Safety
/// `ns_window` must be the `NSWindow` of a live Tauri window.
pub unsafe fn configure(ns_window: *mut c_void, frame: Rect) {
    let Some(window) = (ns_window as *const NSWindow).as_ref() else {
        return;
    };
    window.setLevel(SCREEN_SAVER_LEVEL);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setHasShadow(false);
    window.setHidesOnDeactivate(false);
    let main_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    // Set directly: AppKit would otherwise keep the window below the menu bar.
    window.setFrame_display(cocoa_frame(frame, main_height), false);
}

/// Shows the crosshair as soon as the overlays are up. The page asks for it too, but the web
/// view only applies a page's cursor once the mouse moves, and only while the app is active:
/// macOS may refuse to make a background app active, which left the arrow showing. Main
/// thread only.
pub fn overlays_shown() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    NSCursor::crosshairCursor().set();
    if cfg!(debug_assertions) {
        let app = NSApplication::sharedApplication(mtm);
        let key = app.keyWindow().is_some();
        eprintln!(
            "screenshot: overlays shown, app active {}, key window {key}",
            app.isActive()
        );
    }
}

/// Sets the crosshair again after something reset the cursor: the app finishing becoming
/// active (macOS does that a moment after the overlays show), or a picker page finishing
/// loading (the first ⌘⇧2 after launch builds the overlays). `why` goes to the dev log.
/// Main thread only.
pub fn crosshair_again(why: &str) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    NSCursor::crosshairCursor().set();
    if cfg!(debug_assertions) {
        eprintln!("screenshot: crosshair again ({why})");
    }
}

/// Puts the arrow back when the overlays go, so a crosshair never lingers over another app
/// until the mouse moves. Main thread only.
pub fn overlays_hidden() {
    if MainThreadMarker::new().is_some() {
        NSCursor::arrowCursor().set();
    }
}

/// Hides the app, which hands the keyboard back to the app that was in front before ⌘⇧2.
/// Main thread only.
pub fn hide_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).hide(None);
    }
}

/// The process that shows the system's permission prompts, among them screen capture's
/// "Allow" that the first grab can bring up over the picker.
const SYSTEM_PROMPTS: &str = "com.apple.UserNotificationCenter";

/// Whether the picker takes the keyboard back as the app `deactivated` (a bundle id) goes to
/// the background: a system prompt closing while the picker is open (`picking`). macOS hands
/// the keyboard to the app that was in front before ⌘⇧2 then, not to the picker, so Esc went
/// there and the first click only brought the picker forward.
fn takes_keyboard_back(deactivated: Option<&str>, picking: bool) -> bool {
    picking && deactivated == Some(SYSTEM_PROMPTS)
}

/// Calls `take_back` (main thread) each time a system prompt closes while `picking()` is true
/// (see [`takes_keyboard_back`]). For the app's lifetime. Main thread only.
pub fn on_prompt_closed(picking: impl Fn() -> bool + 'static, take_back: impl Fn() + 'static) {
    use objc2_app_kit::{
        NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
        NSWorkspaceDidDeactivateApplicationNotification,
    };
    use objc2_foundation::NSNotification;
    if MainThreadMarker::new().is_none() {
        return;
    }
    let block = block2::RcBlock::new(move |note: std::ptr::NonNull<NSNotification>| {
        // SAFETY: AppKit passes a live notification; workspace notifications carry the
        // NSRunningApplication under NSWorkspaceApplicationKey.
        let bundle = unsafe {
            note.as_ref()
                .userInfo()
                .and_then(|info| info.objectForKey(NSWorkspaceApplicationKey))
                .and_then(|app| app.downcast::<NSRunningApplication>().ok())
                .and_then(|app| app.bundleIdentifier())
                .map(|id| id.to_string())
        };
        if takes_keyboard_back(bundle.as_deref(), picking()) {
            eprintln!(
                "screenshot: a system prompt closed over the picker; taking the keyboard back"
            );
            take_back();
        }
    });
    // SAFETY: on the main thread; with no queue the block runs where the notification is
    // posted, the main thread for workspace notifications.
    let observer = unsafe {
        NSWorkspace::sharedWorkspace()
            .notificationCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidDeactivateApplicationNotification),
                None,
                None,
                &block,
            )
    };
    // Observed for as long as the app runs.
    std::mem::forget(observer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_flip_against_the_main_display() {
        let main = Rect {
            x: 0.,
            y: 0.,
            w: 1512.,
            h: 982.,
        };
        let f = cocoa_frame(main, 982.);
        assert_eq!(
            (f.origin.x, f.origin.y, f.size.width, f.size.height),
            (0., 0., 1512., 982.)
        );
        // A display above-left of the main one.
        let other = Rect {
            x: -1920.,
            y: -1080.,
            w: 1920.,
            h: 1080.,
        };
        let f = cocoa_frame(other, 982.);
        assert_eq!((f.origin.x, f.origin.y), (-1920., 982.));
    }
    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }

    #[test]
    fn the_docks_inset_is_the_visible_frames_bottom_edge_above_the_screens() {
        let screen = rect(0., 0., 1512., 982.);
        // Dock at the bottom (70 pt), menu bar at the top.
        assert_eq!(bottom_inset(screen, rect(0., 70., 1512., 875.)), 70.);
        // Dock at the left: nothing at the bottom.
        assert_eq!(bottom_inset(screen, rect(60., 0., 1452., 945.)), 0.);
        // A second display above the main one (AppKit's y goes up).
        let upper = rect(0., 982., 1920., 1080.);
        assert_eq!(bottom_inset(upper, rect(0., 1052., 1920., 985.)), 70.);
    }

    #[test]
    fn the_picker_takes_the_keyboard_back_when_a_system_prompt_over_it_closes() {
        // The screen-capture "Allow" prompt, answered while the picker is open.
        assert!(takes_keyboard_back(
            Some("com.apple.UserNotificationCenter"),
            true
        ));
        // The same prompt with no picker open: the keyboard goes where macOS puts it.
        assert!(!takes_keyboard_back(
            Some("com.apple.UserNotificationCenter"),
            false
        ));
        // Another app going to the background isn't a prompt over the picker.
        assert!(!takes_keyboard_back(
            Some("com.anthropic.claudefordesktop"),
            true
        ));
        assert!(!takes_keyboard_back(None, true));
    }

    #[test]
    fn a_screen_matches_its_display_by_frame() {
        let display = Rect {
            x: 1512.,
            y: 0.,
            w: 1920.,
            h: 1080.,
        };
        let cocoa = cocoa_frame(display, 982.);
        assert!(same_frame(cocoa, rect(1512., -98., 1920., 1080.)));
        assert!(!same_frame(cocoa, rect(0., 0., 1512., 982.)));
    }
}
