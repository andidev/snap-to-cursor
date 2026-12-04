//! AppKit details of the picker overlays: above everything, on every Space, exactly over
//! one display; and giving the keyboard back to the previous app when they hide.

use std::ffi::c_void;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSCursor, NSWindow, NSWindowCollectionBehavior};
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
}
