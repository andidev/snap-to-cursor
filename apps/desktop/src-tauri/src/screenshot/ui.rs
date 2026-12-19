//! Tauri glue for screenshots: the ⌘⇧1 shortcut, one picker overlay per display, the editor
//! window, the `frozen://` image scheme, and the commands of both windows. The rules live in
//! [`Session`]; this file only moves windows and events.
//!
//! On ⌘⇧1 the overlays show at once (transparent, capturing the mouse) while the grab runs on a
//! background thread; ScreenCaptureKit leaves our own windows out of the image. When the frozen
//! state is ready each overlay gets `picker:show` with its display's image. A hover or a pick
//! that arrives before then waits for it. A pick opens the editor on the capture's display.
//!
//! Linux's portal can't leave windows out of its image, so there the overlays show only once
//! the grab is done (about 250 ms).

use crate::card::ui::CardActions;
use crate::card::CardAction;
use crate::i18n::t;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

use super::picker::GestureDto;
pub use super::session::PickerMode;
use super::session::{EditorInit, FinishOutcome, OpenOutcome, Pending, Session, StartOutcome};
use super::Rect;
use crate::commands::ShortcutRegistrar;
#[cfg(not(target_os = "linux"))]
use crate::delivery::{PermissionPane, Permissions, PlatformPermissions};

/// Rust → overlay: show this display's overlay, with its frozen image once it is ready.
pub const SHOW_EVENT: &str = "picker:show";
/// Rust → overlay: the session is over and the overlay hidden; drop its image.
pub const HIDE_EVENT: &str = "picker:hide";
/// Rust → overlays: the open picker's mode changed (P or V on one overlay, or the other mode's
/// shortcut); every overlay shows it.
pub const MODE_EVENT: &str = "picker:mode";
/// Rust → overlay: Enter or F for this overlay (a [`KeyPayload`]); the page takes the whole
/// display, with the skip-editor key's state (⌘ on the Mac, Alt elsewhere) as it was when the
/// key was pressed. On Linux the
/// window takes them from the page (see `linux_overlay::handle_keys`); everywhere, another
/// overlay that had the keyboard hands them over (`picker_key_elsewhere`).
pub const KEY_EVENT: &str = "picker:key";

/// The `picker:key` event's payload: `{"key":"Enter","alt":true}`. `alt` is the skip-editor key
/// (⌘ on the Mac, Alt elsewhere); it rides along because the overlay that gets the event never
/// saw the key press.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeyPayload {
    pub key: String,
    pub alt: bool,
}
/// Rust → editor: ⌘⇧1 while editing; finish as if Done were pressed.
pub const FINISH_REQUEST_EVENT: &str = "screenshot:finish-request";
/// The custom scheme serving the frozen display images (`frozen://<display id>?s=<session>`) and
/// the editor's capture (`frozen://capture`).
pub const SCHEME: &str = "frozen";
/// Editor windows are `screenshot-editor-<n>`: see [`next_editor_label`].
const EDITOR_LABEL_PREFIX: &str = "screenshot-editor-";

/// A new editor window's label. Unique, because a closed editor is destroyed a moment later
/// and keeps its label until then: a new editor opened meanwhile can't reuse it.
fn next_editor_label() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{EDITOR_LABEL_PREFIX}{n}")
}

/// The label of the newest editor window (empty before the first).
static CURRENT_EDITOR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// The open (or just closed, not yet destroyed) editor window.
fn editor_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let label = CURRENT_EDITOR.lock().unwrap().clone();
    app.get_webview_window(&label)
}

/// Asks the open editor to finish as if Done were pressed.
fn request_finish(app: &AppHandle) {
    let label = CURRENT_EDITOR.lock().unwrap().clone();
    let _ = app.emit_to(EventTarget::webview_window(label), FINISH_REQUEST_EVENT, ());
}

/// An image opened before setup managed the session, for setup to open.
static LAUNCH_OPEN: LaunchOpen = LaunchOpen::new();

/// An Open With that arrived before setup managed the session (a launch by opening a file).
#[derive(Default)]
pub struct LaunchOpen(std::sync::Mutex<Option<(std::path::PathBuf, bool)>>);

impl LaunchOpen {
    pub const fn new() -> Self {
        LaunchOpen(std::sync::Mutex::new(None))
    }
    pub fn hold(&self, path: std::path::PathBuf, beside: bool) {
        *self.0.lock().unwrap() = Some((path, beside));
    }
    pub fn take(&self) -> Option<(std::path::PathBuf, bool)> {
        self.0.lock().unwrap().take()
    }
}
const LABEL_PREFIX: &str = "picker-";
/// The notification when screenshots aren't allowed: its title and text. On Linux the grabber
/// forgets the "Deny" when this shows, so the next shortcut asks again.
fn permission_note() -> (String, String) {
    if cfg!(target_os = "linux") {
        (t("shot-denied-title", &[]), t("shot-denied-text", &[]))
    } else {
        (t("shot-permission-title", &[]), t("shot-permission-text", &[]))
    }
}

/// The overlay window's label for a display.
pub fn label(display: u32) -> String {
    format!("{LABEL_PREFIX}{display}")
}

/// The display of a `picker-<id>` overlay label; `None` for any other window.
pub fn display_of_label(label: &str) -> Option<u32> {
    label.strip_prefix(LABEL_PREFIX)?.parse().ok()
}

/// The URL the overlay loads its frozen image from; the session number defeats caching.
pub fn image_url(display: u32, session: u64) -> String {
    if cfg!(target_os = "windows") {
        // WebView2 serves a custom scheme as `http://<scheme>.localhost/`.
        format!("http://{SCHEME}.localhost/{display}?s={session}")
    } else {
        format!("{SCHEME}://{display}?s={session}")
    }
}

/// What a `frozen://` URL asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrozenImage {
    /// `frozen://<display id>`: a display's frozen image while picking.
    Display(u32),
    /// `frozen://capture`: the capture being edited.
    Capture,
}

pub fn frozen_image(uri: &str) -> Option<FrozenImage> {
    let url = url::Url::parse(uri).ok()?;
    // `frozen://<what>`; on Windows the page asks for `http://frozen.localhost/<what>`, which
    // reaches the handler as `frozen://localhost/<what>`.
    let what = if url.scheme() == SCHEME && url.host_str() == Some("localhost") {
        url.path_segments()?.next()?.to_string()
    } else if url.scheme() == SCHEME {
        url.host_str()?.to_string()
    } else if matches!(url.scheme(), "http" | "https")
        && url.host_str() == Some(&format!("{SCHEME}.localhost"))
    {
        url.path_segments()?.next()?.to_string()
    } else {
        return None;
    };
    match what.as_str() {
        "capture" => Some(FrozenImage::Capture),
        what => what.parse().ok().map(FrozenImage::Display),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShowPayload {
    pub display: u32,
    /// The overlay ignores events of an older or closed session.
    pub session: u64,
    pub frame: Rect,
    /// `None` while the grab runs: the overlay stays transparent.
    pub image: Option<String>,
    /// How far the overlay reaches past the display on each side; sent when the overlay
    /// shows, not with its image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin: Option<Margin>,
    /// Photo (⌘⇧1) or Video (the record shortcut, Record Screen).
    pub mode: PickerMode,
    /// Whether the picker offers Video at all (macOS 15+).
    pub video: bool,
    /// Whether the mouse is on this display when the overlays show: its overlay shows the
    /// toolbar before the mouse moves. Sent when the overlay shows, not with the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse: Option<bool>,
    /// The points at the display's bottom that the Dock takes (its visible frame's bottom
    /// inset): the toolbar sits above it. Sent when the overlay shows, not with the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dock: Option<f64>,
    /// The global shortcuts as Settings has them now, shown in the Photo | Video segment. Sent
    /// when the overlay shows, not with the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcuts: Option<PickerShortcuts>,
}

/// The screenshot and record shortcuts (accelerators, e.g. `CmdOrCtrl+Shift+1`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PickerShortcuts {
    pub photo: String,
    pub video: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModePayload {
    pub session: u64,
    pub mode: PickerMode,
}

/// The display whose overlay shows the toolbar (and takes the keyboard) as the overlays show:
/// the one under the mouse, or the main display (listed first) when the mouse can't be read.
fn toolbar_display(displays: &[(u32, Rect)], mouse: Option<super::Point>) -> Option<u32> {
    displays
        .iter()
        .find(|(_, f)| mouse.is_some_and(|p| f.contains(p)))
        .or(displays.first())
        .map(|&(id, _)| id)
}

fn emit_mode(app: &AppHandle, session: u64, mode: PickerMode) {
    SHOWN.lock().unwrap().set_mode(session, mode);
    let _ = app.emit(MODE_EVENT, ModePayload { session, mode });
    crate::recording::meter::kick();
}

/// Whether a picker shows in Video mode now (the Mic button's level meter follows it).
pub fn picking_video() -> bool {
    SHOWN.lock().unwrap().video()
}

/// Whether a picker is open, in Photo or Video mode.
pub fn picker_open() -> bool {
    SHOWN.lock().unwrap().any_open()
}

/// An overlay's reach past its display on each side, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Margin {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HidePayload {
    pub display: u32,
    pub session: u64,
}

fn ms(since: Instant) -> u128 {
    since.elapsed().as_millis()
}

/// The screenshot side of the card buttons: Edit on a PNG or JPEG opens it in the photo editor.
struct ScreenshotActions {
    app: AppHandle,
}

/// Edit needs the file: a file that has gone is the card's to say, not a notification later.
fn edit_precheck(file: &std::path::Path) -> Result<(), String> {
    if file.is_file() {
        Ok(())
    } else {
        Err(t("card-capture-gone", &[]))
    }
}

impl CardActions for ScreenshotActions {
    fn act(&self, action: &CardAction) -> Option<Result<(), String>> {
        match action {
            CardAction::Edit { file } if super::open::is_editable_image(file) => {
                if let Err(e) = edit_precheck(file) {
                    return Some(Err(e));
                }
                // A busy editor is reported by `open_image` itself.
                open_image(&self.app, file.clone(), true);
                Some(Ok(()))
            }
            _ => None,
        }
    }
}

/// The screenshot cards' buttons, for the card window.
pub fn card_actions(app: &AppHandle) -> Option<Arc<dyn CardActions>> {
    Some(Arc::new(ScreenshotActions { app: app.clone() }))
}

fn session_state(app: &AppHandle) -> Option<Arc<Session>> {
    app.try_state::<Arc<Session>>().map(|s| s.inner().clone())
}

/// Sets up screenshots on macOS 14+: the overlays (hidden), the global-shortcut plugin, and a
/// ScreenCaptureKit warm-up when permission is already granted. Never prompts. The shortcut
/// itself is registered through [`registrar`]. Call from `setup` (main thread).
pub fn setup(app: &AppHandle, session: Session) {
    if !super::supported() {
        return;
    }
    #[cfg(target_os = "linux")]
    super::linux_grab::init(app);
    if session.can_capture() {
        std::thread::spawn(super::warm_up);
    }
    app.manage(Arc::new(session));
    ensure_overlays(app, &super::display_frames());
    if let Some((path, beside)) = LAUNCH_OPEN.take() {
        open_image(app, path, beside);
    }
    // Linux: the plugin grabs keys only on X11 desktops other than GNOME (see `linux_shortcut`).
    #[cfg(target_os = "linux")]
    let plugin = super::linux_shortcut::route() == super::linux_shortcut::Route::Plugin;
    #[cfg(not(target_os = "linux"))]
    let plugin = true;
    if plugin {
        if let Err(e) = install_shortcut_plugin(app) {
            eprintln!("screenshot: could not set up the shortcut: {e}");
        }
    }
}

/// The plugin's handler serves whichever shortcut is registered, so changing it in Settings
/// needs no restart.
fn install_shortcut_plugin(app: &AppHandle) -> tauri::Result<()> {
    use tauri_plugin_global_shortcut::ShortcutState;
    app.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    // Releasing Alt (or Win) after the shortcut would otherwise open a menu
                    // bar (or Start).
                    #[cfg(target_os = "windows")]
                    {
                        use tauri_plugin_global_shortcut::Modifiers;
                        if _shortcut.mods.intersects(Modifiers::ALT | Modifiers::SUPER) {
                            super::windows_overlay::break_alt_menu();
                        }
                    }
                    if !crate::recording::ui::on_shortcut(app, _shortcut) {
                        take_screenshot(app);
                    }
                }
            })
            .build(),
    )
}

