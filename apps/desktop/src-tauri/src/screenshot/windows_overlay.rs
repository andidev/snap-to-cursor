//! Win32 details of the screenshot windows: the picker overlays above everything (the taskbar
//! included), exactly over one display in physical pixels and out of captures while the screen
//! is grabbed (a recording sees them after); windows
//! placed in physical pixels; and giving the keyboard back to the app that had it before the
//! shortcut.

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsWindow, LoadCursorW, SetCursor, SetForegroundWindow,
    SetWindowDisplayAffinity, SetWindowPos, HWND_TOPMOST, IDC_CROSS, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

use super::windows_rules::PhysRect;

/// The window that had the keyboard when the shortcut was pressed (as a raw handle, so it can
/// be kept in a static).
static PREVIOUS: Mutex<Option<isize>> = Mutex::new(None);

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

/// Puts an overlay above every other window, the taskbar included, exactly over `frame`, and
/// keeps it out of every screen capture (ours included): the grab runs while it shows.
pub fn configure(window: HWND, frame: PhysRect) {
    // SAFETY: plain calls on a live window handle; a failure leaves the window as it was.
    unsafe {
        if let Err(e) = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) {
            eprintln!("screenshot: could not keep the overlay out of captures: {e}");
        }
        if let Err(e) = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            frame.x,
            frame.y,
            frame.w,
            frame.h,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        ) {
            eprintln!("screenshot: could not place the overlay: {e}");
        }
    }
}

/// Lets other captures (a recording, a screen share) see an overlay again, once the grab it was
/// kept out of is done. [`configure`] keeps it out again before the next grab.
pub fn allow_capture(window: HWND) {
    // SAFETY: a plain call on a live window handle; a failure leaves it out of captures.
    if let Err(e) = unsafe { SetWindowDisplayAffinity(window, WDA_NONE) } {
        eprintln!("screenshot: could not let captures see the overlay: {e}");
    }
}

/// Remembers which window has the keyboard, before the overlays take it. `own` tells our own
/// windows apart: those are never remembered.
pub fn remember_foreground(own: impl Fn(HWND) -> bool) {
    // SAFETY: plain query.
    let fg = unsafe { GetForegroundWindow() };
    let keep = (!fg.is_invalid() && !own(fg)).then_some(fg.0 as isize);
    *PREVIOUS.lock().unwrap() = keep;
}

/// Gives the keyboard back to the window that had it before the shortcut, if it is still open.
pub fn restore_foreground() {
    let Some(raw) = PREVIOUS.lock().unwrap().take() else {
        return;
    };
    let w = hwnd(raw);
    // SAFETY: IsWindow checks the handle; SetForegroundWindow fails harmlessly on a stale one.
    unsafe {
        if IsWindow(Some(w)).as_bool() {
            let _ = SetForegroundWindow(w);
        }
    }
}

/// Brings `window` to the foreground so it gets the keyboard (Esc, Enter). Windows refuses
/// `SetForegroundWindow` to a process that isn't in front, even right after its hotkey; joining
/// the foreground window's input queue for the call lifts that. Main thread only.
pub fn take_foreground(window: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{BringWindowToTop, GetWindowThreadProcessId};
    // SAFETY: plain calls; the input queues are detached again before returning.
    unsafe {
        let fg = GetForegroundWindow();
        if fg == window {
            return;
        }
        let me = GetCurrentThreadId();
        let theirs = if fg.is_invalid() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let attached = theirs != 0 && theirs != me && AttachThreadInput(me, theirs, true).as_bool();
        let _ = BringWindowToTop(window);
        let ok = SetForegroundWindow(window).as_bool();
        let _ = SetFocus(Some(window));
        if attached {
            let _ = AttachThreadInput(me, theirs, false);
        }
        if !ok {
            eprintln!("screenshot: Windows kept the keyboard with another app");
        }
    }
}

/// Presses and releases an unassigned key. A shortcut with Alt takes its key from every app, so
/// the window with the keyboard sees Alt go down and up with nothing between: Windows then
/// opens that window's menu bar, which keeps Esc and Enter from the picker (or leaves the
/// previous app in its menu). A key between them stops that. Call when the shortcut fires,
/// while Alt is still held.
pub fn break_alt_menu() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    };
    /// Unassigned, so no app acts on it (PowerToys uses it for the same reason).
    const UNASSIGNED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: UNASSIGNED,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    // SAFETY: a plain call with a correctly sized array of keyboard inputs.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
}

/// Shows the crosshair as soon as the overlays are up; the page asks for it too, but the web
/// view only applies it once the mouse moves.
pub fn crosshair() {
    // SAFETY: a system cursor, shared and never freed.
    unsafe {
        if let Ok(c) = LoadCursorW(None, IDC_CROSS) {
            SetCursor(Some(c));
        }
    }
}
