//! One screenshot at a time: idle → picking → editing → done or discarded.
//!
//! ⌘⇧1 starts picking: the screen is grabbed (frozen) and the overlays show it. The pick is cropped,
//! saved to the store and, in Clipboard mode, put on the clipboard at once (what it held is kept in
//! memory). The editor then shows it. Done replaces the file with the annotated image and copies or
//! saves it; Esc deletes it and puts the clipboard back, unless the owner has copied something since.
//!
//! Free of Tauri, so it is tested with fakes; `ui.rs` is the glue.

use crate::i18n::t;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::encode::encode_png;
use super::picker::{self, Gesture, GestureDto, GestureKind, Selection};
use super::settings::ScreenshotSettings;
use super::{
    CapturePermission, ClipboardSnapshot, Frozen, History, Point, Rect, ScreenGrabber,
    ScreenshotClipboard,
};
use crate::card::ui::{NoReporter, Reporter};
use crate::card::{Card, CardKind, CardStatus};
use crate::delivery::{
    self, folder_display_name, DeliveryConfig, DeliveryMode, DeliveryOutcome, DeliverySettings,
    LatestCapture, PasteInput,
};
use crate::notify::{NoNotifier, Notifier};
use crate::store::{CaptureKind, CaptureRecord, Origin, SaveMeta, Store};

/// The window under the mouse: its visible rect in overlay-local points (flattened, so the
/// shape stays `{x,y,w,h}`), and which window it is.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HoverInfo {
    #[serde(flatten)]
    pub rect: Rect,
    pub window: HoverWindow,
}

/// `frame` is the whole window in global points (what a recording of it starts from).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HoverWindow {
    pub id: u32,
    pub title: String,
    pub frame: Rect,
}

/// The editor's image: the capture's current file, served on the overlays' `frozen://` scheme
/// (which WebView2, on Windows, serves as `http://frozen.localhost/`).
#[cfg(not(target_os = "windows"))]
pub const CAPTURE_URL: &str = "frozen://capture";
#[cfg(target_os = "windows")]
pub const CAPTURE_URL: &str = "http://frozen.localhost/capture";
/// How long a hover or a pick waits for the frozen state. The grab gives up by itself after
/// two of ScreenCaptureKit's 3 s timeouts.
const FROZEN_WAIT: Duration = Duration::from_secs(7);
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The title of the notification a failed screenshot shows; its body is the reason.
pub fn failure_title() -> String {
    t("shot-failed-title", &[])
}
/// A failure's reason is cut to this many characters in its notification.
const REASON_MAX: usize = 120;
/// The editor window never gets smaller than this (points), so its bar fits on one line
/// (it needs about 780 pt with the Downloads label).
const EDITOR_MIN: (f64, f64) = (840., 400.);
/// The editor fits within this share of its display.
const EDITOR_SHARE: f64 = 0.9;
/// Room around the capture in the editor (points per side), to draw outside it. The editor
/// page uses the same margin.
const EDITOR_MARGIN: f64 = 64.;
/// Room under the capture instead, for the pill above the bar, the bar and its labels below
/// it, a gap between each (the page's `BAR_ROOM_PT`).
const EDITOR_BAR_ROOM: f64 = 134.;

/// What a press of the shortcut did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartOutcome {
    /// Picking session `id` opened: show the overlays and grab.
    Picking(u64),
    /// Picking session `id` was open: the press cancelled it (an escape hatch when Esc can't
    /// reach the overlay).
    CancelledPick(u64),
    /// Picking session `id` stays open: the other mode's shortcut switched its mode.
    Switched(u64),
    /// No Screen Recording permission: the system prompt was asked for; nothing else happened.
    NeedsPermission,
    Unsupported,
    /// An editor is open: it is asked to finish as if Done were pressed; picking starts after.
    FinishingEditor,
}

/// What a pick takes: a screenshot, or the source of a recording (the picker then calls
/// `recording_ready` instead of `picker_finish`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickerMode {
    Photo,
    Video,
}

/// Whether the shortcut for `wants`, pressed while the picker shows `shown`, switches it to
/// `wants`; otherwise (its own mode, or Video that isn't offered) the press closes it.
pub fn switches(shown: PickerMode, wants: PickerMode, video: bool) -> bool {
    shown != wants && (wants == PickerMode::Photo || video)
}

/// The mode a picker opened for `wants` shows: Photo when Video isn't offered.
pub fn opening_mode(wants: PickerMode, video: bool) -> PickerMode {
    if video {
        wants
    } else {
        PickerMode::Photo
    }
}

/// What Done did. JSON: `"copied"`, `{"saved":{"folder":…,"message":…}}`, `{"failed":"…"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FinishOutcome {
    Copied,
    /// `folder` is the folder's name; `message` explains a fall-back to Downloads.
    Saved {
        folder: String,
        message: Option<String>,
    },
    Failed(String),
}

/// What runs once the open editor finishes with Done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    /// ⌘⇧1 (or the record shortcut) while editing: picking starts, for this mode.
    Pick(PickerMode),
    /// An image opened while editing: it opens next (`beside`: Folder mode saves next to it).
    Open { path: PathBuf, beside: bool },
}

/// What opening an image file did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenOutcome {
    /// The editor shows it: open the editor window.
    Editing,
    /// An editor is open: it is asked to finish; the image opens after its Done.
    FinishingEditor,
    /// The picker is showing: ignored.
    Busy,
    /// The file couldn't be opened; the reason is for the owner.
    Failed(String),
}

/// What the editor window starts from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EditorInit {
    /// [`CAPTURE_URL`].
    pub image: String,
    /// The capture's size in pixels.
    pub width: u32,
    pub height: u32,
    /// Its display's pixels per point (2 on Retina): marks are sized in points.
    pub scale: f64,
    /// The colour and size the last screenshot's marks had (see [`super::settings::ScreenshotConfig`]).
    pub mark_color: Option<String>,
    pub mark_size: Option<String>,
    /// Where Folder mode saves: the custom folder's name, or "Downloads".
    pub folder_name: String,
    /// ⌘⇧1 already asked to finish (possibly before the window existed, when the
    /// finish-request event had no one to reach): the editor runs Done as soon as it loads.
    pub finish_requested: bool,
}

struct Picking {
    id: u64,
    /// What the overlays show: Photo or Video. Changed only under the session's lock, so the
    /// shortcuts, P and V, and what the overlays are told can't cross.
    mode: PickerMode,
    /// `None` while the grab runs.
    frozen: Option<Arc<Frozen>>,
    pngs: HashMap<u32, Arc<Vec<u8>>>,
}

/// The clipboard as it was before we wrote to it, and the change count our write left.
struct Clip {
    before: ClipboardSnapshot,
    ours: i64,
}

struct Editing {
    record: CaptureRecord,
    /// The display the capture came from, in global points, and its pixels per point.
    display: Rect,
    /// The display's id when the pick was on one; `None` for an opened image.
    display_id: Option<u32>,
    scale: f64,
    width: u32,
    height: u32,
    source: Source,
    /// ⌘⇧1 or an opened image while editing: what runs after Done.
    after_done: Option<Pending>,
}

/// Where the image being edited came from.
enum Source {
    /// A fresh ⌘⇧1 capture. `clip` is set when the pick copied the raw screenshot.
    Capture { clip: Option<Clip> },
    /// An image file opened in the editor, copied into the store. `beside`: Folder mode saves
    /// next to `original`; otherwise to the save folder.
    File { original: PathBuf, beside: bool },
}

// One session at a time, held in place: the size difference costs nothing.
#[allow(clippy::large_enum_variant)]
enum Phase {
    Idle,
    Picking(Picking),
    Editing(Editing),
}

struct State {
    /// The newest picking session's id; 0 before the first.
    last_id: u64,
    phase: Phase,
    /// Done finished an editor that ⌘⇧1 asked to finish: the glue starts picking.
    pending: Option<Pending>,
}

/// A capture card's id: its saved file's stem (unique per capture, as the name is a timestamp),
/// or the time when nothing was saved.
fn card_id(file: Option<&Path>, now: DateTime<Local>) -> String {
    match file.and_then(Path::file_stem) {
        Some(stem) => format!("shot-{}", stem.to_string_lossy()),
        None => format!("shot-{}", now.format("%Y%m%d-%H%M%S%.3f")),
    }
}

pub struct Session {
    grabber: Arc<dyn ScreenGrabber>,
    clipboard: Arc<dyn ScreenshotClipboard>,
    store: Arc<Store>,
    settings: Arc<ScreenshotSettings>,
    delivery: Arc<DeliverySettings>,
    latest: Arc<LatestCapture>,
    downloads_dir: Option<PathBuf>,
    notifier: Arc<dyn Notifier>,
    reporter: Arc<dyn Reporter>,
    now: fn() -> DateTime<Local>,
    own_pid: i32,
    state: Mutex<State>,
    changed: Condvar,
}

impl Session {
    pub fn new(
        grabber: Arc<dyn ScreenGrabber>,
        clipboard: Arc<dyn ScreenshotClipboard>,
        store: Arc<Store>,
        settings: Arc<ScreenshotSettings>,
        delivery: Arc<DeliverySettings>,
        latest: Arc<LatestCapture>,
        downloads_dir: Option<PathBuf>,
    ) -> Self {
        Session {
            grabber,
            clipboard,
            store,
            settings,
            delivery,
            latest,
            downloads_dir,
            notifier: Arc::new(NoNotifier),
            reporter: Arc::new(NoReporter),
            now: Local::now,
            own_pid: std::process::id() as i32,
            state: Mutex::new(State {
                last_id: 0,
                phase: Phase::Idle,
                pending: None,
            }),
            changed: Condvar::new(),
        }
    }

