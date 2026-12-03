//! Tauri glue for the screenshot picker: the ⌘⇧2 shortcut, one overlay window per display,
//! the `frozen://` image scheme, and the overlay's commands.
//!
//! On ⌘⇧2 the overlays show at once (transparent, capturing the mouse) while the grab runs
//! on a background thread; ScreenCaptureKit leaves our own windows out of the image. When the
//! frozen state is ready each overlay gets `picker:show` with its display's image. A hover or
//! a pick that arrives before then waits for it.
//!
//! [`Picker`] holds the session and is free of Tauri, so it is tested with fakes.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::picker::{self, Gesture};
use super::{CapturePermission, Frozen, Point, Rect, ScreenGrabber, ScreenshotClipboard};
use crate::delivery::LatestCapture;
use crate::store::{CaptureKind, CaptureRecord, Origin, SaveMeta, Store};

/// Rust → overlay: show this display's overlay, with its frozen image once it is ready.
pub const SHOW_EVENT: &str = "picker:show";
/// Rust → overlay: the session is over and the overlay hidden; drop its image.
pub const HIDE_EVENT: &str = "picker:hide";
/// The custom scheme serving the frozen display images: `frozen://<display id>?s=<session>`.
pub const SCHEME: &str = "frozen";
const LABEL_PREFIX: &str = "picker-";
/// How long a hover or a pick waits for the frozen state. The grab gives up by itself after
/// two of ScreenCaptureKit's 3 s timeouts.
const FROZEN_WAIT: Duration = Duration::from_secs(7);

/// The overlay window's label for a display.
pub fn label(display: u32) -> String {
    format!("{LABEL_PREFIX}{display}")
}

/// The URL the overlay loads its frozen image from; the session number defeats caching.
pub fn image_url(display: u32, session: u64) -> String {
    format!("{SCHEME}://{display}?s={session}")
}

/// The display id in a `frozen://<display id>…` URL.
pub fn display_from_uri(uri: &str) -> Option<u32> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != SCHEME {
        return None;
    }
    url.host_str()?.parse().ok()
}

/// An overlay-local point (the display's top-left is 0, 0) in global points.
pub fn to_global(frame: &Rect, x: f64, y: f64) -> Point {
    Point {
        x: frame.x + x,
        y: frame.y + y,
    }
}