/// The screenshot shortcut through the global-shortcut plugin (on Linux: on X11; GNOME on
/// Wayland gets a custom keyboard shortcut). Its calls wait on the main thread, so call them
/// from `setup` or a background thread.
struct PluginShortcuts(AppHandle);

impl PluginShortcuts {
    fn plugin_register(&self, accelerator: &str) -> Result<(), String> {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        self.0
            .global_shortcut()
            .register(accelerator)
            .map_err(|e| e.to_string())
    }

    fn plugin_unregister(&self, accelerator: &str) {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        if let Err(e) = self.0.global_shortcut().unregister(accelerator) {
            eprintln!("screenshot: could not unregister {accelerator}: {e}");
        }
    }
}

impl ShortcutRegistrar for PluginShortcuts {
    #[cfg(not(target_os = "linux"))]
    fn register(&self, accelerator: &str) -> Result<(), String> {
        self.plugin_register(accelerator)
    }

    #[cfg(target_os = "linux")]
    fn register(&self, accelerator: &str) -> Result<(), String> {
        use super::linux_shortcut::{register_gnome, route, Route, NO_SHORTCUT_HERE};
        match route() {
            Route::Plugin => self.plugin_register(accelerator),
            Route::Gnome => register_gnome(accelerator, &self.0.config().identifier),
            Route::None => Err(NO_SHORTCUT_HERE.into()),
        }
    }

    #[cfg(target_os = "linux")]
    fn unavailable(&self) -> Option<String> {
        use super::linux_shortcut::{route, Route, NO_SHORTCUT_HERE};
        (route() == Route::None).then(|| NO_SHORTCUT_HERE.into())
    }

    #[cfg(not(target_os = "linux"))]
    fn unregister(&self, accelerator: &str) {
        self.plugin_unregister(accelerator);
    }

    #[cfg(target_os = "linux")]
    fn unregister(&self, accelerator: &str) {
        use super::linux_shortcut::{route, unregister_gnome, Route};
        match route() {
            Route::Plugin => self.plugin_unregister(accelerator),
            Route::Gnome => unregister_gnome(),
            Route::None => {}
        }
    }
}

/// Registers the screenshot shortcut (after [`setup`] installed the plugin).
pub fn registrar(app: &AppHandle) -> Arc<dyn ShortcutRegistrar> {
    Arc::new(PluginShortcuts(app.clone()))
}

/// How far an overlay reaches past its display, in points, on each side with no display
/// next to it. macOS counts a window's top and right edges as outside it, and the pointer can
/// sit exactly on the screen's edge: there a click went to the menu bar (opening a menu hidden
/// under the overlay, which then took the Esc). And the web view ignores clicks within about a
/// point of its window's edge. Reaching further puts the screen's edges well inside the page,
/// which counts a click in the margin as on the edge. Sides that touch another display get
/// none, so a click there stays on the display under it.
const OVERLAY_EDGE_PT: f64 = if cfg!(target_os = "macos") { 8.0 } else { 0.0 };

/// The overlay's margin for `display`, among all the displays (itself included).
fn overlay_margin(display: Rect, displays: &[Rect]) -> Margin {
    const NEAR: f64 = 0.5;
    let a = display;
    let others = || displays.iter().filter(move |o| **o != a);
    // Another display along a side: on its line, overlapping it.
    let across = |o: &Rect| o.x < a.x + a.w && o.x + o.w > a.x;
    let along = |o: &Rect| o.y < a.y + a.h && o.y + o.h > a.y;
    let side = |touched: bool| if touched { 0. } else { OVERLAY_EDGE_PT };
    Margin {
        left: side(others().any(|o| (o.x + o.w - a.x).abs() < NEAR && along(o))),
        top: side(others().any(|o| (o.y + o.h - a.y).abs() < NEAR && across(o))),
        right: side(others().any(|o| (o.x - (a.x + a.w)).abs() < NEAR && along(o))),
        bottom: side(others().any(|o| (o.y - (a.y + a.h)).abs() < NEAR && across(o))),
    }
}

/// The overlay window's frame for a display: the display, grown by its margin.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn overlay_window_frame(display: Rect, m: Margin) -> Rect {
    Rect {
        x: display.x - m.left,
        y: display.y - m.top,
        w: display.w + m.left + m.right,
        h: display.h + m.top + m.bottom,
    }
}

fn build_overlay(
    app: &AppHandle,
    display: u32,
    frame: Rect,
) -> tauri::Result<tauri::WebviewWindow> {
    // The display's frame; on macOS each show then grows it by the margin (see `configure`).
    let window = frame;
    let w = WebviewWindowBuilder::new(
        app,
        label(display),
        WebviewUrl::App(format!("index.html?display={display}#picker").into()),
    )
    // The grab finds the overlays by this title, to leave them out of the image.
    .title(super::OVERLAY_TITLE)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .visible_on_all_workspaces(true)
    .accept_first_mouse(true)
    .focused(false)
    .visible(false)
    .position(window.x, window.y)
    .inner_size(window.w, window.h)
    // A page that finishes loading resets the cursor: if the overlay is already up (the
    // first ⌘⇧1 after launch builds it), show the crosshair again.
    .on_page_load(|w, payload| {
        if payload.event() == tauri::webview::PageLoadEvent::Finished
            && w.is_visible().unwrap_or(false)
        {
            #[cfg(target_os = "macos")]
            let _ = w.run_on_main_thread(|| super::macos_overlay::crosshair_again("page loaded"));
        }
    })
    .build()?;
    #[cfg(target_os = "linux")]
    super::linux_overlay::handle_keys(&w, {
        let app = app.clone();
        move |key| match key {
            super::linux_overlay::Key::Escape => cancel_pick(&app),
            super::linux_overlay::Key::Page(name, alt) => {
                // The keyboard's overlay need not be the pointer's: on a second display F took
                // the first (and the recording's ready control showed on the other).
                let under = super::linux_overlay::display_under_pointer(&app);
                let to = key_receiver(display, under, |d| {
                    app.get_webview_window(&label(d))
                        .is_some_and(|w| w.is_visible().unwrap_or(false))
                });
                let _ = app.emit_to(
                    EventTarget::webview_window(label(to)),
                    KEY_EVENT,
                    KeyPayload { key: name.into(), alt },
                );
            }
        }
    });
    // macOS makes the app active a moment after the overlays show, which resets the cursor.
    let shown = w.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Focused(true) = e {
            if shown.is_visible().unwrap_or(false) {
                #[cfg(target_os = "macos")]
                super::macos_overlay::crosshair_again("overlay became active");
            }
        }
    });
    Ok(w)
}

