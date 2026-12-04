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

/// A picker key the window took from the page.
pub enum Key {
    Escape,
    /// Sent to the page as an event: `"Enter"` or `"f"`.
    Page(&'static str),
}

/// Takes Esc, Enter and F before the page sees them and hands them to `on_key`. WebKitGTK
/// sometimes drops a key its window got (one Esc or Enter in three or four on a just-shown
/// overlay, in the VM), which left the picker up; the window itself always sees it. Space
/// (move the area while dragging) still goes to the page.
pub fn handle_keys(w: &tauri::WebviewWindow, on_key: impl Fn(Key) + 'static) {
    use gtk::gdk::keys::constants as k;
    use gtk::gdk::ModifierType as M;
    let Ok(gw) = w.gtk_window() else {
        return;
    };
    gw.connect_key_press_event(move |_, ev| {
        let plain = !ev
            .state()
            .intersects(M::CONTROL_MASK | M::MOD1_MASK | M::SUPER_MASK | M::META_MASK);
        let key = ev.keyval();
        let taken = if key == k::Escape {
            Key::Escape
        } else if key == k::Return || key == k::KP_Enter {
            Key::Page("Enter")
        } else if plain && (key == k::f || key == k::F) {
            Key::Page("f")
        } else {
            return gtk::glib::Propagation::Proceed;
        };
        on_key(taken);
        gtk::glib::Propagation::Stop
    });
}