/// A global rect in overlay-local points.
pub fn to_local(frame: &Rect, r: Rect) -> Rect {
    Rect {
        x: r.x - frame.x,
        y: r.y - frame.y,
        ..r
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GestureKind {
    Click,
    Drag,
    Enter,
}

/// What the overlay reports, in overlay-local points.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct GestureDto {
    pub kind: GestureKind,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub x2: Option<f64>,
    #[serde(default)]
    pub y2: Option<f64>,
}

/// The overlay's gesture in global points. A drag is classified again by the same threshold,
/// so a too-short "drag" is a click; a drag without an end point is `None`.
pub fn to_gesture(dto: &GestureDto, frame: &Rect) -> Option<Gesture> {
    let p = to_global(frame, dto.x, dto.y);
    Some(match dto.kind {
        GestureKind::Click => Gesture::Click(p),
        GestureKind::Enter => Gesture::Enter(p),
        GestureKind::Drag => picker::classify(p, to_global(frame, dto.x2?, dto.y2?)),
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShowPayload {
    pub display: u32,
    /// The overlay ignores events of an older or closed session.
    pub session: u64,
    pub frame: Rect,
    /// `None` while the grab runs: the overlay stays transparent.
    pub image: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HidePayload {
    pub display: u32,
    pub session: u64,
}

/// What a press of the shortcut did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A new session opened.
    Started(u64),
    /// A session was open: the press cancelled it (an escape hatch when Esc can't reach it).
    Cancelled(u64),
}

/// A capture's PNG: fast compression, adaptive filtering for a smaller file.
pub fn encode_png(img: &image::RgbaImage) -> anyhow::Result<Vec<u8>> {
    encode_with(img, image::codecs::png::FilterType::Adaptive)
}

/// A frozen display's PNG for the overlay, where only speed counts: the Sub filter is about
/// twice as fast as adaptive (5K, release: ~7 ms for a typical screen, ~45 ms for noise).
pub fn encode_frozen_png(img: &image::RgbaImage) -> anyhow::Result<Vec<u8>> {
    encode_with(img, image::codecs::png::FilterType::Sub)
}

fn encode_with(
    img: &image::RgbaImage,
    filter: image::codecs::png::FilterType,
) -> anyhow::Result<Vec<u8>> {
    Ok(png_fast::encode_rgba(
        img.as_raw(),
        img.width(),
        img.height(),
        filter,
    )?)
}

pub struct PickerDeps {
    pub grabber: Arc<dyn ScreenGrabber>,
    pub clipboard: Arc<dyn ScreenshotClipboard>,
    pub store: Arc<Store>,
    pub latest: Arc<LatestCapture>,
}

#[derive(Default)]
struct Session {
    id: u64,
    active: bool,
    /// The overlays' displays: their frames turn overlay-local points into global ones.
    displays: Vec<(u32, Rect)>,
    /// `None` while the grab runs.
    frozen: Option<Arc<Frozen>>,
    pngs: HashMap<u32, Arc<Vec<u8>>>,
}

/// One picker session at a time: begun by ⌘⇧2, ended by a pick or a cancel.
pub struct Picker {
    deps: PickerDeps,
    own_pid: i32,
    session: Mutex<Session>,
    changed: Condvar,
}

impl Picker {
    pub fn new(deps: PickerDeps, own_pid: i32) -> Picker {
        Picker {
            deps,
            own_pid,
            session: Mutex::new(Session::default()),
            changed: Condvar::new(),
        }
    }

    pub fn grabber(&self) -> &Arc<dyn ScreenGrabber> {
        &self.deps.grabber
    }

    /// Opens a session over `displays`; `None` while one is already open.
    pub fn begin(&self, displays: Vec<(u32, Rect)>) -> Option<u64> {
        let mut s = self.session.lock().unwrap();
        if s.active {
            return None;
        }
        let id = s.id + 1;
        *s = Session {
            id,
            active: true,
            displays,
            ..Session::default()
        };
        Some(id)
    }

    /// The shortcut: opens a session, or cancels the open one.
    pub fn press(&self, displays: Vec<(u32, Rect)>) -> Press {
        if let Some(id) = self.begin(displays) {
            return Press::Started(id);
        }
        let id = self.session_id();
        self.cancel();
        Press::Cancelled(id)
    }

    /// The newest session's id (open or not); 0 before the first.
    pub fn session_id(&self) -> u64 {
        self.session.lock().unwrap().id
    }

    /// The grab of session `id` finished. `Ok(Some)` when it is still the open session,
    /// `Ok(None)` when that session already ended, `Err` when the grab failed (the session ends).
    pub fn frozen_ready(
        &self,
        id: u64,
        result: anyhow::Result<Frozen>,
    ) -> Result<Option<Arc<Frozen>>, String> {
        let mut s = self.session.lock().unwrap();
        if !s.active || s.id != id {
            return Ok(None);
        }
        let out = match result {
            Ok(frozen) => {
                let frozen = Arc::new(frozen);
                s.frozen = Some(frozen.clone());
                Ok(Some(frozen))
            }
            Err(e) => {
                s.active = false;
                Err(format!("{e:#}"))
            }
        };
        self.changed.notify_all();
        out
    }

    /// Keeps a display's encoded frozen image for the `frozen://` scheme.
    pub fn set_png(&self, id: u64, display: u32, png: Vec<u8>) -> bool {
        let mut s = self.session.lock().unwrap();
        if !s.active || s.id != id {
            return false;
        }
        s.pngs.insert(display, Arc::new(png));
        true
    }

    pub fn png(&self, display: u32) -> Option<Arc<Vec<u8>>> {
        self.session.lock().unwrap().pngs.get(&display).cloned()
    }

    pub fn is_active(&self) -> bool {
        self.session.lock().unwrap().active
    }

    /// Whether session `id` is still the open one.
    pub fn is_open(&self, id: u64) -> bool {
        let s = self.session.lock().unwrap();
        s.active && s.id == id
    }

    /// The open session's display frame and frozen state, waiting (bounded) for the grab.
    fn wait_frozen(&self, display: u32) -> anyhow::Result<(u64, Rect, Arc<Frozen>)> {
        let s = self.session.lock().unwrap();
        let (s, _) = self
            .changed
            .wait_timeout_while(s, FROZEN_WAIT, |s| s.active && s.frozen.is_none())
            .unwrap();
        anyhow::ensure!(s.active, "no picker is open");
        let frozen = s
            .frozen
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the screen grab took too long"))?;
        let frame = s
            .displays
            .iter()
            .find(|(id, _)| *id == display)
            .map(|(_, f)| *f)
            .ok_or_else(|| anyhow::anyhow!("display {display} has no overlay"))?;
        Ok((s.id, frame, frozen))
    }

    /// The window under an overlay-local point, clipped to that display, in overlay-local points.
    pub fn hover(&self, display: u32, x: f64, y: f64) -> Option<Rect> {
        let (_, frame, frozen) = self.wait_frozen(display).ok()?;
        let p = to_global(&frame, x, y);
        let w = picker::window_at(&frozen.windows, p, self.own_pid)?;
        w.frame.intersect(&frame).map(|r| to_local(&frame, r))
    }

    /// Ends the session without capturing anything.
    pub fn cancel(&self) {
        let mut s = self.session.lock().unwrap();
        s.active = false;
        s.frozen = None;
        s.pngs.clear();
        self.changed.notify_all();
    }

    /// Ends the session with the owner's pick: crop, PNG, store, clipboard, latest capture.
    /// `Ok(None)` when the gesture picks nothing (off every display). Enter takes the display
    /// under `mouse` (the pointer now) when known: the overlay's last point may be on another
    /// display than the one the pointer has moved to.
    pub fn finish(
        &self,
        display: u32,
        dto: GestureDto,
        mouse: Option<Point>,
    ) -> anyhow::Result<Option<CaptureRecord>> {
        let waited = self.wait_frozen(display);
        self.cancel();
        let (_, frame, frozen) = waited?;
        let gesture = match (dto.kind, mouse) {
            (GestureKind::Enter, Some(p)) => Some(Gesture::Enter(p)),
            _ => to_gesture(&dto, &frame),
        };
        let Some(gesture) = gesture else {
            return Ok(None);
        };
        let Some(sel) = picker::resolve(&gesture, &frozen.displays, &frozen.windows, self.own_pid)
        else {
            return Ok(None);
        };
        let Some(img) = picker::crop(&frozen, &sel) else {
            return Ok(None);
        };
        drop(frozen);
        let png = encode_png(&img)?;
        let rec = self
            .deps
            .store
            .save_bytes(
                SaveMeta {
                    request_id: None,
                    kind: CaptureKind::Screenshot,
                    mime: "image/png".into(),
                    original_name: "Screenshot.png".into(),
                    prompt: None,
                    origin: Origin::Owner,
                },
                &png,
            )
            .map_err(|e| anyhow::anyhow!("saving the screenshot: {e:?}"))?;
        self.deps.clipboard.write_png(&png)?;
        self.deps.latest.set(rec.clone());
        Ok(Some(rec))
    }
}

// ---------------------------------------------------------------------------------------------
// Tauri side: windows, events, scheme, commands, shortcut.

use tauri::{AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindowBuilder};

fn ms(since: Instant) -> u128 {
    since.elapsed().as_millis()
}

fn picker_state(app: &AppHandle) -> Option<Arc<Picker>> {
    app.try_state::<Arc<Picker>>().map(|s| s.inner().clone())
}

/// Builds the picker on macOS 14+: the overlays (hidden), the shortcut from the screenshot
/// settings, and a ScreenCaptureKit warm-up when permission is already granted. Never prompts.
/// Call from `setup` (main thread).
pub fn setup(app: &AppHandle, deps: PickerDeps, shortcut: &str) {
    if !super::supported() {
        return;
    }
    let granted = deps.grabber.permission() == CapturePermission::Granted;
    app.manage(Arc::new(Picker::new(deps, std::process::id() as i32)));
    if granted {
        std::thread::spawn(super::warm_up);
    }
    ensure_overlays(app, &super::display_frames());
    #[cfg(target_os = "macos")]
    if let Err(e) = register_shortcut(app, shortcut) {
        eprintln!("screenshot: could not register {shortcut}: {e}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = shortcut;
}

#[cfg(target_os = "macos")]
fn register_shortcut(app: &AppHandle, accelerator: &str) -> anyhow::Result<()> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    let shortcut: Shortcut = accelerator.parse()?;
    app.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    on_shortcut(app);
                }
            })
            .build(),
    )?;
    app.global_shortcut().register(shortcut)?;
    Ok(())
}

fn build_overlay(
    app: &AppHandle,
    display: u32,
    frame: Rect,
) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(
        app,
        label(display),
        WebviewUrl::App(format!("index.html?display={display}#picker").into()),
    )
    .title("SnapToCursor Screenshot")
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .visible_on_all_workspaces(true)
    .accept_first_mouse(true)
    .focused(false)
    .visible(false)
    .position(frame.x, frame.y)
    .inner_size(frame.w, frame.h)
    .build()
}