/// One overlay per display: builds the missing ones and closes those of displays that are
/// gone. Main thread only.
fn ensure_overlays(app: &AppHandle, displays: &[(u32, Rect)]) {
    for (l, w) in app.webview_windows() {
        if display_of_label(&l).is_some_and(|id| !displays.iter().any(|(d, _)| *d == id)) {
            let _ = w.destroy();
        }
    }
    for &(id, frame) in displays {
        if app.get_webview_window(&label(id)).is_none() {
            match build_overlay(app, id, frame) {
                // Hidden until a show sets its frame: no full-display backing stores meanwhile.
                #[cfg(target_os = "macos")]
                Ok(w) => shrink_hidden(&w),
                #[cfg(not(target_os = "macos"))]
                Ok(_) => {}
                Err(e) => {
                    eprintln!("screenshot: could not build the overlay for display {id}: {e}")
                }
            }
        }
    }
}

/// macOS: a hidden window down to one point (see [`super::macos_overlay::shrink_hidden`]).
#[cfg(target_os = "macos")]
pub fn shrink_hidden(w: &tauri::WebviewWindow) {
    if let Ok(ns) = w.ns_window() {
        // SAFETY: the NSWindow of a live window, on the main thread.
        unsafe { super::macos_overlay::shrink_hidden(ns) };
    }
}

/// macOS: a window [`shrink_hidden`] kept ordered in, ordered out: it hides with the app again.
#[cfg(target_os = "macos")]
pub fn ordered_out(w: &tauri::WebviewWindow) {
    if let Ok(ns) = w.ns_window() {
        // SAFETY: the NSWindow of a live window, on the main thread.
        unsafe { super::macos_overlay::ordered_out(ns) };
    }
}

fn emit_show(app: &AppHandle, payload: ShowPayload) {
    SHOWN.lock().unwrap().remember(&payload);
    crate::recording::meter::kick();
    let target = EventTarget::webview_window(label(payload.display));
    let _ = app.emit_to(target, SHOW_EVENT, payload);
}

/// What each overlay was last told to show, for a page that loads after the events went out:
/// an overlay built for a display connected since launch is shown before its page has loaded,
/// so it missed `picker:show` and stayed blank. The page asks for it (`picker_current`) once its
/// listeners are up.
#[derive(Debug, Default)]
struct Shown {
    open: std::collections::BTreeMap<u32, ShowPayload>,
    /// The newest session that is over: nothing of it or older is kept.
    closed: u64,
}

impl Shown {
    /// Keeps `p`: a newer session replaces what was kept; the same session's later payloads
    /// add to it (the image comes after the show, the show's mouse, Dock and shortcuts stay).
    /// The mode stays as kept: a payload's mode was read before it went out, so it can be
    /// older than a switch [`Shown::set_mode`] already has.
    fn remember(&mut self, p: &ShowPayload) {
        if p.session <= self.closed {
            return;
        }
        match self.open.get_mut(&p.display) {
            Some(kept) if kept.session == p.session => {
                kept.frame = p.frame;
                kept.video = p.video;
                if p.image.is_some() {
                    kept.image.clone_from(&p.image);
                }
                if p.margin.is_some() {
                    kept.margin = p.margin;
                }
                if p.mouse.is_some() {
                    kept.mouse = p.mouse;
                }
                if p.dock.is_some() {
                    kept.dock = p.dock;
                }
                if p.shortcuts.is_some() {
                    kept.shortcuts.clone_from(&p.shortcuts);
                }
            }
            Some(kept) if kept.session > p.session => {}
            _ => {
                self.open.insert(p.display, p.clone());
            }
        }
    }

    /// P, V or the segment switched session `session`'s mode.
    fn set_mode(&mut self, session: u64, mode: PickerMode) {
        for kept in self.open.values_mut().filter(|k| k.session == session) {
            kept.mode = mode;
        }
    }

    /// Session `session` (and every older one) is over.
    fn close(&mut self, session: u64) {
        self.closed = self.closed.max(session);
        let closed = self.closed;
        self.open.retain(|_, k| k.session > closed);
    }

    /// Some overlay of an open session shows.
    fn any_open(&self) -> bool {
        self.open.values().any(|k| k.session > self.closed)
    }

    /// Some overlay of an open session shows Video mode.
    fn video(&self) -> bool {
        self.open.values().any(|k| k.session > self.closed && k.mode == PickerMode::Video)
    }

    fn current(&self, display: u32) -> Option<ShowPayload> {
        self.open.get(&display).cloned()
    }
}

static SHOWN: std::sync::Mutex<Shown> = std::sync::Mutex::new(Shown {
    open: std::collections::BTreeMap::new(),
    closed: 0,
});

/// What overlay `display` should show now, for its page once it has loaded (see [`Shown`]),
/// in the session's mode as it is now.
#[tauri::command]
pub async fn picker_current(app: AppHandle, display: u32) -> Option<ShowPayload> {
    let mut p = SHOWN.lock().unwrap().current(display)?;
    let session = session_state(&app);
    let id = p.session;
    let mode = tauri::async_runtime::spawn_blocking(move || session?.picking_mode(id))
        .await
        .ok()
        .flatten();
    if let Some(mode) = mode {
        p.mode = mode;
    }
    Some(p)
}

/// ⌘⇧1 or the menu's Take Screenshot. The session may wait on a pick being saved or ask for
/// permission, so it runs on a background thread.
pub fn take_screenshot(app: &AppHandle) {
    // Waiting to record is the Video picker's last step: switch from it, as in the picker.
    if crate::recording::ui::cancel_waiting(app) {
        eprintln!("screenshot: the shortcut cancelled the recording that was waiting");
    }
    open_picker(app, PickerMode::Photo);
}

/// The record shortcut or the menu's Record Screen: the picker in Video mode.
pub fn record_screen(app: &AppHandle) {
    open_picker(app, PickerMode::Video);
}

/// A pick in Video mode became a recording's source: picking ends without a capture, and the
/// overlays hide without handing the keyboard back (the ready control takes it).
pub fn end_pick_for_recording(app: &AppHandle) {
    if let Some(session) = session_state(app) {
        session.cancel_pick();
        hide_overlays(app, session.last_id(), false);
    }
}

fn open_picker(app: &AppHandle, mode: PickerMode) {
    let pressed = Instant::now();
    let Some(session) = session_state(app) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || start(&app, &session, pressed, mode, false));
}

/// How long a tray menu item waits before its picker grabs the screen. Linux grabs before
/// anything shows, while the menu is still fading out (it was in the image): wait for it to go
/// first. GNOME's was gone after 300 ms; KDE Plasma's still showed faintly then.
fn menu_fade() -> std::time::Duration {
    if cfg!(target_os = "linux") {
        std::time::Duration::from_millis(500)
    } else {
        std::time::Duration::ZERO
    }
}

/// Opens a tray menu item's picker once the menu has faded (see [`menu_fade`]).
fn after_menu_fade(app: &AppHandle, open: fn(&AppHandle)) {
    let fade = menu_fade();
    if fade.is_zero() {
        return open(app);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(fade);
        open(&app);
    });
}

/// The menu's Take Screenshot.
pub fn take_screenshot_from_menu(app: &AppHandle) {
    after_menu_fade(app, take_screenshot);
}

/// The menu's Record Screen: the Video picker's image showed the fading menu too.
pub fn record_screen_from_menu(app: &AppHandle) {
    after_menu_fade(app, record_screen);
}

/// Open With (an image file) or Edit Last Screenshot: the image opens in the editor on the
/// display under the mouse. `beside`: Folder mode saves next to the file. Any thread.
pub fn open_image(app: &AppHandle, path: std::path::PathBuf, beside: bool) {
    let Some(session) = session_state(app) else {
        // Launched by opening the file: setup hasn't run yet, and opens it when it does.
        LAUNCH_OPEN.hold(path, beside);
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let displays = super::display_frames();
        let mouse = super::mouse_location();
        let Some(&(id, frame)) = displays
            .iter()
            .find(|(_, f)| mouse.is_some_and(|p| f.contains(p)))
            .or(displays.first())
        else {
            eprintln!("screenshot: no display to open {} on", path.display());
            return;
        };
        match session.open_image(&path, beside, frame, super::display_scale(id)) {
            OpenOutcome::Editing => open_editor(&app, &session),
            OpenOutcome::FinishingEditor => {
                request_finish(&app);
            }
            OpenOutcome::Busy => eprintln!("screenshot: picking; ignored {}", path.display()),
            OpenOutcome::Failed(reason) => {
                crate::notify::app_notifier(&app).notify(&t("shot-open-failed-title", &[]), &reason)
            }
        }
    });
}

/// The menu's Edit Last Screenshot: the latest screenshot in the editor, or a notification.
pub fn edit_last_screenshot(app: &AppHandle) {
    let Some(session) = session_state(app) else {
        return;
    };
    match session.latest_screenshot() {
        Some(path) => open_image(app, path, false),
        None => crate::notify::app_notifier(app).notify(&t("shot-nothing-to-edit-title", &[]), &t("shot-nothing-to-edit-text", &[])),
    }
}

