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
    // Undoes a `shrink_hidden` whose late hide a new show cancelled.
    window.setCanHide(true);
    let main_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    // Set directly: AppKit would otherwise keep the window below the menu bar.
    window.setFrame_display(cocoa_frame(frame, main_height), false);
}

/// Shrinks a hidden window to one point, keeping its top-left corner. WebKit keeps a hidden
/// page's layer backing stores at the window's size, 28 MB each for a 3360×2100 px display, and
/// the picker and the recording controls kept 2–4 of them after use (docs/perf). The next show
/// sets the full frame again. Main thread only.
///
/// # Safety
/// `ns_window` must be the `NSWindow` of a live Tauri window.
pub unsafe fn shrink_hidden(ns_window: *mut c_void) {
    let Some(window) = (ns_window as *const NSWindow).as_ref() else {
        return;
    };
    let f = window.frame();
    let top_left = CGPoint::new(f.origin.x, f.origin.y + f.size.height - 1.);
    window.setFrame_display(CGRect::new(top_left, CGSize::new(1., 1.)), false);
    // Stays ordered in when the app hides to hand the keyboard back, so the page still draws at
    // this size; the window is ordered out a moment later (see `ordered_out`).
    window.setCanHide(false);
}

/// The window a [`shrink_hidden`] kept ordered in, now ordered out: it hides with the app again.
/// Main thread only.
///
/// # Safety
/// `ns_window` must be the `NSWindow` of a live Tauri window.
pub unsafe fn ordered_out(ns_window: *mut c_void) {
    if let Some(window) = (ns_window as *const NSWindow).as_ref() {
        window.setCanHide(true);
    }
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
/// loading (the first ⌘⇧1 after launch builds the overlays). `why` goes to the dev log.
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

/// Hides the app, which hands the keyboard back to the app that was in front before ⌘⇧1.
/// Main thread only.
pub fn hide_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).hide(None);
    }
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