/// One overlay per display: builds the missing ones and closes those of displays that are
/// gone. Main thread only.
fn ensure_overlays(app: &AppHandle, displays: &[(u32, Rect)]) {
    for (l, w) in app.webview_windows() {
        let gone = l
            .strip_prefix(LABEL_PREFIX)
            .and_then(|id| id.parse::<u32>().ok())
            .is_some_and(|id| !displays.iter().any(|(d, _)| *d == id));
        if gone {
            let _ = w.destroy();
        }
    }
    for &(id, frame) in displays {
        if app.get_webview_window(&label(id)).is_none() {
            if let Err(e) = build_overlay(app, id, frame) {
                eprintln!("screenshot: could not build the overlay for display {id}: {e}");
            }
        }
    }
}

fn emit_show(app: &AppHandle, payload: ShowPayload) {
    let target = EventTarget::webview_window(label(payload.display));
    let _ = app.emit_to(target, SHOW_EVENT, payload);
}

/// ⌘⇧2: show the overlays now and grab the screen meanwhile.
fn on_shortcut(app: &AppHandle) {
    let pressed = Instant::now();
    let Some(picker) = picker_state(app) else {
        return;
    };
    if picker.grabber().permission() != CapturePermission::Granted {
        // Task 5 explains this to the owner; for now only the system prompt.
        let grabber = picker.grabber().clone();
        std::thread::spawn(move || grabber.request_permission());
        return;
    }
    let displays = super::display_frames();
    let session = match picker.press(displays.clone()) {
        Press::Started(id) => id,
        Press::Cancelled(id) => {
            eprintln!("screenshot: ⌘⇧2 again cancelled session {id}");
            hide_overlays(app, id);
            return;
        }
    };
    {
        let (app, picker) = (app.clone(), picker.clone());
        std::thread::spawn(move || grab_and_publish(&app, &picker, session, pressed));
    }
    let shown = app.clone();
    let _ = app.run_on_main_thread(move || {
        // A grab that already failed has ended the session: show nothing.
        if picker.is_open(session) {
            show_overlays(&shown, &displays, session, pressed);
        }
    });
}