/// Runs the shortcut for `mode`: show the overlays and grab meanwhile, switch an open picker to
/// `mode`, or whatever else the session says. `editor`: the shortcut was pressed in the editor,
/// which is still on screen after its Done: the grab takes it in as it is, whole (closed first,
/// Windows' fade-out was caught half way), and it closes once the picker covers it. Background
/// thread.
fn start(app: &AppHandle, session: &Arc<Session>, pressed: Instant, mode: PickerMode, editor: bool) {
    let video = crate::recording::ui::video_offered(app);
    // Switch or close is decided, and the overlays told, under the session's lock.
    let outcome = session.start_in(mode, video, |id, m| emit_mode(app, id, m));
    if editor && !matches!(outcome, StartOutcome::Picking(_)) {
        close_editor(app);
    }
    match outcome {
        StartOutcome::Switched(id) => {
            eprintln!("screenshot: the shortcut switched session {id} to {mode:?}");
        }
        StartOutcome::Picking(id) => {
            // The capture cards go first: never in the screenshot (Linux grabs right away).
            crate::card::ui::hide_for_capture(app);
            let displays = super::display_frames();
            let (shown, s) = (app.clone(), session.clone());
            let show = move || {
                let _ = shown.clone().run_on_main_thread(move || {
                    // A grab that already failed has ended the session: show nothing.
                    if s.is_picking(id) {
                        show_overlays(&shown, &displays, id, pressed, editor);
                    }
                });
            };
            // Linux's grab would catch the overlays: show them once it is done.
            if cfg!(target_os = "linux") {
                grab_and_publish(app, session, id, pressed, Some(Box::new(show)), editor);
            } else {
                show();
                grab_and_publish(app, session, id, pressed, None, editor);
            }
        }
        StartOutcome::CancelledPick(id) => {
            eprintln!("screenshot: ⌘⇧1 again cancelled session {id}");
            hide_overlays(app, id, true);
        }
        StartOutcome::NeedsPermission => {
            eprintln!("screenshot: no Screen Recording permission");
            // Linux's permissions need the keyboard grant, and Linux never asks for this one.
            #[cfg(not(target_os = "linux"))]
            PlatformPermissions.open_settings(PermissionPane::ScreenRecording);
            let (title, text) = permission_note();
            crate::notify::app_notifier(app).notify(&title, &text);
        }
        StartOutcome::Unsupported => eprintln!("screenshot: not supported here"),
        StartOutcome::FinishingEditor => {
            // The picker opens after Done, in this mode (the session keeps it).
            request_finish(app);
        }
    }
}

/// The Dock's bottom inset on each display, in points (AppKit's visible frames, see
/// `macos_overlay::bottom_insets`): what the picker's toolbar and the recording controls keep
/// clear of. From any thread: off the main thread it asks the main thread and waits up to a
/// second, and is `None` when that wait runs out (keep what you had). Empty on Linux, and for
/// displays the system doesn't list.
pub fn dock_insets(
    app: &AppHandle,
    displays: &[(u32, Rect)],
) -> Option<std::collections::HashMap<u32, f64>> {
    #[cfg(target_os = "macos")]
    {
        if objc2::MainThreadMarker::new().is_some() {
            return Some(super::macos_overlay::bottom_insets(displays));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let displays = displays.to_vec();
        app.run_on_main_thread(move || {
            let _ = tx.send(super::macos_overlay::bottom_insets(&displays));
        })
        .ok()?;
        rx.recv_timeout(std::time::Duration::from_secs(1)).ok()
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        Some(super::windows_grab::bottom_insets(displays))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, displays);
        Some(Default::default())
    }
}

/// `editor`: the editor is still in front (see [`start`]), so the app to hand the keyboard back
/// to is still the one from before it.
fn show_overlays(
    app: &AppHandle,
    displays: &[(u32, Rect)],
    session: u64,
    pressed: Instant,
    editor: bool,
) {
    #[cfg(not(target_os = "windows"))]
    let _ = editor;
    #[cfg(target_os = "macos")]
    SHOW_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ensure_overlays(app, displays);
    let mouse = super::mouse_location();
    let settings = session_state(app).map(|s| s.settings().get());
    // Read on every show, so a shortcut changed in Settings shows in the next picker.
    let shortcuts = settings.map(|s| PickerShortcuts {
        photo: s.shortcut,
        video: crate::recording::ui::shortcut_accelerator(app).unwrap_or_default(),
    });
    let mut key = None;
    let toolbar = toolbar_display(displays, mouse);
    let mode = session_state(app)
        .and_then(|s| s.picking_mode(session))
        .unwrap_or(PickerMode::Photo);
    let docks = dock_insets(app, displays).unwrap_or_default();
    let frames: Vec<Rect> = displays.iter().map(|&(_, f)| f).collect();
    #[cfg(target_os = "windows")]
    {
        let own: Vec<isize> = app
            .webview_windows()
            .values()
            .filter_map(|w| hwnd_of(w).map(|h| h.0 as isize))
            .collect();
        if !editor {
            super::windows_overlay::remember_foreground(|h| own.contains(&(h.0 as isize)));
        }
    }
    for &(id, frame) in displays {
        let Some(w) = app.get_webview_window(&label(id)) else {
            continue;
        };
        let margin = overlay_margin(frame, &frames);
        #[cfg(target_os = "macos")]
        if let Ok(ns) = w.ns_window() {
            // SAFETY: the NSWindow of a live window, on the main thread.
            unsafe { super::macos_overlay::configure(ns, overlay_window_frame(frame, margin)) };
        }
        #[cfg(target_os = "windows")]
        if let (Some(h), Some(phys)) = (
            hwnd_of(&w),
            super::windows_grab::to_physical(overlay_window_frame(frame, margin)),
        ) {
            super::windows_overlay::configure(h, phys);
        }
        #[cfg(target_os = "linux")]
        super::linux_overlay::configure(&w, frame);
        emit_show(
            app,
            ShowPayload {
                display: id,
                session,
                frame,
                image: None,
                margin: Some(margin),
                mode,
                video: crate::recording::ui::video_offered(app),
                mouse: Some(toolbar == Some(id)),
                dock: docks.get(&id).copied(),
                shortcuts: shortcuts.clone(),
            },
        );
        #[cfg(not(target_os = "macos"))]
        crate::hidden::before_show(&w);
        let _ = w.show();
        if key.is_none() || toolbar == Some(id) {
            key = Some(w);
        }
    }
    // The overlay under the mouse takes the keyboard (Esc, Enter), and keeps it through ⌘Tab.
    #[cfg(target_os = "macos")]
    crate::macos_prompts::PICKER.set(true);
    // macOS: not before the grab. Making the app active deactivates the app in front, and
    // windows that hide when it does (iTerm2's hotkey window, Spotlight, popovers, menus) were
    // caught half gone. Showing the overlays doesn't activate the app; the grab focuses this
    // one once it is done (see `focus_after_grab`).
    #[cfg(target_os = "macos")]
    {
        *PENDING_FOCUS.lock().unwrap() = key.map(|w| (session, w.label().to_string()));
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(w) = key {
        bring_to_front(&w);
    }
    #[cfg(target_os = "macos")]
    super::macos_overlay::overlays_shown();
    #[cfg(target_os = "windows")]
    super::windows_overlay::crosshair();
    eprintln!("screenshot: shortcut→overlay visible {} ms", ms(pressed));
}

/// Grabs, then sends each overlay its image. `show` (Linux) shows the overlays once the grab is
/// done. `editor`: close the editor once the images are sent (see [`start`]).
fn grab_and_publish(
    app: &AppHandle,
    session: &Session,
    id: u64,
    pressed: Instant,
    show: Option<Box<dyn FnOnce()>>,
    editor: bool,
) {
    let frozen = match session.grab(id) {
        Ok(Some(f)) => f,
        Ok(None) => {
            if editor {
                close_editor(app);
            }
            return;
        }
        Err(e) => {
            eprintln!("screenshot: grab failed: {e}");
            hide_overlays(app, id, true);
            if editor {
                close_editor(app);
            }
            session.notify_failure(&e);
            return;
        }
    };
    eprintln!("screenshot: shortcut→frozen ready {} ms", ms(pressed));
    #[cfg(target_os = "macos")]
    focus_after_grab(app, id, pressed);
    // Kept out of captures only for the grab: a recording running meanwhile shows the picker.
    // Queued after the show (which keeps them out), on the main thread.
    #[cfg(target_os = "windows")]
    {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            for (l, w) in handle.webview_windows() {
                if display_of_label(&l).is_some() {
                    if let Some(h) = hwnd_of(&w) {
                        super::windows_overlay::allow_capture(h);
                    }
                }
            }
        });
    }
    if let Some(show) = show {
        show();
    }
    // Encode the displays side by side; each overlay gets its image as soon as it is ready.
    std::thread::scope(|scope| {
        for d in &frozen.displays {
            scope.spawn(move || {
                let started = Instant::now();
                match super::encode::encode_frozen_png(&d.image) {
                    Ok(png) => {
                        eprintln!(
                            "screenshot: encode display {} ({}x{}) {} ms",
                            d.id,
                            d.image.width(),
                            d.image.height(),
                            ms(started)
                        );
                        if session.set_png(id, d.id, png) {
                            emit_show(
                                app,
                                ShowPayload {
                                    display: d.id,
                                    session: id,
                                    frame: d.frame,
                                    image: Some(image_url(d.id, id)),
                                    margin: None,
                                    mode: session.picking_mode(id).unwrap_or(PickerMode::Photo),
                                    video: crate::recording::ui::video_offered(app),
                                    mouse: None,
                                    dock: None,
                                    shortcuts: None,
                                },
                            );
                        }
                    }
                    Err(e) => eprintln!("screenshot: encode display {} failed: {e:#}", d.id),
                }
            });
        }
    });
    eprintln!("screenshot: shortcut→images sent {} ms", ms(pressed));
    // The overlays show the frozen screen over it now. The keyboard stays with the picker,
    // unless it was cancelled meanwhile.
    if editor {
        if session.is_picking(id) {
            close_editor_with(app, false);
        } else {
            close_editor(app);
        }
    }
}

