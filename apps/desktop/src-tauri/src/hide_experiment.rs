//! Windows and Linux: experiments for the performance measurements (`docs/perf/`), on what a
//! hidden full-display window (the picker overlays, the recording controls) keeps after use.
//! Off unless `SNAPTOCURSOR_HIDE_EXPERIMENT` is set, to a comma-separated list of:
//!
//! - `shrink`: like the Mac's fix, the window shrinks to 1×1 px at once, stays shown 150 ms so its
//!   page draws once at that size, then hides (unless it was shown again meanwhile).
//! - `invisible` (Windows): also tells WebView2 the page is hidden (`ICoreWebView2Controller::
//!   IsVisible`); hiding a window alone doesn't, so WebView2 still treats it as on screen.
//! - `lowmem` (Windows): `MemoryUsageTargetLevel` Low while hidden, Normal again before it shows.
//!
//! Unset, [`hide`] is `w.hide()` and [`before_show`] does nothing: the app behaves as before.
//! macOS has its own fix (`screenshot::ui::shrink_hidden`) and doesn't use this.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use tauri::{Manager, WebviewWindow};

#[derive(Default, Debug)]
struct Mode {
    shrink: bool,
    invisible: bool,
    lowmem: bool,
}

fn mode() -> &'static Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    MODE.get_or_init(|| {
        let mut m = Mode::default();
        let v = std::env::var("SNAPTOCURSOR_HIDE_EXPERIMENT").unwrap_or_default();
        for part in v.split(',').map(str::trim) {
            match part {
                "shrink" => m.shrink = true,
                "invisible" => m.invisible = true,
                "lowmem" => m.lowmem = true,
                _ => {}
            }
        }
        if !v.is_empty() {
            eprintln!("hide-experiment: {m:?}");
        }
        m
    })
}

/// How long a shrunk window stays shown so its page draws at that size.
const HIDE_AFTER_DRAW: Duration = Duration::from_millis(150);

/// Counts [`before_show`] calls, so a late hide leaves a window shown again meanwhile alone.
static SHOWS: AtomicU64 = AtomicU64::new(0);

/// Hides `w` the way the experiment says. Main thread only.
pub fn hide(w: &WebviewWindow) {
    let m = mode();
    page_hidden(w, true);
    if !m.shrink || !w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    shrink(w);
    let shows = SHOWS.load(Ordering::Relaxed);
    let w = w.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDE_AFTER_DRAW);
        let app = w.app_handle().clone();
        let _ = app.run_on_main_thread(move || {
            if SHOWS.load(Ordering::Relaxed) == shows {
                let _ = w.hide();
                force_hidden(&w);
            }
        });
    });
}

/// Call before `w.show()`: undoes what [`hide`] told the page. The caller sets the frame again,
/// which undoes `shrink`. Main thread only.
pub fn before_show(w: &WebviewWindow) {
    SHOWS.fetch_add(1, Ordering::Relaxed);
    page_hidden(w, false);
}

#[cfg(target_os = "windows")]
fn page_hidden(w: &WebviewWindow, hidden: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core_062::Interface;
    let m = mode();
    if !m.invisible && !m.lowmem {
        return;
    }
    let (invisible, lowmem) = (m.invisible, m.lowmem);
    let _ = w.with_webview(move |pw| {
        let controller = pw.controller();
        // SAFETY: the live controller, on the main thread.
        unsafe {
            if invisible {
                if let Err(e) = controller.SetIsVisible(!hidden) {
                    eprintln!("hide-experiment: IsVisible: {e}");
                }
            }
            if lowmem {
                let level = if hidden {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                match controller.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
                    Ok(v) => {
                        if let Err(e) = v.SetMemoryUsageTargetLevel(level) {
                            eprintln!("hide-experiment: MemoryUsageTargetLevel: {e}");
                        }
                    }
                    Err(e) => eprintln!("hide-experiment: ICoreWebView2_19: {e}"),
                }
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn page_hidden(_: &WebviewWindow, _: bool) {}

/// Down to 1×1 px, where it is: out of view at once, without hiding.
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

/// Down to 1×1 px: out of fullscreen (the overlays), then resized.
#[cfg(target_os = "linux")]
fn shrink(w: &WebviewWindow) {
    use gtk::prelude::*;
    if let Ok(gw) = w.gtk_window() {
        gw.unfullscreen();
        gw.resize(1, 1);
    }
}

#[cfg(target_os = "macos")]
fn shrink(_: &WebviewWindow) {}

/// Windows: hides the shrunk window with Win32 as well, in case tao, whose state already says
/// hidden after a resize behind its back, skips it.
#[cfg(target_os = "windows")]
fn force_hidden(w: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    if let Ok(h) = w.hwnd() {
        // SAFETY: the HWND of a live window.
        let _ = unsafe { ShowWindow(HWND(h.0 as _), SW_HIDE) };
    }
}

#[cfg(not(target_os = "windows"))]
fn force_hidden(_: &WebviewWindow) {}