    /// Shows failures that have no card (a grab that failed, say).
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = notifier;
        self
    }

    /// Where Done reports what it copied and saved.
    pub fn with_reporter(mut self, reporter: Arc<dyn Reporter>) -> Self {
        self.reporter = reporter;
        self
    }

    /// The clock that names saved files (tests fix it).
    pub fn with_clock(mut self, now: fn() -> DateTime<Local>) -> Self {
        self.now = now;
        self
    }

    pub fn settings(&self) -> &Arc<ScreenshotSettings> {
        &self.settings
    }

    /// Whether the grab can run now (preflight; never prompts).
    pub fn can_capture(&self) -> bool {
        self.grabber.permission() == CapturePermission::Granted
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The screenshot shortcut, Photo, with no Video on offer (see [`start_in`](Self::start_in)).
    pub fn start(&self) -> StartOutcome {
        self.start_in(PickerMode::Photo, false, |_, _| {})
    }

    /// The shortcut for `wants` (`video`: Video can be offered now). Editing: ask the editor to
    /// finish, and pick in `wants` after. Picking: switch to `wants` when the picker shows the
    /// other mode and can show this one (`Switched`; `on_switch(id, mode)` runs under the
    /// session's lock, so the overlays hear the switches in order), otherwise cancel it.
    /// Otherwise open a picking session in [`opening_mode`], or ask for permission.
    pub fn start_in(
        &self,
        wants: PickerMode,
        video: bool,
        on_switch: impl FnOnce(u64, PickerMode),
    ) -> StartOutcome {
        let mut st = self.lock();
        match &mut st.phase {
            Phase::Editing(ed) => {
                ed.after_done = Some(Pending::Pick(wants));
                return StartOutcome::FinishingEditor;
            }
            Phase::Picking(p) => {
                let id = p.id;
                if switches(p.mode, wants, video) {
                    p.mode = wants;
                    on_switch(id, wants);
                    return StartOutcome::Switched(id);
                }
                st.phase = Phase::Idle;
                self.changed.notify_all();
                return StartOutcome::CancelledPick(id);
            }
            Phase::Idle => {}
        }
        match self.grabber.permission() {
            CapturePermission::Granted => {}
            CapturePermission::Unsupported => return StartOutcome::Unsupported,
            CapturePermission::Denied => {
                drop(st);
                self.grabber.request_permission();
                return StartOutcome::NeedsPermission;
            }
        }
        st.last_id += 1;
        st.pending = None;
        st.phase = Phase::Picking(Picking {
            id: st.last_id,
            mode: opening_mode(wants, video),
            frozen: None,
            pngs: HashMap::new(),
        });
        StartOutcome::Picking(st.last_id)
    }

    /// P or V (or a click on the segment): picking session `id` shows `mode`. Refused (false)
    /// once that session is over, and for Video when it isn't offered (`video`). `on_change`
    /// runs under the session's lock with the new mode, so the overlays hear changes in order.
    pub fn set_mode(
        &self,
        id: u64,
        mode: PickerMode,
        video: bool,
        on_change: impl FnOnce(PickerMode),
    ) -> bool {
        if mode == PickerMode::Video && !video {
            return false;
        }
        let mut st = self.lock();
        match &mut st.phase {
            Phase::Picking(p) if p.id == id => {
                p.mode = mode;
                on_change(mode);
                true
            }
            _ => false,
        }
    }

    /// The mode picking session `id` shows; `None` once it is over.
    pub fn picking_mode(&self, id: u64) -> Option<PickerMode> {
        match &self.lock().phase {
            Phase::Picking(p) if p.id == id => Some(p.mode),
            _ => None,
        }
    }

    /// The newest picking session's id (open or not); 0 before the first.
    pub fn last_id(&self) -> u64 {
        self.lock().last_id
    }

    /// A pick or its editor is under way (the editor window may not be built yet). Takes the
    /// session lock, which a pick or Done holds across encoding, saving and the clipboard.
    pub fn active(&self) -> bool {
        !matches!(self.lock().phase, Phase::Idle)
    }

    /// Whether picking session `id` is still open.
    pub fn is_picking(&self, id: u64) -> bool {
        matches!(&self.lock().phase, Phase::Picking(p) if p.id == id)
    }

    /// Grabs the screen for picking session `id` (blocks; call it off the main thread).
    /// `Ok(Some)` when that session is still open, `Ok(None)` when it already ended, `Err` when the
    /// grab failed (the session ends).
    pub fn grab(&self, id: u64) -> Result<Option<Arc<Frozen>>, String> {
        let result = self.grabber.grab();
        self.frozen_ready(id, result)
    }

    fn frozen_ready(
        &self,
        id: u64,
        result: anyhow::Result<Frozen>,
    ) -> Result<Option<Arc<Frozen>>, String> {
        let mut st = self.lock();
        let Phase::Picking(p) = &mut st.phase else {
            return Ok(None);
        };
        if p.id != id {
            return Ok(None);
        }
        let out = match result {
            Ok(frozen) => {
                let frozen = Arc::new(frozen);
                p.frozen = Some(frozen.clone());
                Ok(Some(frozen))
            }
            Err(e) => {
                st.phase = Phase::Idle;
                Err(format!("{e:#}"))
            }
        };
        self.changed.notify_all();
        out
    }

    /// Keeps a display's encoded frozen image for the `frozen://` scheme.
    pub fn set_png(&self, id: u64, display: u32, png: Vec<u8>) -> bool {
        match &mut self.lock().phase {
            Phase::Picking(p) if p.id == id => {
                p.pngs.insert(display, Arc::new(png));
                true
            }
            _ => false,
        }
    }

    /// A display's frozen image while picking.
    pub fn png(&self, display: u32) -> Option<Arc<Vec<u8>>> {
        match &self.lock().phase {
            Phase::Picking(p) => p.pngs.get(&display).cloned(),
            _ => None,
        }
    }

    /// The open picking session's frozen state, waiting (bounded) for the grab.
    fn wait_frozen(&self) -> anyhow::Result<Arc<Frozen>> {
        let st = self.lock();
        let (st, _) = self
            .changed
            .wait_timeout_while(
                st,
                FROZEN_WAIT,
                |st| matches!(&st.phase, Phase::Picking(p) if p.frozen.is_none()),
            )
            .unwrap();
        match &st.phase {
            Phase::Picking(Picking {
                frozen: Some(f), ..
            }) => Ok(f.clone()),
            Phase::Picking(_) => anyhow::bail!("the screen grab took too long"),
            _ => anyhow::bail!("no picker is open"),
        }
    }

    /// The window under an overlay-local point, clipped to that display, in overlay-local points.
    pub fn hover(&self, display: u32, x: f64, y: f64) -> Option<Rect> {
        self.hover_info(display, x, y).map(|h| h.rect)
    }

    /// `hover`, with which window it is (for a recording that follows it).
    pub fn hover_info(&self, display: u32, x: f64, y: f64) -> Option<HoverInfo> {
        let frozen = self.wait_frozen().ok()?;
        let frame = frozen.displays.iter().find(|d| d.id == display)?.frame;
        let p = picker::to_global(&frame, x, y);
        let w = picker::window_at(&frozen.windows, p, self.own_pid)?;
        let rect = w.frame.intersect(&frame).map(|r| picker::to_local(&frame, r))?;
        Some(HoverInfo {
            rect,
            window: HoverWindow {
                id: w.id,
                title: w.title.clone(),
                frame: w.frame,
            },
        })
    }

    /// The overlay's gesture as a selection; `None` picks nothing (off every display). Enter takes
    /// the display under `mouse` (the pointer now) when known: the overlay's last point may be on
    /// another display than the one the pointer has moved to.
    pub fn select(
        &self,
        display: u32,
        dto: GestureDto,
        mouse: Option<Point>,
    ) -> anyhow::Result<Option<Selection>> {
        let frozen = self.wait_frozen()?;
        let frame = frozen
            .displays
            .iter()
            .find(|d| d.id == display)
            .map(|d| d.frame)
            .ok_or_else(|| anyhow::anyhow!("display {display} has no overlay"))?;
        let gesture = match (dto.kind, mouse) {
            (GestureKind::Enter, Some(p)) => Some(Gesture::Enter(p)),
            _ => picker::to_gesture(&dto, &frame),
        };
        Ok(gesture
            .and_then(|g| picker::resolve(&g, &frozen.displays, &frozen.windows, self.own_pid)))
    }

    /// The overlay reported the owner's gesture: pick what it selects, or end picking when it
    /// selects nothing. `Ok(Some)` means an editor should open.
    pub fn finish_pick(
        &self,
        display: u32,
        dto: GestureDto,
        mouse: Option<Point>,
    ) -> anyhow::Result<Option<CaptureRecord>> {
        match self.select(display, dto, mouse) {
            Ok(Some(sel)) => self.pick(&sel).map(Some),
            Ok(None) => {
                self.cancel_pick();
                Ok(None)
            }
            Err(e) => {
                // Picking that already ended (cancelled, or a failed grab that said so) has
                // nothing left to fail.
                let mut st = self.lock();
                if !matches!(st.phase, Phase::Picking(_)) {
                    return Ok(None);
                }
                st.phase = Phase::Idle;
                self.changed.notify_all();
                Err(e)
            }
        }
    }

    /// Tells the owner a screenshot failed (the grab, saving the pick, or opening the editor):
    /// one notification with a short reason.
    pub fn notify_failure(&self, reason: &str) {
        self.notifier.notify(&failure_title(), &short_reason(reason));
    }

    /// Crops the pick, saves it and (Clipboard mode) copies it, keeping what the clipboard held.
    /// Picking ends either way; on success the session is editing.
    pub fn pick(&self, sel: &Selection) -> anyhow::Result<CaptureRecord> {
        // Held to the end, so a ⌘⇧1 meanwhile sees the editor this pick opens.
        let mut st = self.lock();
        let frozen = match &st.phase {
            Phase::Picking(Picking {
                frozen: Some(f), ..
            }) => f.clone(),
            _ => anyhow::bail!("no picker is open"),
        };
        st.phase = Phase::Idle;
        self.changed.notify_all();
        let shot = frozen
            .displays
            .iter()
            .find(|d| d.id == sel.display())
            .ok_or_else(|| anyhow::anyhow!("display {} was not grabbed", sel.display()))?;
        let (display, scale) = (shot.frame, shot.scale);
        let img = picker::crop(&frozen, sel).ok_or_else(|| anyhow::anyhow!("nothing selected"))?;
        drop(frozen);
        let png = encode_png(&img)?;
        let record = self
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
        // Ready to paste at once; the editor keeps the copy current, and Done copies again. Only
        // Done's copy goes to clipboard history: this one, and the editor's, are transient.
        let clip = match self.copy(&png, self.clipboard.snapshot(), History::Skip) {
            Ok(clip) => Some(clip),
            Err(e) => {
                eprintln!("screenshot: copying the pick failed: {e}");
                None
            }
        };
        st.phase = Phase::Editing(Editing {
            record: record.clone(),
            display,
            display_id: Some(sel.display()),
            scale,
            width: img.width(),
            height: img.height(),
            source: Source::Capture { clip },
            after_done: None,
        });
        Ok(record)
    }

    /// Puts `png` on the clipboard, which held `before`. A failed write can leave the clipboard
    /// half written, so it gets `before` back.
    fn copy(
        &self,
        png: &[u8],
        before: ClipboardSnapshot,
        history: History,
    ) -> Result<Clip, String> {
        match self.clipboard.write_png(png, history) {
            Ok(ours) => Ok(Clip { before, ours }),
            Err(e) => {
                if let Err(r) = self.clipboard.restore(&before) {
                    eprintln!("screenshot: restoring the clipboard failed: {r:#}");
                }
                Err(format!("{e:#}"))
            }
        }
    }

    /// Puts the clipboard back as it was before our write, unless it changed since.
    fn put_back(&self, clip: &Clip) {
        if self.clipboard.change_count() != clip.ours {
            return;
        }
        if let Err(e) = self.clipboard.restore(&clip.before) {
            eprintln!("screenshot: restoring the clipboard failed: {e:#}");
        }
    }

    /// While editing: the screenshot as it is now, marks and all, replaces our copy on the
    /// clipboard, so a paste mid-edit gets the latest. Only while the clipboard still holds our
    /// copy: something copied since is the owner's, and stays. Not where clipboard history
    /// ignores the "don't record" marker.
    pub fn copy_live(&self, png: &[u8]) -> Result<(), String> {
        // Where clipboard history records every copy, each would be an entry of its own.
        if !self.clipboard.honors_no_history() {
            return Ok(());
        }
        let mut st = self.lock();
        let Phase::Editing(ed) = &mut st.phase else {
            return Ok(());
        };
        let Source::Capture { clip: Some(clip) } = &mut ed.source else {
            return Ok(());
        };
        if !png.starts_with(PNG_SIGNATURE) || self.clipboard.change_count() != clip.ours {
            return Ok(());
        }
        let ours = self
            .clipboard
            .write_png(png, History::Skip)
            .map_err(|e| format!("{e:#}"))?;
        clip.ours = ours;
        Ok(())
    }

    /// Esc on the overlays: nothing is captured and the clipboard is untouched.
    pub fn cancel_pick(&self) {
        let mut st = self.lock();
        if matches!(st.phase, Phase::Picking(_)) {
            st.phase = Phase::Idle;
            self.changed.notify_all();
        }
    }

    /// The editor's Done with the annotated image. Copied or saved, it becomes the latest capture
    /// and the session ends; a failure keeps the editor open.
    pub fn done(&self, annotated_png: &[u8]) -> FinishOutcome {
        self.finish(annotated_png, false)
    }

    /// The editor's Done with no marks: the image as saved, byte for byte, rather than the
    /// canvas's re-encode, so a clipboard history that compares bytes sees the pick's copy again.
    pub fn done_unmarked(&self) -> FinishOutcome {
        self.finish_as_saved(false, false)
    }

    /// ⌥ at the pick: Done at once with no marks, on the capture as saved. Its card offers Edit.
    pub fn finish_unedited(&self) -> FinishOutcome {
        self.finish_as_saved(true, true)
    }

    /// Done on the editing record's file as it is. `capture_only`: an opened image fails.
    fn finish_as_saved(&self, capture_only: bool, editable: bool) -> FinishOutcome {
        // The lock is dropped at the end of this block: `finish` takes it again, and the file
        // read in between needs no lock. A change in between only makes `finish` fail.
        let path = {
            let st = self.lock();
            match &st.phase {
                Phase::Editing(Editing { record, source, .. })
                    if !capture_only || matches!(source, Source::Capture { .. }) =>
                {
                    record.path.clone()
                }
                _ => return FinishOutcome::Failed(t("shot-not-editing", &[])),
            }
        };
        match std::fs::read(&path) {
            Ok(png) => self.finish(&png, editable),
            Err(e) => FinishOutcome::Failed(t(
                "shot-save-failed-because",
                &[("error", e.to_string().into())],
            )),
        }
    }

    /// Done's work; `editable` gives the saved card an Edit button.
    fn finish(&self, annotated_png: &[u8], editable: bool) -> FinishOutcome {
        let mut st = self.lock();
        let Phase::Editing(ed) = &mut st.phase else {
            return FinishOutcome::Failed(t("shot-not-editing", &[]));
        };
        // Only a Done that succeeds runs what waits for it: it is taken at the end, so a failure
        // leaves it for the next Done.
        if !annotated_png.starts_with(PNG_SIGNATURE) {
            return FinishOutcome::Failed(t("shot-markup-not-png", &[]));
        }
        if let Err(e) = replace_file(&ed.record.path, annotated_png) {
            return FinishOutcome::Failed(t("shot-save-failed-because", &[("error", e.to_string().into())]));
        }
        ed.record.bytes = annotated_png.len() as u64;
        // Both: copied, ready to paste, and saved, ready to use as a file. What to put back if
        // the copy fails: what the clipboard held before ⌘⇧1 while it still holds our copy,
        // otherwise what it holds now.
        let clip = match &mut ed.source {
            Source::Capture { clip } => clip.take(),
            Source::File { .. } => None,
        };
        let before = match clip {
            Some(c) if self.clipboard.change_count() == c.ours => c.before,
            _ => self.clipboard.snapshot(),
        };
        // The copy clipboard history keeps: the screenshot's one entry there.
        let copied = self.copy(annotated_png, before, History::Record);
        let beside = matches!(&ed.source, Source::File { beside: true, .. });
        let (saved, file) = match &ed.source {
            Source::File {
                original,
                beside: true,
            } => self.save_beside(&ed.record.path, original),
            _ => self.save_to_folder(&ed.record.path),
        };
        let outcome = match (copied, saved) {
            (Err(c), FinishOutcome::Failed(s)) => {
                return FinishOutcome::Failed(t(
                    "shot-copy-and-save-failed",
                    &[("copy_error", c.to_string().into()), ("save_error", s.into())],
                ));
            }
            // Copied: ready to paste, though not saved; the card says why.
            (Ok(_), FinishOutcome::Failed(s)) => {
                self.report_failed(&t("shot-copied-not-saved", &[]), s, None, ed.display_id);
                FinishOutcome::Copied
            }
            (Err(c), saved) => {
                self.report_failed(
                    &t("shot-saved-not-copied", &[]),
                    t(
                        "shot-copy-failed-because",
                        &[("error", c.to_string().into())],
                    ),
                    file,
                    ed.display_id,
                );
                saved
            }
            (Ok(_), saved) => {
                if let FinishOutcome::Saved { folder, message } = &saved {
                    // An opened image saved beside itself says so; one that fell back to the save
                    // folder (it has a message saying why) reads as any other capture.
                    let (title, note_title) = if beside && message.is_none() {
                        (t("shot-image-saved", &[]), t("shot-image-saved", &[]))
                    } else {
                        (t("card-shot-copied", &[]), t("shot-copied-and-saved", &[]))
                    };
                    self.report_saved(
                        (title, note_title),
                        folder,
                        message.as_deref(),
                        file,
                        ed.display_id,
                        editable,
                    );
                }
                saved
            }
        };
        let Phase::Editing(mut ed) = std::mem::replace(&mut st.phase, Phase::Idle) else {
            unreachable!()
        };
        let after_done = ed.after_done.take();
        // Its time is Done's, not the pick's: a long edit stays within get_latest_capture's window.
        ed.record.captured_at = chrono::Utc::now();
        self.latest.set(ed.record);
        st.pending = after_done;
        outcome
    }

    /// A card for a capture that is on the clipboard and in `folder` as `file`, with the
    /// notification's title (what the toast said before cards) beside the card's. `message` says
    /// what went differently (the save folder was gone); only the notification has room for it.
    fn report_saved(
        &self,
        (title, note_title): (String, String),
        folder: &str,
        message: Option<&str>,
        file: Option<PathBuf>,
        display: Option<u32>,
        editable: bool,
    ) {
        let name = file
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let saved_in = t(
            "shot-file-in-folder",
            &[("file", name.as_str().into()), ("folder", folder.into())],
        );
        let note_body = match message {
            Some(m) => format!("{saved_in} {m}"),
            None => saved_in,
        };
        let card = Card {
            id: card_id(file.as_deref(), (self.now)()),
            kind: CardKind::Screenshot,
            status: CardStatus::Done,
            title,
            detail: crate::card::place(folder, &name),
            thumb: file.as_deref().and_then(crate::card::thumb_data_url),
            actions: match (&file, editable) {
                (Some(f), true) => vec![crate::card::CardAction::Edit { file: f.clone() }],
                _ => Vec::new(),
            },
            file,
            hint: None,
            display,
        };
        self.reporter
            .report_with_note(card, Some((note_title, note_body)));
    }

    /// A failed card: the capture is only half delivered. `file` is where it was saved, if it was.
    fn report_failed(
        &self,
        title: &str,
        reason: String,
        file: Option<PathBuf>,
        display: Option<u32>,
    ) {
        let card = Card {
            id: card_id(file.as_deref(), (self.now)()),
            kind: CardKind::Screenshot,
            status: CardStatus::Failed,
            title: title.to_string(),
            detail: reason.clone(),
            thumb: file.as_deref().and_then(crate::card::thumb_data_url),
            file,
            actions: Vec::new(),
            hint: None,
            display,
        };
        self.reporter
            .report_with_note(card, Some((title.to_string(), reason)));
    }

    /// Folder-mode Done: a timestamped copy in the save folder (Downloads when the custom folder
    /// fails), and the file it wrote.
    fn save_to_folder(&self, path: &Path) -> (FinishOutcome, Option<PathBuf>) {
        let now = (self.now)();
        let cfg = DeliveryConfig {
            mode: DeliveryMode::Folder,
            folder: self.delivery.get().folder,
            cleanup_days: None,
            saved_days: None,
            card: true,
        };
        let input = PasteInput {
            kind: CaptureKind::Screenshot,
            original: path.to_path_buf(),
            agent_jpeg: None,
            file_name: None,
        };
        let (r, file) = delivery::save_with_path(&cfg, &input, self.downloads_dir.as_deref(), now);
        match (r.result, r.folder) {
            (DeliveryOutcome::Saved, Some(folder)) => (
                FinishOutcome::Saved {
                    folder,
                    message: r.message,
                },
                file,
            ),
            _ => (
                FinishOutcome::Failed(r.message.unwrap_or_else(|| t("shot-save-failed", &[]))),
                None,
            ),
        }
    }

    /// Folder-mode Done for an opened image: `<stem> edited.png` next to `original`, never
    /// overwriting. When that folder can't be written, the save folder instead, saying why.
    fn save_beside(&self, path: &Path, original: &Path) -> (FinishOutcome, Option<PathBuf>) {
        let dir = original.parent().unwrap_or(Path::new("."));
        let name = super::open::edited_name(original);
        // A JPEG original stays a JPEG: re-encode the edited PNG into a temp file in the store.
        let jpeg = if name.ends_with(".jpg") {
            match png_to_jpeg_file(path) {
                Ok(j) => Some(j),
                Err(e) => {
                    eprintln!("screenshot: JPEG encode for {} failed: {e}", original.display());
                    None
                }
            }
        } else {
            None
        };
        let saved = match &jpeg {
            Some(j) => delivery::copy_to_folder_as(j, dir, &name),
            // The encode failed: a PNG beside it still keeps the edit.
            None => delivery::copy_to_folder_as(
                path,
                dir,
                &super::open::edited_name(&original.with_extension("png")),
            ),
        };
        if let Some(j) = &jpeg {
            let _ = std::fs::remove_file(j);
        }
        match saved {
            Ok(saved) => {
                let folder = folder_display_name(dir);
                (
                    FinishOutcome::Saved {
                        folder,
                        message: None,
                    },
                    Some(saved),
                )
            }
            Err(e) => {
                eprintln!(
                    "screenshot: saving beside {} failed: {e}",
                    original.display()
                );
                let name = original
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match self.save_to_folder(path) {
                    (FinishOutcome::Saved { folder, message }, file) => {
                        let why = t(
                            "shot-saved-elsewhere",
                            &[("name", name.into()), ("folder", folder.as_str().into())],
                        );
                        (
                            FinishOutcome::Saved {
                                message: Some(match message {
                                    Some(m) => format!("{why} {m}"),
                                    None => why,
                                }),
                                folder,
                            },
                            file,
                        )
                    }
                    failed => failed,
                }
            }
        }
    }

    /// Done ran for an editor that ⌘⇧1 or an opened image asked to finish: what runs now (once).
    pub fn take_pending(&self) -> Option<Pending> {
        self.lock().pending.take()
    }

    /// Opens an image file in the editor (see [`OpenOutcome`]). Never touches the clipboard.
    /// `display` and `display_scale`: where the editor goes, and the scale when the file has none.
    pub fn open_image(
        &self,
        path: &Path,
        beside: bool,
        display: Rect,
        display_scale: f64,
    ) -> OpenOutcome {
        // Decoding a large photo takes a while: not under the lock.
        {
            let mut st = self.lock();
            match &mut st.phase {
                Phase::Idle => {}
                Phase::Picking(_) => return OpenOutcome::Busy,
                Phase::Editing(ed) => {
                    ed.after_done = Some(Pending::Open {
                        path: path.to_path_buf(),
                        beside,
                    });
                    return OpenOutcome::FinishingEditor;
                }
            }
        }
        if !path.is_file() {
            return OpenOutcome::Failed(t("card-capture-gone", &[]));
        }
        let loaded = match super::open::load_image(path) {
            Ok(l) => l,
            Err(reason) => return OpenOutcome::Failed(reason),
        };
        let original_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Image.png".into());
        let record = match self.store.save_bytes(
            SaveMeta {
                request_id: None,
                kind: CaptureKind::Screenshot,
                mime: "image/png".into(),
                original_name,
                prompt: None,
                origin: Origin::Owner,
            },
            &loaded.png,
        ) {
            Ok(r) => r,
            Err(e) => return OpenOutcome::Failed(t("shot-copy-image-failed", &[("error", format!("{e:?}").into())])),
        };
        let mut st = self.lock();
        if !matches!(st.phase, Phase::Idle) {
            // ⌘⇧1 or another open won the race while this one decoded.
            let _ = std::fs::remove_file(&record.path);
            return OpenOutcome::Busy;
        }
        st.phase = Phase::Editing(Editing {
            record,
            display,
            display_id: None,
            scale: loaded.scale.unwrap_or(display_scale),
            width: loaded.width,
            height: loaded.height,
            source: Source::File {
                original: path.to_path_buf(),
                beside,
            },
            after_done: None,
        });
        OpenOutcome::Editing
    }

    /// The latest capture when it is a screenshot whose file still exists.
    pub fn latest_screenshot(&self) -> Option<PathBuf> {
        let rec = self.latest.get()?;
        (rec.kind == CaptureKind::Screenshot && rec.path.is_file()).then_some(rec.path)
    }

    /// Esc, or the editor window closed: the capture is deleted and the clipboard put back,
    /// unless the owner has copied something since.
    pub fn discard(&self) {
        let mut st = self.lock();
        if !matches!(st.phase, Phase::Editing(_)) {
            return;
        }
        let Phase::Editing(ed) = std::mem::replace(&mut st.phase, Phase::Idle) else {
            unreachable!()
        };
        if let Err(e) = std::fs::remove_file(&ed.record.path) {
            eprintln!(
                "screenshot: deleting {} failed: {e}",
                ed.record.path.display()
            );
        }
        if let Source::Capture { clip: Some(clip) } = &ed.source {
            self.put_back(clip);
        }
    }

    /// The file the open editor was opened on (an opened image), if any.
    pub fn opened_file(&self) -> Option<PathBuf> {
        match &self.lock().phase {
            Phase::Editing(Editing {
                source: Source::File { original, .. },
                ..
            }) => Some(original.clone()),
            _ => None,
        }
    }

    pub fn current(&self) -> Option<EditorInit> {
        let st = self.lock();
        let Phase::Editing(ed) = &st.phase else {
            return None;
        };
        let cfg = self.settings.get();
        Some(EditorInit {
            image: CAPTURE_URL.into(),
            width: ed.width,
            height: ed.height,
            scale: ed.scale,
            mark_color: cfg.mark_color,
            mark_size: cfg.mark_size,
            folder_name: match &ed.source {
                Source::File {
                    original,
                    beside: true,
                } => original
                    .parent()
                    .map(folder_display_name)
                    .unwrap_or_else(|| "Downloads".into()),
                _ => self
                    .delivery
                    .get()
                    .folder
                    .as_deref()
                    .map(folder_display_name)
                    .unwrap_or_else(|| "Downloads".into()),
            },
            finish_requested: ed.after_done.is_some(),
        })
    }

    /// The capture's current file, for `frozen://capture`.
    pub fn capture_png(&self) -> Option<Vec<u8>> {
        let path = match &self.lock().phase {
            Phase::Editing(ed) => ed.record.path.clone(),
            _ => return None,
        };
        std::fs::read(path).ok()
    }

    /// Where the editor window goes: on the capture's display, centred.
    pub fn editor_frame(&self) -> Option<Rect> {
        match &self.lock().phase {
            Phase::Editing(ed) => Some(fit_editor(ed.display, ed.scale, ed.width, ed.height)),
            _ => None,
        }
    }
}