/// Hides every overlay and tells it session `session` is over (it drops the image, and ignores a
/// late one). With `release`, hands the keyboard back to the previous app as well.
fn hide_overlays(app: &AppHandle, session: u64, release: bool) {
    SHOWN.lock().unwrap().close(session);
    crate::recording::meter::kick();
    #[cfg(target_os = "macos")]
    crate::macos_prompts::PICKER.set(false);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // Windows lets only the app in front hand the keyboard on: do it while we still are.
        if release && cfg!(target_os = "windows") {
            release_keyboard(&handle, None);
        }
        for (l, w) in handle.webview_windows() {
            if let Some(display) = display_of_label(&l) {
                // macOS: shrunk to a point at once, but hidden only a moment later, so the page
                // draws once without its image first. WebKit doesn't draw a hidden page: its
                // last frame, frozen image and all, stayed in memory (docs/perf).
                #[cfg(target_os = "macos")]
                shrink_hidden(&w);
                #[cfg(not(target_os = "macos"))]
                crate::hidden::hide(&w);
                let _ = handle.emit_to(
                    EventTarget::webview_window(label(display)),
                    HIDE_EVENT,
                    HidePayload { display, session },
                );
            }
        }
        #[cfg(target_os = "macos")]
        {
            super::macos_overlay::overlays_hidden();
            // The keyboard goes back now: the app hides, the shrunk overlays stay ordered in.
            if release {
                release_keyboard(&handle, None);
            }
            let shown = SHOW_COUNT.load(std::sync::atomic::Ordering::Relaxed);
            std::thread::spawn(move || {
                std::thread::sleep(HIDE_AFTER_DRAW);
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    // A new ⌘⇧1 meanwhile has shown them again.
                    if SHOW_COUNT.load(std::sync::atomic::Ordering::Relaxed) != shown {
                        return;
                    }
                    for (l, w) in app.webview_windows() {
                        if display_of_label(&l).is_some() {
                            let _ = w.hide();
                            ordered_out(&w);
                        }
                    }
                });
            });
        }
        #[cfg(target_os = "linux")]
        if release {
            release_keyboard(&handle, None);
        }
    });
    // After the keyboard went back above: the cards come back (queued behind it).
    crate::card::ui::after_capture(app);
}

/// macOS: how long a closing overlay, already shrunk to a point, stays ordered in so its page
/// draws once without the image (see [`hide_overlays`]).
#[cfg(target_os = "macos")]
const HIDE_AFTER_DRAW: std::time::Duration = std::time::Duration::from_millis(150);

/// The overlay that takes the keyboard once the grab is done: its session and window label.
/// Set by [`show_overlays`], taken by [`focus_after_grab`].
#[cfg(target_os = "macos")]
static PENDING_FOCUS: std::sync::Mutex<Option<(u64, String)>> = std::sync::Mutex::new(None);

/// macOS: brings session `id`'s keyboard overlay to the front, making the app active, now that
/// the screen is grabbed. Queued on the main thread after the show, so it runs after it even
/// when the grab beat the show there. Nothing if the session ended meanwhile.
#[cfg(target_os = "macos")]
fn focus_after_grab(app: &AppHandle, id: u64, pressed: Instant) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let pending = PENDING_FOCUS.lock().unwrap().take();
        let Some((session, label)) = pending else {
            return;
        };
        if session != id || !session_state(&handle).is_some_and(|s| s.is_picking(id)) {
            return;
        }
        if let Some(w) = handle.get_webview_window(&label) {
            bring_to_front(&w);
            eprintln!("screenshot: shortcut→overlay focused {} ms", ms(pressed));
        }
    });
}

/// Counts the overlays' shows, so a late hide leaves a newer show alone.
#[cfg(target_os = "macos")]
static SHOW_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Hands the keyboard back to the app that was in front before ⌘⇧1, unless a SnapToCursor
/// window (Settings, pairing, the editor) is on screen; `closing` is a window about to hide,
/// which doesn't count. Main thread only.
fn release_keyboard(app: &AppHandle, closing: Option<&str>) {
    let other_open = app.webview_windows().iter().any(|(l, w)| {
        display_of_label(l).is_none()
            && !crate::card::ui::is_card(l)
            && Some(l.as_str()) != closing
            && w.is_visible().unwrap_or(false)
    });
    #[cfg(target_os = "macos")]
    if !other_open {
        super::macos_overlay::hide_app();
    }
    #[cfg(target_os = "windows")]
    if !other_open {
        super::windows_overlay::restore_foreground();
    }
    #[cfg(target_os = "linux")]
    let _ = other_open;
}

/// Gives a window the keyboard. On Windows it first takes the foreground, which Windows
/// otherwise keeps with the app in front. Main thread only.
fn bring_to_front(w: &tauri::WebviewWindow) {
    #[cfg(target_os = "windows")]
    if let Some(h) = hwnd_of(w) {
        super::windows_overlay::take_foreground(h);
    }
    #[cfg(target_os = "linux")]
    super::linux_overlay::present(w);
    let _ = w.set_focus();
}

/// A window's handle as this crate's `windows` version types it.
#[cfg(target_os = "windows")]
fn hwnd_of(w: &tauri::WebviewWindow) -> Option<windows::Win32::Foundation::HWND> {
    w.hwnd()
        .ok()
        .map(|h| windows::Win32::Foundation::HWND(h.0 as _))
}

/// [`release_keyboard`] from any thread.
fn release_keyboard_soon(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || release_keyboard(&handle, None));
}

/// The editors' look on the Mac: see-through, the page shading what's behind (no blur), light
/// or dark with the system, the title bar part of it (the traffic lights over the page, which
/// keeps clear of them and drags the window by its top). Elsewhere: the usual window.
pub fn editor_chrome<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    b: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    let b = b
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .transparent(true);
    b
}

/// The editor window's title: where the image came from. The Mac hides the title bar, but
/// Windows, Linux and screen readers use it.
/// `from_phone` is the phone's name when it is known (`Some(None)`: a phone, unnamed).
fn editor_title(from_phone: Option<Option<&str>>) -> String {
    if let Some(device) = from_phone {
        let device = device.map_or_else(|| t("card-device-fallback", &[]), str::to_string);
        t("window-photo-from-phone", &[("device", device.into())])
    } else {
        t("window-screenshot-editor", &[])
    }
}

fn build_editor(app: &AppHandle, frame: Rect, title: &str) -> tauri::Result<tauri::WebviewWindow> {
    let label = next_editor_label();
    let w = editor_chrome(WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html#editor".into())))
        .title(title)
        .minimizable(false)
        .visible(false)
        .position(frame.x, frame.y)
        .inner_size(frame.w, frame.h)
        .build()?;
    place_editor(&w, frame);
    *CURRENT_EDITOR.lock().unwrap() = label;
    // The close button (and ⌘W) count as Esc.
    let handle = app.clone();
    w.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            discard_editor(&handle);
        }
    });
    Ok(w)
}

/// Puts an editor (the screenshot's or the video's) at `frame`, its whole window. Windows:
/// Tauri places a window in the logical pixels of whichever display it starts on; the frame's
/// points belong to the capture's display, so it is placed in physical pixels there, and its
/// title bar and borders come out of the content, so it stays clear of the taskbar. Main
/// thread only.
pub fn place_editor(w: &tauri::WebviewWindow, frame: Rect) {
    #[cfg(not(target_os = "windows"))]
    let _ = (w, frame);
    #[cfg(target_os = "windows")]
    if let Some(p) = super::windows_grab::to_physical(frame) {
        // Moved first: a move to a display of another scale resizes the window.
        let _ = w.set_position(tauri::PhysicalPosition::new(p.x, p.y));
        // The frame is the whole window: its title bar and borders come out of the content,
        // so the window stays clear of the taskbar.
        let deco = match (w.outer_size(), w.inner_size()) {
            (Ok(o), Ok(i)) => (
                o.width.saturating_sub(i.width) as i32,
                o.height.saturating_sub(i.height) as i32,
            ),
            _ => (0, 0),
        };
        let _ = w.set_size(tauri::PhysicalSize::new(
            (p.w - deco.0).max(1) as u32,
            (p.h - deco.1).max(1) as u32,
        ));
    }
}