fn show_overlays(app: &AppHandle, displays: &[(u32, Rect)], session: u64, pressed: Instant) {
    ensure_overlays(app, displays);
    let mouse = super::mouse_location();
    let mut key = None;
    for &(id, frame) in displays {
        let Some(w) = app.get_webview_window(&label(id)) else {
            continue;
        };
        #[cfg(target_os = "macos")]
        if let Ok(ns) = w.ns_window() {
            // SAFETY: the NSWindow of a live window, on the main thread.
            unsafe { super::macos_overlay::configure(ns, frame) };
        }
        emit_show(
            app,
            ShowPayload {
                display: id,
                session,
                frame,
                image: None,
            },
        );
        let _ = w.show();
        if key.is_none() || mouse.is_some_and(|p| frame.contains(p)) {
            key = Some(w);
        }
    }
    // The overlay under the mouse takes the keyboard (Esc, Enter).
    if let Some(w) = key {
        let _ = w.set_focus();
    }
    eprintln!("screenshot: shortcut→overlay visible {} ms", ms(pressed));
}

fn grab_and_publish(app: &AppHandle, picker: &Picker, session: u64, pressed: Instant) {
    let frozen = match picker.frozen_ready(session, picker.grabber().grab()) {
        Ok(Some(f)) => f,
        Ok(None) => return,
        Err(e) => {
            eprintln!("screenshot: grab failed: {e}");
            hide_overlays(app, session);
            return;
        }
    };
    eprintln!("screenshot: shortcut→frozen ready {} ms", ms(pressed));
    // Encode the displays side by side; each overlay gets its image as soon as it is ready.
    std::thread::scope(|scope| {
        for d in &frozen.displays {
            scope.spawn(move || {
                let started = Instant::now();
                match encode_frozen_png(&d.image) {
                    Ok(png) => {
                        eprintln!(
                            "screenshot: encode display {} ({}x{}) {} ms",
                            d.id,
                            d.image.width(),
                            d.image.height(),
                            ms(started)
                        );
                        if picker.set_png(session, d.id, png) {
                            emit_show(
                                app,
                                ShowPayload {
                                    display: d.id,
                                    session,
                                    frame: d.frame,
                                    image: Some(image_url(d.id, session)),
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
}

/// Hides every overlay, tells it session `session` is over (it drops the image, and ignores a
/// late one), and hands the keyboard back to the previous app unless a SnapToCursor window is open.
fn hide_overlays(app: &AppHandle, session: u64) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let mut other_open = false;
        for (l, w) in handle.webview_windows() {
            match l
                .strip_prefix(LABEL_PREFIX)
                .and_then(|id| id.parse::<u32>().ok())
            {
                Some(display) => {
                    let _ = w.hide();
                    let _ = handle.emit_to(
                        EventTarget::webview_window(label(display)),
                        HIDE_EVENT,
                        HidePayload { display, session },
                    );
                }
                None => other_open |= w.is_visible().unwrap_or(false),
            }
        }
        #[cfg(target_os = "macos")]
        if !other_open {
            super::macos_overlay::hide_app();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = other_open;
    });
}

/// Serves `frozen://<display id>`: the open session's PNG of that display.
pub fn serve_frozen(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let png = display_from_uri(&request.uri().to_string())
        .and_then(|d| picker_state(ctx.app_handle())?.png(d));
    let builder = tauri::http::Response::builder().header("Cache-Control", "no-store");
    let response = match png {
        Some(png) => builder
            .status(200)
            .header("Content-Type", "image/png")
            .body(png.to_vec()),
        None => builder.status(404).body(Vec::new()),
    };
    if let Ok(r) = response {
        responder.respond(r);
    }
}

/// The window under the mouse, in overlay-local points, while the picker is open.
#[tauri::command]
pub async fn picker_hover(app: AppHandle, display: u32, x: f64, y: f64) -> Option<Rect> {
    let picker = picker_state(&app)?;
    tauri::async_runtime::spawn_blocking(move || picker.hover(display, x, y))
        .await
        .ok()
        .flatten()
}

/// The owner picked: hide the overlays now, then crop, store and copy.
#[tauri::command]
pub async fn picker_finish(
    app: AppHandle,
    display: u32,
    gesture: GestureDto,
) -> Result<(), String> {
    let up = Instant::now();
    let picker = picker_state(&app).ok_or("screenshots are not available")?;
    hide_overlays(&app, picker.session_id());
    let mouse = super::mouse_location();
    let result =
        tauri::async_runtime::spawn_blocking(move || picker.finish(display, gesture, mouse))
            .await
            .map_err(|e| e.to_string())?;
    match result {
        Ok(Some(_)) => {
            eprintln!("screenshot: mouse up→clipboard {} ms", ms(up));
            Ok(())
        }
        Ok(None) => {
            eprintln!("screenshot: nothing picked");
            Ok(())
        }
        Err(e) => {
            eprintln!("screenshot: pick failed: {e:#}");
            Err(format!("{e:#}"))
        }
    }
}

/// Esc: nothing is captured and the clipboard is untouched.
#[tauri::command]
pub fn picker_cancel(app: AppHandle) {
    if let Some(picker) = picker_state(&app) {
        picker.cancel();
        hide_overlays(&app, picker.session_id());
    }
}

/// A timing line from the overlay (frame times while styles are being compared), printed next to
/// the other `screenshot:` timings.
#[tauri::command]
pub fn picker_log(line: String) {
    let line: String = line.chars().take(200).collect();
    eprintln!("screenshot: overlay {line}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenshot::{ClipboardSnapshot, DisplayShot, WindowInfo};

    const OWN: i32 = 100;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn dto(kind: GestureKind, x: f64, y: f64, end: Option<(f64, f64)>) -> GestureDto {
        GestureDto {
            kind,
            x,
            y,
            x2: end.map(|e| e.0),
            y2: end.map(|e| e.1),
        }
    }

    #[test]
    fn local_and_global_points_convert_both_ways() {
        let frame = r(-1920., -200., 1920., 1080.);
        assert_eq!(
            to_global(&frame, 20., 30.),
            Point {
                x: -1900.,
                y: -170.
            }
        );
        assert_eq!(
            to_local(&frame, r(-1900., -170., 50., 60.)),
            r(20., 30., 50., 60.)
        );
    }

    #[test]
    fn gesture_dto_adds_the_frame_origin() {
        let frame = r(1512., 0., 1920., 1080.);
        let p = |x, y| Point { x, y };
        assert_eq!(
            to_gesture(&dto(GestureKind::Click, 5., 6., None), &frame),
            Some(Gesture::Click(p(1517., 6.)))
        );
        assert_eq!(
            to_gesture(&dto(GestureKind::Enter, 5., 6., None), &frame),
            Some(Gesture::Enter(p(1517., 6.)))
        );
        assert_eq!(
            to_gesture(&dto(GestureKind::Drag, 10., 20., Some((110., 70.))), &frame),
            Some(Gesture::Drag(p(1522., 20.), p(1622., 70.)))
        );
    }

    #[test]
    fn short_drag_is_a_click_and_a_drag_needs_an_end() {
        let frame = r(0., 0., 100., 100.);
        assert_eq!(
            to_gesture(&dto(GestureKind::Drag, 10., 10., Some((12., 11.))), &frame),
            Some(Gesture::Click(Point { x: 12., y: 11. }))
        );
        assert_eq!(
            to_gesture(&dto(GestureKind::Drag, 10., 10., None), &frame),
            None
        );
    }

    #[test]
    fn gesture_dto_parses_the_overlays_json() {
        let g: GestureDto =
            serde_json::from_str(r#"{"kind":"drag","x":1,"y":2,"x2":3,"y2":4}"#).unwrap();
        assert_eq!(g, dto(GestureKind::Drag, 1., 2., Some((3., 4.))));
        let g: GestureDto = serde_json::from_str(r#"{"kind":"enter","x":1,"y":2}"#).unwrap();
        assert_eq!(g, dto(GestureKind::Enter, 1., 2., None));
    }

    #[test]
    fn frozen_urls_carry_the_display() {
        assert_eq!(image_url(69733378, 3), "frozen://69733378?s=3");
        assert_eq!(display_from_uri("frozen://69733378?s=3"), Some(69733378));
        assert_eq!(display_from_uri("frozen://localhost/1"), None);
        assert_eq!(display_from_uri("https://1/"), None);
        assert_eq!(label(7), "picker-7");
    }

    // --- Picker sessions, with a fake grabber and clipboard ---------------------------------

    /// One 100×50 pt display at (-100, 0), scale 2, red; a window at (-90, 10, 30, 20).
    fn frozen() -> Frozen {
        let mut image = image::RgbaImage::from_pixel(200, 100, image::Rgba([255, 0, 0, 255]));
        image.put_pixel(20, 20, image::Rgba([0, 0, 255, 255]));
        Frozen {
            displays: vec![DisplayShot {
                id: 1,
                frame: r(-100., 0., 100., 50.),
                scale: 2.,
                image,
            }],
            windows: vec![
                WindowInfo {
                    id: 9,
                    frame: r(-100., 0., 100., 50.),
                    pid: OWN,
                    app: "SnapToCursor".into(),
                    title: String::new(),
                    layer: 0,
                },
                WindowInfo {
                    id: 5,
                    frame: r(-90., 10., 30., 20.),
                    pid: 7,
                    app: "Safari".into(),
                    title: String::new(),
                    layer: 0,
                },
            ],
        }
    }

    struct NoGrab;
    impl ScreenGrabber for NoGrab {
        fn permission(&self) -> CapturePermission {
            CapturePermission::Granted
        }
        fn request_permission(&self) {}
        fn grab(&self) -> anyhow::Result<Frozen> {
            Ok(frozen())
        }
    }

    #[derive(Default)]
    struct FakeClipboard(Mutex<Vec<Vec<u8>>>);
    impl ScreenshotClipboard for FakeClipboard {
        fn snapshot(&self) -> ClipboardSnapshot {
            ClipboardSnapshot {
                items: vec![],
                change_count: 0,
            }
        }
        fn write_png(&self, png: &[u8]) -> anyhow::Result<i64> {
            let mut w = self.0.lock().unwrap();
            w.push(png.to_vec());
            Ok(w.len() as i64)
        }
        fn change_count(&self) -> i64 {
            self.0.lock().unwrap().len() as i64
        }
        fn restore(&self, _: &ClipboardSnapshot) -> anyhow::Result<()> {
            Ok(())
        }
    }

    struct Fixture {
        picker: Arc<Picker>,
        clipboard: Arc<FakeClipboard>,
        latest: Arc<LatestCapture>,
        _dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let clipboard = Arc::new(FakeClipboard::default());
        let latest = Arc::new(LatestCapture::default());
        let picker = Arc::new(Picker::new(
            PickerDeps {
                grabber: Arc::new(NoGrab),
                clipboard: clipboard.clone(),
                store: Arc::new(Store::new(dir.path().to_path_buf())),
                latest: latest.clone(),
            },
            OWN,
        ));
        Fixture {
            picker,
            clipboard,
            latest,
            _dir: dir,
        }
    }

    const DISPLAYS: [(u32, Rect); 1] = [(
        1,
        Rect {
            x: -100.,
            y: 0.,
            w: 100.,
            h: 50.,
        },
    )];

    fn open(f: &Fixture) -> u64 {
        let id = f.picker.begin(DISPLAYS.to_vec()).unwrap();
        f.picker.frozen_ready(id, Ok(frozen())).unwrap().unwrap();
        id
    }

    #[test]
    fn hover_returns_the_window_in_local_points_skipping_our_own() {
        let f = fixture();
        open(&f);
        assert_eq!(f.picker.hover(1, 15., 15.), Some(r(10., 10., 30., 20.)));
        // Only our own (overlay) window there: nothing to outline.
        assert_eq!(f.picker.hover(1, 80., 40.), None);
    }

    #[test]
    fn hover_waits_for_the_frozen_state() {
        let f = fixture();
        let id = f.picker.begin(DISPLAYS.to_vec()).unwrap();
        let p = f.picker.clone();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            p.frozen_ready(id, Ok(frozen())).unwrap();
        });
        assert_eq!(f.picker.hover(1, 15., 15.), Some(r(10., 10., 30., 20.)));
        late.join().unwrap();
    }

    #[test]
    fn one_session_at_a_time() {
        let f = fixture();
        open(&f);
        assert_eq!(f.picker.begin(DISPLAYS.to_vec()), None);
        f.picker.cancel();
        assert!(f.picker.begin(DISPLAYS.to_vec()).is_some());
    }

    #[test]
    fn a_second_press_while_open_cancels() {
        let f = fixture();
        assert_eq!(f.picker.press(DISPLAYS.to_vec()), Press::Started(1));
        assert_eq!(f.picker.press(DISPLAYS.to_vec()), Press::Cancelled(1));
        assert!(!f.picker.is_active());
        assert!(f.clipboard.0.lock().unwrap().is_empty());
        assert_eq!(f.picker.press(DISPLAYS.to_vec()), Press::Started(2));
    }

    #[test]
    fn enter_follows_the_mouse_not_the_overlays_last_point() {
        let f = fixture();
        open(&f);
        // The overlay's last point is on the display, but the mouse has moved off it.
        let enter = dto(GestureKind::Enter, 1., 1., None);
        let off = Some(Point { x: 500., y: 500. });
        assert!(f.picker.finish(1, enter, off).unwrap().is_none());
        open(&f);
        let on = Some(Point { x: -50., y: 25. });
        let rec = f.picker.finish(1, enter, on).unwrap().unwrap();
        let img = image::open(&rec.path).unwrap();
        assert_eq!((img.width(), img.height()), (200, 100));
    }

    #[test]
    fn payloads_carry_the_session() {
        let show = ShowPayload {
            display: 1,
            session: 3,
            frame: r(0., 0., 1., 1.),
            image: None,
        };
        let v = serde_json::to_value(&show).unwrap();
        assert_eq!(
            (v["display"].as_u64(), v["session"].as_u64()),
            (Some(1), Some(3))
        );
        let v = serde_json::to_value(HidePayload {
            display: 1,
            session: 3,
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({ "display": 1, "session": 3 }));
    }

    #[test]
    fn click_on_a_window_crops_saves_and_copies_it() {
        let f = fixture();
        open(&f);
        let rec = f
            .picker
            .finish(1, dto(GestureKind::Click, 15., 15., None), None)
            .unwrap()
            .unwrap();
        assert_eq!(rec.kind, CaptureKind::Screenshot);
        assert_eq!(rec.origin, Origin::Owner);
        assert_eq!(rec.mime, "image/png");
        let copied = f.clipboard.0.lock().unwrap().clone();
        assert_eq!(copied.len(), 1);
        assert_eq!(std::fs::read(&rec.path).unwrap(), copied[0]);
        let img = image::load_from_memory(&copied[0]).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (60, 40));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(
            f.latest
                .get_since(chrono::Duration::minutes(1))
                .unwrap()
                .path,
            rec.path
        );
        assert!(!f.picker.is_active());
    }

    #[test]
    fn finish_waits_for_the_grab() {
        let f = fixture();
        let id = f.picker.begin(DISPLAYS.to_vec()).unwrap();
        let p = f.picker.clone();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            p.frozen_ready(id, Ok(frozen())).unwrap();
        });
        let rec = f
            .picker
            .finish(1, dto(GestureKind::Enter, 1., 1., None), None)
            .unwrap()
            .unwrap();
        let img = image::open(&rec.path).unwrap();
        assert_eq!((img.width(), img.height()), (200, 100));
        late.join().unwrap();
    }

    #[test]
    fn cancel_captures_nothing_and_drops_a_late_grab() {
        let f = fixture();
        let id = f.picker.begin(DISPLAYS.to_vec()).unwrap();
        f.picker.cancel();
        assert!(matches!(f.picker.frozen_ready(id, Ok(frozen())), Ok(None)));
        assert!(!f.picker.set_png(id, 1, vec![1]));
        assert!(f.clipboard.0.lock().unwrap().is_empty());
        assert!(f.latest.get_since(chrono::Duration::minutes(1)).is_none());
        assert!(f
            .picker
            .finish(1, dto(GestureKind::Enter, 1., 1., None), None)
            .is_err());
    }

    #[test]
    fn a_failed_grab_ends_the_session() {
        let f = fixture();
        let id = f.picker.begin(DISPLAYS.to_vec()).unwrap();
        assert!(f
            .picker
            .frozen_ready(id, Err(anyhow::anyhow!("denied")))
            .is_err());
        assert!(!f.picker.is_active());
        assert_eq!(f.picker.hover(1, 15., 15.), None);
    }

    #[test]
    fn pngs_are_served_for_the_open_session_only() {
        let f = fixture();
        let id = open(&f);
        assert!(f.picker.set_png(id, 1, vec![1, 2]));
        assert_eq!(f.picker.png(1).as_deref(), Some(&vec![1, 2]));
        f.picker
            .finish(1, dto(GestureKind::Enter, 1., 1., None), None)
            .unwrap();
        assert_eq!(f.picker.png(1), None);
    }

    #[test]
    fn a_drag_off_every_display_picks_nothing() {
        let f = fixture();
        open(&f);
        // Starts right of the display (local x 150 is global 50, off the only display).
        let out = f
            .picker
            .finish(
                1,
                dto(GestureKind::Drag, 150., 10., Some((180., 40.))),
                None,
            )
            .unwrap();
        assert!(out.is_none());
        assert!(f.clipboard.0.lock().unwrap().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_default_shortcut_parses() {
        use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};
        let s: Shortcut = crate::screenshot::settings::DEFAULT_SHORTCUT
            .parse()
            .unwrap();
        assert_eq!(
            s,
            Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit2)
        );
    }

    /// Encode time of a worst-case (noise) frozen image the size of a 5K display, run by hand:
    /// `cargo test encode_time_5k -- --ignored --nocapture` (add `--release` to compare).
    #[test]
    #[ignore]
    fn encode_time_5k() {
        let mut img = image::RgbaImage::new(5120, 2880);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8, 255]);
        }
        let started = Instant::now();
        let png = encode_frozen_png(&img).unwrap();
        eprintln!("5120x2880 noise: {} bytes in {} ms", png.len(), ms(started));
        // A whole-display pick: crop (a copy) and the capture's encode.
        let frozen = Frozen {
            displays: vec![DisplayShot {
                id: 1,
                frame: r(0., 0., 2560., 1440.),
                scale: 2.,
                image: img,
            }],
            windows: vec![],
        };
        let started = Instant::now();
        let crop = picker::crop(&frozen, &picker::Selection::Display { display: 1 }).unwrap();
        eprintln!("5120x2880 crop: {} ms", ms(started));
        let started = Instant::now();
        let png = encode_png(&crop).unwrap();
        eprintln!(
            "5120x2880 capture encode: {} bytes in {} ms",
            png.len(),
            ms(started)
        );
    }
}
