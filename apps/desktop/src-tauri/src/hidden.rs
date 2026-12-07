//! Windows and Linux: hiding the long-lived windows (the picker overlays, the recording controls)
//! so they don't keep what they held on screen. macOS has its own way
//! (`screenshot::ui::shrink_hidden`) and doesn't use this.
//!
//! - Windows: a window hidden at full-display size kept its last frame in WebView2's GPU process.
//!   It shrinks to 1×1 px at once (out of view), stays shown 150 ms so its page draws at that
//!   size, then hides, unless it was shown again meanwhile: ~100 MB less after use.
//! - Linux: shrinking gave nothing back (WebKitGTK keeps no surfaces for a hidden page). The
//!   growth is the main process's malloc arenas, freed by the recording threads but kept by glibc:
//!   `malloc_trim(0)` 3 s after the last hide returns 30–80 MB.
//!
//! Measured in `docs/perf/hidden-windows-2026-12-07-windows-linux.md`.

#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindow;

/// How long a shrunk window stays shown so its page draws at that size.
#[cfg(target_os = "windows")]
const HIDE_AFTER_DRAW: std::time::Duration = std::time::Duration::from_millis(150);

/// Counts [`before_show`] calls per window label, so a late hide leaves a window shown again
/// meanwhile alone. Per window: one count for all let the recording controls' shows cancel the
/// picker's pending hide, and the picker stayed on screen at 1×1.
#[cfg(target_os = "windows")]
static SHOWS: std::sync::Mutex<std::collections::BTreeMap<String, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(target_os = "windows")]
fn shows(label: &str) -> u64 {
    let shows = SHOWS.lock().unwrap_or_else(|e| e.into_inner());
    shows.get(label).copied().unwrap_or(0)
}

/// Hides `w`. Main thread only.
#[cfg(target_os = "windows")]
pub fn hide(w: &WebviewWindow) {
    use tauri::Manager;
    if !w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    shrink(w);
    let shown = shows(w.label());
    let w = w.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDE_AFTER_DRAW);
        let app = w.app_handle().clone();
        let _ = app.run_on_main_thread(move || {
            if shows(w.label()) == shown {
                let _ = w.hide();
                force_hidden(&w);
            }
        });
    });
}

/// Hides `w`. Main thread only.
#[cfg(target_os = "linux")]
pub fn hide(w: &WebviewWindow) {
    let _ = w.hide();
    trim_soon();
}

/// Call before showing a window [`hide`] may still be hiding. The caller sets the window's frame
/// again, which undoes the shrink. Main thread only.
#[cfg(target_os = "windows")]
pub fn before_show(w: &WebviewWindow) {
    let mut shows = SHOWS.lock().unwrap_or_else(|e| e.into_inner());
    *shows.entry(w.label().to_string()).or_default() += 1;
}

#[cfg(target_os = "linux")]
pub fn before_show(_: &WebviewWindow) {}

/// Down to 1×1 px where it is: out of view at once, without hiding.
#[cfg(target_os = "windows")]
fn shrink(w: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
    };
    if let Ok(h) = w.hwnd() {
        // SAFETY: the HWND of a live window.
        let _ = unsafe {
            SetWindowPos(
                HWND(h.0 as _),
                None,
                0,
                0,
                1,
                1,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            )
        };
    }
}

/// Hides the shrunk window with Win32 as well: tao, whose state may already say hidden after a
/// resize behind its back, can skip it.
#[cfg(target_os = "windows")]
fn force_hidden(w: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    if let Ok(h) = w.hwnd() {
        // SAFETY: the HWND of a live window.
        let _ = unsafe { ShowWindow(HWND(h.0 as _), SW_HIDE) };
    }
}

/// Once per burst of hides: 3 s after the first, by when the rest (and the editors) have closed.
#[cfg(target_os = "linux")]
fn trim_soon() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        PENDING.store(false, Ordering::Relaxed);
        // SAFETY: glibc's malloc_trim, safe from any thread.
        #[cfg(target_env = "gnu")]
        unsafe {
            libc::malloc_trim(0);
        }
    });
}