/// Opens the editor on the capture's display, in front. Any thread.
fn open_editor(app: &AppHandle, session: &Arc<Session>) {
    let Some(frame) = session.editor_frame() else {
        return;
    };
    let phone = session
        .opened_file()
        .and_then(|f| super::open::phone_photo(&f));
    let title = editor_title(phone.as_ref().map(|d| d.as_deref()));
    let (handle, session) = (app.clone(), session.clone());
    let _ = app.run_on_main_thread(move || {
        // A just-closed editor is hidden and waits to be destroyed; the new one has its own
        // label, so it needn't wait.
        if let Some(old) = editor_window(&handle) {
            let _ = old.destroy();
        }
        match build_editor(&handle, frame, &title) {
            Ok(w) => {
                editor_findable(&handle, true);
                let _ = w.show();
                bring_to_front(&w);
            }
            Err(e) => {
                // The capture is deleted and the clipboard put back, as on Esc.
                eprintln!("screenshot: could not open the editor: {e}");
                std::thread::spawn(move || {
                    session.discard();
                    session.notify_failure(&t("shot-editor-did-not-open", &[("error", e.to_string().into())]));
                });
                release_keyboard(&handle, None);
            }
        }
    });
}

/// While an editor is open it can be found again once another window covers it: on macOS the
/// app gets a Dock icon and a place in ⌘Tab (`crate::app::sync_dock`, shared with Settings);
/// everywhere the tray menu gets "Show Screenshot Editor". Main thread only.
fn editor_findable(app: &AppHandle, open: bool) {
    crate::app::set_editor_open(app, open);
    crate::app::show_editor_menu_item(app, open);
}

/// Brings an open editor back to the front (the tray's "Show Screenshot Editor", a click on
/// the Dock icon). False when no editor is open. Main thread only.
pub fn bring_editor_back(app: &AppHandle) -> bool {
    match editor_window(app) {
        Some(w) if w.is_visible().unwrap_or(false) => {
            let _ = w.unminimize();
            bring_to_front(&w);
            true
        }
        _ => false,
    }
}

/// Closes the editor and hands the keyboard back. Any thread.
fn close_editor(app: &AppHandle) {
    close_editor_with(app, true);
}

/// Closes the editor; with `release`, hands the keyboard back too (not when the picker has just
/// taken it, see [`start`]). Any thread.
fn close_editor_with(app: &AppHandle, release: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let editor = editor_window(&handle);
        // Windows lets only the app in front hand the keyboard on: do it while we still are.
        if release && cfg!(target_os = "windows") {
            release_keyboard(&handle, editor.as_ref().map(|w| w.label()));
        }
        if let Some(w) = editor {
            let _ = w.hide();
            destroy_later(w);
        }
        editor_findable(&handle, false);
        if release && !cfg!(target_os = "windows") {
            release_keyboard(&handle, None);
        }
    });
}

/// How long a closed editor stays hidden before it is destroyed.
const RETIRE_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

/// Destroys a window that was just hidden, a moment later. WebKit crashed (in its scrolling
/// tree, from a display refresh) when the editor's web view was torn down while still on
/// screen, as ⌘⇧1 showed the pickers. A new editor destroys a hidden one at once.
fn destroy_later(w: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        std::thread::sleep(RETIRE_AFTER);
        let handle = w.app_handle().clone();
        let _ = handle.run_on_main_thread(move || {
            let _ = w.destroy();
        });
    });
}

/// Esc in the editor or its window closed: discard (off the main thread), then close it.
fn discard_editor(app: &AppHandle) {
    let Some(session) = session_state(app) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        session.discard();
        close_editor(&app);
    });
}

/// The app is quitting, or restarting for an update: an open editor counts as Esc (the capture
/// is deleted and the clipboard put back if it still holds ours). Blocks briefly.
pub fn discard_on_exit(app: &AppHandle) {
    if let Some(session) = session_state(app) {
        session.discard();
    }
}

/// Serves `frozen://<display id>` (the picking session's PNG of that display) and
/// `frozen://capture` (the edited capture's current file). Looked up off the main thread: the
/// session can be busy saving a pick.
pub fn serve_frozen(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let what = frozen_image(&request.uri().to_string());
    if what.is_none() {
        eprintln!("screenshot: no frozen image at {}", request.uri());
    }
    let session = session_state(ctx.app_handle());
    // The dev server's origin counts as ours in debug builds only.
    let dev_origin = cfg!(debug_assertions)
        .then(|| ctx.app_handle().config().build.dev_url.as_ref())
        .flatten()
        .map(|u| u.origin().ascii_serialization());
    let allow_origin = request
        .headers()
        .get("Origin")
        .and_then(|v| v.to_str().ok())
        .and_then(|o| cors_origin(o, dev_origin.as_deref()))
        .map(str::to_owned);
    std::thread::spawn(move || {
        let png = session.zip(what).and_then(|(s, what)| match what {
            FrozenImage::Display(d) => s.png(d).map(|p| p.to_vec()),
            FrozenImage::Capture => s.capture_png(),
        });
        // The editor fetches the capture (the page's origin is not `frozen://`): without CORS
        // that cross-origin fetch fails. Only our own pages are allowed to read it.
        let mut builder = tauri::http::Response::builder().header("Cache-Control", "no-store");
        if let Some(origin) = allow_origin {
            builder = builder
                .header("Access-Control-Allow-Origin", origin)
                .header("Vary", "Origin");
        }
        let response = match png {
            Some(png) => builder
                .status(200)
                .header("Content-Type", "image/png")
                .body(png),
            None => builder.status(404).body(Vec::new()),
        };
        if let Ok(r) = response {
            responder.respond(r);
        }
    });
}

/// The `Access-Control-Allow-Origin` for a `frozen://` response: the requesting page's own
/// origin when it is one of the app's pages (`dev_origin`, the dev server, in debug builds),
/// else none.
pub fn cors_origin<'a>(origin: &'a str, dev_origin: Option<&str>) -> Option<&'a str> {
    let ours = matches!(origin, "tauri://localhost" | "http://tauri.localhost")
        || dev_origin.is_some_and(|d| d == origin);
    ours.then_some(origin)
}

/// The overlay an Enter or F pressed in `from`'s overlay is for: the display under the mouse,
/// when that is another display. `None` when it is `from` itself or can't be told.
fn key_target(displays: &[(u32, Rect)], mouse: Option<super::Point>, from: u32) -> Option<u32> {
    let p = mouse?;
    let (id, _) = displays.iter().find(|(_, f)| f.contains(p))?;
    (*id != from).then_some(*id)
}

/// Which overlay an Enter or F goes to on Linux, where the window takes them from the page: the
/// shown overlay under the pointer, else `own`, the one holding the keyboard.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn key_receiver(own: u32, under: Option<u32>, shown: impl Fn(u32) -> bool) -> u32 {
    match under {
        Some(d) if d != own && shown(d) => d,
        _ => own,
    }
}

/// Enter or F in an overlay the mouse isn't known to be over: the overlay holding the keyboard
/// can be on another display than the mouse. Sends the key to the overlay under the mouse
/// (`picker:key`, which takes the whole display there) and says whether it did; when not, the
/// asking overlay acts itself. `alt`: the skip-editor key (⌘ on the Mac, Alt elsewhere) was
/// held, which the other overlay never saw.
#[tauri::command]
pub async fn picker_key_elsewhere(app: AppHandle, display: u32, key: String, alt: bool) -> bool {
    if key != "Enter" && key != "f" {
        return false;
    }
    let target = tauri::async_runtime::spawn_blocking(move || {
        key_target(&super::display_frames(), super::mouse_location(), display)
    })
    .await
    .ok()
    .flatten();
    let Some(target) = target else {
        return false;
    };
    let visible = app
        .get_webview_window(&label(target))
        .is_some_and(|w| w.is_visible().unwrap_or(false));
    visible
        && app
            .emit_to(
                EventTarget::webview_window(label(target)),
                KEY_EVENT,
                KeyPayload { key, alt },
            )
            .is_ok()
}

/// The window under the mouse, in overlay-local points, while the picker is open.
#[tauri::command]
pub async fn picker_hover(
    app: AppHandle,
    display: u32,
    x: f64,
    y: f64,
) -> Option<super::session::HoverInfo> {
    let session = session_state(&app)?;
    tauri::async_runtime::spawn_blocking(move || session.hover_info(display, x, y))
        .await
        .ok()
        .flatten()
}

/// The owner picked: hide the overlays now, then crop, store, copy and open the editor.
#[tauri::command]
pub async fn picker_finish(
    app: AppHandle,
    display: u32,
    gesture: GestureDto,
) -> Result<(), String> {
    let up = Instant::now();
    let session = session_state(&app).ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    // The keyboard stays with us: the editor opens next.
    hide_overlays(&app, session.last_id(), false);
    let mouse = super::mouse_location();
    let skip_editor = gesture.skip_editor;
    let s = session.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || s.finish_pick(display, gesture, mouse))
            .await
            .map_err(|e| e.to_string())?;
    match result {
        Ok(Some(_)) => {
            eprintln!("screenshot: mouse up→saved {} ms", ms(up));
            if skip_editor {
                // ⌥: Done with no marks, at once; the card offers Edit.
                let s = session.clone();
                let outcome = tauri::async_runtime::spawn_blocking(move || s.finish_unedited())
                    .await
                    .map_err(|e| e.to_string())?;
                if let super::session::FinishOutcome::Failed(reason) = outcome {
                    // Still editing, capture intact: open the editor so Done retries and Esc
                    // ends it, rather than leaving a session no one can finish.
                    session.notify_failure(&reason);
                    open_editor(&app, &session);
                } else {
                    release_keyboard_soon(&app);
                    run_pending(&app, session, false);
                }
            } else {
                open_editor(&app, &session);
            }
            Ok(())
        }
        Ok(None) => {
            eprintln!("screenshot: nothing picked");
            release_keyboard_soon(&app);
            Ok(())
        }
        Err(e) => {
            // Picking has ended and nothing was copied (the clipboard is written last).
            eprintln!("screenshot: pick failed: {e:#}");
            session.notify_failure(&format!("{e:#}"));
            release_keyboard_soon(&app);
            Err(format!("{e:#}"))
        }
    }
}