/// A failure's reason for a notification: its first line, capitalised, cut to [`REASON_MAX`]
/// characters.
fn short_reason(reason: &str) -> String {
    let line = reason.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(REASON_MAX).collect();
    if line.chars().count() > REASON_MAX {
        out.push('…');
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => t("error-something-went-wrong", &[]),
    }
}

/// The editor window's frame: the capture at its size in points with [`EDITOR_MARGIN`] around
/// it ([`EDITOR_BAR_ROOM`] under it), shrunk to fit within 90% of its display (never below
/// [`EDITOR_MIN`] unless the display is that small), centred on the display.
pub fn fit_editor(display: Rect, scale: f64, width: u32, height: u32) -> Rect {
    let (max_w, max_h) = (display.w * EDITOR_SHARE, display.h * EDITOR_SHARE);
    let (w, h) = (width as f64 / scale, height as f64 / scale);
    let (room_w, room_h) = (2. * EDITOR_MARGIN, EDITOR_MARGIN + EDITOR_BAR_ROOM);
    let f = ((max_w - room_w) / w).min((max_h - room_h) / h).min(1.0);
    let w = (w * f + room_w).max(EDITOR_MIN.0).min(max_w);
    let h = (h * f + room_h).max(EDITOR_MIN.1).min(max_h);
    Rect {
        x: display.x + (display.w - w) / 2.,
        y: display.y + (display.h - h) / 2.,
        w,
        h,
    }
}

