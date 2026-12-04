//! GTK details of the picker overlays: Wayland lets no app place its windows, so each overlay
//! goes fullscreen on its own display instead, which also puts it above the top bar and the
//! dock. On X11 the same call works.

use gtk::prelude::*;

use super::Rect;

/// Covers the display whose frame (in points) is `frame`, above everything.
pub fn configure(w: &tauri::WebviewWindow, frame: Rect) {
    let Ok(gw) = w.gtk_window() else {
        return;
    };
    gw.set_keep_above(true);
    let monitor = super::linux_grab::monitor_index(frame);
    match (monitor, WidgetExt::screen(&gw)) {
        (Some(i), Some(screen)) => gw.fullscreen_on_monitor(&screen, i as i32),
        _ => gw.fullscreen(),
    }
}