/// P or V on an overlay: the open picker shows `mode` on every overlay. Ignored once session
/// `session` is over, and for Video when it isn't offered.
#[tauri::command]
pub async fn picker_set_mode(app: AppHandle, session: u64, mode: PickerMode) {
    let Some(s) = session_state(&app) else {
        return;
    };
    let video = crate::recording::ui::video_offered(&app);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        // Checked, set and told under the session's lock: two quick presses can't cross.
        s.set_mode(session, mode, video, |m| emit_mode(&app, session, m));
    })
    .await;
}

/// Esc on the overlays: nothing is captured and the clipboard is untouched. Async, so a pick
/// being saved meanwhile never blocks the main thread.
#[tauri::command]
pub async fn picker_cancel(app: AppHandle) {
    cancel_pick(&app);
}

fn cancel_pick(app: &AppHandle) {
    if let Some(session) = session_state(app) {
        session.cancel_pick();
        hide_overlays(app, session.last_id(), true);
    }
}

/// A timing line from the overlay (frame times while styles are being compared), printed next to
/// the other `screenshot:` timings. Debug builds only.
#[tauri::command]
pub fn picker_log(line: String) {
    if !cfg!(debug_assertions) {
        return;
    }
    let line: String = line.chars().take(200).collect();
    eprintln!("screenshot: overlay {line}");
}

/// What the editor shows: its image URL, size and where Done sends it.
#[tauri::command]
pub async fn screenshot_current(app: AppHandle) -> Option<EditorInit> {
    session_state(&app)?.current()
}

/// The editor's Done, with the annotated PNG as the raw request body. Copied or saved closes the
/// editor (and starts the picker when ⌘⇧1 asked for the finish); a failure keeps it open.
/// The editor's marked-up screenshot as it is now, to keep the clipboard's copy current.
#[tauri::command]
pub async fn screenshot_copy_live(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let session = session_state(&app).ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Ok(());
    };
    let png = png.clone();
    tauri::async_runtime::spawn_blocking(move || session.copy_live(&png))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn screenshot_done(
    app: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<FinishOutcome, String> {
    let session = session_state(&app).ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Ok(FinishOutcome::Failed(
            t("shot-markup-missing", &[]),
        ));
    };
    let (png, s) = (png.clone(), session.clone());
    let outcome = tauri::async_runtime::spawn_blocking(move || s.done(&png))
        .await
        .map_err(|e| e.to_string())?;
    if !matches!(outcome, FinishOutcome::Failed(_)) {
        // A shortcut's pick closes the editor itself, after grabbing it.
        run_pending(&app, session, true);
    }
    Ok(outcome)
}

/// Done with no marks: the screenshot as saved, so the clipboard gets the pick's own bytes.
#[tauri::command]
pub async fn screenshot_done_unmarked(app: AppHandle) -> Result<FinishOutcome, String> {
    let session = session_state(&app).ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    let s = session.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || s.done_unmarked())
        .await
        .map_err(|e| e.to_string())?;
    if !matches!(outcome, FinishOutcome::Failed(_)) {
        // A shortcut's pick closes the editor itself, after grabbing it.
        run_pending(&app, session, true);
    }
    Ok(outcome)
}

/// After a finish: what a shortcut or a card asked for meanwhile (the picker, or a file to open).
/// `editor`: the finished editor is still open; it closes here, or after the pick's grab.
fn run_pending(app: &AppHandle, session: Arc<Session>, editor: bool) {
    match session.take_pending() {
        Some(Pending::Pick(mode)) => {
            let app = app.clone();
            // In the mode of the shortcut that asked for the finish.
            std::thread::spawn(move || start(&app, &session, Instant::now(), mode, editor));
        }
        pending => {
            if editor {
                close_editor(app);
            }
            if let Some(Pending::Open { path, beside }) = pending {
                open_image(app, path, beside);
            }
        }
    }
}

/// The editor's Esc: the capture is deleted and the clipboard put back.
#[tauri::command]
pub fn screenshot_discard(app: AppHandle) {
    discard_editor(&app);
}