/// Writes `bytes` over `path` through a sibling temp file, so a failed write keeps the old file.
fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
    if let Err(e) = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// The PNG at `png` as a quality-90 JPEG file beside it (named `<png>.jpg`); the caller removes it.
fn png_to_jpeg_file(png: &Path) -> Result<PathBuf, String> {
    // JPEG has no alpha: composite onto opaque white, not onto whatever the hidden RGB was.
    let rgba = image::open(png).map_err(|e| e.to_string())?.to_rgba8();
    let mut img = image::RgbImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = u32::from(p[3]);
        let over = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        img.put_pixel(x, y, image::Rgb([over(p[0]), over(p[1]), over(p[2])]));
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode_image(&img)
        .map_err(|e| e.to_string())?;
    let mut out = png.as_os_str().to_owned();
    out.push(".jpg");
    let out = PathBuf::from(out);
    std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenshot::settings::GoesTo;
    use crate::screenshot::{DisplayShot, WindowInfo};
    use chrono::TimeZone;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn own() -> i32 {
        std::process::id() as i32
    }

    /// One 100×50 pt display at (-100, 0), scale 2, red with one blue pixel at (20, 20); our own
    /// window covers it, a Safari window is at (-90, 10, 30, 20).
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
                    pid: own(),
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

    struct FakeGrabber {
        granted: AtomicBool,
        asked: AtomicUsize,
        grabs: AtomicUsize,
    }

    impl ScreenGrabber for FakeGrabber {
        fn permission(&self) -> CapturePermission {
            if self.granted.load(Ordering::SeqCst) {
                CapturePermission::Granted
            } else {
                CapturePermission::Denied
            }
        }
        fn request_permission(&self) {
            self.asked.fetch_add(1, Ordering::SeqCst);
        }
        fn grab(&self) -> anyhow::Result<Frozen> {
            self.grabs.fetch_add(1, Ordering::SeqCst);
            Ok(frozen())
        }
    }

    /// Per clipboard item, its `(type, data)` pairs.
    type Items = Vec<Vec<(String, Vec<u8>)>>;

    /// A clipboard holding one text item until something is written; the change count goes up on
    /// every write and restore, and `copy_elsewhere` is the owner copying in another app.
    struct FakeClipboard {
        items: Mutex<Items>,
        count: AtomicI64,
        pngs: Mutex<Vec<Vec<u8>>>,
        /// The PNGs written for clipboard history to keep (not marked transient).
        remembered: Mutex<Vec<Vec<u8>>>,
        restores: AtomicUsize,
        fail_writes: AtomicBool,
        /// Clipboard history here ignores the "don't record" marker (GNOME).
        ignores_marker: AtomicBool,
    }

    impl Default for FakeClipboard {
        fn default() -> Self {
            FakeClipboard {
                items: Mutex::new(vec![vec![(
                    "public.utf8-plain-text".into(),
                    b"before".to_vec(),
                )]]),
                count: AtomicI64::new(10),
                pngs: Mutex::default(),
                remembered: Mutex::default(),
                restores: AtomicUsize::new(0),
                fail_writes: AtomicBool::new(false),
                ignores_marker: AtomicBool::new(false),
            }
        }
    }

    impl FakeClipboard {
        fn copy_elsewhere(&self, text: &str) {
            *self.items.lock().unwrap() = vec![vec![(
                "public.utf8-plain-text".into(),
                text.as_bytes().to_vec(),
            )]];
            self.count.fetch_add(1, Ordering::SeqCst);
        }
        fn text(&self) -> Option<String> {
            let items = self.items.lock().unwrap();
            let (t, data) = items.first()?.first()?;
            (t == "public.utf8-plain-text").then(|| String::from_utf8(data.clone()).unwrap())
        }
        fn pngs(&self) -> Vec<Vec<u8>> {
            self.pngs.lock().unwrap().clone()
        }
        fn remembered(&self) -> Vec<Vec<u8>> {
            self.remembered.lock().unwrap().clone()
        }
    }

    impl ScreenshotClipboard for FakeClipboard {
        fn snapshot(&self) -> ClipboardSnapshot {
            ClipboardSnapshot {
                items: self.items.lock().unwrap().clone(),
                change_count: self.count.load(Ordering::SeqCst),
            }
        }
        fn write_png(&self, png: &[u8], history: History) -> anyhow::Result<i64> {
            // Like the real one, a failing write has already cleared the clipboard.
            *self.items.lock().unwrap() = vec![vec![("public.png".into(), png.to_vec())]];
            let n = self.count.fetch_add(1, Ordering::SeqCst) + 1;
            anyhow::ensure!(!self.fail_writes.load(Ordering::SeqCst), "TIFF failed");
            self.pngs.lock().unwrap().push(png.to_vec());
            if history == History::Record {
                self.remembered.lock().unwrap().push(png.to_vec());
            }
            Ok(n)
        }
        fn change_count(&self) -> i64 {
            self.count.load(Ordering::SeqCst)
        }
        fn honors_no_history(&self) -> bool {
            !self.ignores_marker.load(Ordering::SeqCst)
        }
        fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()> {
            *self.items.lock().unwrap() = snap.items.clone();
            self.count.fetch_add(1, Ordering::SeqCst);
            self.restores.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeNotifier(Mutex<Vec<(String, String)>>);
    impl Notifier for FakeNotifier {
        fn notify(&self, title: &str, body: &str) {
            self.0.lock().unwrap().push((title.into(), body.into()));
        }
    }

    type Reported = (Card, Option<(String, String)>);

    #[derive(Default)]
    struct FakeReporter(Mutex<Vec<Reported>>);
    impl Reporter for FakeReporter {
        fn report(&self, card: Card) {
            self.0.lock().unwrap().push((card, None));
        }
        fn report_with_note(&self, card: Card, note: Option<(String, String)>) {
            self.0.lock().unwrap().push((card, note));
        }
    }

    impl FakeReporter {
        fn all(&self) -> Vec<Reported> {
            self.0.lock().unwrap().clone()
        }
    }

    fn fixed_now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 23, 20, 3).unwrap()
    }

    struct Fixture {
        session: Arc<Session>,
        grabber: Arc<FakeGrabber>,
        clipboard: Arc<FakeClipboard>,
        latest: Arc<LatestCapture>,
        settings: Arc<ScreenshotSettings>,
        delivery: Arc<DeliverySettings>,
        notifier: Arc<FakeNotifier>,
        reporter: Arc<FakeReporter>,
        downloads: PathBuf,
        dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("Downloads");
        std::fs::create_dir(&downloads).unwrap();
        let grabber = Arc::new(FakeGrabber {
            granted: AtomicBool::new(true),
            asked: AtomicUsize::new(0),
            grabs: AtomicUsize::new(0),
        });
        let clipboard = Arc::new(FakeClipboard::default());
        let latest = Arc::new(LatestCapture::default());
        let settings = ScreenshotSettings::load(&dir.path().join("screenshot.json"));
        let delivery = DeliverySettings::load(&dir.path().join("delivery.json"));
        let notifier = Arc::new(FakeNotifier::default());
        let reporter = Arc::new(FakeReporter::default());
        let session = Session::new(
            grabber.clone(),
            clipboard.clone(),
            Arc::new(Store::new(dir.path().join("captures"))),
            settings.clone(),
            delivery.clone(),
            latest.clone(),
            Some(downloads.clone()),
        )
        .with_notifier(notifier.clone())
        .with_reporter(reporter.clone())
        .with_clock(fixed_now);
        Fixture {
            session: Arc::new(session),
            grabber,
            clipboard,
            latest,
            settings,
            delivery,
            notifier,
            reporter,
            downloads,
            dir,
        }
    }

    /// Starts picking and grabs.
    fn open(f: &Fixture) -> u64 {
        let StartOutcome::Picking(id) = f.session.start() else {
            panic!("not picking");
        };
        f.session.grab(id).unwrap().unwrap();
        id
    }

    /// Picks the whole display: a 200×100 px capture.
    fn pick(f: &Fixture) -> CaptureRecord {
        open(f);
        f.session.pick(&Selection::Display { display: 1 }).unwrap()
    }

    fn annotated() -> Vec<u8> {
        encode_png(&image::RgbaImage::from_pixel(
            200,
            100,
            image::Rgba([0, 255, 0, 255]),
        ))
        .unwrap()
    }

    fn latest_path(f: &Fixture) -> Option<PathBuf> {
        f.latest
            .get_since(chrono::Duration::minutes(1))
            .map(|r| r.path)
    }

    fn dto(kind: GestureKind, x: f64, y: f64, end: Option<(f64, f64)>) -> GestureDto {
        GestureDto {
            kind,
            x,
            y,
            x2: end.map(|e| e.0),
            y2: end.map(|e| e.1),
            skip_editor: false,
        }
    }

    // --- The brief's session tests ---------------------------------------------------------------

    #[test]
    fn pick_in_clipboard_mode_copies_the_raw_png_at_once() {
        let f = fixture();
        let rec = pick(&f);
        assert_eq!(rec.kind, CaptureKind::Screenshot);
        assert_eq!(rec.origin, Origin::Owner);
        assert_eq!(rec.mime, "image/png");
        let raw = std::fs::read(&rec.path).unwrap();
        assert_eq!(f.clipboard.pngs(), vec![raw]);
        let init = f.session.current().unwrap();
        assert_eq!(
            init,
            EditorInit {
                image: CAPTURE_URL.into(),
                width: 200,
                height: 100,
                scale: 2.,
                mark_color: None,
                mark_size: None,
                folder_name: "Downloads".into(),
                finish_requested: false,
            }
        );
        // Copied, but not yet the latest capture: that waits for Done.
        assert_eq!(latest_path(&f), None);
    }

    #[test]
    fn a_pick_copies_whatever_the_old_goes_to_setting() {
        let f = fixture();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let rec = pick(&f);
        assert!(rec.path.exists());
        assert_eq!(f.clipboard.pngs().len(), 1);
    }

    #[test]
    fn finish_unedited_copies_saves_and_offers_edit() {
        let f = fixture();
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        assert_eq!(
            f.session.finish_unedited(),
            FinishOutcome::Saved { folder: "Downloads".into(), message: None }
        );
        assert_eq!(f.clipboard.pngs().last(), Some(&raw));
        assert_eq!(f.session.current(), None);
        let saved = f.downloads.join("Screenshot 2026-12-01 at 23.20.03.png");
        assert_eq!(std::fs::read(&saved).unwrap(), raw);
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].0.status, CardStatus::Done);
        assert_eq!(
            cards[0].0.actions,
            vec![crate::card::CardAction::Edit { file: saved }]
        );
    }

    /// Done with no marks copies the capture's own bytes: the canvas's re-encode would differ, and
    /// a clipboard history that compares bytes (GNOME's Clipboard Indicator) would keep both.
    #[test]
    fn done_unmarked_copies_the_saved_bytes() {
        let f = fixture();
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        assert_eq!(
            f.session.done_unmarked(),
            FinishOutcome::Saved { folder: "Downloads".into(), message: None }
        );
        assert_eq!(f.clipboard.pngs(), vec![raw.clone(), raw.clone()]);
        assert_eq!(f.clipboard.remembered(), vec![raw.clone()]);
        let saved = f.downloads.join("Screenshot 2026-12-01 at 23.20.03.png");
        assert_eq!(std::fs::read(&saved).unwrap(), raw);
        assert_eq!(f.session.current(), None);
        // As any Done from the editor: no Edit on its card.
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1);
        assert!(cards[0].0.actions.is_empty(), "{:?}", cards[0].0.actions);
    }

    #[test]
    fn done_unmarked_of_an_opened_file_copies_it_as_opened() {
        let f = fixture();
        let original = image_file(f.dir.path(), "Shot.png", 10, 10, false);
        f.session.open_image(&original, true, screen(), 2.);
        assert!(matches!(f.session.done_unmarked(), FinishOutcome::Saved { .. }));
        let latest = latest_path(&f).unwrap();
        assert_eq!(f.clipboard.pngs(), vec![std::fs::read(&latest).unwrap()]);
    }

    #[test]
    fn done_unmarked_without_an_editor_fails() {
        let f = fixture();
        assert!(matches!(f.session.done_unmarked(), FinishOutcome::Failed(_)));
    }

    #[test]
    fn finish_unedited_without_an_editor_fails() {
        let f = fixture();
        assert!(matches!(f.session.finish_unedited(), FinishOutcome::Failed(_)));
    }

    #[test]
    fn finish_unedited_of_an_opened_file_is_rejected() {
        let f = fixture();
        let original = image_file(f.dir.path(), "Shot.png", 10, 10, false);
        assert_eq!(
            f.session.open_image(&original, true, screen(), 2.),
            OpenOutcome::Editing
        );
        assert_eq!(
            f.session.finish_unedited(),
            FinishOutcome::Failed(t("shot-not-editing", &[]))
        );
        // Still editing.
        assert!(f.session.current().is_some());
    }

    #[test]
    fn a_failed_done_keeps_what_waits_for_it() {
        let f = fixture();
        pick(&f);
        assert_eq!(
            press(&f, PickerMode::Video, true),
            StartOutcome::FinishingEditor
        );
        assert!(matches!(f.session.done(b"not a png"), FinishOutcome::Failed(_)));
        assert_eq!(f.session.take_pending(), None);
        assert!(matches!(f.session.done(&annotated()), FinishOutcome::Saved { .. }));
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Pick(PickerMode::Video))
        );
    }

    #[test]
    fn a_failed_finish_unedited_leaves_the_editor_session_recoverable() {
        let f = fixture();
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        // Make the capture unreadable as a file: a directory in its place.
        std::fs::remove_file(&rec.path).unwrap();
        std::fs::create_dir(&rec.path).unwrap();
        assert!(matches!(f.session.finish_unedited(), FinishOutcome::Failed(_)));
        // Still editing, so the editor can open and Done/Esc work.
        assert!(f.session.current().is_some());
        std::fs::remove_dir(&rec.path).unwrap();
        std::fs::write(&rec.path, &raw).unwrap();
        assert!(matches!(f.session.done(&raw), FinishOutcome::Saved { .. }));
    }

    #[test]
    fn a_normal_done_card_has_no_edit() {
        let f = fixture();
        pick(&f);
        f.session.done(&annotated());
        assert!(f.reporter.all()[0].0.actions.is_empty());
    }

    #[test]
    fn gesture_dto_reads_skip_editor() {
        let d: GestureDto = serde_json::from_value(
            serde_json::json!({"kind":"click","x":1.0,"y":2.0,"skipEditor":true}),
        )
        .unwrap();
        assert!(d.skip_editor);
        let d: GestureDto =
            serde_json::from_value(serde_json::json!({"kind":"click","x":1.0,"y":2.0})).unwrap();
        assert!(!d.skip_editor);
    }

    #[test]
    fn done_copies_and_saves_the_annotated_png_and_sets_latest() {
        let f = fixture();
        let rec = pick(&f);
        let png = annotated();
        assert_eq!(f.session.done(&png), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        assert_eq!(f.clipboard.pngs().last(), Some(&png));
        // The record points at the annotated image.
        assert_eq!(std::fs::read(&rec.path).unwrap(), png);
        let latest = f.latest.get_since(chrono::Duration::minutes(1)).unwrap();
        assert_eq!(latest.path, rec.path);
        assert_eq!(latest.bytes, png.len() as u64);
        assert_eq!(f.session.current(), None);
        // Nothing to restore: the annotated image stays on the clipboard.
        assert_eq!(f.clipboard.restores.load(Ordering::SeqCst), 0);
        let saved = f.downloads.join("Screenshot 2026-12-01 at 23.20.03.png");
        assert_eq!(std::fs::read(&saved).unwrap(), png);
        // Nothing else happens after Done.
        assert_eq!(f.session.take_pending(), None);
        // One card: copied, where it was saved, with its thumbnail, on the display it was
        // picked on. With the card setting off, the toast reads as it always did.
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1);
        let (card, note) = &cards[0];
        assert_eq!(card.kind, CardKind::Screenshot);
        assert_eq!(card.status, CardStatus::Done);
        assert_eq!(card.title, "Screenshot copied");
        assert_eq!(
            card.detail,
            "Downloads \u{b7} Screenshot 2026-12-01 at 23.20.03.png"
        );
        assert_eq!(card.file.as_deref(), Some(saved.as_path()));
        assert!(card
            .thumb
            .as_deref()
            .unwrap()
            .starts_with("data:image/jpeg;base64,"));
        assert_eq!(card.display, Some(1));
        assert_eq!(card.id, "shot-Screenshot 2026-12-01 at 23.20.03");
        assert_eq!(
            note,
            &Some((
                "Screenshot copied and saved".to_string(),
                "Screenshot 2026-12-01 at 23.20.03.png is in Downloads.".to_string()
            ))
        );
        assert!(f.notifier.0.lock().unwrap().is_empty());
    }

    #[test]
    fn done_saves_with_timestamped_name_and_falls_back_to_downloads() {
        let f = fixture();
        f.delivery
            .set_folder(Some(f.dir.path().join("Receipts")))
            .unwrap();
        let rec = pick(&f);
        assert_eq!(f.session.current().unwrap().folder_name, "Receipts");
        let png = annotated();
        assert_eq!(
            f.session.done(&png),
            FinishOutcome::Saved {
                folder: "Downloads".into(),
                message: Some(
                    "The folder Receipts is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings."
                        .into()
                ),
            }
        );
        let saved = f.downloads.join("Screenshot 2026-12-01 at 23.20.03.png");
        assert_eq!(std::fs::read(&saved).unwrap(), png);
        // Copied too.
        assert_eq!(f.clipboard.pngs().last(), Some(&png));
        assert_eq!(latest_path(&f), Some(rec.path));
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1);
        let (_, note) = &cards[0];
        let body = &note.as_ref().unwrap().1;
        assert!(body.contains("Screenshot 2026-12-01 at 23.20.03.png"));
        assert!(body.contains("Downloads"));
        assert!(body.contains("Choose another"));
        // The phone's delivery settings are untouched.
        assert_eq!(f.delivery.get().mode, DeliveryMode::Paste);
    }

    #[test]
    fn active_while_picking_and_editing() {
        let f = fixture();
        assert!(!f.session.active());
        open(&f);
        assert!(f.session.active(), "picking");
        f.session.cancel_pick();
        assert!(!f.session.active(), "cancelled");
        pick(&f);
        assert!(f.session.active(), "editing");
        f.session.discard();
        assert!(!f.session.active(), "discarded");
    }

    #[test]
    fn discard_deletes_the_capture_and_restores_the_clipboard() {
        let f = fixture();
        let rec = pick(&f);
        assert!(rec.path.exists());
        f.session.discard();
        assert!(!rec.path.exists());
        assert_eq!(f.clipboard.text().as_deref(), Some("before"));
        assert_eq!(f.clipboard.restores.load(Ordering::SeqCst), 1);
        assert_eq!(f.session.current(), None);
    }

    #[test]
    fn discard_leaves_a_newer_clipboard_alone() {
        let f = fixture();
        let rec = pick(&f);
        f.clipboard.copy_elsewhere("the owner's own copy");
        f.session.discard();
        assert!(!rec.path.exists());
        assert_eq!(f.clipboard.text().as_deref(), Some("the owner's own copy"));
        assert_eq!(f.clipboard.restores.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn start_without_permission_asks_instead_of_picking() {
        let f = fixture();
        f.grabber.granted.store(false, Ordering::SeqCst);
        assert_eq!(f.session.start(), StartOutcome::NeedsPermission);
        assert_eq!(f.grabber.asked.load(Ordering::SeqCst), 1);
        assert_eq!(f.grabber.grabs.load(Ordering::SeqCst), 0);
        assert!(!f.session.is_picking(f.session.last_id()));
        assert!(f.clipboard.pngs().is_empty());
    }

    #[test]
    fn start_while_editing_asks_the_editor_to_finish() {
        let f = fixture();
        pick(&f);
        assert_eq!(f.session.start(), StartOutcome::FinishingEditor);
        // Still editing: nothing was grabbed or picked again.
        assert!(f.session.current().is_some());
        assert_eq!(f.grabber.grabs.load(Ordering::SeqCst), 1);
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        // Done tells the glue to start picking, once.
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Pick(PickerMode::Photo))
        );
        assert_eq!(f.session.take_pending(), None);
        assert!(matches!(f.session.start(), StartOutcome::Picking(_)));
    }

    #[test]
    fn a_shortcut_during_an_unedited_finish_is_left_for_the_glue() {
        // ⌥: the shortcut is pressed while the pick is being saved with no editor.
        let f = fixture();
        pick(&f);
        assert_eq!(f.session.start(), StartOutcome::FinishingEditor);
        assert_eq!(f.session.finish_unedited(), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Pick(PickerMode::Photo))
        );
    }

    #[test]
    fn a_finish_asked_before_the_editor_opened_reaches_it_on_load() {
        // ⌘⇧1 while the pick is still being saved: the finish-request event goes out before the
        // editor window exists, so the editor learns of it from `current()` instead.
        let f = fixture();
        pick(&f);
        assert!(!f.session.current().unwrap().finish_requested);
        assert_eq!(f.session.start(), StartOutcome::FinishingEditor);
        assert!(f.session.current().unwrap().finish_requested);
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Pick(PickerMode::Photo))
        );
    }

    #[test]
    fn discard_never_sets_latest() {
        let f = fixture();
        pick(&f);
        f.session.discard();
        assert_eq!(latest_path(&f), None);
        // In folder mode too.
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        pick(&f);
        f.session.discard();
        assert_eq!(latest_path(&f), None);
        assert_eq!(std::fs::read_dir(&f.downloads).unwrap().count(), 0);
    }

    // --- More session rules ----------------------------------------------------------------------

    #[test]
    fn a_failed_clipboard_write_at_pick_restores_the_clipboard_and_still_edits() {
        let f = fixture();
        f.clipboard.fail_writes.store(true, Ordering::SeqCst);
        let rec = pick(&f);
        assert_eq!(f.clipboard.text().as_deref(), Some("before"));
        assert!(rec.path.exists());
        assert!(f.session.current().is_some());
    }

    #[test]
    fn a_failed_clipboard_write_at_done_still_saves_and_says_so() {
        let f = fixture();
        pick(&f);
        f.clipboard.fail_writes.store(true, Ordering::SeqCst);
        assert!(matches!(f.session.done(&annotated()), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.text().as_deref(), Some("before"));
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1, "{cards:?}");
        let (card, note) = &cards[0];
        assert_eq!(card.status, CardStatus::Failed);
        assert_eq!(card.title, "Screenshot saved, not copied");
        assert!(card.detail.contains("TIFF failed"), "{card:?}");
        let (nt, nb) = note.as_ref().unwrap();
        assert_eq!(nt, "Screenshot saved, not copied");
        assert!(nb.contains("TIFF failed"));
    }

    #[test]
    fn a_failed_save_at_done_still_copies_and_says_so() {
        let f = fixture();
        pick(&f);
        std::fs::remove_dir(&f.downloads).unwrap();
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Copied);
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1, "{cards:?}");
        let (card, note) = &cards[0];
        assert_eq!(card.status, CardStatus::Failed);
        assert_eq!(card.title, "Screenshot copied, not saved");
        assert!(!card.detail.is_empty());
        assert_eq!(card.file, None);
        assert_eq!(card.thumb, None);
        assert_eq!(note.as_ref().unwrap().0, "Screenshot copied, not saved");
    }

    #[test]
    fn a_failed_save_and_copy_at_done_keeps_editing() {
        let f = fixture();
        pick(&f);
        f.clipboard.fail_writes.store(true, Ordering::SeqCst);
        std::fs::remove_dir(&f.downloads).unwrap();
        assert!(matches!(f.session.done(&annotated()), FinishOutcome::Failed(_)));
        assert!(f.session.current().is_some());
        assert_eq!(latest_path(&f), None);
    }

    #[test]
    fn done_refuses_bytes_that_are_not_a_png() {
        let f = fixture();
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        assert!(matches!(f.session.done(b"nope"), FinishOutcome::Failed(_)));
        assert_eq!(std::fs::read(&rec.path).unwrap(), raw);
        assert!(f.session.current().is_some());
    }

    #[test]
    fn editing_keeps_the_clipboards_copy_current_until_something_else_is_copied() {
        let f = fixture();
        pick(&f);
        let one = annotated();
        f.session.copy_live(&one).unwrap();
        assert_eq!(f.clipboard.pngs().last(), Some(&one));
        f.clipboard.copy_elsewhere("mine");
        let mut two = annotated();
        two.push(0);
        f.session.copy_live(&two).unwrap();
        assert_eq!(f.clipboard.text().as_deref(), Some("mine"));
        // Done is asked for: it copies.
        assert!(matches!(f.session.done(&two), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.pngs().last(), Some(&two));
    }

    /// Clipboard history (Maccy, Raycast, Win+V) gets one entry per screenshot, Done's: the
    /// pick's copy and the editor's live copies are transient.
    #[test]
    fn only_dones_copy_goes_to_clipboard_history() {
        let f = fixture();
        pick(&f);
        f.session.copy_live(&annotated()).unwrap();
        let mut done = annotated();
        done.push(0);
        assert!(matches!(f.session.done(&done), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.pngs().len(), 3);
        assert_eq!(f.clipboard.remembered(), vec![done]);
    }

    #[test]
    fn an_unedited_done_also_leaves_one_history_entry() {
        let f = fixture();
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        assert!(matches!(f.session.finish_unedited(), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.remembered(), vec![raw]);
    }

    #[test]
    fn a_discarded_screenshot_leaves_nothing_in_clipboard_history() {
        let f = fixture();
        pick(&f);
        f.session.copy_live(&annotated()).unwrap();
        f.session.discard();
        assert!(f.clipboard.remembered().is_empty());
    }

    /// GNOME's Clipboard Indicator records transient copies too: there the editor makes none.
    #[test]
    fn where_history_ignores_the_marker_marking_up_copies_nothing() {
        let f = fixture();
        f.clipboard.ignores_marker.store(true, Ordering::SeqCst);
        let rec = pick(&f);
        let raw = std::fs::read(&rec.path).unwrap();
        f.session.copy_live(&annotated()).unwrap();
        assert_eq!(f.clipboard.pngs(), vec![raw]);
        let mut png = annotated();
        png.push(1);
        assert!(matches!(f.session.done(&png), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.pngs().last(), Some(&png));
        assert_eq!(f.clipboard.pngs().len(), 2);
    }

    #[test]
    fn where_history_ignores_the_marker_esc_still_puts_the_clipboard_back() {
        let f = fixture();
        f.clipboard.ignores_marker.store(true, Ordering::SeqCst);
        pick(&f);
        f.session.copy_live(&annotated()).unwrap();
        f.session.discard();
        assert_eq!(f.clipboard.text().as_deref(), Some("before"));
    }

    #[test]
    fn done_and_discard_without_an_editor_do_nothing() {
        let f = fixture();
        assert!(matches!(
            f.session.done(&annotated()),
            FinishOutcome::Failed(_)
        ));
        f.session.discard();
        assert_eq!(f.clipboard.restores.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn capture_png_serves_the_current_file() {
        let f = fixture();
        assert_eq!(f.session.capture_png(), None);
        let rec = pick(&f);
        assert_eq!(
            f.session.capture_png(),
            Some(std::fs::read(&rec.path).unwrap())
        );
        let png = annotated();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        f.delivery
            .set_folder(Some(f.dir.path().join("gone")))
            .unwrap();
        // Saving fails only when Downloads fails too; here it falls back, so the session ends.
        assert!(matches!(f.session.done(&png), FinishOutcome::Saved { .. }));
        assert_eq!(f.session.capture_png(), None);
    }

    #[test]
    fn finish_outcome_json_for_the_editor() {
        assert_eq!(
            serde_json::to_value(FinishOutcome::Copied).unwrap(),
            serde_json::json!("copied")
        );
        assert_eq!(
            serde_json::to_value(FinishOutcome::Saved {
                folder: "Downloads".into(),
                message: None
            })
            .unwrap(),
            serde_json::json!({ "saved": { "folder": "Downloads", "message": null } })
        );
        assert_eq!(
            serde_json::to_value(FinishOutcome::Failed("x".into())).unwrap(),
            serde_json::json!({ "failed": "x" })
        );
        let init = EditorInit {
            image: CAPTURE_URL.into(),
            width: 2,
            height: 1,
            scale: 2.,
            mark_color: Some("blue".into()),
            mark_size: None,
            folder_name: "Downloads".into(),
            finish_requested: true,
        };
        assert_eq!(
            serde_json::to_value(init).unwrap(),
            serde_json::json!({ "image": CAPTURE_URL, "width": 2, "height": 1, "scale": 2.0,
                "mark_color": "blue", "mark_size": null,
                "folder_name": "Downloads", "finish_requested": true })
        );
    }

    #[test]
    fn editor_fits_within_ninety_percent_of_its_display_centred() {
        let display = r(-1920., -200., 1920., 1080.);
        // A whole Retina display, 3840×2160 px = 1920×1080 pt: shrunk to fit 90% with the
        // margin (the height limits it: 972 pt, of which 198 are margin and the bar's room).
        let f = fit_editor(display, 2., 3840, 2160);
        assert_eq!((f.h, f.y), (972., -146.));
        assert!((f.w - (774. * 16. / 9. + 128.)).abs() < 0.01);
        // A mid-size capture keeps its size in points, plus 64 pt of room on each side but
        // the bottom, which keeps 134 for the bar.
        assert_eq!(
            fit_editor(display, 2., 1600, 1000),
            r(-1424., -9., 928., 698.)
        );
        // A tiny one gets room for the bar on one line.
        assert_eq!(fit_editor(display, 1., 20, 10), r(-1380., 140., 840., 400.));
        // A tall one fits the height.
        let f = fit_editor(display, 1., 500, 2000);
        assert_eq!((f.h, f.w), (972., 840.));
    }

    #[test]
    fn editor_frame_is_on_the_capture_display() {
        let f = fixture();
        assert_eq!(f.session.editor_frame(), None);
        pick(&f);
        // 200×100 px at scale 2 is 100×50 pt, raised to the minimum but held to 90% of 100×50.
        assert_eq!(f.session.editor_frame(), Some(r(-95., 2.5, 90., 45.)));
    }

    // --- Picking (moved from the spike's Picker) -------------------------------------------------

    #[test]
    fn hover_returns_the_window_in_local_points_skipping_our_own() {
        let f = fixture();
        open(&f);
        assert_eq!(f.session.hover(1, 15., 15.), Some(r(10., 10., 30., 20.)));
        // Only our own (overlay) window there: nothing to outline.
        assert_eq!(f.session.hover(1, 80., 40.), None);
        // It says which window, and serialises flat plus `window`.
        let h = f.session.hover_info(1, 15., 15.).unwrap();
        assert_eq!(h.window.id, 5);
        let v = serde_json::to_value(&h).unwrap();
        assert_eq!(v["x"], 10.);
        assert_eq!(v["window"]["id"], 5);
    }

    #[test]
    fn hover_waits_for_the_frozen_state() {
        let f = fixture();
        let StartOutcome::Picking(id) = f.session.start() else {
            panic!()
        };
        let s = f.session.clone();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            s.frozen_ready(id, Ok(frozen())).unwrap();
        });
        assert_eq!(f.session.hover(1, 15., 15.), Some(r(10., 10., 30., 20.)));
        late.join().unwrap();
    }

    #[test]
    fn a_second_press_while_picking_cancels() {
        let f = fixture();
        assert_eq!(f.session.start(), StartOutcome::Picking(1));
        assert_eq!(f.session.start(), StartOutcome::CancelledPick(1));
        assert!(!f.session.is_picking(1));
        assert!(f.clipboard.pngs().is_empty());
        assert_eq!(f.session.start(), StartOutcome::Picking(2));
    }

    #[test]
    fn a_shortcut_switches_an_open_picker_to_its_mode_or_closes_it() {
        use PickerMode::{Photo, Video};
        // ⌘⇧2 over Photo: Video; ⌘⇧1 over Video: Photo.
        assert!(switches(Photo, Video, true));
        assert!(switches(Video, Photo, true));
        assert!(switches(Video, Photo, false));
        // The mode already shown: the press closes the picker, as before.
        assert!(!switches(Photo, Photo, true));
        assert!(!switches(Video, Video, true));
        // No Video (below macOS 15, or while a recording is open): ⌘⇧2 closes it.
        assert!(!switches(Photo, Video, false));
    }

    #[test]
    fn the_picker_opens_in_photo_when_video_isnt_offered() {
        use PickerMode::{Photo, Video};
        assert_eq!(opening_mode(Video, true), Video);
        assert_eq!(opening_mode(Video, false), Photo);
        assert_eq!(opening_mode(Photo, true), Photo);
    }

    /// `start_in` without caring about the switch callback, which only some tests check.
    fn press(f: &Fixture, wants: PickerMode, video: bool) -> StartOutcome {
        f.session.start_in(wants, video, |_, _| {})
    }

    #[test]
    fn a_pick_opens_in_the_shortcuts_mode() {
        use PickerMode::{Photo, Video};
        let f = fixture();
        assert_eq!(press(&f, Video, true), StartOutcome::Picking(1));
        assert_eq!(f.session.picking_mode(1), Some(Video));
        assert_eq!(press(&f, Video, true), StartOutcome::CancelledPick(1));
        assert_eq!(f.session.picking_mode(1), None);
        // Video not offered: the record shortcut opens a Photo picker.
        assert_eq!(press(&f, Video, false), StartOutcome::Picking(2));
        assert_eq!(f.session.picking_mode(2), Some(Photo));
    }

    #[test]
    fn the_other_modes_shortcut_switches_under_the_lock_and_its_own_closes() {
        use PickerMode::{Photo, Video};
        let f = fixture();
        assert_eq!(press(&f, Photo, true), StartOutcome::Picking(1));
        let mut heard = vec![];
        // ⌘⇧2 over Photo: Video, and the overlays are told.
        let out = f.session.start_in(Video, true, |id, m| heard.push((id, m)));
        assert_eq!(out, StartOutcome::Switched(1));
        assert_eq!(f.session.picking_mode(1), Some(Video));
        // ⌘⇧1 over Video: Photo.
        let out = f.session.start_in(Photo, true, |id, m| heard.push((id, m)));
        assert_eq!(out, StartOutcome::Switched(1));
        assert_eq!(heard, vec![(1, Video), (1, Photo)]);
        // ⌘⇧1 again over Photo: closes, and nothing is told.
        let out = f.session.start_in(Photo, true, |_, _| panic!("no switch"));
        assert_eq!(out, StartOutcome::CancelledPick(1));
        assert!(!f.session.is_picking(1));
        // ⌘⇧2 where Video isn't offered: closes too.
        assert_eq!(press(&f, Photo, false), StartOutcome::Picking(2));
        assert_eq!(press(&f, Video, false), StartOutcome::CancelledPick(2));
    }

    #[test]
    fn the_shortcut_switches_from_the_mode_p_and_v_set() {
        use PickerMode::{Photo, Video};
        let f = fixture();
        assert_eq!(press(&f, Photo, true), StartOutcome::Picking(1));
        // V on an overlay: the picker shows Video, so ⌘⇧2 now closes it and ⌘⇧1 switches.
        assert!(f.session.set_mode(1, Video, true, |_| {}));
        assert_eq!(press(&f, Photo, true), StartOutcome::Switched(1));
        assert_eq!(press(&f, Photo, true), StartOutcome::CancelledPick(1));
    }

    #[test]
    fn set_mode_refuses_video_not_offered_and_a_session_that_is_over() {
        use PickerMode::{Photo, Video};
        let f = fixture();
        // Nothing open.
        assert!(!f.session.set_mode(1, Photo, true, |_| panic!("idle")));
        assert_eq!(press(&f, Photo, true), StartOutcome::Picking(1));
        // Video isn't offered.
        assert!(!f.session.set_mode(1, Video, false, |_| panic!("no video")));
        assert_eq!(f.session.picking_mode(1), Some(Photo));
        // Another session's.
        assert!(!f.session.set_mode(0, Video, true, |_| panic!("old")));
        let mut heard = vec![];
        assert!(f.session.set_mode(1, Video, true, |m| heard.push(m)));
        assert_eq!(heard, vec![Video]);
        // Over.
        f.session.cancel_pick();
        assert!(!f.session.set_mode(1, Photo, true, |_| panic!("over")));
    }

    #[test]
    fn a_shortcut_while_editing_picks_in_its_mode_after_done() {
        let f = fixture();
        pick(&f);
        // The record shortcut while editing: the pick after Done opens in Video.
        assert_eq!(
            press(&f, PickerMode::Video, true),
            StartOutcome::FinishingEditor
        );
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Pick(PickerMode::Video))
        );
    }

    #[test]
    fn enter_follows_the_mouse_not_the_overlays_last_point() {
        let f = fixture();
        open(&f);
        // The overlay's last point is on the display, but the mouse has moved off it.
        let enter = dto(GestureKind::Enter, 1., 1., None);
        let off = Some(Point { x: 500., y: 500. });
        assert!(f.session.finish_pick(1, enter, off).unwrap().is_none());
        open(&f);
        let on = Some(Point { x: -50., y: 25. });
        let rec = f.session.finish_pick(1, enter, on).unwrap().unwrap();
        let img = image::open(&rec.path).unwrap();
        assert_eq!((img.width(), img.height()), (200, 100));
    }

    #[test]
    fn click_on_a_window_crops_saves_and_copies_it() {
        let f = fixture();
        open(&f);
        let rec = f
            .session
            .finish_pick(1, dto(GestureKind::Click, 15., 15., None), None)
            .unwrap()
            .unwrap();
        let copied = f.clipboard.pngs();
        assert_eq!(copied.len(), 1);
        assert_eq!(std::fs::read(&rec.path).unwrap(), copied[0]);
        let img = image::load_from_memory(&copied[0]).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (60, 40));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert!(!f.session.is_picking(f.session.last_id()));
        assert!(f.session.current().is_some());
    }

    #[test]
    fn finish_pick_waits_for_the_grab() {
        let f = fixture();
        let StartOutcome::Picking(id) = f.session.start() else {
            panic!()
        };
        let s = f.session.clone();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            s.frozen_ready(id, Ok(frozen())).unwrap();
        });
        let rec = f
            .session
            .finish_pick(1, dto(GestureKind::Enter, 1., 1., None), None)
            .unwrap()
            .unwrap();
        let img = image::open(&rec.path).unwrap();
        assert_eq!((img.width(), img.height()), (200, 100));
        late.join().unwrap();
    }

    #[test]
    fn cancel_captures_nothing_and_drops_a_late_grab() {
        let f = fixture();
        let StartOutcome::Picking(id) = f.session.start() else {
            panic!()
        };
        f.session.cancel_pick();
        assert!(matches!(f.session.frozen_ready(id, Ok(frozen())), Ok(None)));
        assert!(!f.session.set_png(id, 1, vec![1]));
        assert!(f.clipboard.pngs().is_empty());
        assert_eq!(latest_path(&f), None);
        // A pick that arrives after the cancel picks nothing, and has nothing to report.
        assert!(matches!(
            f.session
                .finish_pick(1, dto(GestureKind::Enter, 1., 1., None), None),
            Ok(None)
        ));
        assert!(f.session.pick(&Selection::Display { display: 1 }).is_err());
    }

    #[test]
    fn a_failed_grab_ends_picking() {
        let f = fixture();
        let StartOutcome::Picking(id) = f.session.start() else {
            panic!()
        };
        assert!(f
            .session
            .frozen_ready(id, Err(anyhow::anyhow!("denied")))
            .is_err());
        assert!(!f.session.is_picking(id));
        assert_eq!(f.session.hover(1, 15., 15.), None);
    }

    #[test]
    fn a_pick_on_a_display_that_was_not_grabbed_fails_and_ends_picking() {
        let f = fixture();
        let id = open(&f);
        let err = f
            .session
            .finish_pick(99, dto(GestureKind::Click, 1., 1., None), None)
            .unwrap_err();
        assert!(err.to_string().contains("display 99"), "{err}");
        assert!(!f.session.is_picking(id));
        assert!(f.clipboard.pngs().is_empty());
    }

    #[test]
    fn a_failure_notifies_once_with_a_short_reason() {
        let f = fixture();
        f.session
            .notify_failure("the screen grab took too long\ncaused by: timeout");
        f.session.notify_failure(&"x".repeat(300));
        f.session.notify_failure("");
        let shown = f.notifier.0.lock().unwrap().clone();
        assert_eq!(shown.len(), 3);
        assert!(shown
            .iter()
            .all(|(t, _)| t == "Couldn't take the screenshot"));
        assert_eq!(shown[0].1, "The screen grab took too long");
        assert_eq!(shown[1].1.chars().count(), REASON_MAX + 1);
        assert!(shown[1].1.ends_with('…'));
        assert_eq!(shown[2].1, "Something went wrong.");
    }

    #[test]
    fn the_latest_capture_is_timed_at_done_not_at_the_pick() {
        let f = fixture();
        pick(&f);
        // A 20-minute edit: the pick is older than get_latest_capture's 15 minutes.
        if let Phase::Editing(ed) = &mut f.session.lock().phase {
            ed.record.captured_at = chrono::Utc::now() - chrono::Duration::minutes(20);
        }
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        let rec = f.latest.get_since(chrono::Duration::minutes(15)).unwrap();
        assert!(chrono::Utc::now() - rec.captured_at < chrono::Duration::minutes(1));
    }

    #[test]
    fn pngs_are_served_while_picking_only() {
        let f = fixture();
        let id = open(&f);
        assert!(f.session.set_png(id, 1, vec![1, 2]));
        assert_eq!(f.session.png(1).as_deref(), Some(&vec![1, 2]));
        f.session
            .finish_pick(1, dto(GestureKind::Enter, 1., 1., None), None)
            .unwrap();
        assert_eq!(f.session.png(1), None);
    }

    #[test]
    fn a_drag_off_every_display_picks_nothing() {
        let f = fixture();
        open(&f);
        // Starts right of the display (local x 150 is global 50, off the only display).
        let out = f
            .session
            .finish_pick(
                1,
                dto(GestureKind::Drag, 150., 10., Some((180., 40.))),
                None,
            )
            .unwrap();
        assert!(out.is_none());
        assert!(f.clipboard.pngs().is_empty());
        assert!(!f.session.is_picking(f.session.last_id()));
    }

    // --- Opening an image file -------------------------------------------------------------------

    /// A `w`×`h` PNG written at `dir/name`, 144 dpi when `retina`.
    fn image_file(dir: &Path, name: &str, w: u32, h: u32, retina: bool) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let mut png = encode_png(&image::RgbaImage::from_pixel(
            w,
            h,
            image::Rgba([1, 2, 3, 255]),
        ))
        .unwrap();
        if retina {
            // A pHYs chunk of 5669 px/m (144 dpi) right after IHDR; png_scale ignores its CRC.
            let at = 8 + 4 + 4 + 13 + 4;
            let mut chunk = 9u32.to_be_bytes().to_vec();
            chunk.extend_from_slice(b"pHYs");
            chunk.extend_from_slice(&5669u32.to_be_bytes());
            chunk.extend_from_slice(&5669u32.to_be_bytes());
            chunk.push(1);
            chunk.extend_from_slice(&[0, 0, 0, 0]);
            png.splice(at..at, chunk);
        }
        let path = dir.join(name);
        std::fs::write(&path, png).unwrap();
        path
    }

    fn screen() -> Rect {
        r(0., 0., 1440., 900.)
    }

    fn store_files(f: &Fixture) -> usize {
        std::fs::read_dir(f.dir.path().join("captures"))
            .map(|d| d.count())
            .unwrap_or(0)
    }

    fn clipboard_untouched(f: &Fixture) {
        assert!(f.clipboard.pngs().is_empty());
        assert_eq!(f.clipboard.restores.load(Ordering::SeqCst), 0);
        assert_eq!(f.clipboard.text().as_deref(), Some("before"));
    }

    #[test]
    fn open_image_enters_editing_without_touching_the_clipboard() {
        let f = fixture();
        let original = image_file(&f.dir.path().join("Desk"), "a.png", 30, 20, false);
        assert_eq!(
            f.session.open_image(&original, true, screen(), 2.),
            OpenOutcome::Editing
        );
        let init = f.session.current().unwrap();
        assert_eq!((init.width, init.height), (30, 20));
        clipboard_untouched(&f);
        let served = f.session.capture_png().unwrap();
        assert!(served.starts_with(PNG_SIGNATURE));
        assert_eq!(store_files(&f), 1);
        // The editor works on a copy in the store, not on the original.
        assert!(!f.dir.path().join("captures").join("a.png").exists());
        assert!(original.is_file());
    }

    #[test]
    fn open_image_uses_the_files_scale_then_the_displays() {
        let f = fixture();
        let shot = image_file(f.dir.path(), "shot.png", 300, 200, true);
        assert_eq!(
            f.session.open_image(&shot, true, screen(), 1.),
            OpenOutcome::Editing
        );
        assert_eq!(f.session.current().unwrap().scale, 2.);
        assert_eq!(
            f.session.editor_frame(),
            Some(fit_editor(screen(), 2., 300, 200))
        );
        f.session.discard();
        let jpeg = f.dir.path().join("p.jpg");
        image::RgbImage::from_pixel(8, 6, image::Rgb([9, 9, 9]))
            .save_with_format(&jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(
            f.session.open_image(&jpeg, true, screen(), 2.),
            OpenOutcome::Editing
        );
        assert_eq!(f.session.current().unwrap().scale, 2.);
    }

    #[test]
    fn open_image_failure_leaves_no_store_file() {
        let f = fixture();
        let bad = f.dir.path().join("bad.png");
        std::fs::write(&bad, b"not an image").unwrap();
        match f.session.open_image(&bad, true, screen(), 2.) {
            OpenOutcome::Failed(reason) => assert!(reason.contains("bad.png"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert!(f.session.current().is_none());
        assert_eq!(store_files(&f), 0);
    }

    #[test]
    fn open_while_editing_finishes_then_opens() {
        let f = fixture();
        pick(&f);
        let next = image_file(f.dir.path(), "next.png", 10, 10, false);
        assert_eq!(
            f.session.open_image(&next, true, screen(), 2.),
            OpenOutcome::FinishingEditor
        );
        assert!(f.session.current().unwrap().finish_requested);
        assert_eq!(f.session.done(&annotated()), FinishOutcome::Saved { folder: "Downloads".into(), message: None });
        assert_eq!(
            f.session.take_pending(),
            Some(Pending::Open {
                path: next,
                beside: true
            })
        );
        assert_eq!(f.session.take_pending(), None);
    }

    #[test]
    fn open_while_picking_is_ignored() {
        let f = fixture();
        let id = open(&f);
        let img = image_file(f.dir.path(), "a.png", 10, 10, false);
        assert_eq!(
            f.session.open_image(&img, true, screen(), 2.),
            OpenOutcome::Busy
        );
        assert!(f.session.is_picking(id));
        assert_eq!(store_files(&f), 0);
    }

    #[test]
    fn discard_of_an_opened_file_touches_neither_original_nor_clipboard() {
        let f = fixture();
        let original = image_file(f.dir.path(), "keep.png", 12, 12, false);
        let before = std::fs::read(&original).unwrap();
        assert_eq!(
            f.session.open_image(&original, true, screen(), 2.),
            OpenOutcome::Editing
        );
        f.session.discard();
        assert_eq!(std::fs::read(&original).unwrap(), before);
        assert_eq!(store_files(&f), 0);
        clipboard_untouched(&f);
        assert!(f.session.current().is_none());
    }

    #[test]
    fn folder_name_is_the_originals_folder_when_beside() {
        let f = fixture();
        let img = image_file(&f.dir.path().join("Desktopish"), "a.png", 10, 10, false);
        f.session.open_image(&img, true, screen(), 2.);
        assert_eq!(f.session.current().unwrap().folder_name, "Desktopish");
        f.session.discard();
        f.session.open_image(&img, false, screen(), 2.);
        assert_eq!(f.session.current().unwrap().folder_name, "Downloads");
    }

    #[test]
    fn latest_screenshot_needs_an_existing_screenshot() {
        let f = fixture();
        assert_eq!(f.session.latest_screenshot(), None);
        let rec = pick(&f);
        f.session.done(&annotated());
        assert_eq!(f.session.latest_screenshot(), Some(rec.path.clone()));
        std::fs::remove_file(&rec.path).unwrap();
        assert_eq!(f.session.latest_screenshot(), None);
    }

    // --- Done for an opened file ---------------------------------------------------------------

    /// A PNG of the given size, distinct from any `image_file`.
    fn marked(w: u32, h: u32) -> Vec<u8> {
        encode_png(&image::RgbaImage::from_pixel(
            w,
            h,
            image::Rgba([0, 200, 0, 255]),
        ))
        .unwrap()
    }

    #[test]
    fn clipboard_done_of_an_opened_file_copies_and_sets_latest() {
        let f = fixture();
        let original = image_file(f.dir.path(), "Shot.png", 10, 10, false);
        let before = std::fs::read(&original).unwrap();
        f.session.open_image(&original, true, screen(), 2.);
        let png = marked(10, 10);
        assert!(matches!(f.session.done(&png), FinishOutcome::Saved { .. }));
        assert_eq!(f.clipboard.pngs(), vec![png.clone()]);
        let latest = latest_path(&f).unwrap();
        assert_eq!(std::fs::read(&latest).unwrap(), png);
        assert_ne!(latest, original);
        assert_eq!(std::fs::read(&original).unwrap(), before);
    }

    fn jpeg_file(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        image::RgbImage::from_pixel(12, 8, image::Rgb([9, 9, 9]))
            .save_with_format(&path, image::ImageFormat::Jpeg)
            .unwrap();
        path
    }

    #[test]
    fn done_of_an_opened_jpeg_writes_a_jpeg_beside_it() {
        let f = fixture();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let dir = f.dir.path().join("a");
        let original = jpeg_file(&dir, "IMG_1.jpg");
        let before = std::fs::read(&original).unwrap();
        assert_eq!(
            f.session.open_image(&original, true, screen(), 2.),
            OpenOutcome::Editing
        );
        let png = marked(12, 8);
        assert!(matches!(f.session.done(&png), FinishOutcome::Saved { .. }));
        let edited = std::fs::read(dir.join("IMG_1 edited.jpg")).unwrap();
        assert!(edited.starts_with(&[0xFF, 0xD8]));
        assert!(!dir.join("IMG_1 edited.png").exists());
        assert_eq!(std::fs::read(&original).unwrap(), before);
        // The clipboard copy stays a PNG.
        assert_eq!(f.clipboard.pngs(), vec![png]);
        // No temp file is left in the folder.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }

    #[test]
    fn a_jpeg_is_composited_onto_white_not_the_hidden_color() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("t.png");
        let mut img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 255]));
        // Fully transparent black: dropping alpha would give black.
        for x in 0..8 {
            img.put_pixel(x, 0, image::Rgba([0, 0, 0, 0]));
        }
        img.save(&png).unwrap();
        let jpeg = png_to_jpeg_file(&png).unwrap();
        let back = image::open(&jpeg).unwrap().to_rgb8();
        let p = back.get_pixel(4, 0);
        assert!(p.0.iter().all(|&c| c >= 250), "{p:?}");
    }

    #[test]
    fn a_semi_transparent_pixel_blends_with_white_in_a_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("t.png");
        // Half-transparent black over the whole image: about mid grey on white.
        image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 0, 128]))
            .save(&png)
            .unwrap();
        let jpeg = png_to_jpeg_file(&png).unwrap();
        let back = image::open(&jpeg).unwrap().to_rgb8();
        let p = back.get_pixel(8, 8);
        assert!(p.0.iter().all(|&c| (120..=135).contains(&c)), "{p:?}");
    }

    #[test]
    fn a_second_edit_of_the_same_file_does_not_overwrite() {
        let f = fixture();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let dir = f.dir.path().join("a");
        let original = jpeg_file(&dir, "x.jpg");
        let before = std::fs::read(&original).unwrap();
        f.session.open_image(&original, true, screen(), 2.);
        f.session.done(&marked(12, 8));
        let first = std::fs::read(dir.join("x edited.jpg")).unwrap();
        f.session.open_image(&original, true, screen(), 2.);
        f.session.done(&marked(12, 8));
        assert!(dir.join("x edited (2).jpg").is_file());
        assert_eq!(std::fs::read(dir.join("x edited.jpg")).unwrap(), first);
        assert_eq!(std::fs::read(&original).unwrap(), before);
    }

    #[test]
    fn edit_of_a_missing_file_fails_with_capture_gone() {
        let f = fixture();
        let gone = f.dir.path().join("gone.jpg");
        assert_eq!(
            f.session.open_image(&gone, true, screen(), 2.),
            OpenOutcome::Failed(t("card-capture-gone", &[]))
        );
        assert!(f.session.current().is_none());
        assert_eq!(store_files(&f), 0);
    }

    #[test]
    fn folder_done_saves_beside_the_original() {
        let f = fixture();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let dir = f.dir.path().join("a");
        let original = image_file(&dir, "Shot.png", 10, 10, false);
        let before = std::fs::read(&original).unwrap();
        f.session.open_image(&original, true, screen(), 2.);
        let png = marked(10, 10);
        assert_eq!(
            f.session.done(&png),
            FinishOutcome::Saved {
                folder: "a".into(),
                message: None
            }
        );
        assert_eq!(std::fs::read(dir.join("Shot edited.png")).unwrap(), png);
        assert_eq!(std::fs::read(&original).unwrap(), before);
        assert_eq!(f.clipboard.pngs(), vec![png.clone()]);
        let cards = f.reporter.all();
        assert_eq!(cards.len(), 1);
        let (card, note) = &cards[0];
        assert_eq!(card.status, CardStatus::Done);
        assert_eq!(card.title, "Image saved");
        assert_eq!(card.detail, "a \u{b7} Shot edited.png");
        assert_eq!(card.file, Some(dir.join("Shot edited.png")));
        // An opened image has no picked display.
        assert_eq!(card.display, None);
        assert_eq!(
            note,
            &Some((
                "Image saved".to_string(),
                "Shot edited.png is in a.".to_string()
            ))
        );
        // Again: never overwrites.
        f.session.open_image(&original, true, screen(), 2.);
        f.session.done(&png);
        assert!(dir.join("Shot edited (2).png").is_file());
    }

    // Read-only by Unix mode bits; Windows has no such folder permission to set here.
    #[cfg(unix)]
    #[test]
    fn folder_done_falls_back_when_the_original_folder_is_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let f = fixture();
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let dir = f.dir.path().join("a");
        let original = image_file(&dir, "Shot.png", 10, 10, false);
        f.session.open_image(&original, true, screen(), 2.);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let outcome = f.session.done(&marked(10, 10));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        match outcome {
            FinishOutcome::Saved {
                folder,
                message: Some(m),
            } => {
                assert_eq!(folder, "Downloads");
                assert!(m.contains("Couldn't save next to Shot.png"), "{m}");
            }
            other => panic!("{other:?}"),
        }
        assert!(f
            .downloads
            .join("Screenshot 2026-12-01 at 23.20.03.png")
            .is_file());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn folder_done_of_the_last_screenshot_goes_to_the_save_folder() {
        let f = fixture();
        pick(&f);
        f.session.done(&annotated());
        f.settings.set_goes_to(GoesTo::Folder).unwrap();
        let last = f.session.latest_screenshot().unwrap();
        assert_eq!(
            f.session.open_image(&last, false, screen(), 2.),
            OpenOutcome::Editing
        );
        assert_eq!(
            f.session.done(&annotated()),
            FinishOutcome::Saved {
                folder: "Downloads".into(),
                message: None
            }
        );
        assert!(f
            .downloads
            .join("Screenshot 2026-12-01 at 23.20.03.png")
            .is_file());
    }
}
