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

/// Brings the window to the front with the keyboard. On X11 a plain present carries no time, and
/// GNOME's focus-stealing prevention keeps the keyboard with the window the user last typed in
/// when the shortcut came through GNOME (`snaptocursor --screenshot`): the picker showed but Esc
/// went to that window. The X server's current time is newer than that key press. Given before
/// the window is mapped, or while GNOME still places a just-mapped window, it can still lose (3
/// rounds of 4, and 1 cold start of 4, in the VM), so it is given again while the window is
/// shown without the keyboard.
pub fn present(w: &tauri::WebviewWindow) {
    let Ok(gw) = w.gtk_window() else {
        return;
    };
    present_now(&gw);
    retry_present(gw, PRESENT_RETRIES);
}

const PRESENT_RETRIES: u32 = 4;
const PRESENT_RETRY_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

fn retry_present(gw: gtk::ApplicationWindow, left: u32) {
    if left == 0 {
        return;
    }
    gtk::glib::timeout_add_local_once(PRESENT_RETRY_EVERY, move || {
        if gw.is_visible() && !gw.is_active() {
            present_now(&gw);
            retry_present(gw, left - 1);
        }
    });
}

fn present_now(gw: &gtk::ApplicationWindow) {
    let time = gw
        .window()
        .and_then(|g| g.downcast::<gdkx11::X11Window>().ok())
        .map(|x| gdkx11::x11_get_server_time(&x));
    match time {
        Some(t) => gw.present_with_time(t),
        None => gw.present(),
    }
}

/// The display of the picker overlay under the pointer, from GDK: on Wayland the pointer's
/// focus surface, which the compositor names when the overlay maps under a still pointer; on
/// X11 the X server's answer. `None` over no overlay. Main thread only.
pub fn display_under_pointer(app: &tauri::AppHandle) -> Option<u32> {
    use tauri::Manager;
    let pointer = gtk::gdk::Display::default()?.default_seat()?.pointer()?;
    let under = pointer.window_at_position().0?.toplevel();
    app.webview_windows().into_iter().find_map(|(label, w)| {
        let display = super::ui::display_of_label(&label)?;
        let own = w.gtk_window().ok()?.window()?;
        (own == under).then_some(display)
    })
}

/// A picker key the window took from the page.
pub enum Key {
    Escape,
    /// Sent to the page as an event: `"Enter"` or `"f"`, and whether Alt (Linux's skip-editor key) was held.
    Page(&'static str, bool),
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
        let alt = ev.state().contains(M::MOD1_MASK);
        let taken = if key == k::Escape {
            Key::Escape
        } else if key == k::Return || key == k::KP_Enter {
            Key::Page("Enter", alt)
        } else if plain && (key == k::f || key == k::F) {
            Key::Page("f", alt)
        } else {
            return gtk::glib::Propagation::Proceed;
        };
        on_key(taken);
        gtk::glib::Propagation::Stop
    });
}