/// The colour and size the editor's marks last had: the next screenshot starts with them.
#[tauri::command]
pub async fn set_screenshot_mark_style(
    app: AppHandle,
    color: String,
    size: String,
) -> Result<(), String> {
    let session = session_state(&app).ok_or_else(|| t("error-screenshots-unavailable", &[]))?;
    session
        .settings()
        .set_mark_style(color, size)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_of_a_file_that_has_gone_says_so_on_the_card() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone.png");
        assert_eq!(edit_precheck(&gone), Err(t("card-capture-gone", &[])));
        std::fs::write(&gone, b"x").unwrap();
        assert_eq!(edit_precheck(&gone), Ok(()));
    }

    #[test]
    fn the_editor_is_titled_by_its_source() {
        assert_eq!(editor_title(None), t("window-screenshot-editor", &[]));
        let phone = editor_title(Some(None));
        assert_eq!(
            phone,
            t(
                "window-photo-from-phone",
                &[("device", t("card-device-fallback", &[]).into())]
            )
        );
        assert!(phone.contains(&t("card-device-fallback", &[])), "{phone}");
        assert_ne!(phone, editor_title(None));
        // A phone with a name is titled by it.
        let named = editor_title(Some(Some("iPhone")));
        assert_eq!(
            named,
            t("window-photo-from-phone", &[("device", "iPhone".into())])
        );
        assert!(named.contains("iPhone") && !named.contains(&t("card-device-fallback", &[])));
    }

    #[test]
    fn a_forwarded_key_carries_alt() {
        let p = KeyPayload { key: "Enter".into(), alt: true };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::json!({"key": "Enter", "alt": true})
        );
    }

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// A second display: F with the keyboard in the main display's overlay and the mouse on the
    /// other goes to the other (the hands-on test took the main one).
    #[test]
    fn a_key_goes_to_the_overlay_under_the_mouse() {
        let main = r(0., 0., 1680., 1050.);
        let above = r(-671., -1440., 3440., 1440.);
        let displays = [(1, main), (2, above)];
        let at = |x: f64, y: f64| Some(crate::screenshot::Point { x, y });
        assert_eq!(key_target(&displays, at(1000., -700.), 1), Some(2));
        assert_eq!(key_target(&displays, at(800., 500.), 2), Some(1));
        // Already there, off every display, or no mouse: the asking overlay acts.
        assert_eq!(key_target(&displays, at(800., 500.), 1), None);
        assert_eq!(key_target(&displays, at(5000., 5000.), 1), None);
        assert_eq!(key_target(&displays, None, 1), None);
    }

    /// Linux: F in the first display's overlay with the pointer on the second takes the second
    /// (the VM's two-display run recorded the first).
    #[test]
    fn a_linux_key_goes_to_the_shown_overlay_under_the_pointer() {
        let shown = |d: u32| d == 1 || d == 2;
        assert_eq!(key_receiver(1, Some(2), shown), 2);
        assert_eq!(key_receiver(2, Some(1), shown), 1);
        // Already there, no overlay under the pointer, or that one isn't shown: the own one.
        assert_eq!(key_receiver(1, Some(1), shown), 1);
        assert_eq!(key_receiver(1, None, shown), 1);
        assert_eq!(key_receiver(1, Some(3), shown), 1);
    }

    /// Take Screenshot and Record Screen in the tray wait out the menu's fade on Linux (the VM's
    /// Record Screen showed the menu in the picker's image).
    #[test]
    fn menu_items_wait_for_the_menu_to_fade_on_linux() {
        let want = if cfg!(target_os = "linux") { 500 } else { 0 };
        assert_eq!(menu_fade().as_millis(), want);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn overlays_reach_past_their_display_except_toward_another_display() {
        let e = OVERLAY_EDGE_PT;
        let main = r(0., 0., 1512., 982.);
        // Alone: every side, the menu bar's top edge included.
        let alone = overlay_margin(main, &[main]);
        assert_eq!(
            alone,
            Margin {
                left: e,
                top: e,
                right: e,
                bottom: e,
            }
        );
        assert_eq!(
            overlay_window_frame(main, alone),
            r(-e, -e, 1512. + 2. * e, 982. + 2. * e)
        );
        // A second display to the right, lower down, and one above: those sides stay put.
        let right = r(1512., 200., 1920., 1080.);
        let above = r(0., -1080., 1920., 1080.);
        let all = [main, right, above];
        assert_eq!(
            overlay_margin(main, &all),
            Margin {
                left: e,
                top: 0.,
                right: 0.,
                bottom: e,
            }
        );
        assert_eq!(
            overlay_margin(right, &all),
            Margin {
                left: 0.,
                top: e,
                right: e,
                bottom: e,
            }
        );
        // Diagonal neighbours (corner to corner) share no side.
        let corner = r(1512., 982., 800., 600.);
        assert_eq!(overlay_margin(corner, &[main, corner]).top, e);
        assert_eq!(overlay_margin(corner, &[main, corner]).left, e);
    }

    #[test]
    fn frozen_urls_carry_the_display_or_the_capture() {
        assert_eq!(
            frozen_image(&image_url(69733378, 3)),
            Some(FrozenImage::Display(69733378))
        );
        assert_eq!(
            frozen_image("frozen://69733378?s=3"),
            Some(FrozenImage::Display(69733378))
        );
        // As WebView2 (Windows) asks for them.
        assert_eq!(
            frozen_image("http://frozen.localhost/2?s=3"),
            Some(FrozenImage::Display(2))
        );
        assert_eq!(
            frozen_image("http://frozen.localhost/capture"),
            Some(FrozenImage::Capture)
        );
        assert_eq!(frozen_image("http://tauri.localhost/capture"), None);
        assert_eq!(frozen_image("http://frozen.localhost.evil/2"), None);
        assert_eq!(
            frozen_image(crate::screenshot::session::CAPTURE_URL),
            Some(FrozenImage::Capture)
        );
        // How Windows hands the request to the handler.
        assert_eq!(
            frozen_image("frozen://localhost/1"),
            Some(FrozenImage::Display(1))
        );
        assert_eq!(
            frozen_image("frozen://localhost/capture"),
            Some(FrozenImage::Capture)
        );
        assert_eq!(frozen_image("frozen://localhost/"), None);
        assert_eq!(frozen_image("https://1/"), None);
    }

    #[test]
    fn frozen_images_are_shared_with_our_pages_only() {
        assert_eq!(
            cors_origin("tauri://localhost", None),
            Some("tauri://localhost")
        );
        assert_eq!(
            cors_origin("http://tauri.localhost", None),
            Some("http://tauri.localhost")
        );
        let dev = Some("http://localhost:1420");
        assert_eq!(
            cors_origin("http://localhost:1420", dev),
            Some("http://localhost:1420")
        );
        // Without a dev server (release builds) it is not ours.
        assert_eq!(cors_origin("http://localhost:1420", None), None);
        assert_eq!(cors_origin("http://localhost:1421", dev), None);
        assert_eq!(cors_origin("https://example.com", dev), None);
        assert_eq!(cors_origin("null", dev), None);
        assert_eq!(cors_origin("tauri://localhost.example.com", None), None);
    }

    #[test]
    fn overlay_labels_carry_the_display() {
        assert_eq!(label(7), "picker-7");
        assert_eq!(display_of_label(&label(69733378)), Some(69733378));
        assert_eq!(display_of_label("settings"), None);
        assert_eq!(display_of_label(&next_editor_label()), None);
        assert_eq!(display_of_label("picker-"), None);
        assert_eq!(display_of_label("picker-x"), None);
    }

    #[test]
    fn every_editor_window_gets_its_own_label() {
        // A closed editor is destroyed only later, and its label stays taken until then.
        let (a, b) = (next_editor_label(), next_editor_label());
        assert_ne!(a, b);
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let windows: Vec<&str> = caps["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap())
            .collect();
        for l in [&a, &b] {
            assert!(l.starts_with("screenshot-editor-"), "{l}");
            assert!(
                windows.iter().any(|w| w
                    .strip_suffix('*')
                    .map_or(*w == l.as_str(), |p| l.starts_with(p))),
                "{l} has no capability in {windows:?}"
            );
        }
    }

    #[test]
    fn the_toolbar_shows_under_the_mouse_or_on_the_main_display() {
        let displays = [(1, r(0., 0., 1512., 982.)), (2, r(1512., 0., 1920., 1080.))];
        let at = |x, y| Some(super::super::Point { x, y });
        assert_eq!(toolbar_display(&displays, at(2000., 500.)), Some(2));
        assert_eq!(toolbar_display(&displays, at(10., 10.)), Some(1));
        // The mouse can't be read, or is on no display: the main one (listed first).
        assert_eq!(toolbar_display(&displays, None), Some(1));
        assert_eq!(toolbar_display(&displays, at(-50., -50.)), Some(1));
        assert_eq!(toolbar_display(&[], None), None);
    }

    #[test]
    fn mode_payload_and_mode_from_the_page() {
        let v = serde_json::to_value(ModePayload {
            session: 4,
            mode: PickerMode::Video,
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({ "session": 4, "mode": "video" }));
        let m: PickerMode = serde_json::from_value(serde_json::json!("photo")).unwrap();
        assert_eq!(m, PickerMode::Photo);
    }

    #[test]
    fn an_open_before_setup_is_held_until_setup() {
        let held = LaunchOpen::default();
        assert_eq!(held.take(), None);
        held.hold(std::path::PathBuf::from("/a.png"), true);
        // Only the newest is kept, as Open With opens one image.
        held.hold(std::path::PathBuf::from("/b.png"), true);
        assert_eq!(
            held.take(),
            Some((std::path::PathBuf::from("/b.png"), true))
        );
        assert_eq!(held.take(), None);
    }

    /// A display connected after launch: its overlay's page loads after the show went out, and
    /// asks for it. It gets the session's show with its image and mode, and nothing once over.
    #[test]
    fn a_late_page_gets_what_its_overlay_shows() {
        let show = |session: u64, image: Option<&str>, mouse: Option<bool>| ShowPayload {
            display: 2,
            session,
            frame: r(-671., -1440., 3440., 1440.),
            image: image.map(str::to_string),
            margin: None,
            mode: PickerMode::Video,
            video: true,
            mouse,
            dock: mouse.map(|_| 0.),
            shortcuts: None,
        };
        let mut shown = Shown::default();
        assert_eq!(shown.current(2), None);
        assert!(!shown.video());
        shown.remember(&show(5, None, Some(true)));
        // The Mic button's meter follows Video mode.
        assert!(shown.video());
        shown.remember(&show(5, Some("frozen://2?s=5"), None));
        shown.set_mode(5, PickerMode::Photo);
        assert!(!shown.video());
        let now = shown.current(2).unwrap();
        assert_eq!(now.image.as_deref(), Some("frozen://2?s=5"));
        assert_eq!(now.mouse, Some(true));
        assert_eq!(now.dock, Some(0.));
        assert_eq!(now.mode, PickerMode::Photo);
        // An image read before a switch doesn't undo it.
        let mut late = show(5, Some("frozen://2?s=5"), None);
        late.mode = PickerMode::Video;
        shown.remember(&late);
        assert_eq!(shown.current(2).unwrap().mode, PickerMode::Photo);
        // An older session's late image changes nothing.
        shown.remember(&show(4, Some("frozen://2?s=4"), None));
        assert_eq!(shown.current(2).unwrap().session, 5);
        // Over: nothing to show, and a late image for it isn't kept.
        shown.set_mode(5, PickerMode::Video);
        assert!(shown.video());
        shown.close(5);
        assert!(!shown.video());
        assert_eq!(shown.current(2), None);
        shown.remember(&show(5, Some("frozen://2?s=5"), None));
        assert_eq!(shown.current(2), None);
        // The next session replaces it.
        shown.remember(&show(6, None, Some(false)));
        assert_eq!(shown.current(2).unwrap().session, 6);
    }

    #[test]
    fn payloads_carry_the_session() {
        let show = ShowPayload {
            display: 1,
            session: 3,
            frame: r(0., 0., 1., 1.),
            image: None,
            margin: Some(Margin {
                left: 8.,
                top: 8.,
                right: 0.,
                bottom: 8.,
            }),
            mode: PickerMode::Video,
            video: true,
            mouse: Some(true),
            dock: Some(70.),
            shortcuts: Some(PickerShortcuts {
                photo: "CmdOrCtrl+Shift+1".into(),
                video: "CmdOrCtrl+Shift+2".into(),
            }),
        };
        let v = serde_json::to_value(&show).unwrap();
        assert_eq!(
            (v["display"].as_u64(), v["session"].as_u64()),
            (Some(1), Some(3))
        );
        // The record shortcut opens it in Video mode.
        assert_eq!(
            (v["mode"].as_str(), v["video"].as_bool()),
            (Some("video"), Some(true))
        );
        // The overlay under the mouse shows the toolbar before the mouse moves.
        assert_eq!(v["mouse"], true);
        // The toolbar sits above the Dock.
        assert_eq!(v["dock"], 70.);
        // Each mode's segment shows its global shortcut, as Settings has it.
        assert_eq!(
            v["shortcuts"],
            serde_json::json!({ "photo": "CmdOrCtrl+Shift+1", "video": "CmdOrCtrl+Shift+2" })
        );
        assert_eq!(
            v["margin"],
            serde_json::json!({ "left": 8., "top": 8., "right": 0., "bottom": 8. })
        );
        let v = serde_json::to_value(HidePayload {
            display: 1,
            session: 3,
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({ "display": 1, "session": 3 }));
    }

    #[test]
    fn the_default_shortcut_parses() {
        use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};
        let s: Shortcut = crate::screenshot::settings::DEFAULT_SHORTCUT
            .parse()
            .unwrap();
        assert_eq!(
            s,
            // ⌘⇧1 on the Mac, Alt+Shift+1 on Windows and Linux.
            Shortcut::new(
                Some(if cfg!(target_os = "macos") {
                    Modifiers::SUPER | Modifiers::SHIFT
                } else {
                    Modifiers::ALT | Modifiers::SHIFT
                }),
                Code::Digit1
            )
        );
    }
}
