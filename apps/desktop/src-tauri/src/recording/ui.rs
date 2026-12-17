//! Tauri glue for screen recording: the record shortcut, the tray menu and title, the
//! recording controls (`#ready`, `#recpill`, `#outline`), the video editor window, and the
//! commands and events of those pages. The rules live in [`RecSession`]; this file moves
//! windows and events.
//!
//! The controls are made hidden at launch, before any recording starts: the Mac recorder
//! leaves out our windows titled [`RECORDING_CONTROLS_TITLE`] that exist when it starts.
//!
//! Two threads follow the session: one acts on every phase change (windows, menu, events),
//! one ticks every 250 ms (the state while recording, the tray, the exports' progress). Both may wait on the session's lock
//! (held while the recorder starts or stops); the main thread never does.

use crate::i18n::t;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::menu::Menu;
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::Shortcut;

use crate::card::ui::{CardActions, CardReporter, Reporter};
use crate::card::{Card, CardAction, CardKind, CardStatus};
use crate::delivery::{folder_display_name, DeliverySettings, LatestCapture};
use crate::recording::deliver::platform_deliver;
use crate::recording::keys::{self, Key};
use crate::recording::model::{Export, Format, Media, Muted, Source, Trim};
use crate::recording::recorder::{
    mic_connected, mic_devices, platform_recorder, DiskSpace, MicDevice, Permission, Recorder,
    RECORDING_CONTROLS_TITLE,
};
use crate::recording::session::{
    Ask, AudioNote, EditorInit, ExportEnd, ExportStatus, JobEnd, JobId, Phase, Pressed, RecSession,
    StopOutcome,
};
use crate::recording::settings::{RecordingConfig, RecordingSettings, StartMode};
use crate::recording::sidecar;
use crate::recording::tray::{self, menu_model, MicLine, TrayMenu};
use crate::screenshot::Rect;
use crate::store::{CaptureKind, CaptureRecord, Store};

/// Rust → pages: the recording's state, every 250 ms while recording or counting down and on
/// every phase change ([`StatePayload`]).
pub const STATE_EVENT: &str = "recording://state";
/// Rust → pages: Discard or Restart from the tray asks first ([`Ask`]); the pill shows it.
pub const ASK_EVENT: &str = "recording://ask";
/// Rust → editor: its close button was the first Esc ("Press Esc again to discard this
/// recording").
pub const ESC_AGAIN_EVENT: &str = "recording://esc-again";
/// The record shortcut while editing: the editor runs Done, and the Video picker opens after.
pub const FINISH_REQUEST_EVENT: &str = "recording://finish-request";
/// The tray icon's id (set by the app), for its title.
pub const TRAY_ID: &str = "main";

pub const READY_LABEL: &str = "recording-ready";
pub const PILL_LABEL: &str = "recording-pill";
pub const OUTLINE_LABEL: &str = "recording-outline";
const EDITOR_LABEL_PREFIX: &str = "recording-editor-";
const RECORDING_FILE: &str = "recording.json";
const TICK: Duration = Duration::from_millis(250);
/// The pill window's size, in points; the page draws within it.
pub const PILL_SIZE: (f64, f64) = (320., 52.);
/// The pill's gap below the recorded area, and from the display's bottom edge.
const PILL_GAP: f64 = 12.;
/// Extra height under the clip for the filmstrip and its label, in points.
const FILMSTRIP_PT: f64 = 120.;
/// The title of the notification when a recording can't be opened again.
fn reopen_failed_title() -> String {
    t("rec-reopen-failed-title", &[])
}
/// How long a closed editor stays hidden before it is destroyed (see the screenshot editor).
const RETIRE_AFTER: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatePayload {
    pub phase: Phase,
    pub elapsed_ms: u64,
    pub disk_warning: bool,
    /// The mic is (or will be) recorded: on, and allowed; while recording, what the take has.
    pub mic: bool,
    /// The Mic setting is on, whatever the permission says.
    pub mic_wanted: bool,
    /// Ready, not recording: the Mic setting is on but the mic the take would use isn't
    /// connected, so the take starts without it. False while recording (`mic` says what the
    /// take has).
    pub mic_missing: bool,
    /// The take's mic is muted (the pill's Mic button); false with no take recording.
    pub mic_muted: bool,
    /// `not_asked`, `allowed` or `denied`.
    pub mic_permission: &'static str,
    /// Computer audio is (or will be) recorded; while recording, what the take has.
    pub computer_audio: bool,
    /// The take's computer audio is muted (the pill's Speaker button); false with no take
    /// recording.
    pub computer_audio_muted: bool,
    /// Why a source the owner pressed stayed off, for a few seconds (the pill's tip).
    pub audio_note: Option<AudioNote>,
    pub show_clicks: bool,
    /// The recorder sees clicks: the ready control offers Show clicks only then.
    pub clicks: bool,
    /// What the export container is called: `WebM` or `MP4`.
    pub video_label: &'static str,
    /// When the recording starts after the pick (the picker's toolbar shows and cycles it).
    pub start: StartMode,
    /// Its length in seconds, also while it is off.
    pub countdown_s: u8,
    /// The record shortcut (an accelerator): it also stops a recording, so the pill's Stop says it.
    pub shortcut: String,
    pub source: Option<Source>,
    /// Where the source is on screen (global points): the picked area or display, or the
    /// followed window (its latest bounds while recording).
    pub frame: Option<Rect>,
    /// Where the full-display windows (`#ready`, `#outline`) are (global points): the page
    /// draws `frame` at `frame - overlay`. On Linux the display's work area (see
    /// [`Recording::control_rect`]), and the pill's window too.
    pub overlay: Option<Rect>,
    /// The display holding `frame` (its id): a window resized on the ready screen becomes an
    /// area there.
    pub display: Option<u32>,
    /// The points at that display's bottom that the Dock takes: the ready control stays above
    /// them, as the picker's toolbar does. 0 without a Dock there (and off macOS).
    pub dock: f64,
    /// Linux, while recording: where the pill sits in its window (which covers `overlay`), in
    /// the window's points; `None` when there's no room for it outside the area. Elsewhere
    /// always `None`: the pill's own window is placed instead.
    pub pill: Option<Rect>,
    /// Elsewhere, while recording: the side of the pill's window kept for its tooltip.
    pub pill_tip: Option<TipSide>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MicState {
    pub mic: bool,
    pub device: Option<String>,
    /// `not_asked`, `allowed` or `denied`.
    pub permission: &'static str,
}

/// What Settings shows in its Screen recordings group and the Microphone permission row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordingView {
    /// Recording works here: macOS 15 or later, Windows 10 2004 or later, or Linux with the
    /// ScreenCast portal and GStreamer's plugins (see [`crate::recording::session::unsupported`]).
    pub supported: bool,
    pub config: RecordingConfig,
    /// `not_asked`, `allowed` or `denied`.
    pub mic_permission: &'static str,
    pub mic_devices: Vec<MicDevice>,
    /// What Settings calls the video format: `MP4`, or `WebM` where the export is WebM (Linux
    /// without an H.264 encoder).
    pub video_label: &'static str,
    /// Why recording is off, when there's more to say than Settings' usual line (Linux: KDE
    /// Plasma on X11). Only when not `supported`.
    pub unsupported_reason: Option<&'static str>,
    /// Why there's no record shortcut on this desktop (Linux: Wayland other than GNOME).
    pub shortcut_error: Option<String>,
}

/// What the record shortcut did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    OpenPicker,
    Stopped,
    /// A take was starting (the portal's dialog up): it is thrown away once started.
    Cancelled,
    /// Waiting for the start key, or counting down: back to nothing, as Esc does.
    CancelledWaiting,
    /// The editor is open: it finishes (Done), then the Video picker opens.
    FinishEditor,
    Ignored,
}

pub struct Recording {
    pub session: Arc<RecSession>,
    pub settings: Arc<RecordingSettings>,
    recorder: Arc<dyn Recorder>,
    latest: Arc<LatestCapture>,
    /// The record shortcut as registered.
    shortcut: Mutex<Option<Shortcut>>,
    /// Serializes shortcut changes; held across the plugin's main-thread waits, so the main
    /// thread never takes it (it takes `shortcut`, briefly).
    changing: Mutex<()>,
    /// A picked window's frame, as the picker saw it (global points).
    picked_frame: Mutex<Option<Rect>>,
    /// Each display's Dock inset in points ([`crate::screenshot::ui::dock_insets`]), read
    /// again on every phase change: AppKit's screens are main-thread only, and the ticker
    /// shouldn't ask four times a second.
    docks: Mutex<HashMap<u32, f64>>,
    /// Linux: each display's work area in points (without the top bar, dock or panels), read
    /// again on every phase change. The control windows cover it rather than the display:
    /// Wayland lets no app place a window, and GNOME puts one as big as the work area at its
    /// corner (a display-sized one went there too, and the outline was drawn 66 × 29 pt off).
    works: Mutex<HashMap<u32, Rect>>,
    /// The phase the windows were last put in step with.
    shown: Mutex<Phase>,
    menu: Mutex<Option<TrayMenu>>,
    /// What the tray last showed, so the ticker only changes what changed.
    title: Mutex<Option<String>>,
    /// The take folder of the last export that failed: the tray says so, and offers Try again
    /// and Open in editor for it, until the owner acts on it, an export of that folder starts,
    /// or a later export ends Ready.
    failed: Mutex<Option<PathBuf>>,
    /// Windows and Linux: the tray shows the recording icon.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
    tray_red: AtomicBool,
    /// The pill is up for this take. Linux has none when the area leaves it no room: Discard
    /// and Restart from the tray then ask in a dialog.
    pill_shown: AtomicBool,
    /// The recording keys registered now ([`keys::wanted`]).
    keys: Mutex<Vec<Key>>,
    /// Until when Esc alone goes back: a take's first seconds.
    esc_until: Mutex<Option<Instant>>,
    /// The side of the pill's window kept for its tooltip, while it is placed.
    pill_tip: Mutex<Option<TipSide>>,
    /// Where exports are saved, for the progress card ("Then copied, and saved to Pictures").
    delivery: Option<Arc<DeliverySettings>>,
    /// Exports that ended lately: the ticker reports no more progress for them, and holds the
    /// lock while it reports, so an end's card always lands after the job's last progress.
    ended: Mutex<EndedJobs>,
    /// The last answer to "is this mic connected": its id, the answer and when it was
    /// asked. Listing the mics can be slow (Linux), and the state is built often.
    mic_seen: Mutex<Option<(String, bool, Instant)>>,
}

/// How long a "connected or not" answer for a mic stays good.
const MIC_SEEN_FOR: Duration = Duration::from_secs(2);

impl Recording {
    /// Done in the editor. An accepted Done of a recording saves its format (a refused GIF
    /// doesn't); a video opened from a file, which can't be a GIF, leaves the setting alone.
    pub fn done(&self, format: Format) -> anyhow::Result<()> {
        let (_, opened) = self.session.done_opened(format)?;
        if !opened {
            if let Err(e) = self.settings.update(|c| c.format = format) {
                eprintln!("recording: saving the format failed: {e}");
            }
        }
        Ok(())
    }

    pub fn new(
        session: Arc<RecSession>,
        settings: Arc<RecordingSettings>,
        recorder: Arc<dyn Recorder>,
        latest: Arc<LatestCapture>,
    ) -> Self {
        Recording {
            session,
            settings,
            recorder,
            latest,
            shortcut: Mutex::new(None),
            changing: Mutex::new(()),
            picked_frame: Mutex::new(None),
            docks: Mutex::new(HashMap::new()),
            works: Mutex::new(HashMap::new()),
            shown: Mutex::new(Phase::Idle),
            menu: Mutex::new(None),
            title: Mutex::new(None),
            failed: Mutex::new(None),
            tray_red: AtomicBool::new(false),
            pill_shown: AtomicBool::new(false),
            keys: Mutex::new(Vec::new()),
            esc_until: Mutex::new(None),
            pill_tip: Mutex::new(None),
            delivery: None,
            ended: Mutex::new(EndedJobs::default()),
            mic_seen: Mutex::new(None),
        }
    }

    /// Whether the mic `device` is connected, remembering the answer for [`MIC_SEEN_FOR`]
    /// per device; `list` (the slow part) runs only when it has to, and not for "default".
    fn mic_is_connected(
        &self,
        device: &str,
        now: Instant,
        list: impl FnOnce() -> Vec<MicDevice>,
    ) -> bool {
        if device == "default" {
            return true;
        }
        if let Some((id, ok, at)) = &*self.mic_seen.lock().unwrap() {
            if id == device && now.saturating_duration_since(*at) < MIC_SEEN_FOR {
                return *ok;
            }
        }
        // The lock is not held while the devices are listed.
        let ok = mic_connected(device, &list());
        *self.mic_seen.lock().unwrap() = Some((device.to_string(), ok, now));
        ok
    }

    /// Reads the save folder from `delivery`, for the progress card.
    pub fn with_delivery(mut self, delivery: Arc<DeliverySettings>) -> Self {
        self.delivery = Some(delivery);
        self
    }

    /// The save folder's name, as the progress card says it.
    fn save_folder(&self) -> String {
        let folder = self.delivery.as_ref().and_then(|d| d.get().folder);
        save_folder_name(
            folder.as_deref(),
            crate::platform::downloads_dir().as_deref(),
        )
    }

    pub fn supported(&self) -> bool {
        self.recorder.supported()
    }

    /// Everything the pages show. Waits on the session's lock: not on the main thread.
    pub fn state(&self, displays: &[(u32, Rect)]) -> StatePayload {
        let cfg = self.settings.get();
        let phase = self.session.phase();
        let source = self.session.source();
        let picked = *self.picked_frame.lock().unwrap();
        let frame = self
            .session
            .bounds()
            .or_else(|| source_frame(source.as_ref()?, picked, displays));
        let overlay = frame.and_then(|f| display_for(f, displays));
        let dock = overlay.map_or(0., |(id, _)| self.dock(id));
        let window = overlay.map(|(id, d)| self.control_rect(id, d));
        let pill = match (phase, frame, window) {
            (Phase::Recording | Phase::Paused, Some(f), Some(w)) if PILL_OUTSIDE_ONLY => {
                pill_in_window(f, w, dock)
            }
            _ => None,
        };
        let live = matches!(phase, Phase::Recording | Phase::Paused);
        // The side the placed window has; before it is placed, the side it will have.
        let placed = *self.pill_tip.lock().unwrap();
        let pill_tip = match (frame, overlay) {
            _ if !live || PILL_OUTSIDE_ONLY => None,
            _ if placed.is_some() => placed,
            (Some(f), Some((id, d))) => {
                pill_spot(cfg.pill_at.get(&id).copied(), f, d, dock).map(|(_, side)| side)
            }
            _ => None,
        };
        let mic_missing = !live
            && cfg.mic_device.is_some()
            && !self.mic_is_connected(&cfg.mic_for_take(), Instant::now(), mic_devices);
        StatePayload {
            phase,
            elapsed_ms: self.session.elapsed_ms(),
            disk_warning: self.session.disk_warning(),
            mic: self.session.recording_mic().unwrap_or(
                cfg.mic_device.is_some()
                    && !mic_missing
                    && self.recorder.mic_permission() == Permission::Allowed,
            ),
            mic_wanted: cfg.mic_device.is_some(),
            mic_missing,
            mic_muted: self.session.recording_mic_muted(),
            mic_permission: self.mic_permission_name(),
            computer_audio: self.session.recording_computer_audio().unwrap_or(cfg.computer_audio),
            computer_audio_muted: self.session.recording_computer_audio_muted(),
            audio_note: self.session.audio_note(),
            show_clicks: cfg.show_clicks,
            clicks: self.recorder.sees_clicks(),
            video_label: video_label(self.recorder.as_ref()),
            // Back from a take, the waiting screen waits for a key.
            start: if self.session.key_wait() {
                StartMode::Key
            } else {
                cfg.start
            },
            countdown_s: cfg.countdown_s,
            shortcut: cfg.shortcut.clone(),
            source,
            frame,
            overlay: window,
            display: overlay.map(|(id, _)| id),
            dock,
            pill,
            pill_tip,
        }
    }

    /// Linux: new work areas, kept like the Dock insets. Empty (no X answer) keeps the last.
    fn set_works(&self, read: HashMap<u32, Rect>) {
        if !read.is_empty() {
            *self.works.lock().unwrap() = read;
        }
    }

    /// Where display `id`'s control windows go: its work area on Linux (when known), else the
    /// whole display `d`.
    fn control_rect(&self, id: u32, d: Rect) -> Rect {
        let works = self.works.lock().unwrap();
        works.get(&id).and_then(|a| a.intersect(&d)).unwrap_or(d)
    }

    /// A new read of the Dock insets; `None` (the read timed out) keeps the last good one,
    /// rather than putting the controls on the Dock until the next phase change.
    fn set_docks(&self, read: Option<HashMap<u32, f64>>) {
        if let Some(docks) = read {
            *self.docks.lock().unwrap() = docks;
        }
    }

    /// The Dock's inset on display `id`, as last read (0 when none).
    fn dock(&self, id: u32) -> f64 {
        self.docks.lock().unwrap().get(&id).copied().unwrap_or(0.)
    }

    /// Whether the tray says the last export failed. An export of the failed folder running
    /// again (Try again, or the editor's Done) settles it.
    fn has_failed(&self, exports: &[ExportStatus]) -> bool {
        let mut failed = self.failed.lock().unwrap();
        if failed
            .as_ref()
            .is_some_and(|dir| exports.iter().any(|e| &e.dir == dir))
        {
            *failed = None;
        }
        failed.is_some()
    }

    /// An export ended: a failure is offered again (Try again, Open in editor) until the owner
    /// acts on it, an export of it starts, or a later export ends Ready. A cancel is no failure.
    fn note_export_end(&self, job: &JobEnd) {
        let mut failed = self.failed.lock().unwrap();
        match &job.export {
            Export::Ready => *failed = None,
            Export::Failed { reason } if reason != "cancelled" => *failed = Some(job.dir.clone()),
            _ => {}
        }
    }

    fn model(
        &self,
        phase: Phase,
        elapsed_ms: u64,
        exports: &[ExportStatus],
    ) -> Vec<tray::MenuItem> {
        let failed = self.has_failed(exports);
        // The same choice as the pill's Mic button: turn an off mic on, or mute / unmute.
        let mic = self.session.recording_mic().map(|on| {
            if !on {
                MicLine::TurnOn
            } else if self.session.recording_mic_muted() {
                MicLine::Unmute
            } else {
                MicLine::Mute
            }
        });
        let model = menu_model(phase, self.supported(), elapsed_ms, exports, failed, mic);
        menu_for_platform(model, cfg!(target_os = "macos"), self.supported())
    }

    /// The menu and title for `phase`, or `None` when the session has moved on since (a
    /// render worked out before a stop or an export's end would undo the newer one).
    fn tray_update(
        &self,
        phase: Phase,
        elapsed_ms: u64,
    ) -> Option<(Vec<tray::MenuItem>, Option<String>)> {
        if self.session.current_phase() != phase {
            return None;
        }
        let exports = self.session.exports();
        let failed = self.has_failed(&exports);
        Some((
            self.model(phase, elapsed_ms, &exports),
            tray_title(phase, elapsed_ms, &exports, failed),
        ))
    }

    /// The menu and the tray title, changed only where they differ; a stale phase is
    /// dropped. Both threads render under the menu lock, so the check and the render are one
    /// step. Any thread but the main.
    fn refresh_tray(&self, app: &AppHandle, phase: Phase, elapsed_ms: u64) {
        let mut menu = self.menu.lock().unwrap();
        let Some((model, title)) = self.tray_update(phase, elapsed_ms) else {
            return;
        };
        if let Some(menu) = menu.as_mut() {
            menu.render(&model);
        }
        let mut shown = self.title.lock().unwrap();
        if *shown != title {
            #[cfg(target_os = "macos")]
            if let Some(t) = app.tray_by_id(TRAY_ID) {
                let _ = t.set_title(title.as_deref());
            }
            #[cfg(target_os = "windows")]
            if let Some(t) = app.tray_by_id(TRAY_ID) {
                let _ = t.set_tooltip(Some(tray_tooltip(title.as_deref())));
            }
            // AppIndicator shows the title next to the icon (GNOME; KDE Plasma ignores it, and its
            // tooltip stays the app's name); it has no tooltip of its own.
            #[cfg(target_os = "linux")]
            if let Some(t) = app.tray_by_id(TRAY_ID) {
                let _ = t.set_title(title.as_deref());
            }
            *shown = title;
        }
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let red = matches!(phase, Phase::Recording | Phase::Paused);
            if self.tray_red.load(Ordering::Relaxed) != red {
                if let Some(t) = app.tray_by_id(TRAY_ID) {
                    // Remembered only when set, so a failure is tried again next refresh.
                    if t.set_icon(Some(tray_icon(red))).is_ok() {
                        self.tray_red.store(red, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    fn mic_permission_name(&self) -> &'static str {
        match self.recorder.mic_permission() {
            Permission::NotAsked => "not_asked",
            Permission::Allowed => "allowed",
            Permission::Denied => "denied",
        }
    }

    fn mic_state(&self) -> MicState {
        let cfg = self.settings.get();
        MicState {
            mic: cfg.mic_device.is_some(),
            device: cfg.mic_device,
            permission: self.mic_permission_name(),
        }
    }

    /// The tray's Try again or Open in editor, for the export that failed last. Returns its
    /// take's folder.
    fn after_failure(&self, how: Redo) -> anyhow::Result<PathBuf> {
        let Some(dir) = self.failed.lock().unwrap().clone() else {
            anyhow::bail!("There's no recording to reopen");
        };
        self.redo(&dir, how).map(|()| dir)
    }

    /// Try again, Save as MP4 or Open in editor for the take in `dir`, from the tray or its
    /// card; the editor opens on the phase change, as Edit Last does. When the tray offers this
    /// take, its failure clears, and comes back if this fails too, so Try again stays on offer.
    fn redo(&self, dir: &Path, how: Redo) -> anyhow::Result<()> {
        let was = {
            let mut failed = self.failed.lock().unwrap();
            if failed.as_deref() == Some(dir) {
                failed.take()
            } else {
                None
            }
        };
        let result = match how {
            Redo::Retry => self.session.retry_export(dir).map(|_| ()),
            Redo::AsMp4 => self.session.retry_as_mp4(dir).map(|_| ()),
            Redo::Open => self.session.reopen(dir).map(|_| ()),
        };
        if let (Err(_), Some(dir)) = (&result, was) {
            // Unless a later failure took its place.
            self.failed.lock().unwrap().get_or_insert(dir);
        }
        result
    }

    /// Settings' recording group. Devices are listed only where recording is supported.
    pub fn view(&self, devices: impl FnOnce() -> Vec<MicDevice>) -> RecordingView {
        let supported = self.supported();
        RecordingView {
            supported,
            config: self.settings.get(),
            mic_permission: self.mic_permission_name(),
            mic_devices: if supported { devices() } else { Vec::new() },
            video_label: video_label(self.recorder.as_ref()),
            unsupported_reason: if supported { None } else { self.recorder.unsupported_reason() },
            shortcut_error: None,
        }
    }

    /// Settings' Microphone: a device, or `None` for off. A device also becomes the one the
    /// ready control's Mic restores, and the first one asks for permission, as turning Mic on
    /// does there.
    pub fn set_mic_device(&self, device: Option<String>) -> Result<RecordingConfig, String> {
        let device = device.filter(|d| !d.is_empty());
        let cfg = self
            .settings
            .update(|c| {
                if device.is_some() {
                    c.last_mic_device = device.clone();
                }
                c.mic_device = device;
            })
            .map_err(|e| t("error-save-microphone", &[("error", e.to_string().into())]))?;
        if cfg.mic_device.is_some() && self.recorder.mic_permission() == Permission::NotAsked {
            self.recorder.request_mic();
        }
        Ok(cfg)
    }
}

/// Off the Mac, "Record Screen" is in the menu only where recording is supported: there is no
/// "Needs macOS 15" for a Linux desktop or a Windows older than 2004.
fn menu_for_platform(
    mut model: Vec<tray::MenuItem>,
    is_mac: bool,
    supported: bool,
) -> Vec<tray::MenuItem> {
    if !is_mac && !supported {
        model.retain(|i| i.id != tray::RECORD_SCREEN);
    }
    model
}

/// The tray's tooltip (Windows): the app's name, and the tray title after it when there is one.
pub fn tray_tooltip(title: Option<&str>) -> String {
    match title {
        Some(t) => format!("SnapToCursor · {t}"),
        None => "SnapToCursor".into(),
    }
}

/// `rgba` (`w` × `h`, 4 bytes a pixel) with a red dot (`#ff3b30`, radius 7 px) in the
/// bottom-right corner, edge pixels blended for a smooth rim.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux", test)), allow(dead_code))]
fn with_recording_dot(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    const R: f32 = 7.;
    let (cx, cy) = (w as f32 - R - 1., h as f32 - R - 1.);
    let mut out = rgba.to_vec();
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let cover = (R + 0.5 - d).clamp(0., 1.);
            if cover > 0. {
                let i = ((y * w + x) * 4) as usize;
                let dot: [u8; 3] = [0xff, 0x3b, 0x30];
                for (c, v) in dot.iter().enumerate() {
                    out[i + c] = (f32::from(out[i + c]) * (1. - cover) + f32::from(*v) * cover)
                        .round() as u8;
                }
                out[i + 3] = out[i + 3].max((cover * 255.).round() as u8);
            }
        }
    }
    out
}

/// The tray icon (Windows, Linux): the app's, or with the recording dot. Built once.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn tray_icon(recording: bool) -> tauri::image::Image<'static> {
    use std::sync::OnceLock;
    static ICONS: OnceLock<(tauri::image::Image<'static>, tauri::image::Image<'static>)> =
        OnceLock::new();
    let (normal, red) = ICONS.get_or_init(|| {
        let img = image::load_from_memory(include_bytes!("../../icons/32x32.png"))
            .expect("the tray icon decodes")
            .to_rgba8();
        let (w, h) = img.dimensions();
        let red = with_recording_dot(img.as_raw(), w, h);
        (
            tauri::image::Image::new_owned(img.into_raw(), w, h),
            tauri::image::Image::new_owned(red, w, h),
        )
    });
    if recording { red } else { normal }.clone()
}

/// The tray's title (macOS): `● m:ss` while recording; else the newest export's progress
/// (`GIF 37%`); else `⚠︎` after a failed export (there is no ring or red icon art yet).
pub fn tray_title(
    phase: Phase,
    elapsed_ms: u64,
    exports: &[ExportStatus],
    failed: bool,
) -> Option<String> {
    if matches!(phase, Phase::Recording | Phase::Paused) {
        return Some(format!("● {}", tray::fmt_elapsed(elapsed_ms)));
    }
    if let Some(e) = exports.last() {
        return Some(format!("{} {}%", tray::format_name(e.format), e.pct));
    }
    (phase == Phase::Idle && failed).then(|| "\u{26A0}\u{FE0E}".into())
}

/// The record shortcut: Idle opens the picker in Video mode, Ready or Countdown goes back to
/// nothing (the same shortcut closes what it opened), Recording or Paused stops (the editor
/// then opens, or for a take picked with ⌥ its export starts), Editing asks the editor to
/// finish. Blocks while stopping.
pub fn on_record_shortcut(session: &RecSession) -> ShortcutAction {
    if session.cancel_start() {
        return ShortcutAction::Cancelled;
    }
    match session.phase() {
        Phase::Idle if session.can_start() => ShortcutAction::OpenPicker,
        Phase::Ready | Phase::Countdown if session.cancel_waiting() => {
            ShortcutAction::CancelledWaiting
        }
        Phase::Editing => ShortcutAction::FinishEditor,
        Phase::Recording | Phase::Paused => match session.stop() {
            Ok(_) => ShortcutAction::Stopped,
            Err(e) => {
                eprintln!("recording: stop failed: {e:#}");
                ShortcutAction::Ignored
            }
        },
        _ => ShortcutAction::Ignored,
    }
}

/// The editor's trim, clamped by the session (kept in order, at least 1 s, within the take).
pub fn set_trim(session: &RecSession, start_ms: u64, end_ms: u64) -> Trim {
    session.set_trim(Trim { start_ms, end_ms })
}

/// Edit Last Capture: the recording when it is the latest capture, or newer than it (a
/// recording whose export failed or was cancelled never becomes the latest).
pub fn edit_last_is_recording(
    latest: Option<&CaptureRecord>,
    last_recording: Option<&CaptureRecord>,
) -> bool {
    match (latest, last_recording) {
        (Some(l), _) if l.kind == CaptureKind::Recording => true,
        (Some(l), Some(r)) => r.captured_at > l.captured_at,
        (None, Some(_)) => true,
        (_, None) => false,
    }
}

/// Where a source is on screen: a display's frame, the area, or the picked window's frame.
fn source_frame(source: &Source, picked: Option<Rect>, displays: &[(u32, Rect)]) -> Option<Rect> {
    let display = |id: u32| displays.iter().find(|(d, _)| *d == id).map(|(_, f)| *f);
    match source {
        Source::Display { id } => display(*id),
        Source::Area { rect, .. } => Some(*rect),
        Source::Window { .. } => picked,
    }
}

/// The display holding the frame's centre, else the first.
fn display_for(frame: Rect, displays: &[(u32, Rect)]) -> Option<(u32, Rect)> {
    let c = crate::screenshot::Point {
        x: frame.x + frame.w / 2.,
        y: frame.y + frame.h / 2.,
    };
    displays
        .iter()
        .find(|(_, d)| d.contains(c))
        .or(displays.first())
        .copied()
}

/// Linux: the ScreenCast portal can't leave our windows out, so the pill is never inside the
/// recorded area (see [`pill_frame`]).
const PILL_OUTSIDE_ONLY: bool = cfg!(target_os = "linux");

/// The pill: centred under the recorded area, or at the display's bottom centre when there's
/// no room below it (a whole screen). Either way above the Dock, which takes `dock` points at
/// the display's bottom.
///
/// `outside_only` (Linux, where the pill would be in the video): under the area, else above
/// it, else to its right, else to its left, each wholly on the display and clear of the area.
/// `None` when none fits (a whole screen): then there's no pill, and the tray and the record
/// shortcut control the take.
pub fn pill_frame(frame: Rect, display: Rect, dock: f64, outside_only: bool) -> Option<Rect> {
    let (w, h) = PILL_SIZE;
    let bottom_edge = display.y + display.h - dock.max(0.);
    let bottom = bottom_edge - h - PILL_GAP;
    let below = frame.y + frame.h + PILL_GAP;
    if !outside_only {
        let (cx, y) = if below <= bottom {
            (frame.x + frame.w / 2., below)
        } else {
            (display.x + display.w / 2., bottom)
        };
        let x = (cx - w / 2.).clamp(display.x, display.x + display.w - w);
        return Some(Rect { x, y, w, h });
    }
    let centred_x = (frame.x + frame.w / 2. - w / 2.).clamp(display.x, display.x + display.w - w);
    let centred_y = (frame.y + frame.h / 2. - h / 2.).clamp(display.y, bottom_edge - h);
    let candidates = [
        Rect { x: centred_x, y: below, w, h },
        Rect { x: centred_x, y: frame.y - PILL_GAP - h, w, h },
        Rect { x: frame.x + frame.w + PILL_GAP, y: centred_y, w, h },
        Rect { x: frame.x - PILL_GAP - w, y: centred_y, w, h },
    ];
    // Under the area (the first) keeps the gap above the bottom edge, as on the Mac and Windows.
    let on_display = |i: usize, p: &Rect| {
        let max_y = if i == 0 { bottom } else { bottom_edge - h };
        p.x >= display.x && p.y >= display.y && p.x + p.w <= display.x + display.w && p.y <= max_y
    };
    let clear = |p: &Rect| {
        p.x >= frame.x + frame.w
            || p.x + p.w <= frame.x
            || p.y >= frame.y + frame.h
            || p.y + p.h <= frame.y
    };
    candidates
        .into_iter()
        .enumerate()
        .find(|(i, p)| on_display(*i, p) && clear(p))
        .map(|(_, p)| p)
}

/// Linux: the pill inside its window, which covers `window` (global points): where
/// [`pill_frame`] puts it, outside the area, in the window's own points.
pub fn pill_in_window(frame: Rect, window: Rect, dock: f64) -> Option<Rect> {
    let p = pill_frame(frame, window, dock, true)?;
    Some(Rect {
        x: p.x - window.x,
        y: p.y - window.y,
        ..p
    })
}

/// Linux: every display's work area; nothing elsewhere.
fn work_areas() -> HashMap<u32, Rect> {
    #[cfg(target_os = "linux")]
    return crate::screenshot::linux_grab::work_areas();
    #[cfg(not(target_os = "linux"))]
    HashMap::new()
}

fn state(app: &AppHandle) -> Option<Arc<Recording>> {
    app.try_state::<Arc<Recording>>().map(|s| s.inner().clone())
}

/// A recording is set up, counting down, running or paused: a phone capture is not pasted
/// then. Reads the phase as last published, so it never waits on the session.
pub fn holds_paste(app: &AppHandle) -> bool {
    state(app).is_some_and(|r| busy(r.session.current_phase()))
}

/// Video picks being handed to the recording: the picker has ended, and the phase isn't
/// published yet (see [`handover`]).
static HANDING_OVER: AtomicUsize = AtomicUsize::new(0);

/// A Video pick is on its way to becoming a recording: neither the picker nor the recording
/// phase shows it. Lock-free.
pub fn starting_from_pick() -> bool {
    HANDING_OVER.load(Ordering::SeqCst) > 0
}

/// Counts one handover in [`HANDING_OVER`] while alive (also when its future is dropped).
struct Handover;

impl Handover {
    fn begin() -> Handover {
        HANDING_OVER.fetch_add(1, Ordering::SeqCst);
        Handover
    }
}

impl Drop for Handover {
    fn drop(&mut self) {
        HANDING_OVER.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Ends the pick (`end_pick`), then awaits `start`, which publishes the recording's phase, with
/// [`starting_from_pick`] true from before the pick ends until `start` has ended, however it
/// ends: something in progress never looks like nothing.
async fn handover<T>(end_pick: impl FnOnce(), start: impl std::future::Future<Output = T>) -> T {
    let _handing_over = Handover::begin();
    end_pick();
    start.await
}

/// A recording is set up, counting down, running or paused (see [`holds_paste`]).
fn busy(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::Ready | Phase::Countdown | Phase::Recording | Phase::Paused
    )
}

/// The record shortcut as Settings has it (an accelerator); `None` before setup.
pub fn shortcut_accelerator(app: &AppHandle) -> Option<String> {
    state(app).map(|r| r.settings.get().shortcut)
}

/// Whether this Mac records (macOS 15+); false before setup.
pub fn supported(app: &AppHandle) -> bool {
    state(app).is_some_and(|r| r.supported())
}

/// Whether the picker offers Video: supported, and no recording, editor or export open.
/// Reads the published phase only, so any thread may ask.
pub fn video_offered(app: &AppHandle) -> bool {
    state(app).is_some_and(|r| offers_video(r.supported(), r.session.current_phase()))
}

fn offers_video(supported: bool, phase: Phase) -> bool {
    supported && phase == Phase::Idle
}

/// Whether a Video pick can become (or resize) the ready state now; checked before the pick
/// is ended, so a refused pick stays open.
fn can_take_pick(supported: bool, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Ready | Phase::Countdown => Ok(()),
        Phase::Idle if supported => Ok(()),
        Phase::Idle => Err(crate::recording::session::unsupported()),
        _ => Err(t("error-recording-open", &[])),
    }
}

/// Sets up recording: marks interrupted recordings failed, makes the session, and on macOS
/// 15+ the hidden controls, the record shortcut and the threads that follow the session.
/// Call from `setup` (main thread), after screenshots' setup installed the shortcut plugin.
pub fn setup(
    app: &AppHandle,
    data_dir: &Path,
    store: Arc<Store>,
    latest: Arc<LatestCapture>,
    delivery: Arc<DeliverySettings>,
) {
    // Before recovering: a take discarded while its per-source job ran must not come back.
    let discarded = crate::recording::sidecar::remove_discarded(store.captures_dir());
    if discarded > 0 {
        eprintln!("recording: removed {discarded} discarded take(s)");
    }
    let recovered = store.recover_recordings();
    eprintln!(
        "recording: {} interrupted recording(s) marked failed",
        recovered.len()
    );
    let removed = crate::recording::sidecar::remove_leftovers(store.captures_dir());
    if removed > 0 {
        eprintln!("recording: removed {removed} leftover sound file(s)");
    }
    let settings = RecordingSettings::load(&data_dir.join(RECORDING_FILE));
    let recorder = platform_recorder(&crate::config::Paths::under(data_dir).screencast_token_file);
    let session = RecSession::new(
        store,
        settings.clone(),
        recorder.clone(),
        Arc::new(DiskSpace),
        latest.clone(),
        platform_deliver(delivery.clone()),
    );
    let rec = Arc::new(Recording::new(session, settings, recorder, latest).with_delivery(delivery));
    app.manage(rec.clone());
    if !rec.supported() {
        #[cfg(target_os = "linux")]
        set_up_once_supported(app.clone(), rec);
        return;
    }
    set_up_controls(app, rec);
}

/// How long to wait before asking the ScreenCast portal again, after `pause`: doubling, up to
/// a minute.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn next_portal_pause(pause: std::time::Duration) -> std::time::Duration {
    (pause * 2).min(std::time::Duration::from_secs(60))
}

/// Linux: the ScreenCast portal is asked in the background (at login it may still be
/// starting, and asking held up the app's start). Once it says yes, the controls, the shortcut
/// and the tray's Record Screen follow; while it gives no answer it is asked again.
#[cfg(target_os = "linux")]
fn set_up_once_supported(app: AppHandle, rec: Arc<Recording>) {
    let _ = std::thread::Builder::new()
        .name("rec-setup".into())
        .spawn(move || {
            let mut pause = std::time::Duration::from_secs(1);
            loop {
                match crate::recording::linux::wait_supported(std::time::Duration::from_secs(15)) {
                    Some(true) => break,
                    Some(false) => return,
                    None => {
                        std::thread::sleep(pause);
                        pause = next_portal_pause(pause);
                    }
                }
            }
            eprintln!("recording: the ScreenCast portal answered; recording is on");
            let (a, r) = (app.clone(), rec.clone());
            if let Err(e) = app.run_on_main_thread(move || set_up_controls(&a, r)) {
                eprintln!("recording: could not set up the controls: {e}");
                return;
            }
            rec.refresh_tray(&app, Phase::Idle, 0);
        });
}

/// The hidden controls, the record shortcut and the threads that follow the session. Main
/// thread.
fn set_up_controls(app: &AppHandle, rec: Arc<Recording>) {
    for (label, route) in [
        (READY_LABEL, "ready"),
        (PILL_LABEL, "recpill"),
        (OUTLINE_LABEL, "outline"),
    ] {
        if let Err(e) = build_control(app, label, route) {
            eprintln!("recording: could not build the {route} window: {e}");
        }
    }
    register_shortcut(app, &rec);
    follow_phases(app.clone(), rec.clone());
    follow_settings(app.clone(), rec.clone());
    follow_stopping(app.clone(), rec.clone());
    follow_sidecars(app.clone(), rec.clone());
    follow_exports(app.clone(), rec.clone());
    #[cfg(not(target_os = "linux"))]
    follow_pill_pointer(app.clone(), rec.clone());
    let meter_rec = rec.clone();
    let level_rec = rec.clone();
    crate::recording::meter::start(
        app.clone(),
        move |_| meter_wants(&meter_rec),
        move |level| level_rec.session.note_level(level),
    );
    tick(app.clone(), rec);
}

/// The mic the level meter opens now: the take's while it records the mic unmuted (for the
/// pill); before a take starts (the ready screen and its countdown), the one it will record, so
/// its Mic button shows the level as the picker's does; else the picker's (see
/// [`crate::recording::meter::wanted`]) while idle.
fn meter_wants(rec: &Recording) -> Option<String> {
    if let Some(mic) = rec.session.metered_mic() {
        return Some(mic);
    }
    let before_take = matches!(rec.session.current_phase(), Phase::Ready | Phase::Countdown);
    let video = crate::screenshot::ui::picking_video();
    if !before_take && (!video || rec.session.current_phase() != Phase::Idle) {
        return None;
    }
    let cfg = rec.settings.get();
    let permission = rec.recorder.mic_permission();
    crate::recording::meter::wanted(true, cfg.mic_device.as_deref(), permission)
}

fn register_shortcut(app: &AppHandle, rec: &Recording) {
    let accelerator = rec.settings.get().shortcut;
    let parsed: Shortcut = match accelerator.parse() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("recording: {accelerator} isn't a shortcut: {e}");
            return;
        }
    };
    match RealPlugin(app).register(parsed) {
        Ok(()) => *rec.shortcut.lock().unwrap() = Some(parsed),
        Err(e) => eprintln!("recording: could not register {accelerator}: {e}"),
    }
}

/// The global-shortcut plugin, as `change_shortcut` uses it. Its calls wait on the main
/// thread, so no lock the main thread takes may be held across them.
trait ShortcutPlugin {
    fn register(&self, shortcut: Shortcut) -> Result<(), String>;
    fn unregister(&self, shortcut: Shortcut);
}

/// The plugin, or on Linux whatever the desktop allows (see `screenshot::linux_shortcut`):
/// GNOME's custom shortcut running `snaptocursor --record`, the plugin on other X11 desktops,
/// nothing on other Wayland desktops.
struct RealPlugin<'a>(&'a AppHandle);

impl ShortcutPlugin for RealPlugin<'_> {
    fn register(&self, shortcut: Shortcut) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            use crate::screenshot::linux_shortcut::{
                register_gnome_record, route, Route, NO_RECORD_SHORTCUT_HERE,
            };
            match route() {
                Route::Plugin => {}
                // `into_string` is `shift+alt+Digit2`, which GNOME's binding rule reads.
                Route::Gnome => {
                    return register_gnome_record(
                        &shortcut.into_string(),
                        &self.0.config().identifier,
                    )
                }
                Route::None => return Err(NO_RECORD_SHORTCUT_HERE.into()),
            }
        }
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        self.0
            .global_shortcut()
            .register(shortcut)
            .map_err(|e| e.to_string())
    }
    fn unregister(&self, shortcut: Shortcut) {
        #[cfg(target_os = "linux")]
        {
            use crate::screenshot::linux_shortcut::{route, unregister_gnome_record, Route};
            match route() {
                Route::Plugin => {}
                Route::Gnome => return unregister_gnome_record(),
                Route::None => return,
            }
        }
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        let _ = self.0.global_shortcut().unregister(shortcut);
    }
}

/// Why this desktop has no record shortcut (Linux: Wayland other than GNOME), if it has none.
fn record_shortcut_unavailable() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        use crate::screenshot::linux_shortcut::{route, Route, NO_RECORD_SHORTCUT_HERE};
        if route() == Route::None {
            return Some(NO_RECORD_SHORTCUT_HERE.into());
        }
    }
    None
}

/// What Settings says under the record shortcut: why this desktop has none, or, when another
/// app held it as SnapToCursor started, that it is in use (as the screenshot shortcut says).
fn shortcut_problem(unavailable: Option<String>, registered: bool) -> Option<String> {
    unavailable.or_else(|| (!registered).then(crate::commands::shortcut_in_use))
}

/// Makes `accelerator` the record shortcut at once. One that is invalid, or that another app
/// holds, changes nothing (the old one stays registered).
pub fn change_shortcut(app: &AppHandle, accelerator: &str) -> Result<RecordingConfig, String> {
    let rec = state(app).ok_or_else(|| t("error-recording-unavailable", &[]))?;
    if !rec.supported() {
        return Err(crate::recording::session::unsupported());
    }
    crate::commands::validate_shortcut(accelerator)?;
    if let Some(why) = record_shortcut_unavailable() {
        return Err(why);
    }
    let parsed: Shortcut = accelerator
        .parse()
        .map_err(|_| crate::commands::invalid_shortcut())?;
    // The tray shows the new shortcut from this worker thread, under the menu lock like
    // `refresh_tray`: the item setters marshal to the main thread and wait, so the main thread
    // must never take that lock.
    swap_shortcut(&rec, &RealPlugin(app), parsed, accelerator, &|acc| {
        if let Some(menu) = rec.menu.lock().unwrap().as_ref() {
            if let Err(e) = menu.set_shortcut(acc) {
                eprintln!("recording: the menu can't show {acc}: {e}");
            }
        }
    })
}

/// The register/save steps of [`change_shortcut`]. `rec.shortcut` (which the main thread's
/// shortcut handler locks) is held only to read and to store; the plugin calls and the file
/// write run without it, serialized by `changing` instead. `saved` runs after a successful
/// change, still under `changing`, so two changes can't leave the tray on the older one.
fn swap_shortcut(
    rec: &Recording,
    plugin: &dyn ShortcutPlugin,
    parsed: Shortcut,
    accelerator: &str,
    saved: &dyn Fn(&str),
) -> Result<RecordingConfig, String> {
    let _changing = rec.changing.lock().unwrap();
    let old = *rec.shortcut.lock().unwrap();
    if old == Some(parsed) {
        return Ok(rec.settings.get());
    }
    if let Some(old) = old {
        plugin.unregister(old);
    }
    let put_back = || {
        if let Some(old) = old {
            if plugin.register(old).is_err() {
                *rec.shortcut.lock().unwrap() = None;
            }
        }
    };
    if plugin.register(parsed).is_err() {
        put_back();
        return Err(crate::commands::shortcut_in_use());
    }
    match rec
        .settings
        .update(|c| c.shortcut = accelerator.to_string())
    {
        Ok(cfg) => {
            *rec.shortcut.lock().unwrap() = Some(parsed);
            saved(accelerator);
            Ok(cfg)
        }
        Err(e) => {
            plugin.unregister(parsed);
            put_back();
            Err(t("error-save-shortcut", &[("error", e.to_string().into())]))
        }
    }
}

/// The recording group for Settings; `None` before recording is set up.
pub fn settings_view(app: &AppHandle) -> Option<RecordingView> {
    state(app).map(|r| {
        let mut view = r.view(mic_devices);
        if view.supported {
            let registered = r.shortcut.lock().unwrap().is_some();
            view.shortcut_error = shortcut_problem(record_shortcut_unavailable(), registered);
        }
        view
    })
}

/// A Settings setter: changes the recording config and returns it.
pub fn update_settings(
    app: &AppHandle,
    f: impl FnOnce(&mut RecordingConfig),
) -> Result<RecordingConfig, String> {
    let rec = state(app).ok_or_else(|| t("error-recording-unavailable", &[]))?;
    rec.settings
        .update(f)
        .map_err(|e| t("error-save-setting", &[("error", e.to_string().into())]))
}

/// Settings' Microphone.
pub fn set_mic_device(app: &AppHandle, device: Option<String>) -> Result<RecordingConfig, String> {
    state(app)
        .ok_or_else(|| t("error-recording-unavailable", &[]))?
        .set_mic_device(device)
}

/// The global-shortcut plugin's handler: true when `shortcut` is the record shortcut (then
/// handled here), false for the screenshot shortcut.
pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut) -> bool {
    let Some(rec) = state(app) else {
        return false;
    };
    if rec.shortcut.lock().unwrap().as_ref() == Some(shortcut) {
        record_shortcut_pressed(app);
        return true;
    }
    match Key::of(shortcut) {
        Some(key) if rec.keys.lock().unwrap().contains(&key) => {
            let app = app.clone();
            // The session may wait on the recorder: off the main thread.
            std::thread::spawn(move || on_key(&app, &rec, key));
            true
        }
        _ => false,
    }
}

/// A recording key ([`keys`]). Restart, Discard and Back ask first past 10 s, and the same key
/// again says yes.
fn on_key(app: &AppHandle, rec: &Recording, key: Key) {
    let s = &rec.session;
    let again = |ask: Ask| s.open_ask() == ask && s.confirm_ask(ask);
    match key {
        Key::Esc | Key::Back if TRAY_DIALOG.load(Ordering::SeqCst) => {}
        Key::Esc | Key::Back => ask_from_tray(app, rec, s.back()),
        Key::Pause if s.phase() == Phase::Paused => s.resume(),
        Key::Pause => s.pause(),
        Key::Mic => {
            // Worked or not (a failure leaves a note): the pill and the menu show it now, not at
            // the next tick.
            let _ = s.toggle_mic();
            crate::recording::meter::kick();
            let st = rec.state(&crate::screenshot::display_frames());
            let _ = app.emit(STATE_EVENT, &st);
            rec.refresh_tray(app, st.phase, st.elapsed_ms);
        }
        Key::Restart | Key::Discard if TRAY_DIALOG.load(Ordering::SeqCst) => {}
        Key::Restart if again(Ask::ConfirmRestart) => {}
        Key::Restart => ask_from_tray(app, rec, s.restart()),
        Key::Discard if again(Ask::ConfirmDiscard) => {}
        Key::Discard => ask_from_tray(app, rec, s.discard()),
    }
}

/// Registers the recording keys `phase` wants and lets go of the rest. Waits on the main
/// thread: a background thread only.
fn sync_keys(app: &AppHandle, rec: &Recording, phase: Phase) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    // Linux without the plugin (GNOME on Wayland, other Wayland desktops): the menu and the pill.
    #[cfg(target_os = "linux")]
    {
        use crate::screenshot::linux_shortcut::{route, Route};
        if route() != Route::Plugin {
            return;
        }
    }
    let esc = rec.esc_until.lock().unwrap().is_some_and(|t| Instant::now() < t);
    let want = keys::wanted(phase, esc);
    let mut live = rec.keys.lock().unwrap();
    let gs = app.global_shortcut();
    for k in live.clone() {
        if !want.contains(&k) {
            let _ = gs.unregister(k.shortcut());
            live.retain(|l| *l != k);
        }
    }
    for k in want {
        if live.contains(&k) {
            continue;
        }
        match gs.register(k.shortcut()) {
            Ok(()) => live.push(k),
            // Another app has it: the menu and the pill still do the job.
            Err(e) => eprintln!("recording: {} is taken: {e}", k.accelerator()),
        }
    }
}

/// A take started: Esc alone goes back for its first seconds, then reaches the apps again.
fn open_esc_window(app: &AppHandle, rec: &Arc<Recording>) {
    *rec.esc_until.lock().unwrap() = Some(Instant::now() + keys::ESC_WINDOW);
    let (app, rec) = (app.clone(), rec.clone());
    let _ = std::thread::Builder::new()
        .name("rec-esc".into())
        .spawn(move || {
            std::thread::sleep(keys::ESC_WINDOW);
            sync_keys(&app, &rec, rec.session.current_phase());
        });
}

/// The notification for the record shortcut where recording is off: the recorder's reason,
/// else the platform's line. None where recording works.
fn unsupported_notice(rec: &Recording) -> Option<(String, String)> {
    (!rec.supported()).then(|| {
        let why = rec.recorder.unsupported_reason();
        (
            t("rec-cannot-record-title", &[]),
            why.map(str::to_string).unwrap_or_else(crate::recording::session::unsupported),
        )
    })
}

/// The record shortcut, however it arrived (the plugin, or on Linux `snaptocursor --record`
/// from GNOME's custom shortcut): opens the picker in Video mode, or stops a recording. Where
/// recording is off it says why (GNOME's shortcut stays bound).
pub fn record_shortcut_pressed(app: &AppHandle) {
    let Some(rec) = state(app) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        // Just after login the portal may not have answered yet.
        #[cfg(target_os = "linux")]
        let _ = crate::recording::linux::wait_supported(Duration::from_secs(10));
        if let Some((title, body)) = unsupported_notice(&rec) {
            crate::notify::app_notifier(&app).notify(&title, &body);
            return;
        }
        match on_record_shortcut(&rec.session) {
            ShortcutAction::OpenPicker => crate::screenshot::ui::record_screen(&app),
            ShortcutAction::FinishEditor => {
                for (label, _) in app.webview_windows() {
                    if is_editor(&label) {
                        let _ = app.emit_to(EventTarget::webview_window(label), FINISH_REQUEST_EVENT, ());
                    }
                }
            }
            _ => {}
        }
    });
}

/// The screenshot shortcut (or Take Screenshot): a recording still waiting for its start key
/// or counting down goes back to nothing first, so the Photo picker never opens over it.
pub fn cancel_waiting(app: &AppHandle) -> bool {
    state(app).is_some_and(|r| r.session.cancel_waiting())
}

/// Puts the recording lines in the tray menu, around its Take Screenshot item, and keeps them
/// in step from then on.
pub fn install_menu(app: &AppHandle, menu: &Menu<Wry>) {
    let Some(rec) = state(app) else {
        return;
    };
    let shortcut = rec.settings.get().shortcut;
    match TrayMenu::new(app, menu.clone(), &shortcut) {
        Ok(mut m) => {
            m.render(&rec.model(Phase::Idle, 0, &[]));
            *rec.menu.lock().unwrap() = Some(m);
        }
        Err(e) => eprintln!("recording: could not build the menu: {e}"),
    }
}

/// Sets the recording lines' text again, in the language now in use. Any thread but the main.
pub fn relabel(app: &AppHandle) {
    let Some(rec) = state(app) else {
        return;
    };
    let s = &rec.session;
    rec.refresh_tray(app, s.current_phase(), s.elapsed_ms());
}

/// Whether a tray menu id is one of the recording lines.
pub fn is_menu_id(id: &str) -> bool {
    matches!(
        id,
        tray::RECORD_SCREEN
            | tray::EDIT_LAST
            | tray::STOP
            | tray::PAUSE_RESUME
            | tray::RESTART
            | tray::DISCARD
            | tray::MIC
            | tray::BACK
            | tray::RETRY_EXPORT
            | tray::OPEN_FAILED
    ) || tray::parse_cancel_export(id).is_some()
}

/// A recording line was clicked. The session may be busy with the recorder: off the main
/// thread.
pub fn on_menu(app: &AppHandle, id: &str) {
    let Some(rec) = state(app) else {
        return;
    };
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let s = &rec.session;
        match id.as_str() {
            tray::RECORD_SCREEN if s.can_start() => {
                crate::screenshot::ui::record_screen_from_menu(&app)
            }
            tray::EDIT_LAST => edit_last_capture(&app, &rec),
            tray::STOP => {
                if let Err(e) = s.stop() {
                    eprintln!("recording: stop failed: {e:#}");
                }
            }
            tray::PAUSE_RESUME if s.phase() == Phase::Paused => s.resume(),
            tray::PAUSE_RESUME => s.pause(),
            tray::RESTART | tray::DISCARD if TRAY_DIALOG.load(Ordering::SeqCst) => {}
            tray::RESTART => ask_from_tray(&app, &rec, s.restart()),
            tray::DISCARD => ask_from_tray(&app, &rec, s.discard()),
            tray::MIC => on_key(&app, &rec, Key::Mic),
            tray::BACK => on_key(&app, &rec, Key::Back),
            id if tray::parse_cancel_export(id).is_some() => {
                if let Some(job) = tray::parse_cancel_export(id) {
                    s.cancel_export(job);
                }
            }
            tray::RETRY_EXPORT | tray::OPEN_FAILED => {
                let how = if id == tray::RETRY_EXPORT {
                    Redo::Retry
                } else {
                    Redo::Open
                };
                match rec.after_failure(how) {
                    Ok(dir) => expire_failed_cards(&app, &dir),
                    Err(e) => {
                        let body = format!("{e:#}");
                        crate::notify::app_notifier(&app).notify(&reopen_failed_title(), &body);
                        rec.refresh_tray(&app, s.current_phase(), s.elapsed_ms());
                    }
                }
            }
            _ => {}
        }
    });
}

/// Set while the tray's Discard/Restart dialog shows.
static TRAY_DIALOG: AtomicBool = AtomicBool::new(false);

/// Discard or Restart from the tray past 10 s: the pill asks; with no pill (Linux, an area that
/// leaves it no room) a dialog does, as the pill would ("Discard 0:42?"). Blocks while it shows:
/// a worker thread only. One dialog at a time (`TRAY_DIALOG`; Discard and Restart are ignored
/// while one shows), and yes acts only if its ask is still the open one.
fn ask_from_tray(app: &AppHandle, rec: &Recording, ask: Ask) {
    if rec.pill_shown.load(Ordering::Relaxed) {
        return emit_ask(app, ask);
    }
    let (verb, question) = match ask {
        Ask::ConfirmDiscard => ("rec-menu-discard", "rec-menu-ask-discard"),
        Ask::ConfirmRestart => ("rec-menu-restart", "rec-menu-ask-restart"),
        Ask::ConfirmBack => ("rec-ask-go-back", "rec-menu-ask-back"),
        _ => return,
    };
    if TRAY_DIALOG.swap(true, Ordering::SeqCst) {
        return;
    }
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let time = tray::fmt_elapsed(rec.session.elapsed_ms());
    let yes = app
        .dialog()
        .message(t(question, &[("time", time.into())]))
        .title("SnapToCursor")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(t(verb, &[]), t("dialog-cancel", &[])))
        .blocking_show();
    TRAY_DIALOG.store(false, Ordering::SeqCst);
    if yes {
        rec.session.confirm_ask(ask);
    }
}

fn emit_ask(app: &AppHandle, ask: Ask) {
    if ask != Ask::None {
        let _ = app.emit(ASK_EVENT, ask);
    }
}

/// Edit Last Capture: the latest of a screenshot and a recording.
fn edit_last_capture(app: &AppHandle, rec: &Recording) {
    let latest = rec.latest.get();
    let last = rec.session.last_recording();
    if !edit_last_is_recording(latest.as_ref(), last.as_ref()) {
        crate::screenshot::ui::edit_last_screenshot(app);
        return;
    }
    *rec.failed.lock().unwrap() = None;
    // The editor opens on the phase change.
    if let Err(e) = rec.session.reopen_last() {
        crate::notify::app_notifier(app).notify(&reopen_failed_title(), &format!("{e:#}"));
    }
}

/// What the main thread needs to put the windows in step, worked out beforehand (it may wait
/// on the session).
struct Layout {
    phase: Phase,
    frame: Option<Rect>,
    display: Option<(u32, Rect)>,
    /// The take's size in pixels, for the editor.
    take_px: Option<(u32, u32)>,
    /// The Dock's inset on the source's display, in points.
    dock: f64,
    /// Where the control windows go ([`StatePayload::overlay`]): on Linux the source display's
    /// work area.
    overlay: Option<Rect>,
    /// Linux: the pill in its window ([`StatePayload::pill`]).
    pill: Option<Rect>,
}

/// Whether a settings change touches what the pages show (the picker's and the ready control's
/// Mic, computer audio, Show clicks and countdown), so they need the state again.
fn shown_settings_changed(a: &RecordingConfig, b: &RecordingConfig) -> bool {
    a.show_clicks != b.show_clicks
        || a.computer_audio != b.computer_audio
        || a.start != b.start
        || a.countdown_s != b.countdown_s
        || a.mic_device != b.mic_device
}

/// Sends the pages the state again when Settings (or the ready control) changes what they
/// show: `recording://state` otherwise goes out only on phase changes and ticks, so the open
/// ready control kept the old Show clicks.
fn follow_settings(app: AppHandle, rec: Arc<Recording>) {
    let mut rx = rec.settings.subscribe();
    let _ = std::thread::Builder::new()
        .name("rec-settings".into())
        .spawn(move || {
            let mut prev = rx.borrow_and_update().clone();
            while tauri::async_runtime::block_on(rx.changed()).is_ok() {
                let next = rx.borrow_and_update().clone();
                if shown_settings_changed(&prev, &next) {
                    // Waits on the session's lock: this thread, never the main one.
                    let st = rec.state(&crate::screenshot::display_frames());
                    let _ = app.emit(STATE_EVENT, &st);
                }
                prev = next;
            }
        });
}

/// True while a stop finishes the take's file, before the editor opens: the pill says
/// Saving at once, whatever stopped the take (its Stop, the shortcut, the tray, a lost source).
pub const STOPPING_EVENT: &str = "recording://stopping";

fn follow_stopping(app: AppHandle, rec: Arc<Recording>) {
    let mut rx = rec.session.subscribe_stopping();
    let _ = std::thread::Builder::new()
        .name("rec-stopping".into())
        .spawn(move || {
            while tauri::async_runtime::block_on(rx.changed()).is_ok() {
                let stopping = *rx.borrow_and_update();
                let _ = app.emit(STOPPING_EVENT, stopping);
            }
        });
}

/// A take's per-source sound files were written (or their job ended): the editor looks again.
pub const SIDECARS_EVENT: &str = "recording://sidecars";

fn follow_sidecars(app: AppHandle, rec: Arc<Recording>) {
    let mut rx = rec.session.subscribe_sidecars();
    let _ = std::thread::Builder::new()
        .name("rec-sidecars-ui".into())
        .spawn(move || {
            while tauri::async_runtime::block_on(rx.changed()).is_ok() {
                rx.borrow_and_update();
                let _ = app.emit(SIDECARS_EVENT, ());
            }
        });
}

/// Acts on every phase change: the pages, the tray, the windows.
fn follow_phases(app: AppHandle, rec: Arc<Recording>) {
    let mut rx = rec.session.subscribe();
    let _ = std::thread::Builder::new()
        .name("rec-ui".into())
        .spawn(move || {
            let mut prev = *rx.borrow_and_update();
            let mut prev_take = rec.session.takes();
            while tauri::async_runtime::block_on(rx.changed()).is_ok() {
                rx.borrow_and_update();
                let displays = crate::screenshot::display_frames();
                rec.set_docks(crate::screenshot::ui::dock_insets(&app, &displays));
                rec.set_works(work_areas());
                // Waits out a recorder start or stop, then reads the phase it left.
                let st = rec.state(&displays);
                let phase = st.phase;
                // The pill's window is placed afresh for each recording.
                if !matches!(phase, Phase::Recording | Phase::Paused) {
                    *rec.pill_tip.lock().unwrap() = None;
                }
                // A new take (a restart's can follow the last with no other phase seen
                // between): Esc goes back for its first seconds, and the pill says so.
                let take = rec.session.takes();
                let new_take = take != prev_take && phase == Phase::Recording;
                if new_take {
                    prev_take = take;
                    open_esc_window(&app, &rec);
                    sync_keys(&app, &rec, phase);
                }
                if phase == prev {
                    continue;
                }
                // Linux: the cards are kept out of the video (nothing elsewhere).
                crate::card::ui::recording_busy(&app, busy(phase));
                // The meter follows the take: on while it records the mic, off when paused.
                crate::recording::meter::kick();
                let _ = app.emit(STATE_EVENT, &st);
                rec.refresh_tray(&app, phase, st.elapsed_ms);
                sync_keys(&app, &rec, phase);
                let take_px = (phase == Phase::Editing)
                    .then(|| rec.session.editor_init())
                    .flatten()
                    .and_then(|i| take_size(&i));
                let mouse_display = || {
                    let m = crate::screenshot::mouse_location()?;
                    displays.iter().find(|(_, d)| d.contains(m)).copied()
                };
                let display = st
                    .frame
                    .and_then(|f| display_for(f, &displays))
                    .or_else(mouse_display)
                    .or(displays.first().copied());
                let layout = Layout {
                    phase,
                    frame: st.frame,
                    display,
                    take_px,
                    dock: st.dock,
                    overlay: st.overlay,
                    pill: st.pill,
                };
                let (a, r) = (app.clone(), rec.clone());
                let _ = app.run_on_main_thread(move || apply(&a, &r, layout));
                prev = phase;
            }
        });
}

/// An export end's job, when it is done or failed (a cancel says nothing).
fn ended(end: ExportEnd) -> Option<JobEnd> {
    end.job.filter(|j| j.export != Export::Pending)
}

/// Every export's end, from the session itself: show the end's card (or with cards off,
/// today's notification), and offer Try again and Open in editor for an export that failed.
fn follow_exports(app: AppHandle, rec: Arc<Recording>) {
    let rx = rec.session.export_ends();
    let _ = std::thread::Builder::new()
        .name("rec-export-ui".into())
        .spawn(move || {
            for end in rx {
                let Some(job) = ended(end) else {
                    continue;
                };
                rec.note_export_end(&job);
                report_end(&app, &rec, &job);
                let s = &rec.session;
                rec.refresh_tray(&app, s.current_phase(), s.elapsed_ms());
            }
        });
}

/// How many ended jobs [`EndedJobs`] remembers.
const ENDED_KEPT: usize = 32;

/// The jobs that ended lately, newest last (see [`Recording::ended`]).
#[derive(Debug, Default)]
struct EndedJobs(std::collections::VecDeque<JobId>);

impl EndedJobs {
    fn add(&mut self, id: JobId) {
        self.0.push_back(id);
        if self.0.len() > ENDED_KEPT {
            self.0.pop_front();
        }
    }

    fn contains(&self, id: JobId) -> bool {
        self.0.contains(&id)
    }
}

/// The card's id for export job `id`.
fn export_card_id(id: JobId) -> String {
    format!("rec-{id}")
}

/// What an export of `format` is called on its card: the tray's name, or `WEBM` where the
/// recorder's video is a WebM (`video_ext`).
fn card_format_name(format: Format, video_ext: &str) -> &'static str {
    match format {
        Format::Gif => "GIF",
        Format::Mp4 if video_ext == "webm" => "WEBM",
        Format::Mp4 => "MP4",
    }
}

/// The save folder's name: the custom folder's, else Downloads'.
fn save_folder_name(folder: Option<&Path>, downloads: Option<&Path>) -> String {
    folder
        .or(downloads)
        .map_or_else(|| "Downloads".into(), folder_display_name)
}

/// A running export's card: "Making GIF…", where it goes, and Cancel Export.
fn export_card(status: &ExportStatus, video_ext: &str, folder: &str) -> Card {
    let format = card_format_name(status.format, video_ext);
    Card {
        id: export_card_id(status.id),
        kind: CardKind::Recording,
        status: CardStatus::Progress { pct: status.pct },
        title: t("rec-card-making", &[("format", format.into())]),
        detail: t("rec-card-then", &[("folder", folder.into())]),
        file: None,
        thumb: None,
        actions: vec![CardAction::CancelExport { job: status.id }],
        hint: None,
        display: status.display,
    }
}

/// An ended export's card, or `None` for a cancel (its card just goes). Done says
/// "GIF copied" and where it was saved. Half a delivery is a failure with no buttons, in the
/// end's note, which names the missing half. Failed offers Try again, Open in editor, and for a
/// GIF Save as MP4. Done offers Edit (Open in editor) when the take skipped the editor (⌥).
fn end_card(end: &JobEnd, video_ext: &str) -> Option<Card> {
    let format = card_format_name(end.format, video_ext);
    let (status, title, detail, actions) = match &end.export {
        Export::Ready if end.partial => {
            let (title, body) = end.note.clone().unwrap_or_default();
            (CardStatus::Failed, title, body, Vec::new())
        }
        Export::Failed { reason } if reason == "cancelled" => return None,
        Export::Failed { reason } => {
            let dir = end.dir.clone();
            let mut actions = vec![
                CardAction::TryAgain { dir: dir.clone() },
                CardAction::OpenInEditor { dir: dir.clone() },
            ];
            if end.format == Format::Gif {
                actions.push(CardAction::SaveAsMp4 { dir });
            }
            let title = t("rec-save-failed-title", &[]);
            (CardStatus::Failed, title, reason.clone(), actions)
        }
        Export::Ready | Export::Pending => {
            let detail = end.file.as_ref().map_or_else(String::new, |file| {
                let folder = folder_display_name(file.parent().unwrap_or(Path::new("")));
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                crate::card::place(&folder, &name)
            });
            let title = t("rec-card-copied", &[("format", format.into())]);
            let actions = if end.skipped_editor {
                vec![CardAction::OpenInEditor {
                    dir: end.dir.clone(),
                }]
            } else {
                Vec::new()
            };
            (CardStatus::Done, title, detail, actions)
        }
    };
    Some(Card {
        id: export_card_id(end.id),
        kind: CardKind::Recording,
        status,
        title,
        detail,
        file: end.file.clone(),
        thumb: crate::card::thumb_data_url(&end.dir.join("contact.jpg")),
        actions,
        hint: None,
        display: end.display,
    })
}

fn card_reporter(app: &AppHandle) -> Option<Arc<CardReporter>> {
    app.try_state::<Arc<CardReporter>>()
        .map(|s| s.inner().clone())
}

/// A progress card for each running export whose percentage changed since `carded`.
fn report_progress(
    app: &AppHandle,
    rec: &Recording,
    exports: &[ExportStatus],
    carded: &mut HashMap<JobId, u8>,
) {
    carded.retain(|id, _| exports.iter().any(|e| e.id == *id));
    let changed: Vec<&ExportStatus> = exports
        .iter()
        .filter(|e| carded.insert(e.id, e.pct) != Some(e.pct))
        .collect();
    let Some(cards) = card_reporter(app).filter(|_| !changed.is_empty()) else {
        return;
    };
    let (folder, ext) = (rec.save_folder(), rec.recorder.video_ext());
    let ended = rec.ended.lock().unwrap();
    for e in changed.into_iter().filter(|e| !ended.contains(e.id)) {
        cards.report(export_card(e, ext, &folder));
    }
}

/// An export ended: its card ends too (a cancel's goes). With cards off, the notification says
/// what the toast said before cards.
fn report_end(app: &AppHandle, rec: &Recording, job: &JobEnd) {
    let mut ended = rec.ended.lock().unwrap();
    ended.add(job.id);
    let Some(cards) = card_reporter(app) else {
        return;
    };
    match end_card(job, rec.recorder.video_ext()) {
        Some(card) => cards.report_with_note(card, job.note.clone()),
        None => cards.expire(&export_card_id(job.id)),
    }
}

/// The ids of the failed cards that offer the take in `dir` again.
fn failed_card_ids(cards: &[Card], dir: &Path) -> Vec<String> {
    cards
        .iter()
        .filter(|c| c.status == CardStatus::Failed)
        .filter(|c| {
            c.actions
                .iter()
                .any(|a| matches!(a, CardAction::TryAgain { dir: d } if d == dir))
        })
        .map(|c| c.id.clone())
        .collect()
}

/// The take in `dir` is exporting again or open: its failed cards go.
fn expire_failed_cards(app: &AppHandle, dir: &Path) {
    let Some(cards) = card_reporter(app) else {
        return;
    };
    for id in failed_card_ids(&cards.cards(), dir) {
        cards.expire(&id);
    }
}

/// How to act on a take whose export failed.
#[derive(Debug, Clone, Copy)]
enum Redo {
    Retry,
    AsMp4,
    Open,
}

/// The recording cards' buttons: Cancel Export, Try again, Save as MP4 and Open in editor;
/// and Edit on a phone video's card.
struct RecordingActions {
    rec: Arc<Recording>,
    /// Reads an edited video's length and size.
    media: Arc<dyn crate::media::MediaBackend>,
    /// A take was exported again or opened, from its folder.
    on_redone: Box<dyn Fn(&Path) + Send + Sync>,
}

impl CardActions for RecordingActions {
    fn act(&self, action: &CardAction) -> Option<Result<(), String>> {
        let (dir, how) = match action {
            CardAction::CancelExport { job } => {
                self.rec.session.cancel_export(*job);
                return Some(Ok(()));
            }
            CardAction::TryAgain { dir } => (dir, Redo::Retry),
            CardAction::SaveAsMp4 { dir } => (dir, Redo::AsMp4),
            CardAction::OpenInEditor { dir } => (dir, Redo::Open),
            CardAction::Edit { file } if crate::recording::is_video_file(file) => {
                // The editor opens on the phase change, as for Open in editor. A recording busy
                // says so before the file is read (open_video checks again).
                let opened = self
                    .rec
                    .session
                    .ensure_idle()
                    .and_then(|()| probe_video(self.media.as_ref(), file))
                    .and_then(|probe| self.rec.session.open_video(file, probe));
                return Some(opened.map(|_| ()).map_err(|e| format!("{e:#}")));
            }
            CardAction::Paste { .. } | CardAction::Edit { .. } => return None,
        };
        let done = self.rec.redo(dir, how).map_err(|e| format!("{e:#}"));
        if done.is_ok() {
            (self.on_redone)(dir);
        }
        Some(done)
    }
}

/// The recording cards' buttons, for the card window; `None` before recording's [`setup`].
pub fn card_actions(app: &AppHandle) -> Option<Arc<dyn CardActions>> {
    let rec = state(app)?;
    let handle = app.clone();
    Some(Arc::new(RecordingActions {
        rec,
        media: Arc::new(crate::media::PlatformMedia),
        on_redone: Box::new(move |dir| expire_failed_cards(&handle, dir)),
    }))
}

/// A video's length, and its size from its first frame. A file that's gone says so.
fn probe_video(
    media: &dyn crate::media::MediaBackend,
    file: &Path,
) -> anyhow::Result<crate::recording::session::VideoProbe> {
    anyhow::ensure!(file.is_file(), t("card-capture-gone", &[]));
    let secs = media.video_duration_secs(file)?;
    let frame = media
        .video_frames(file, 1)?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("the video has no frames"))?;
    Ok(crate::recording::session::VideoProbe {
        duration_ms: (secs * 1000.0).round() as u64,
        width: frame.width(),
        height: frame.height(),
    })
}

fn take_size(init: &EditorInit) -> Option<(u32, u32)> {
    media_size(
        &Store::read_recording_record(init.take.parent()?)
            .ok()?
            .media?,
    )
}

/// The take's pixels as its record has them; `None` when unknown.
fn media_size(m: &Media) -> Option<(u32, u32)> {
    (m.width > 0 && m.height > 0).then_some((m.width, m.height))
}

/// Every 250 ms: the state while recording or counting down, the exports' progress cards,
/// and the tray (while recording, or exports run or just changed).
fn tick(app: AppHandle, rec: Arc<Recording>) {
    let _ = std::thread::Builder::new()
        .name("rec-tick".into())
        .spawn(move || {
            let mut last_exports: Vec<(JobId, u8)> = Vec::new();
            let mut carded: HashMap<JobId, u8> = HashMap::new();
            loop {
                std::thread::sleep(TICK);
                if let phase @ (Phase::Recording | Phase::Paused | Phase::Countdown) =
                    rec.session.phase()
                {
                    let st = rec.state(&crate::screenshot::display_frames());
                    let _ = app.emit(STATE_EVENT, &st);
                    rec.refresh_tray(&app, phase, st.elapsed_ms);
                }
                let exports = rec.session.exports();
                let now: Vec<(JobId, u8)> = exports.iter().map(|e| (e.id, e.pct)).collect();
                if !exports.is_empty() || now != last_exports {
                    let s = &rec.session;
                    rec.refresh_tray(&app, s.current_phase(), s.elapsed_ms());
                }
                last_exports = now;
                report_progress(&app, &rec, &exports, &mut carded);
            }
        });
}

/// Puts the windows in step with the phase. Main thread only; never touches the session.
fn apply(app: &AppHandle, rec: &Recording, layout: Layout) {
    let prev = std::mem::replace(&mut *rec.shown.lock().unwrap(), layout.phase);
    if prev == layout.phase {
        return;
    }
    // The ready control keeps the keyboard through ⌘Tab (Esc, Enter); any other phase lets go.
    #[cfg(target_os = "macos")]
    crate::macos_prompts::READY.set(matches!(layout.phase, Phase::Ready | Phase::Countdown));
    let window = |l: &str| app.get_webview_window(l);
    // macOS: shrunk to a point at once, hidden a moment later (see `hide_soon`).
    #[cfg(target_os = "macos")]
    let hide = |labels: &[&str]| hide_soon(app, labels, false);
    #[cfg(not(target_os = "macos"))]
    let hide = |labels: &[&str]| {
        for l in labels {
            if let Some(w) = window(l) {
                crate::hidden::hide(&w);
            }
        }
    };
    let recording = |p: Phase| matches!(p, Phase::Recording | Phase::Paused);
    match layout.phase {
        Phase::Ready | Phase::Countdown => {
            hide(&[PILL_LABEL, OUTLINE_LABEL]);
            if let (Some(w), Some((_, d))) = (window(READY_LABEL), layout.display) {
                place(&w, layout.overlay.unwrap_or(d));
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        p if recording(p) => {
            hide(&[READY_LABEL]);
            if !recording(prev) {
                if let (Some(w), Some((_, d))) = (window(OUTLINE_LABEL), layout.display) {
                    // `place` makes the GTK window first: tao's click-through needs it.
                    place(&w, layout.overlay.unwrap_or(d));
                    let _ = w.set_ignore_cursor_events(true);
                    let _ = w.show();
                }
                let pill = match (window(PILL_LABEL), layout.frame, layout.display) {
                    // Linux: the pill's window covers the work area like the outline's, and the
                    // page draws the pill at `layout.pill`, the only part that takes clicks.
                    (Some(w), Some(_), Some((_, d))) if PILL_OUTSIDE_ONLY => {
                        layout.pill.map(|p| (w, layout.overlay.unwrap_or(d), Some(p)))
                    }
                    (Some(w), Some(f), Some((_, d))) => {
                        let saved = layout.display.and_then(|(id, _)| rec.settings.get().pill_at.get(&id).copied());
                        pill_spot(saved, f, d, layout.dock).map(|(frame, side)| {
                            *rec.pill_tip.lock().unwrap() = Some(side);
                            (w, frame, None)
                        })
                    }
                    _ => None,
                };
                // No place outside the area (Linux): no pill; the tray and the shortcut stop.
                rec.pill_shown.store(pill.is_some(), Ordering::Relaxed);
                if let Some((w, frame, clicks)) = pill {
                    place(&w, frame);
                    if let Some(r) = clicks {
                        take_clicks_only_in(&w, r);
                    }
                    let _ = w.show();
                }
                // The recorded app gets the keyboard back; the pill takes clicks anyway.
                give_keyboard_back(app, false);
            }
        }
        Phase::Editing => {
            let mut timing = crate::recording::timing::Timing::new("open editor");
            hide(&[READY_LABEL, PILL_LABEL, OUTLINE_LABEL]);
            timing.step("hide controls");
            open_editor(app, &layout);
            timing.step("show editor");
        }
        _ => {
            close_editors(app);
            // The ready control or the editor had the keyboard.
            let keyboard = matches!(prev, Phase::Ready | Phase::Countdown | Phase::Editing);
            #[cfg(target_os = "macos")]
            hide_soon(app, &[READY_LABEL, PILL_LABEL, OUTLINE_LABEL], keyboard);
            #[cfg(not(target_os = "macos"))]
            {
                hide(&[READY_LABEL, PILL_LABEL, OUTLINE_LABEL]);
                if keyboard {
                    give_keyboard_back(app, true);
                }
            }
        }
    }
}

/// macOS: how long a closing control, already shrunk to a point, stays ordered in so its page
/// draws once at that size.
#[cfg(target_os = "macos")]
const HIDE_AFTER_DRAW: std::time::Duration = std::time::Duration::from_millis(150);

/// macOS: shrinks the controls to a point at once (gone from view), and hides them a moment
/// later, once their pages have drawn at that size; then, with `keyboard`, hands the keyboard
/// back. WebKit doesn't draw a hidden page, so one hidden at full size kept its full-display
/// layers (28 MB each) for as long as the app ran (docs/perf). A control `place`d again
/// meanwhile is left alone. Main thread only.
#[cfg(target_os = "macos")]
fn hide_soon(app: &AppHandle, labels: &[&str], keyboard: bool) {
    let windows: Vec<_> = labels.iter().filter_map(|l| app.get_webview_window(l)).collect();
    for w in &windows {
        if w.is_visible().unwrap_or(false) {
            crate::screenshot::ui::shrink_hidden(w);
        }
    }
    // The keyboard goes back now: the app hides, unless another window of ours is up; the
    // shrunk controls stay ordered in until they have drawn.
    if keyboard
        && !app.webview_windows().iter().any(|(l, w)| {
            !labels.contains(&l.as_str())
                && !crate::card::ui::is_card(l)
                && w.is_visible().unwrap_or(false)
        })
    {
        crate::screenshot::macos_overlay::hide_app();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDE_AFTER_DRAW);
        let _ = app.run_on_main_thread(move || {
            for w in windows {
                let shrunk = w.outer_size().is_ok_and(|s| s.width <= 2 && s.height <= 2);
                if shrunk {
                    let _ = w.hide();
                    crate::screenshot::ui::ordered_out(&w);
                }
            }
        });
    });
}

/// A hidden, transparent, always-on-top control window, titled so the recorder leaves it out.
fn build_control(app: &AppHandle, label: &str, route: &str) -> tauri::Result<()> {
    WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html#{route}").into()),
    )
    .title(RECORDING_CONTROLS_TITLE)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .accept_first_mouse(true)
    .focused(false)
    .visible(false)
    .inner_size(PILL_SIZE.0, PILL_SIZE.1)
    .build()?;
    Ok(())
}

/// Moves a control window over `frame` (global points), above everything.
fn place(w: &tauri::WebviewWindow, frame: Rect) {
    #[cfg(target_os = "macos")]
    if let Ok(ns) = w.ns_window() {
        // SAFETY: the NSWindow of a live window, on the main thread.
        unsafe { crate::screenshot::macos_overlay::configure(ns, frame) };
        return;
    }
    // Every control is placed right before it shows: a hide still under way leaves it alone.
    #[cfg(not(target_os = "macos"))]
    crate::hidden::before_show(w);
    // Linux: the GTK window exists only once realized, and tao's click-through (asked right
    // after this, before the window shows) unwraps it: it panicked the app on the first take.
    #[cfg(target_os = "linux")]
    if let Ok(gw) = w.gtk_window() {
        gtk::prelude::WidgetExt::realize(&gw);
    }
    let _ = w.set_position(tauri::LogicalPosition::new(frame.x, frame.y));
    let _ = w.set_size(tauri::LogicalSize::new(frame.w, frame.h));
}

/// Linux: the window takes clicks only in `r` (its own points), and lets the rest through to
/// the apps below. Main thread only.
#[cfg(target_os = "linux")]
fn take_clicks_only_in(w: &tauri::WebviewWindow, r: Rect) {
    use gtk::prelude::*;
    let Ok(gw) = w.gtk_window() else {
        return;
    };
    gw.realize();
    let Some(gdk) = gw.window() else {
        return;
    };
    let rect = gtk::cairo::RectangleInt::new(
        r.x.round() as i32,
        r.y.round() as i32,
        r.w.round() as i32,
        r.h.round() as i32,
    );
    gdk.input_shape_combine_region(&gtk::cairo::Region::create_rectangle(&rect), 0, 0);
}

#[cfg(not(target_os = "linux"))]
fn take_clicks_only_in(_: &tauri::WebviewWindow, _: Rect) {}

/// Hands the keyboard back to the app that was in front: with `hide`, by hiding the app when
/// none of its windows is on screen; without, by giving up being active (the controls stay).
/// Main thread only.
fn give_keyboard_back(app: &AppHandle, hide: bool) {
    #[cfg(target_os = "macos")]
    {
        let visible = app
            .webview_windows()
            .iter()
            .any(|(l, w)| !crate::card::ui::is_card(l) && w.is_visible().unwrap_or(false));
        if hide && !visible {
            crate::screenshot::macos_overlay::hide_app();
        } else if !hide {
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                objc2_app_kit::NSApplication::sharedApplication(mtm).deactivate();
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, hide);
}

fn next_editor_label() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "{EDITOR_LABEL_PREFIX}{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn is_editor(label: &str) -> bool {
    label.starts_with(EDITOR_LABEL_PREFIX)
}

/// The video editor, on the source's display, sized for the take. Main thread only.
fn open_editor(app: &AppHandle, layout: &Layout) {
    close_editors(app);
    let Some((id, display)) = layout.display else {
        return;
    };
    let (w, h) = layout.take_px.unwrap_or((1280, 800));
    let scale = crate::screenshot::display_scale(id).max(1.);
    let extra = (FILMSTRIP_PT * scale) as u32;
    let frame = crate::screenshot::session::fit_editor(display, scale, w, h + extra);
    let built = crate::screenshot::ui::editor_chrome(WebviewWindowBuilder::new(
        app,
        next_editor_label(),
        WebviewUrl::App("index.html#editor?kind=video".into()),
    ))
    .title(t("window-recording-editor", &[]))
    .minimizable(false)
    .visible(false)
    .position(frame.x, frame.y)
    .inner_size(frame.w, frame.h)
    .build();
    match built {
        Ok(w) => {
            // Where the screenshot editor goes: clear of the taskbar, title bar included.
            crate::screenshot::ui::place_editor(&w, frame);
            // The close button (and ⌘W) count as Esc.
            let handle = app.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::CloseRequested { api, .. } = e {
                    api.prevent_close();
                    esc_from_window(&handle);
                }
            });
            crate::app::set_video_editor_open(app, true);
            let _ = w.show();
            let _ = w.set_focus();
        }
        Err(e) => eprintln!("recording: could not open the editor: {e}"),
    }
}

fn esc_from_window(app: &AppHandle) {
    let Some(rec) = state(app) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        if rec.session.esc() == Ask::EscAgain {
            for (label, _) in app.webview_windows() {
                if is_editor(&label) {
                    let _ = app.emit_to(EventTarget::webview_window(label), ESC_AGAIN_EVENT, ());
                }
            }
        }
    });
}

/// Hides every video editor, destroying it a moment later (see the screenshot editor). Main
/// thread only.
fn close_editors(app: &AppHandle) {
    crate::app::set_video_editor_open(app, false);
    for (label, w) in app.webview_windows() {
        if !is_editor(&label) {
            continue;
        }
        let _ = w.hide();
        std::thread::spawn(move || {
            std::thread::sleep(RETIRE_AFTER);
            let handle = w.app_handle().clone();
            let _ = handle.run_on_main_thread(move || {
                let _ = w.destroy();
            });
        });
    }
}

// --- Commands ------------------------------------------------------------------------------

/// Runs `f` on a blocking thread: the session may be waiting on the recorder.
async fn blocking<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&Recording) -> T + Send + 'static,
) -> Result<T, String> {
    let rec = state(app).ok_or_else(|| t("error-recording-unavailable", &[]))?;
    tauri::async_runtime::spawn_blocking(move || f(&rec))
        .await
        .map_err(|e| e.to_string())
}

/// The picker's finish in Video mode: picking ends and the recording starts on `source`, after
/// the countdown when it is on. `frame` is a picked window's frame (global points). Called again
/// while ready or counting down, it changes the source (the area was resized). The ready
/// control shows only when the start fails (its error and Record to try again). `skip_editor`:
/// the pick was made with ⌥, so Stop exports the take at once instead of opening the editor.
#[tauri::command]
pub async fn recording_ready(
    app: AppHandle,
    source: Source,
    frame: Option<Rect>,
    skip_editor: Option<bool>,
) -> Result<(), String> {
    blocking(&app, |r| can_take_pick(r.supported(), r.session.phase())).await??;
    let resized = handover(
        || crate::screenshot::ui::end_pick_for_recording(&app),
        blocking(&app, move |r| {
            *r.picked_frame.lock().unwrap() = frame;
            take_pick(&r.session, source, skip_editor).map_err(|e| format!("{e:#}"))
        }),
    )
    .await??;
    // Only phase changes and the countdown's ticks send the state: a resize while ready (after
    // a failed start) sends it itself, so every page has the new source and frame.
    if resized {
        let st = blocking(&app, |r| r.state(&crate::screenshot::display_frames())).await?;
        let _ = app.emit(STATE_EVENT, &st);
    }
    Ok(())
}

/// A pick (or, while ready or counting down, a resize) of `source`: true for a resize. A pick
/// readies and records in one step, so no frame of the ready control shows before the countdown
/// or the take; ⌥ (`skip_editor`, absent meaning no) is set once ready, so a refused ready leaves
/// another take's alone. A resize is no pick: it changes ⌥ only when it says so.
fn take_pick(
    session: &RecSession,
    source: Source,
    skip_editor: Option<bool>,
) -> anyhow::Result<bool> {
    match session.phase() {
        Phase::Ready | Phase::Countdown => {
            session.set_source(source)?;
            if let Some(skip) = skip_editor {
                session.set_skip_editor(skip);
            }
            Ok(true)
        }
        _ => {
            session.ready(source)?;
            session.set_skip_editor(skip_editor.unwrap_or(false));
            session.record()?;
            Ok(false)
        }
    }
}

/// ● Record (or the countdown's end). On Linux the ready control goes first: the portal can't
/// leave it out, and a whole-screen take opened on it. It comes back if the start fails (the
/// session stays Ready, so no phase change would show it).
#[tauri::command]
pub async fn recording_record(app: AppHandle) -> Result<(), String> {
    let waits = blocking(&app, |r| r.settings.get().waits()).await?;
    let phase = blocking(&app, |r| r.session.phase()).await?;
    let hide_first = PILL_OUTSIDE_ONLY && record_starts_now(phase, waits);
    if hide_first {
        if let Some(w) = app.get_webview_window(READY_LABEL) {
            let _ = w.hide();
        }
        // The compositor takes a frame or two to take it off the screen.
        tokio::time::sleep(READY_GONE).await;
    }
    let started = blocking(&app, |r| r.session.record().map_err(|e| format!("{e:#}"))).await?;
    if hide_first && started.is_err() {
        if let Some(w) = app.get_webview_window(READY_LABEL) {
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
    started
}

/// How long the ready control takes to leave the screen once hidden (Linux).
const READY_GONE: Duration = Duration::from_millis(200);

/// Whether Record starts the take now (rather than the countdown or the wait for a key).
fn record_starts_now(phase: Phase, waits: bool) -> bool {
    match phase {
        Phase::Countdown => true,
        Phase::Ready => !waits,
        _ => false,
    }
}

/// A key during the countdown.
#[tauri::command]
pub async fn recording_cancel_countdown(app: AppHandle) -> Result<(), String> {
    blocking(&app, |r| r.session.cancel_countdown()).await
}

#[tauri::command]
pub async fn recording_stop(app: AppHandle) -> Result<StopOutcome, String> {
    let timing = crate::recording::timing::Timing::new("stop command");
    let stopped = blocking(&app, |r| r.session.stop().map_err(|e| format!("{e:#}"))).await?;
    drop(timing);
    stopped
}

#[tauri::command]
pub async fn recording_pause(app: AppHandle) -> Result<(), String> {
    blocking(&app, |r| r.session.pause()).await
}

#[tauri::command]
pub async fn recording_resume(app: AppHandle) -> Result<(), String> {
    blocking(&app, |r| r.session.resume()).await
}

#[tauri::command]
pub async fn recording_discard(app: AppHandle) -> Result<Ask, String> {
    blocking(&app, |r| r.session.discard()).await
}

#[tauri::command]
pub async fn recording_restart(app: AppHandle) -> Result<Ask, String> {
    blocking(&app, |r| r.session.restart()).await
}

/// Yes to the open question (Discard, Restart).
#[tauri::command]
pub async fn recording_confirm(app: AppHandle) -> Result<(), String> {
    blocking(&app, |r| r.session.confirm()).await
}

#[tauri::command]
pub async fn recording_state(app: AppHandle) -> Result<StatePayload, String> {
    blocking(&app, |r| r.state(&crate::screenshot::display_frames())).await
}

/// What the video editor opens with: the session's [`EditorInit`] and what the page needs
/// beside it (where to play the take from, its pixels and bytes for the size estimate, and the
/// saved format, Goes to and folder name).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditorView {
    #[serde(flatten)]
    pub init: EditorInit,
    /// `rec://localhost/rec_<id>/take.mov` (`take.mp4` on Windows) ([`crate::recording::serve`]).
    pub video_url: Option<String>,
    pub width: u32,
    pub height: u32,
    /// The take's size on disk (take.mov on the Mac, take.mp4 on Windows) (0 when unknown). The MP4 export is a passthrough of the kept
    /// range, so its size is about this times the kept fraction.
    pub take_bytes: u64,
    pub format: Format,
    pub folder_name: String,
    /// What the export container is called: `WebM` when the recorder exports WebM, else `MP4`.
    pub video_label: &'static str,
    /// Reopened after a failed export: why it failed (the editor's red pill).
    pub failed: Option<String>,
    /// The mic's level, one byte per [`crate::recording::session::LEVEL_SLOT_MS`] of take time
    /// (empty without the mic, or for a take from before), for the waveform under the frames.
    pub levels: Vec<u8>,
    /// The mic and computer sound each alone, when the take has both beside it (else `None`:
    /// no mute buttons).
    pub sidecars: Option<SidecarUrls>,
}

/// Where the editor plays a take's two sources from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SidecarUrls {
    pub mic: String,
    pub computer: String,
}

/// The container the export is called in the editor: `WebM` when the recorder exports WebM.
pub fn video_label(recorder: &dyn Recorder) -> &'static str {
    if recorder.video_ext() == "webm" {
        "WebM"
    } else {
        "MP4"
    }
}

/// `init` with the take's URL and size, `cfg`'s format and Goes to, and the save folder's
/// name (Downloads when none is set).
pub fn editor_view(
    init: EditorInit,
    cfg: &RecordingConfig,
    folder: Option<&Path>,
    video_label: &'static str,
) -> EditorView {
    let captures = init.take.parent().and_then(Path::parent);
    let video_url =
        captures.and_then(|captures| crate::recording::serve::file_url(captures, &init.take));
    // The take's record, read once: its size and how its last export ended.
    let media = init
        .take
        .parent()
        .and_then(|d| Store::read_recording_record(d).ok())
        .and_then(|r| r.media);
    let (width, height) = media.as_ref().and_then(media_size).unwrap_or((0, 0));
    let take_bytes = std::fs::metadata(&init.take).map_or(0, |m| m.len());
    let failed = media.and_then(|m| match m.export {
        Export::Failed { reason } if reason != "cancelled" => Some(reason),
        _ => None,
    });
    let levels = init
        .take
        .parent()
        .and_then(|d| std::fs::read(d.join(crate::recording::session::LEVELS_FILE)).ok())
        .unwrap_or_default();
    let sidecars = sidecar_urls(&init.take);
    EditorView {
        init,
        sidecars,
        levels,
        video_url,
        width,
        height,
        take_bytes,
        format: cfg.format,
        folder_name: folder
            .map(crate::delivery::folder_display_name)
            .unwrap_or_else(|| "Downloads".into()),
        video_label,
        failed,
    }
}

/// Where the editor plays `take`'s two sources from: both files must be beside it.
fn sidecar_urls(take: &Path) -> Option<SidecarUrls> {
    let dir = take.parent()?;
    let captures = dir.parent()?;
    let url = |t| sidecar::path(dir, t).and_then(|p| crate::recording::serve::file_url(captures, &p));
    Some(SidecarUrls {
        mic: url(sidecar::Track::Mic)?,
        computer: url(sidecar::Track::Computer)?,
    })
}

/// The editing take's per-source files, once both are written (the editor asks after
/// [`SIDECARS_EVENT`]); `None` while they aren't, or when no take is being edited.
#[tauri::command]
pub async fn recording_editor_sidecars(app: AppHandle) -> Result<Option<SidecarUrls>, String> {
    blocking(&app, move |r| {
        r.session
            .editor_init()
            .and_then(|init| sidecar_urls(&init.take))
    })
    .await
}

#[tauri::command]
pub async fn recording_editor_init(app: AppHandle) -> Result<Option<EditorView>, String> {
    let folder = app
        .try_state::<Arc<crate::commands::SettingsState>>()
        .and_then(|s| s.delivery.get().folder);
    blocking(&app, move |r| {
        r.session
            .editor_init()
            .map(|init| editor_view(
                    init,
                    &r.settings.get(),
                    folder.as_deref(),
                    video_label(r.recorder.as_ref()),
                ))
    })
    .await
}

/// The take's sound alone, beside it.
pub const AUDIO_FILE: &str = "audio.m4a";

/// The editor's take's sound alone ([`AUDIO_FILE`], made on the first ask), as the URL the
/// editor plays it from beside the muted video; `None` without the mic, or where the recorder
/// can't make it (the editor then plays the video's own sound).
#[tauri::command]
pub async fn recording_editor_audio(app: AppHandle) -> Result<Option<String>, String> {
    blocking(&app, move |r| editor_audio(r.session.editor_init(), r.recorder.as_ref())).await
}

pub fn editor_audio(init: Option<EditorInit>, recorder: &dyn Recorder) -> Option<String> {
    let init = init?;
    if !init.mic {
        return None;
    }
    let dir = init.take.parent()?;
    let out = dir.join(AUDIO_FILE);
    if !out.is_file() {
        if let Err(e) = recorder.audio_only(&init.take, &out) {
            eprintln!("recording: the take's sound alone: {e}");
            return None;
        }
    }
    crate::recording::serve::file_url(dir.parent()?, &out)
}

#[tauri::command]
pub async fn recording_set_trim(
    app: AppHandle,
    start_ms: u64,
    end_ms: u64,
) -> Result<Trim, String> {
    blocking(&app, move |r| set_trim(&r.session, start_ms, end_ms)).await
}

/// Mutes the mic and/or computer audio of the take in the editor for its export. Returns what
/// is saved; an error when the take has no sidecars to mute.
#[tauri::command]
pub async fn recording_set_muted(
    app: AppHandle,
    mic: bool,
    computer: bool,
) -> Result<Muted, String> {
    let m = Muted { mic, computer };
    blocking(&app, move |r| {
        r.session.set_muted(m).map_err(|e| e.to_string())
    })
    .await
    .and_then(|r| r)
}

/// Esc in the editor.
#[tauri::command]
pub async fn recording_esc(app: AppHandle) -> Result<Ask, String> {
    blocking(&app, |r| r.session.esc()).await
}

/// Done in the editor: the export starts in the background, the session is Idle at once,
/// and a recording's format becomes the saved setting ([`Recording::done`]).
#[tauri::command]
pub async fn recording_done(
    app: AppHandle,
    format: Format,
    then_pick: Option<bool>,
) -> Result<(), String> {
    let picker = app.clone();
    blocking(&app, move |r| r.done(format).map_err(|e| format!("{e:#}"))).await??;
    if then_pick == Some(true) {
        // The record shortcut asked for Done: the Video picker opens next, with no wait for
        // the export.
        tauri::async_runtime::spawn(async move { crate::screenshot::ui::record_screen(&picker) });
    }
    Ok(())
}

/// The ready control's Mic: off, or the last device. The first turn-on asks for permission.
#[tauri::command]
pub async fn recording_toggle_mic(app: AppHandle) -> Result<MicState, String> {
    blocking(&app, |r| {
        let cfg = r.settings.toggle_mic().map_err(|e| e.to_string())?;
        if cfg.mic_device.is_some() && r.recorder.mic_permission() == Permission::NotAsked {
            r.recorder.request_mic();
        }
        // The ready screen's Mic shows the level: the meter opens or closes the mic now.
        crate::recording::meter::kick();
        Ok(r.mic_state())
    })
    .await?
}

/// The pill's Mic button: mutes or unmutes the take's mic, or turns it on. The pages get the
/// state at once (the tick would take up to 250 ms), and the level meter follows.
#[tauri::command]
pub async fn recording_toggle_mic_mute(app: AppHandle) -> Result<Pressed, String> {
    let emit_to = app.clone();
    // A refused press emits too: the pill drops its stale mute at once.
    let pressed = blocking(&app, |r| r.session.toggle_mic().map_err(|e| format!("{e:#}")))
        .await
        .and_then(|p| p);
    crate::recording::meter::kick();
    if let Some(r) = state(&emit_to) {
        let st = r.state(&crate::screenshot::display_frames());
        let _ = emit_to.emit(STATE_EVENT, &st);
    }
    pressed
}

/// The pill's Speaker button: mutes or unmutes the take's computer audio, or turns it on.
/// The pages get the state at once (the tick would take up to 250 ms).
#[tauri::command]
pub async fn recording_toggle_computer_audio_mute(app: AppHandle) -> Result<Pressed, String> {
    let emit_to = app.clone();
    // A refused press emits too: the pill drops its stale mute at once.
    let pressed = blocking(&app, |r| {
        r.session.toggle_computer_audio().map_err(|e| format!("{e:#}"))
    })
    .await
    .and_then(|p| p);
    if let Some(r) = state(&emit_to) {
        let st = r.state(&crate::screenshot::display_frames());
        let _ = emit_to.emit(STATE_EVENT, &st);
    }
    pressed
}

/// The pointer over the pill, in the pill window's points, or `None` once it left.
pub const PILL_POINTER_EVENT: &str = "recording://pill-pointer";

/// Follows the pointer over the pill's window while a take runs, every 50 ms:
/// - tells the page where it is: on macOS the pill's panel is never the key window, and the
///   web view follows the mouse only in the key window, so the page sees no hover of its own
///   (clicks still come);
/// - lets clicks through the room kept for the tooltip ([`pill_window`]), which is otherwise
///   an invisible strip over the app below.
#[cfg(not(target_os = "linux"))]
fn follow_pill_pointer(app: AppHandle, rec: Arc<Recording>) {
    std::thread::spawn(move || {
        let mut last: Option<(i32, i32)> = None;
        let mut through = false;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let live = matches!(rec.session.current_phase(), Phase::Recording | Phase::Paused);
            let Some(w) = app.get_webview_window(PILL_LABEL) else { continue };
            let now = live.then(|| pointer_over(&w)).flatten();
            if now != last {
                let _ = app.emit_to(EventTarget::webview_window(PILL_LABEL), PILL_POINTER_EVENT, now);
                last = now;
            }
            let side = *rec.pill_tip.lock().unwrap();
            let height = w.inner_size().ok().zip(w.scale_factor().ok()).map(|(s, k)| f64::from(s.height) / k);
            let in_room = match (now, side, height) {
                (Some((_, y)), Some(TipSide::Below), Some(h)) => f64::from(y) >= h - PILL_TIP_ROOM,
                (Some((_, y)), Some(TipSide::Above), _) => f64::from(y) < PILL_TIP_ROOM,
                _ => false,
            };
            if in_room != through {
                let _ = w.set_ignore_cursor_events(in_room);
                through = in_room;
            }
        }
    });
}

/// The pointer in the pill window's points, when it is over the window.
#[cfg(not(target_os = "linux"))]
fn pointer_over(w: &tauri::WebviewWindow) -> Option<(i32, i32)> {
    if !w.is_visible().ok()? {
        return None;
    }
    let at = w.cursor_position().ok()?;
    let pos = w.inner_position().ok()?;
    let size = w.inner_size().ok()?;
    let scale = w.scale_factor().ok()?;
    let (x, y) = (at.x - f64::from(pos.x), at.y - f64::from(pos.y));
    let inside = x >= 0. && y >= 0. && x < f64::from(size.width) && y < f64::from(size.height);
    inside.then(|| ((x / scale).round() as i32, (y / scale).round() as i32))
}

/// Room the pill's window takes for its tooltip, in points.
pub const PILL_TIP_ROOM: f64 = 34.;

/// Where the pill's tooltip goes: under the pill, so it never covers what is recorded, else
/// above it when the display ends first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TipSide {
    Above,
    Below,
}

/// Where the pill goes on display `d` for the area `f`: the spot it was dragged to there
/// (`saved`, from the display's top-left), kept on the display, unless that would cover the
/// area; else under the area ([`pill_frame`]). With its window ([`pill_window`]).
pub fn pill_spot(saved: Option<(i32, i32)>, f: Rect, d: Rect, dock: f64) -> Option<(Rect, TipSide)> {
    let default = pill_frame(f, d, dock, false)?;
    let pill = saved
        .map(|(x, y)| keep_on(Rect { x: d.x + f64::from(x), y: d.y + f64::from(y), ..default }, d, dock))
        .filter(|p| !overlaps(p, &f))
        .unwrap_or(default);
    Some(pill_window(pill, d, dock))
}

/// `p` moved the least to lie wholly on `d`, above its Dock.
fn keep_on(p: Rect, d: Rect, dock: f64) -> Rect {
    let x = p.x.clamp(d.x, (d.x + d.w - p.w).max(d.x));
    let y = p.y.clamp(d.y, (d.y + d.h - dock.max(0.) - p.h).max(d.y));
    Rect { x, y, ..p }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The pill's window: the pill (`pill`, from [`pill_frame`]) with room for its tooltip on one
/// side, so a tip shows without the window changing size (which flickered). The room lets
/// clicks through (see `follow_pill_pointer`).
pub fn pill_window(pill: Rect, display: Rect, dock: f64) -> (Rect, TipSide) {
    let room = PILL_TIP_ROOM;
    if pill.y + pill.h + room <= display.y + display.h - dock.max(0.) {
        (Rect { h: pill.h + room, ..pill }, TipSide::Below)
    } else {
        (Rect { y: pill.y - room, h: pill.h + room, ..pill }, TipSide::Above)
    }
}

/// The pill dragged by the page: `start` where it is, `move` by (`dx`, `dy`) points from
/// there, `end` there: kept on its display, the tooltip's room on the side that fits, and the
/// spot saved for that display. Not on Linux, where the pill stays outside the area. Main
/// thread (a sync command).
#[tauri::command]
pub fn recording_pill_drag(app: AppHandle, step: String, dx: f64, dy: f64) {
    static ORIGIN: Mutex<Option<(f64, f64)>> = Mutex::new(None);
    if PILL_OUTSIDE_ONLY {
        return;
    }
    let Some(w) = app.get_webview_window(PILL_LABEL) else { return };
    let Ok(scale) = w.scale_factor() else { return };
    let mut origin = ORIGIN.lock().unwrap();
    if step == "start" || origin.is_none() {
        let Ok(pos) = w.outer_position() else { return };
        let pos = pos.to_logical::<f64>(scale);
        *origin = Some((pos.x, pos.y));
    }
    let (ox, oy) = origin.expect("set above");
    let (x, y) = (ox + dx, oy + dy);
    if step != "end" {
        let _ = w.set_position(tauri::LogicalPosition::new(x, y));
        return;
    }
    *origin = None;
    let Some(rec) = state(&app) else { return };
    let Ok(size) = w.outer_size() else { return };
    let size = size.to_logical::<f64>(scale);
    // The pill without the tooltip's room.
    let side = *rec.pill_tip.lock().unwrap();
    let top = if side == Some(TipSide::Above) { y + PILL_TIP_ROOM } else { y };
    let h = if side.is_some() { size.height - PILL_TIP_ROOM } else { size.height };
    let pill = Rect { x, y: top, w: size.width, h };
    let (cx, cy) = (pill.x + pill.w / 2., pill.y + pill.h / 2.);
    let displays = crate::screenshot::display_frames();
    let Some(&(id, d)) = displays
        .iter()
        .find(|(_, d)| cx >= d.x && cx < d.x + d.w && cy >= d.y && cy < d.y + d.h)
        .or_else(|| displays.first())
    else {
        return;
    };
    let dock = rec.dock(id);
    let pill = keep_on(pill, d, dock);
    let (frame, side) = pill_window(pill, d, dock);
    place(&w, frame);
    *rec.pill_tip.lock().unwrap() = Some(side);
    let at = ((pill.x - d.x).round() as i32, (pill.y - d.y).round() as i32);
    let _ = rec.settings.update(|c| {
        c.pill_at.insert(id, at);
    });
    // The page lays the pill out by the side; the state waits on the session: not here.
    std::thread::spawn(move || {
        let st = rec.state(&crate::screenshot::display_frames());
        let _ = app.emit(STATE_EVENT, &st);
    });
}

/// The ready control's Show clicks; returns the new value.
#[tauri::command]
pub async fn recording_toggle_clicks(app: AppHandle) -> Result<bool, String> {
    blocking(&app, |r| {
        r.settings
            .update(|c| c.show_clicks = !c.show_clicks)
            .map(|c| c.show_clicks)
            .map_err(|e| e.to_string())
    })
    .await?
}

/// The ready control's Computer audio (sound from apps, so the other side of a call); returns
/// the new value.
#[tauri::command]
pub async fn recording_toggle_computer_audio(app: AppHandle) -> Result<bool, String> {
    blocking(&app, |r| {
        r.settings
            .update(|c| c.computer_audio = !c.computer_audio)
            .map(|c| c.computer_audio)
            .map_err(|e| e.to_string())
    })
    .await?
}

/// The mic popover's Open System Settings.
#[tauri::command]
pub fn recording_open_mic_settings() {
    #[cfg(target_os = "macos")]
    crate::platform::open_url(
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
    );
    #[cfg(target_os = "windows")]
    crate::platform::open_url("ms-settings:privacy-microphone");
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pick_handed_to_the_recording_stays_busy_throughout() {
        use std::cell::Cell;
        // The only test that touches HANDING_OVER, so nothing else moves it meanwhile.
        assert!(!starting_from_pick());
        for fails in [false, true] {
            let ended = Cell::new(false);
            let result: Result<(), String> = tauri::async_runtime::block_on(handover(
                || {
                    assert!(starting_from_pick(), "already when the pick ends");
                    ended.set(true);
                },
                async {
                    assert!(ended.get());
                    assert!(starting_from_pick(), "while the phase isn't published");
                    if fails {
                        Err("no".into())
                    } else {
                        Ok(())
                    }
                },
            ));
            assert_eq!(result.is_err(), fails);
            assert!(!starting_from_pick(), "after it ends (fails: {fails})");
        }
        // A handover dropped midway (the command's future cancelled) ends too.
        let mut pending = Box::pin(handover(|| (), std::future::pending::<()>()));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(std::future::Future::poll(pending.as_mut(), &mut cx).is_pending());
        assert!(starting_from_pick());
        drop(pending);
        assert!(!starting_from_pick());
    }

    use super::*;

    use crate::recording::deliver::Deliver;
    use crate::recording::model::{Audio, Muted};
    use crate::recording::recorder::{FreeSpace, RecorderEvent, StartOptions, TakeInfo};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc::Sender;

    #[derive(Default)]
    struct FakeRecorder {
        dir: Mutex<Option<PathBuf>>,
        stops: AtomicUsize,
        fail_export: AtomicBool,
        mic_denied: AtomicBool,
        /// Sound-alone files made ([`Recorder::audio_only`]); `None`: unsupported.
        audio_made: Mutex<Option<usize>>,
        /// Why recording is off here (empty: no more to say than the usual line); `None` records.
        refused: Mutex<Option<&'static str>>,
    }

    impl Recorder for FakeRecorder {
        fn supported(&self) -> bool {
            self.refused.lock().unwrap().is_none()
        }
        fn mic_permission(&self) -> Permission {
            if self.mic_denied.load(Ordering::SeqCst) {
                Permission::Denied
            } else {
                Permission::Allowed
            }
        }
        fn request_mic(&self) {}
        fn unsupported_reason(&self) -> Option<&'static str> {
            self.refused.lock().unwrap().filter(|r| !r.is_empty())
        }
        fn start(
            &self,
            dir: &Path,
            _: StartOptions,
            _: Sender<RecorderEvent>,
        ) -> anyhow::Result<()> {
            *self.dir.lock().unwrap() = Some(dir.to_path_buf());
            Ok(())
        }
        fn pause(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn resume(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn drop_mic(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn stop(&self) -> anyhow::Result<TakeInfo> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            Ok(TakeInfo {
                path: self.dir.lock().unwrap().clone().unwrap().join("take.mov"),
                duration_ms: 21_000,
                width: 640,
                height: 400,
                fps: 30,
                audio: Audio::None,
                sidecars_pending: false,
            })
        }
        fn discard(&self) {}
        fn export_mp4(
            &self,
            _: &Path,
            _: Trim,
            _: &crate::recording::sidecar::ExportAudio,
            out: &Path,
            _: &dyn Fn(u8),
        ) -> anyhow::Result<()> {
            if self.fail_export.load(Ordering::SeqCst) {
                anyhow::bail!("disk full");
            }
            std::fs::write(out, b"mp4")?;
            Ok(())
        }
        fn audio_only(&self, _: &Path, out: &Path) -> anyhow::Result<()> {
            let mut made = self.audio_made.lock().unwrap();
            let Some(n) = made.as_mut() else {
                anyhow::bail!("unsupported");
            };
            *n += 1;
            std::fs::write(out, b"m4a")?;
            Ok(())
        }
    }

    /// The editor's sound beside the muted video: made once per take, only with the mic,
    /// and none where the recorder can't make it.
    #[test]
    fn the_editor_gets_the_takes_sound_alone_once() {
        let d = tempfile::tempdir().unwrap();
        let take = d.path().join("rec_abc/take.mov");
        std::fs::create_dir_all(take.parent().unwrap()).unwrap();
        std::fs::write(&take, b"mov").unwrap();
        let init = |mic| EditorInit {
            id: "abc".into(),
            take: take.clone(),
            duration_ms: 1_000,
            trim: Trim { start_ms: 0, end_ms: 1_000 },
            reopened: false,
            mic,
            muted: Muted::default(),
            gif: true,
        };
        let rec = FakeRecorder::default();
        // Unsupported here: the video's own sound.
        assert_eq!(editor_audio(Some(init(true)), &rec), None);
        *rec.audio_made.lock().unwrap() = Some(0);
        assert_eq!(editor_audio(Some(init(false)), &rec), None);
        assert_eq!(editor_audio(None, &rec), None);
        let url = editor_audio(Some(init(true)), &rec).unwrap();
        assert_eq!(
            crate::recording::serve::rec_path(&url).as_deref(),
            Some("rec_abc/audio.m4a")
        );
        assert_eq!(editor_audio(Some(init(true)), &rec), Some(url));
        assert_eq!(*rec.audio_made.lock().unwrap(), Some(1));
    }

    struct Plenty;
    impl FreeSpace for Plenty {
        fn free_bytes(&self, _: &Path) -> u64 {
            u64::MAX
        }
    }

    struct NoDeliver;
    impl Deliver for NoDeliver {
        fn clipboard_file(&self, _: &Path, _: crate::delivery::History) -> anyhow::Result<()> {
            Ok(())
        }
        fn clear_clipboard_file(&self, _: &Path) -> anyhow::Result<()> {
            Ok(())
        }
        fn to_folder(&self, p: &Path) -> anyhow::Result<PathBuf> {
            Ok(p.to_path_buf())
        }
        fn to_folder_as(&self, _: &Path, dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
            Ok(dir.join(name))
        }
    }

    fn session(dir: &Path, recorder: Arc<FakeRecorder>) -> Arc<RecSession> {
        let settings = RecordingSettings::load(&dir.join(RECORDING_FILE));
        // Record starts the take at once.
        settings.update(|c| c.start = StartMode::Now).unwrap();
        RecSession::new(
            Arc::new(Store::new(dir.join("captures"))),
            settings,
            recorder,
            Arc::new(Plenty),
            Arc::new(LatestCapture::default()),
            Arc::new(NoDeliver),
        )
    }

    fn recording(s: &RecSession) {
        s.ready(Source::Display { id: 1 }).unwrap();
        s.record().unwrap();
        assert_eq!(s.phase(), Phase::Recording);
    }

    /// ⌥ at the pick survives a resize of the area while waiting for the key (which sends no
    /// skipEditor); a pick without it opens the editor.
    #[test]
    fn a_resize_keeps_the_picks_skip_editor() {
        let d = tempfile::tempdir().unwrap();
        let settings = RecordingSettings::load(&d.path().join(RECORDING_FILE));
        settings.update(|c| c.start = StartMode::Key).unwrap();
        let s = RecSession::new(
            Arc::new(Store::new(d.path().join("captures"))),
            settings,
            Arc::new(FakeRecorder::default()),
            Arc::new(Plenty),
            Arc::new(LatestCapture::default()),
            Arc::new(NoDeliver),
        );
        let area = |w| Source::Area {
            display: 1,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w,
                h: 100.0,
            },
        };
        assert!(!take_pick(&s, area(100.0), Some(true)).unwrap());
        assert_eq!(s.phase(), Phase::Countdown);
        // The resize.
        assert!(take_pick(&s, area(200.0), None).unwrap());
        s.record().unwrap();
        assert!(matches!(s.stop().unwrap(), StopOutcome::Exporting(_)));
        s.wait_export();
        // A pick without ⌥.
        assert!(!take_pick(&s, area(100.0), None).unwrap());
        s.record().unwrap();
        assert!(matches!(s.stop().unwrap(), StopOutcome::Editing(_)));
    }

    /// A portal with no answer yet is asked again soon, then at most once a minute.
    #[test]
    fn the_portal_is_asked_again_ever_less_often() {
        let s = std::time::Duration::from_secs;
        assert_eq!(next_portal_pause(s(1)), s(2));
        assert_eq!(next_portal_pause(s(16)), s(32));
        assert_eq!(next_portal_pause(s(32)), s(60));
        assert_eq!(next_portal_pause(s(60)), s(60));
    }

    #[test]
    fn shortcut_stops_while_recording() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        let s = session(d.path(), recorder.clone());
        // Idle: the picker opens in Video mode.
        assert_eq!(on_record_shortcut(&s), ShortcutAction::OpenPicker);
        // Ready: back to nothing, as Esc does.
        s.ready(Source::Display { id: 1 }).unwrap();
        assert_eq!(on_record_shortcut(&s), ShortcutAction::CancelledWaiting);
        assert_eq!(s.phase(), Phase::Idle);
        assert_eq!(s.source(), None);
        s.ready(Source::Display { id: 1 }).unwrap();
        s.record().unwrap();
        // Recording: stops, and the editor is next.
        assert_eq!(on_record_shortcut(&s), ShortcutAction::Stopped);
        assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
        assert_eq!(s.phase(), Phase::Editing);
        // Editing: the editor finishes, and the picker follows.
        assert_eq!(on_record_shortcut(&s), ShortcutAction::FinishEditor);
        assert_eq!(s.phase(), Phase::Editing);
        // Paused stops too (a 21 s take: the second Esc discards it).
        assert_eq!(s.esc(), Ask::EscAgain);
        s.esc();
        recording(&s);
        s.pause();
        assert_eq!(on_record_shortcut(&s), ShortcutAction::Stopped);
        assert_eq!(recorder.stops.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn an_export_that_ends_before_the_follower_looks_is_reported_once() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        let s = session(d.path(), recorder.clone());
        let rx = s.export_ends();
        // Done (Editing → Idle) and the export's end, all before the follower looks.
        recording(&s);
        s.stop().unwrap();
        s.done(Format::Mp4).unwrap();
        s.wait_export();
        assert_eq!(s.current_phase(), Phase::Idle);
        // A failure, likewise.
        recorder.fail_export.store(true, Ordering::SeqCst);
        recording(&s);
        s.stop().unwrap();
        s.done(Format::Mp4).unwrap();
        s.wait_export();
        // Both ends wait for the follower, each once.
        let ends: Vec<_> = rx.try_iter().map(|e| ended(e).map(|j| j.export)).collect();
        assert_eq!(
            ends,
            vec![
                Some(Export::Ready),
                Some(Export::Failed {
                    reason: "disk full".into()
                }),
            ]
        );
    }

    #[test]
    fn a_render_for_a_phase_the_session_has_left_is_dropped() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        let s = session(d.path(), recorder.clone());
        let settings = RecordingSettings::load(&d.path().join(RECORDING_FILE));
        let rec = Recording::new(
            s.clone(),
            settings,
            recorder,
            Arc::new(LatestCapture::default()),
        );
        recording(&s);
        // The ticker read Recording, then waited while Stop ran.
        s.stop().unwrap();
        assert!(rec.tray_update(Phase::Recording, 5_000).is_none());
        let (model, title) = rec.tray_update(Phase::Editing, 0).unwrap();
        assert!(!model.iter().any(|i| i.id == tray::STOP));
        assert_eq!(title, None);
        // An editor render after Done is dropped as well.
        s.done(Format::Mp4).unwrap();
        s.wait_export();
        assert!(rec.tray_update(Phase::Editing, 0).is_none());
        assert!(rec.tray_update(Phase::Idle, 0).is_some());
    }

    fn recording_for(d: &Path) -> Recording {
        let recorder = Arc::new(FakeRecorder::default());
        let s = session(d, recorder.clone());
        let settings = RecordingSettings::load(&d.join(RECORDING_FILE));
        Recording::new(s, settings, recorder, Arc::new(LatestCapture::default()))
    }

    /// A denied mic: Ready knows at once (the setting stays on), and the pill shows no mic.
    #[test]
    fn state_says_the_mic_is_off_when_denied() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        let settings = RecordingSettings::load(&d.path().join(RECORDING_FILE));
        settings
            .update(|c| {
                c.mic_device = Some("default".into());
                c.start = StartMode::Now;
            })
            .unwrap();
        let s = RecSession::new(
            Arc::new(Store::new(d.path().join("captures"))),
            settings.clone(),
            recorder.clone(),
            Arc::new(Plenty),
            Arc::new(LatestCapture::default()),
            Arc::new(NoDeliver),
        );
        let rec = Recording::new(
            s.clone(),
            settings,
            recorder.clone(),
            Arc::new(LatestCapture::default()),
        );
        let st = rec.state(&[]);
        assert!(st.mic && st.mic_wanted);
        assert_eq!(st.mic_permission, "allowed");
        recorder.mic_denied.store(true, Ordering::SeqCst);
        s.ready(Source::Display { id: 1 }).unwrap();
        let st = rec.state(&[]);
        assert!(!st.mic);
        assert!(st.mic_wanted);
        assert_eq!(st.mic_permission, "denied");
        s.record().unwrap();
        // Recording without the mic, even once the permission is given meanwhile.
        recorder.mic_denied.store(false, Ordering::SeqCst);
        assert!(!rec.state(&[]).mic);
    }

    /// A named mic that isn't connected: Ready says so, `mic` is off, and "default" is as before.
    #[test]
    fn state_says_a_missing_mic_is_missing() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        rec.settings
            .update(|c| {
                c.mic_device = Some("AirPods-not-here-1234".into());
                c.last_mic_device = Some("AirPods-not-here-1234".into());
            })
            .unwrap();
        let st = rec.state(&[]);
        assert!(st.mic_wanted && st.mic_missing);
        assert!(!st.mic);
        rec.settings
            .update(|c| c.mic_device = Some("default".into()))
            .unwrap();
        let st = rec.state(&[]);
        assert!(!st.mic_missing && st.mic);
        // Mic off: nothing is missing.
        rec.settings.update(|c| c.mic_device = None).unwrap();
        assert!(!rec.state(&[]).mic_missing);
    }

    /// The answer is kept 2 s per device; "default" never lists.
    #[test]
    fn a_mic_answer_is_cached_per_device() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let t0 = Instant::now();
        let calls = std::cell::Cell::new(0);
        let list = |ids: &'static [&'static str]| {
            calls.set(calls.get() + 1);
            ids.iter()
                .map(|i| MicDevice { id: i.to_string(), name: i.to_string() })
                .collect::<Vec<_>>()
        };
        assert!(rec.mic_is_connected("default", t0, || list(&[])));
        assert_eq!(calls.get(), 0);
        assert!(rec.mic_is_connected("usb", t0, || list(&["usb"])));
        // Unplugged, but asked again at once: the old answer.
        assert!(rec.mic_is_connected("usb", t0 + Duration::from_secs(1), || list(&[])));
        assert_eq!(calls.get(), 1);
        // Older than 2 s: asked again.
        assert!(!rec.mic_is_connected("usb", t0 + Duration::from_secs(3), || list(&[])));
        assert_eq!(calls.get(), 2);
        // Another device: asked again.
        assert!(rec.mic_is_connected("usb2", t0 + Duration::from_secs(3), || list(&["usb2"])));
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn a_settings_change_the_controls_show_pushes_the_state() {
        let before = RecordingConfig::default();
        let changed = |f: fn(&mut RecordingConfig)| {
            let mut c = before.clone();
            f(&mut c);
            shown_settings_changed(&before, &c)
        };
        // Settings → Show clicks while the ready control is open: it shows at once.
        assert!(changed(|c| c.show_clicks = !c.show_clicks));
        assert!(changed(|c| c.computer_audio = true));
        assert!(changed(|c| c.countdown_s = 5));
        assert!(changed(|c| c.start = StartMode::Key));
        assert!(changed(|c| c.mic_device = Some("default".into())));
        // What no control shows: no push.
        assert!(!changed(|_| {}));
        assert!(!changed(|c| c.format = Format::Gif));
    }

    #[test]
    fn video_is_offered_and_taken_only_when_nothing_is_open() {
        assert!(offers_video(true, Phase::Idle));
        assert!(!offers_video(false, Phase::Idle));
        for p in [
            Phase::Ready,
            Phase::Countdown,
            Phase::Recording,
            Phase::Paused,
            Phase::Editing,
        ] {
            assert!(!offers_video(true, p), "{p:?}");
        }
        assert!(can_take_pick(true, Phase::Idle).is_ok());
        assert!(can_take_pick(true, Phase::Ready).is_ok());
        assert!(can_take_pick(true, Phase::Countdown).is_ok());
        assert_eq!(can_take_pick(false, Phase::Idle), Err(crate::recording::session::unsupported()));
        #[cfg(target_os = "linux")]
        assert!(crate::recording::session::unsupported().contains("ScreenCast portal"));
        #[cfg(target_os = "windows")]
        assert!(crate::recording::session::unsupported().contains("Windows 10 version 2004"));
        #[cfg(target_os = "macos")]
        assert!(crate::recording::session::unsupported().contains("macOS 15"));
        for p in [Phase::Recording, Phase::Paused, Phase::Editing] {
            assert!(can_take_pick(true, p).is_err(), "{p:?}");
        }
    }

    #[test]
    fn a_failed_try_again_keeps_the_failure_on_offer() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let gone = d.path().join("rec_gone");
        *rec.failed.lock().unwrap() = Some(gone.clone());
        // Nothing to reopen: both fail, and the tray still says it failed.
        assert!(rec.after_failure(Redo::Retry).is_err());
        assert_eq!(*rec.failed.lock().unwrap(), Some(gone.clone()));
        assert!(rec.after_failure(Redo::Open).is_err());
        assert_eq!(*rec.failed.lock().unwrap(), Some(gone));
    }

    #[test]
    fn a_record_shortcut_another_app_holds_is_shown_in_settings() {
        assert_eq!(shortcut_problem(None, true), None);
        assert_eq!(shortcut_problem(None, false), Some(crate::commands::shortcut_in_use()));
        let here = Some("No shortcuts on this desktop".to_string());
        assert_eq!(shortcut_problem(here.clone(), false), here);
    }

    #[test]
    fn settings_view_carries_config_permission_and_devices() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let mic = || {
            vec![MicDevice {
                id: "BuiltIn".into(),
                name: "MacBook Pro Microphone".into(),
            }]
        };
        let v = rec.view(mic);
        assert!(v.supported);
        let shown = RecordingConfig {
            start: StartMode::Now, // As `session` leaves it.
            ..RecordingConfig::default()
        };
        assert_eq!(v.config, shown);
        assert_eq!(v.mic_permission, "allowed");
        assert_eq!(v.mic_devices, mic());
        assert_eq!(v.video_label, "MP4");
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["config"]["start"], "now");
        assert_eq!(json["config"]["countdown_s"], 3);
        assert_eq!(json["mic_devices"][0]["name"], "MacBook Pro Microphone");
        assert_eq!(json["video_label"], "MP4");
        assert_eq!(json["unsupported_reason"], serde_json::Value::Null);
    }

    /// GNOME's custom shortcut (`snaptocursor --record`) stays bound when recording is off
    /// here: pressed, it did nothing. It says why now.
    #[test]
    fn the_record_shortcut_says_why_when_recording_is_off() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        assert_eq!(unsupported_notice(&rec), None);
        let recorder = Arc::new(FakeRecorder::default());
        *recorder.refused.lock().unwrap() = Some("log in to Plasma (Wayland)");
        let s = session(d.path(), recorder.clone());
        let settings = RecordingSettings::load(&d.path().join(RECORDING_FILE));
        let off = Recording::new(s, settings, recorder.clone(), Arc::new(LatestCapture::default()));
        assert_eq!(
            unsupported_notice(&off),
            Some(("Can't record the screen".to_string(), "log in to Plasma (Wayland)".to_string()))
        );
        // With nothing more to say: the platform's line.
        *recorder.refused.lock().unwrap() = Some("");
        assert_eq!(
            unsupported_notice(&off),
            Some(("Can't record the screen".to_string(), crate::recording::session::unsupported()))
        );
    }

    /// Plasma X11 offered Record Screen, then failed at the portal: it is unsupported up front,
    /// and Settings says why.
    #[test]
    fn settings_says_why_recording_is_off_here() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        *recorder.refused.lock().unwrap() = Some("log in to Plasma (Wayland)");
        let s = session(d.path(), recorder.clone());
        let settings = RecordingSettings::load(&d.path().join(RECORDING_FILE));
        let rec = Recording::new(s, settings, recorder, Arc::new(LatestCapture::default()));
        let v = rec.view(Vec::new);
        assert!(!v.supported);
        assert_eq!(v.unsupported_reason, Some("log in to Plasma (Wayland)"));
    }

    #[test]
    fn picking_a_device_in_settings_sets_the_one_mic_restores() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let c = rec.set_mic_device(Some("AirPods".into())).unwrap();
        assert_eq!(c.mic_device.as_deref(), Some("AirPods"));
        assert_eq!(c.last_mic_device.as_deref(), Some("AirPods"));
        // Off keeps the last device, so the ready control's Mic turns it back on.
        let c = rec.set_mic_device(None).unwrap();
        assert_eq!(
            (c.mic_device, c.last_mic_device.as_deref()),
            (None, Some("AirPods"))
        );
        let c = rec.settings.toggle_mic().unwrap();
        assert_eq!(c.mic_device.as_deref(), Some("AirPods"));
        // An empty choice is off.
        assert_eq!(
            rec.set_mic_device(Some(String::new())).unwrap().mic_device,
            None
        );
    }

    /// A plugin whose calls (which really wait on the main thread) check that the lock the
    /// main thread's handler takes is free, as `on_shortcut` needs it to be.
    struct LockProbe<'a> {
        rec: &'a Recording,
        taken: Vec<Shortcut>,
        calls: Mutex<Vec<String>>,
    }

    impl ShortcutPlugin for LockProbe<'_> {
        fn register(&self, s: Shortcut) -> Result<(), String> {
            assert!(
                self.rec.shortcut.try_lock().is_ok(),
                "rec.shortcut is held during register"
            );
            assert!(self.rec.menu.try_lock().is_ok(), "rec.menu is held during register");
            self.calls.lock().unwrap().push(format!("register {s}"));
            if self.taken.contains(&s) {
                Err("in use".into())
            } else {
                Ok(())
            }
        }
        fn unregister(&self, s: Shortcut) {
            assert!(
                self.rec.shortcut.try_lock().is_ok(),
                "rec.shortcut is held during unregister"
            );
            self.calls.lock().unwrap().push(format!("unregister {s}"));
        }
    }

    #[test]
    fn changing_the_shortcut_never_holds_the_lock_the_main_thread_takes() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let old: Shortcut = "CmdOrCtrl+Shift+2".parse().unwrap();
        let new: Shortcut = "CmdOrCtrl+Shift+5".parse().unwrap();
        let busy: Shortcut = "CmdOrCtrl+Shift+6".parse().unwrap();
        *rec.shortcut.lock().unwrap() = Some(old);
        let probe = LockProbe {
            rec: &rec,
            taken: vec![busy],
            calls: Mutex::new(vec![]),
        };
        let shown = Mutex::new(Vec::<String>::new());
        let saved = |a: &str| shown.lock().unwrap().push(a.to_string());
        let cfg = swap_shortcut(&rec, &probe, new, "CmdOrCtrl+Shift+5", &saved).unwrap();
        assert_eq!(cfg.shortcut, "CmdOrCtrl+Shift+5");
        assert_eq!(*rec.shortcut.lock().unwrap(), Some(new));
        // A shortcut another app holds: the old one is put back.
        let err = swap_shortcut(&rec, &probe, busy, "CmdOrCtrl+Shift+6", &saved).unwrap_err();
        // The tray was told once, for the change that happened, with `changing` held.
        assert_eq!(*shown.lock().unwrap(), ["CmdOrCtrl+Shift+5"]);
        assert_eq!(err, crate::commands::shortcut_in_use());
        assert_eq!(*rec.shortcut.lock().unwrap(), Some(new));
        assert_eq!(rec.settings.get().shortcut, "CmdOrCtrl+Shift+5");
    }

    #[test]
    fn trim_keeps_one_second_and_order() {
        let d = tempfile::tempdir().unwrap();
        let s = session(d.path(), Arc::new(FakeRecorder::default()));
        recording(&s);
        s.stop().unwrap(); // a 21 s take
        let t = |a, b| {
            let t = set_trim(&s, a, b);
            (t.start_ms, t.end_ms)
        };
        assert_eq!(t(18_000, 3_000), (18_000, 19_000));
        assert_eq!(t(20_500, 3_000), (20_000, 21_000));
        assert_eq!(t(5_000, 5_200), (5_000, 6_000));
        assert_eq!(t(2_000, 30_000), (2_000, 21_000));
        assert_eq!(
            s.editor_init().unwrap().trim,
            Trim {
                start_ms: 2_000,
                end_ms: 21_000
            }
        );
    }

    #[test]
    fn record_item_only_where_supported_off_the_mac() {
        let has = |m: &[tray::MenuItem]| m.iter().any(|i| i.id == tray::RECORD_SCREEN);
        let full = |supported| menu_model(Phase::Idle, supported, 0, &[], false, None);
        assert!(has(&full(false)));
        assert!(!has(&menu_for_platform(full(false), false, false)));
        assert!(has(&menu_for_platform(full(true), false, true)));
        assert!(has(&menu_for_platform(full(false), true, false)));
    }

    #[test]
    fn tray_tooltip_text() {
        assert_eq!(tray_tooltip(None), "SnapToCursor");
        assert_eq!(tray_tooltip(Some("● 0:42")), "SnapToCursor · ● 0:42");
    }

    #[test]
    fn recording_dot_is_red_in_the_corner_only() {
        let base = vec![10u8; 32 * 32 * 4];
        let out = with_recording_dot(&base, 32, 32);
        let px = |x: usize, y: usize| &out[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
        assert_eq!(px(24, 24), [0xff, 0x3b, 0x30, 0xff]);
        assert_eq!(px(2, 2), [10, 10, 10, 10]);
    }

    fn status(id: JobId, format: Format, pct: u8) -> ExportStatus {
        ExportStatus {
            id,
            format,
            pct,
            dir: PathBuf::from(format!("/takes/{id}")),
            display: None,
        }
    }

    #[test]
    fn tray_title_prefers_the_recording_time() {
        let gif37 = status(1, Format::Gif, 37);
        assert_eq!(
            tray_title(Phase::Recording, 4_000, std::slice::from_ref(&gif37), false).as_deref(),
            Some("● 0:04")
        );
        assert_eq!(
            tray_title(Phase::Paused, 61_000, &[], false).as_deref(),
            Some("● 1:01")
        );
        assert_eq!(
            tray_title(Phase::Idle, 0, std::slice::from_ref(&gif37), false).as_deref(),
            Some("GIF 37%")
        );
        // Two exports: the newest wins.
        let mp4 = status(2, Format::Mp4, 12);
        assert_eq!(
            tray_title(Phase::Idle, 0, &[gif37.clone(), mp4], false),
            Some(format!("{} 12%", tray::format_name(Format::Mp4)))
        );
        // Progress beats a failure; a failure alone shows only when idle.
        assert_eq!(
            tray_title(Phase::Idle, 0, &[gif37], true).as_deref(),
            Some("GIF 37%")
        );
        assert_eq!(tray_title(Phase::Idle, 0, &[], false), None);
        assert_eq!(
            tray_title(Phase::Idle, 0, &[], true).as_deref(),
            Some("\u{26A0}\u{FE0E}")
        );
        assert_eq!(tray_title(Phase::Editing, 0, &[], true), None);
    }

    fn end(dir: &str, export: Export) -> JobEnd {
        JobEnd {
            id: 1,
            dir: PathBuf::from(dir),
            format: Format::Mp4,
            export,
            note: None,
            file: None,
            partial: false,
            display: None,
            skipped_editor: false,
        }
    }

    fn failed_with(reason: &str) -> Export {
        Export::Failed {
            reason: reason.into(),
        }
    }

    /// A failure that lands mid-recording is still on offer afterwards; it goes only when the
    /// owner acts on it, an export of that folder starts, or a later export ends Ready.
    #[test]
    fn a_failure_stays_until_acted_on_restarted_or_a_later_export_is_ready() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        rec.note_export_end(&end("/takes/a", failed_with("disk full")));
        // A recording starts and stops: nothing clears it.
        recording(&rec.session);
        assert!(rec.has_failed(&[]));
        rec.session.stop().unwrap();
        assert!(rec.has_failed(&[]));
        // A cancel is no failure, and leaves it be.
        rec.note_export_end(&end("/takes/b", failed_with("cancelled")));
        assert_eq!(*rec.failed.lock().unwrap(), Some(PathBuf::from("/takes/a")));
        // An export of another folder running leaves it be; one of that folder settles it.
        assert!(rec.has_failed(&[status(2, Format::Gif, 5)]));
        let mut again = status(3, Format::Mp4, 0);
        again.dir = PathBuf::from("/takes/a");
        assert!(!rec.has_failed(&[again]));
        assert!(!rec.has_failed(&[]));
        // A later export of any take ending Ready clears it too.
        rec.note_export_end(&end("/takes/a", failed_with("disk full")));
        rec.note_export_end(&end("/takes/c", Export::Ready));
        assert!(!rec.has_failed(&[]));
    }

    /// A GIF of job 7 that ended `export`, in `dir`.
    fn gif_end(dir: &Path, export: Export) -> JobEnd {
        JobEnd {
            id: 7,
            dir: dir.to_path_buf(),
            format: Format::Gif,
            export,
            note: None,
            file: None,
            partial: false,
            display: None,
            skipped_editor: false,
        }
    }

    #[test]
    fn end_card_for_a_gif() {
        let d = tempfile::tempdir().unwrap();
        image::RgbImage::from_pixel(320, 90, image::Rgb([1, 2, 3]))
            .save(d.path().join("contact.jpg"))
            .unwrap();
        let mut e = gif_end(d.path(), Export::Ready);
        e.file = Some(PathBuf::from("/Users/me/Pictures/Recording 1.gif"));
        e.note = Some((t("rec-copied-and-saved", &[]), "Ready to paste".into()));
        let card = end_card(&e, "mp4").unwrap();
        assert_eq!(card.id, "rec-7");
        assert_eq!(card.kind, CardKind::Recording);
        assert_eq!(card.status, CardStatus::Done);
        assert_eq!(card.title, "GIF copied");
        assert_eq!(card.file, e.file);
        assert!(card.detail.contains(" · "), "{}", card.detail);
        assert_eq!(card.detail, "Pictures · Recording 1.gif");
        assert!(card.actions.is_empty());
        assert!(card.thumb.is_some());
        assert_eq!(card.display, None);
        e.display = Some(2);
        assert_eq!(end_card(&e, "mp4").unwrap().display, Some(2));
    }

    /// A take picked with ⌥ skipped the editor: its Done card offers Edit, which reopens it.
    #[test]
    fn end_card_of_a_skipped_take_offers_edit() {
        let dir = PathBuf::from("/takes/a");
        let mut e = gif_end(&dir, Export::Ready);
        e.skipped_editor = true;
        let card = end_card(&e, "mp4").unwrap();
        assert_eq!(card.status, CardStatus::Done);
        assert_eq!(
            card.actions,
            [CardAction::OpenInEditor { dir: dir.clone() }]
        );
        // Half a delivery stays a failure with no buttons; a failure keeps its own.
        e.partial = true;
        assert!(end_card(&e, "mp4").unwrap().actions.is_empty());
        let mut failed = gif_end(&dir, failed_with("disk full"));
        failed.skipped_editor = true;
        assert_eq!(end_card(&failed, "mp4").unwrap().actions.len(), 3);
    }

    /// A failed stop, or an export thread that never started: with cards off, one
    /// notification, in the toast's words (the session shows none of its own).
    #[test]
    fn a_failed_end_with_cards_off_notifies_once_in_the_toasts_words() {
        let mut e = gif_end(Path::new("/takes/a"), failed_with("joining failed"));
        let toast = (
            t("rec-save-failed-title", &[]),
            t(
                "rec-save-failed-because",
                &[("reason", "joining failed".into())],
            ),
        );
        e.note = Some(toast.clone());
        let mut hub = crate::card::CardHub::new();
        let effect = crate::card::ui::with_note(
            hub.report(end_card(&e, "mp4").unwrap(), false),
            e.note.clone(),
        );
        assert_eq!(
            effect,
            crate::card::Effect::Notify {
                title: toast.0,
                body: toast.1
            }
        );
        assert!(hub.is_empty());
    }

    #[test]
    fn half_a_delivery_is_a_failure_in_the_notes_words() {
        let d = tempfile::tempdir().unwrap();
        // Copied, not saved.
        let mut e = gif_end(d.path(), Export::Ready);
        e.partial = true;
        e.note = Some((
            t("rec-copied-not-saved", &[]),
            "Couldn't save it: full".into(),
        ));
        let card = end_card(&e, "mp4").unwrap();
        assert_eq!(card.status, CardStatus::Failed);
        assert_eq!(card.title, "Recording copied, not saved");
        assert_eq!(card.detail, "Couldn't save it: full");
        assert_eq!(card.file, None);
        assert!(card.actions.is_empty());
        // Saved, not copied: the saved file stays revealable.
        e.note = Some((
            t("rec-saved-not-copied", &[]),
            "Saved to Pictures. Couldn't copy it: busy".into(),
        ));
        e.file = Some(PathBuf::from("/Users/me/Pictures/Recording 1.gif"));
        let card = end_card(&e, "mp4").unwrap();
        assert_eq!(card.status, CardStatus::Failed);
        assert_eq!(card.title, "Recording saved, not copied");
        assert_eq!(card.detail, "Saved to Pictures. Couldn't copy it: busy");
        assert_eq!(card.file, e.file);
        assert!(card.actions.is_empty());
    }

    #[test]
    fn failed_gif_offers_mp4() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().to_path_buf();
        let card = end_card(&gif_end(&dir, failed_with("disk full")), "mp4").unwrap();
        assert_eq!(card.id, "rec-7");
        assert_eq!(card.status, CardStatus::Failed);
        assert_eq!(card.title, t("rec-save-failed-title", &[]));
        assert_eq!(card.detail, "disk full");
        assert_eq!(card.file, None);
        // No contact sheet in the folder: no thumbnail.
        assert_eq!(card.thumb, None);
        assert_eq!(
            card.actions,
            [
                CardAction::TryAgain { dir: dir.clone() },
                CardAction::OpenInEditor { dir: dir.clone() },
                CardAction::SaveAsMp4 { dir: dir.clone() },
            ]
        );
        let mut mp4 = gif_end(&dir, failed_with("disk full"));
        mp4.format = Format::Mp4;
        let card = end_card(&mp4, "mp4").unwrap();
        assert_eq!(
            card.actions,
            [
                CardAction::TryAgain { dir: dir.clone() },
                CardAction::OpenInEditor { dir },
            ]
        );
    }

    #[test]
    fn cancelled_end_gives_no_card() {
        let e = gif_end(Path::new("/takes/a"), failed_with("cancelled"));
        assert_eq!(end_card(&e, "mp4"), None);
        assert_eq!(export_card_id(e.id), "rec-7");
    }

    #[test]
    fn export_card_shows_progress_and_cancel() {
        let mut gif = status(3, Format::Gif, 42);
        gif.display = Some(5);
        let card = export_card(&gif, "mp4", "Pictures");
        assert_eq!(card.id, "rec-3");
        assert_eq!(card.display, Some(5));
        assert_eq!(card.kind, CardKind::Recording);
        assert_eq!(card.status, CardStatus::Progress { pct: 42 });
        assert_eq!(card.title, "Making GIF…");
        assert_eq!(card.detail, "Then copied, and saved to Pictures");
        assert_eq!(card.actions, [CardAction::CancelExport { job: 3 }]);
        assert_eq!((card.file, card.thumb), (None, None));
        // Where the platform has no H.264 encoder, the video is a WebM.
        let card = export_card(&status(4, Format::Mp4, 0), "webm", "Downloads");
        assert_eq!(card.title, "Making WEBM…");
        let card = export_card(&status(4, Format::Mp4, 0), "mp4", "Downloads");
        assert_eq!(card.title, "Making MP4…");
    }

    #[test]
    fn the_save_folder_is_the_custom_one_else_downloads() {
        let dl = PathBuf::from("/Users/me/Downloads");
        assert_eq!(
            save_folder_name(Some(Path::new("/Users/me/Pictures")), Some(&dl)),
            "Pictures"
        );
        assert_eq!(save_folder_name(None, Some(&dl)), "Downloads");
    }

    #[test]
    fn card_actions_take_only_the_recording_ones() {
        let d = tempfile::tempdir().unwrap();
        let rec = Arc::new(recording_for(d.path()));
        let redone = Arc::new(Mutex::new(Vec::new()));
        let seen = redone.clone();
        let actions = RecordingActions {
            rec: rec.clone(),
            media: Arc::new(FakeMedia(None)),
            on_redone: Box::new(move |dir: &Path| seen.lock().unwrap().push(dir.to_path_buf())),
        };
        let paste = CardAction::Paste {
            capture: "/c.png".into(),
        };
        assert_eq!(actions.act(&paste), None);
        // Cancelling a job that already ended is no error.
        assert_eq!(
            actions.act(&CardAction::CancelExport { job: 99 }),
            Some(Ok(()))
        );
        // A take that's gone: the session's own words, and the tray keeps the failure.
        let gone = d.path().join("rec_gone");
        *rec.failed.lock().unwrap() = Some(gone.clone());
        for a in [
            CardAction::TryAgain { dir: gone.clone() },
            CardAction::SaveAsMp4 { dir: gone.clone() },
            CardAction::OpenInEditor { dir: gone.clone() },
        ] {
            assert!(matches!(actions.act(&a), Some(Err(_))), "{a:?}");
            assert_eq!(*rec.failed.lock().unwrap(), Some(gone.clone()));
        }
        assert!(redone.lock().unwrap().is_empty());
        // Another take open: the session says so.
        recording(&rec.session);
        let other = d.path().join("rec_other");
        let err = actions
            .act(&CardAction::OpenInEditor { dir: other })
            .unwrap()
            .unwrap_err();
        assert_eq!(err, t("error-recording-open", &[]));
    }

    /// A video of 2.5 s at 320 × 180, or this error.
    struct FakeMedia(Option<&'static str>);
    impl crate::media::MediaBackend for FakeMedia {
        fn decode(&self, _: &Path) -> anyhow::Result<image::DynamicImage> {
            anyhow::bail!("not an image")
        }
        fn video_frames(&self, _: &Path, n: u32) -> anyhow::Result<Vec<image::DynamicImage>> {
            if let Some(e) = self.0 {
                anyhow::bail!("{e}");
            }
            Ok((0..n)
                .map(|_| image::DynamicImage::new_rgb8(320, 180))
                .collect())
        }
        fn frames_between(
            &self,
            _: &Path,
            _: &[f64],
        ) -> anyhow::Result<Vec<anyhow::Result<image::DynamicImage>>> {
            anyhow::bail!("unused")
        }
        fn video_duration_secs(&self, _: &Path) -> anyhow::Result<f64> {
            if let Some(e) = self.0 {
                anyhow::bail!("{e}");
            }
            Ok(2.5)
        }
    }

    fn edit(file: &Path) -> CardAction {
        CardAction::Edit {
            file: file.to_path_buf(),
        }
    }

    #[test]
    fn edit_opens_a_phone_video_in_the_editor() {
        let d = tempfile::tempdir().unwrap();
        let rec = Arc::new(recording_for(d.path()));
        let actions = |media| RecordingActions {
            rec: rec.clone(),
            media: Arc::new(media),
            on_redone: Box::new(|_: &Path| panic!("not a take's folder")),
        };
        // Not a video: the screenshot side's, or nobody's.
        assert_eq!(
            actions(FakeMedia(None)).act(&edit(&d.path().join("a.png"))),
            None
        );
        // Gone: the card says so.
        assert_eq!(
            actions(FakeMedia(None)).act(&edit(&d.path().join("gone.MOV"))),
            Some(Err(t("card-capture-gone", &[])))
        );
        let file = d.path().join("IMG_2.MOV");
        std::fs::write(&file, b"phone video").unwrap();
        // Can't be read here: the card says why, and nothing opens.
        let err = actions(FakeMedia(Some("no decoder")))
            .act(&edit(&file))
            .unwrap()
            .unwrap_err();
        assert!(err.contains("no decoder"), "{err}");
        assert_eq!(rec.session.phase(), Phase::Idle);
        assert_eq!(actions(FakeMedia(None)).act(&edit(&file)), Some(Ok(())));
        let init = rec.session.editor_init().unwrap();
        assert!(init.reopened);
        assert_eq!(init.duration_ms, 2_500);
        assert_eq!(take_size(&init), Some((320, 180)));
        let v = editor_view(init.clone(), &RecordingConfig::default(), None, "MP4");
        assert_eq!((v.width, v.height, v.failed), (320, 180, None));
        // The editor is open: a second Edit says so.
        let err = actions(FakeMedia(None))
            .act(&edit(&file))
            .unwrap()
            .unwrap_err();
        assert_eq!(err, t("error-recording-open", &[]));
    }

    /// A recording busy: Edit says so before reading the file, even one that can't be read.
    #[test]
    fn edit_while_recording_says_one_is_open_before_probing() {
        let d = tempfile::tempdir().unwrap();
        let rec = Arc::new(recording_for(d.path()));
        let actions = RecordingActions {
            rec: rec.clone(),
            media: Arc::new(FakeMedia(Some("no decoder"))),
            on_redone: Box::new(|_: &Path| panic!("not a take's folder")),
        };
        let file = d.path().join("IMG_2.MOV");
        std::fs::write(&file, b"phone video").unwrap();
        recording(&rec.session);
        let err = actions.act(&edit(&file)).unwrap().unwrap_err();
        assert_eq!(err, t("error-recording-open", &[]));
        assert_eq!(rec.session.phase(), Phase::Recording);
    }

    /// The format a phone video exports in (MP4, no GIF) is not the owner's choice for later
    /// recordings; a recording's Done saves it.
    #[test]
    fn done_saves_the_format_only_for_a_recording() {
        let d = tempfile::tempdir().unwrap();
        let rec = Arc::new(recording_for(d.path()));
        rec.settings.update(|c| c.format = Format::Gif).unwrap();
        let actions = RecordingActions {
            rec: rec.clone(),
            media: Arc::new(FakeMedia(None)),
            on_redone: Box::new(|_: &Path| panic!("not a take's folder")),
        };
        let file = d.path().join("IMG_2.MOV");
        std::fs::write(&file, b"phone video").unwrap();
        assert_eq!(actions.act(&edit(&file)), Some(Ok(())));
        rec.done(Format::Mp4).unwrap();
        rec.session.wait_export();
        assert_eq!(rec.settings.get().format, Format::Gif);
        recording(&rec.session);
        rec.session.stop().unwrap();
        rec.done(Format::Mp4).unwrap();
        rec.session.wait_export();
        assert_eq!(rec.settings.get().format, Format::Mp4);
    }

    #[test]
    fn a_redone_take_takes_its_failed_cards_away() {
        let dir = PathBuf::from("/takes/a");
        let mut failed = end_card(&gif_end(&dir, failed_with("full")), "mp4").unwrap();
        failed.id = "rec-1".into();
        let other = end_card(&gif_end(Path::new("/takes/b"), failed_with("full")), "mp4").unwrap();
        let progress = export_card(&status(2, Format::Gif, 5), "mp4", "Pictures");
        assert_eq!(failed_card_ids(&[failed, other, progress], &dir), ["rec-1"]);
    }

    #[test]
    fn an_ended_job_gets_no_more_progress() {
        let mut ended = EndedJobs::default();
        assert!(!ended.contains(1));
        for id in 0..(ENDED_KEPT as u64 + 1) {
            ended.add(id);
        }
        assert!(ended.contains(ENDED_KEPT as u64));
        // The oldest is forgotten.
        assert!(!ended.contains(0));
    }

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn pill_sits_under_the_area_or_at_the_bottom_centre() {
        let display = r(0., 0., 1512., 982.);
        let (w, h) = PILL_SIZE;
        // Under the area, centred on it.
        let p = pill_frame(r(100., 100., 600., 400.), display, 0., false).unwrap();
        assert_eq!(p, r(400. - w / 2., 512., w, h));
        // A whole screen: bottom centre, inside it.
        let p = pill_frame(display, display, 0., false).unwrap();
        assert_eq!(p, r(756. - w / 2., 982. - h - 12., w, h));
        // Never off the display's side.
        assert_eq!(pill_frame(r(0., 100., 40., 40.), display, 0., false).unwrap().x, 0.);
    }

    /// The hands-on test: for a whole screen the pill covered the Dock's icons.
    #[test]
    fn pill_stays_above_the_dock() {
        let display = r(0., 0., 1680., 1050.);
        let (w, h) = PILL_SIZE;
        let dock = 70.;
        // A whole screen: bottom centre, above the Dock.
        let p = pill_frame(display, display, dock, false).unwrap();
        assert_eq!(p, r(840. - w / 2., 1050. - dock - h - 12., w, h));
        // An area whose pill would land on the Dock: above it, at the bottom centre.
        let p = pill_frame(r(100., 100., 600., 900.), display, dock, false).unwrap();
        assert_eq!(p.y, 1050. - dock - h - 12.);
        // An area with room above the Dock: under the area, as before.
        let p = pill_frame(r(100., 100., 600., 400.), display, dock, false).unwrap();
        assert_eq!(p.y, 512.);
        // A second display's own frame counts from its top.
        let second = r(1680., -200., 1920., 1080.);
        assert_eq!(pill_frame(second, second, 0., false).unwrap().y, 880. - h - 12.);
    }

    /// Linux: the portal records every window, so the pill sits outside the area or nowhere.
    #[test]
    fn pill_outside_the_area_on_linux() {
        let display = r(0., 0., 1280., 800.);
        let (w, h) = PILL_SIZE;
        let overlaps = |a: Rect, b: Rect| {
            a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
        };
        let on = |p: Rect, d: Rect| {
            p.x >= d.x && p.y >= d.y && p.x + p.w <= d.x + d.w && p.y + p.h <= d.y + d.h
        };
        // Under the area, centred on it.
        let area = r(100., 100., 400., 300.);
        let p = pill_frame(area, display, 0., true).unwrap();
        assert_eq!(p, r(300. - w / 2., 412., w, h));
        assert!(!overlaps(p, area) && on(p, display));
        // At the display's bottom: above it.
        let area = r(100., 500., 400., 300.);
        let p = pill_frame(area, display, 0., true).unwrap();
        assert_eq!(p, r(300. - w / 2., 500. - 12. - h, w, h));
        assert!(!overlaps(p, area) && on(p, display));
        // Full height: beside it, right first, then left.
        let area = r(0., 0., 600., 800.);
        let p = pill_frame(area, display, 0., true).unwrap();
        assert_eq!(p, r(612., 400. - h / 2., w, h));
        let area = r(680., 0., 600., 800.);
        let p = pill_frame(area, display, 0., true).unwrap();
        assert_eq!(p, r(680. - 12. - w, 400. - h / 2., w, h));
        assert!(!overlaps(p, area) && on(p, display));
        // The whole display, or an area that leaves no room: no pill.
        assert_eq!(pill_frame(display, display, 0., true), None);
        assert_eq!(pill_frame(r(10., 10., 1260., 780.), display, 0., true), None);
        // A second display's frame counts from its own edges.
        let second = r(1280., -200., 1920., 1080.);
        let p = pill_frame(r(1300., -100., 400., 300.), second, 0., true).unwrap();
        assert_eq!(p.y, 212.);
        assert!(on(p, second));
    }

    #[test]
    fn pill_keeps_off_the_top_bar_and_the_dock_in_the_work_area() {
        // GNOME's top bar (29) and Ubuntu's dock (66, left) on a 1280x800 display.
        let work = r(66., 29., 1214., 771.);
        let (w, h) = PILL_SIZE;
        // Just under the top bar and as low as the bottom allows: above would be under the
        // bar, so it goes beside, right first.
        let area = r(300., 40., 400., 740.);
        let p = pill_frame(area, work, 0., true).unwrap();
        assert_eq!(p, r(712., 410. - h / 2., w, h));
        // Touching the dock and filling the width to the right: left would be on the dock,
        // and there's no room right, under or above: no pill.
        let area = r(66., 29., 1214., 771.);
        assert_eq!(pill_frame(area, work, 0., true), None);
        let area = r(70., 100., 1000., 600.);
        let p = pill_frame(area, work, 0., true).unwrap();
        assert!(p.x >= 66. && p.y >= 29.);
        assert_eq!(p.y, 712.);
    }

    #[test]
    fn record_starts_now_unless_a_countdown_or_a_key_comes_first() {
        assert!(record_starts_now(Phase::Ready, false));
        assert!(!record_starts_now(Phase::Ready, true));
        // The countdown's end, or the key.
        assert!(record_starts_now(Phase::Countdown, true));
        assert!(!record_starts_now(Phase::Recording, false));
        assert!(!record_starts_now(Phase::Idle, false));
    }

    #[test]
    fn linux_pill_is_drawn_in_its_work_area_window() {
        let work = r(66., 29., 1214., 771.);
        let (w, h) = PILL_SIZE;
        // Under the area, in the window's own points.
        let p = pill_in_window(r(300., 100., 400., 300.), work, 0.).unwrap();
        assert_eq!(p, r(500. - w / 2. - 66., 412. - 29., w, h));
        // The whole work area recorded: no pill.
        assert_eq!(pill_in_window(work, work, 0.), None);
    }

    #[test]
    fn control_windows_cover_the_work_area_once_read() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let display = r(0., 0., 1280., 800.);
        assert_eq!(rec.control_rect(1, display), display);
        rec.set_works(HashMap::from([(1, r(66., 29., 1214., 771.))]));
        assert_eq!(rec.control_rect(1, display), r(66., 29., 1214., 771.));
        // A read that found nothing keeps the last; another display's is its own.
        rec.set_works(HashMap::new());
        assert_eq!(rec.control_rect(1, display), r(66., 29., 1214., 771.));
        assert_eq!(rec.control_rect(2, r(1280., 0., 800., 600.)), r(1280., 0., 800., 600.));
    }

    #[test]
    fn pill_under_the_area_keeps_its_gap_above_the_bottom() {
        let display = r(0., 0., 1280., 800.);
        let (w, h) = PILL_SIZE;
        // Room under the area for the pill and its gap: under it, 12 pt clear of the bottom.
        let bottom = 800. - 12. - h - 12.;
        let p = pill_frame(r(100., 100., 400., bottom - 100.), display, 0., true).unwrap();
        assert_eq!(p, r(300. - w / 2., bottom + 12., w, h));
        // A point less: the pill would touch the bottom edge, so it goes above instead, as on
        // the Mac and Windows.
        let area = r(100., 100., 400., bottom - 100. + 1.);
        let p = pill_frame(area, display, 0., true).unwrap();
        assert_eq!(p.y, 100. - 12. - h);
    }

    #[test]
    fn a_dock_read_that_timed_out_keeps_the_last_insets() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let displays = [(1, r(0., 0., 1680., 1050.))];
        rec.session.ready(Source::Display { id: 1 }).unwrap();
        rec.set_docks(Some(HashMap::from([(1, 70.)])));
        rec.set_docks(None);
        assert_eq!(rec.state(&displays).dock, 70.);
        // A read that worked replaces it, also with no Dock at all.
        rec.set_docks(Some(HashMap::new()));
        assert_eq!(rec.state(&displays).dock, 0.);
    }

    #[test]
    fn state_carries_the_dock_of_the_sources_display() {
        let d = tempfile::tempdir().unwrap();
        let rec = recording_for(d.path());
        let displays = [
            (1, r(0., 0., 1680., 1050.)),
            (2, r(1680., 0., 1920., 1080.)),
        ];
        *rec.docks.lock().unwrap() = HashMap::from([(1, 70.)]);
        rec.session.ready(Source::Display { id: 1 }).unwrap();
        assert_eq!(rec.state(&displays).dock, 70.);
        assert_eq!(rec.state(&displays).display, Some(1));
        // No Dock on the other display.
        rec.session.set_source(Source::Display { id: 2 }).unwrap();
        assert_eq!(rec.state(&displays).dock, 0.);
        assert_eq!(rec.state(&displays).display, Some(2));
    }

    #[test]
    fn the_pill_window_has_room_for_its_tip_below_unless_the_display_ends() {
        let display = r(0., 0., 1680., 1050.);
        let pill = r(600., 640., 320., 52.);
        assert_eq!(pill_window(pill, display, 0.), (r(600., 640., 320., 86.), TipSide::Below));
        // At the bottom, over the dock: above.
        let low = r(600., 1050. - 70. - 52. - 12., 320., 52.);
        assert_eq!(pill_window(low, display, 70.), (r(600., low.y - 34., 320., 86.), TipSide::Above));
    }

    #[test]
    fn a_dragged_pill_goes_back_there_unless_it_would_cover_the_area() {
        let d = r(0., 0., 1680., 1050.);
        let area = r(300., 250., 500., 350.);
        // Never dragged: under the area.
        let (default, _) = pill_spot(None, area, d, 0.).unwrap();
        assert_eq!(default.y, 250. + 350. + PILL_GAP);
        // Dragged to the top-right corner: there, tip room below.
        let (w, side) = pill_spot(Some((1300, 40)), area, d, 0.).unwrap();
        assert_eq!((w.x, w.y, side), (1300., 40., TipSide::Below));
        // Off the display: kept on it.
        let (w, _) = pill_spot(Some((1600, 40)), area, d, 0.).unwrap();
        assert_eq!(w.x, 1680. - 320.);
        // Over the area: under the area instead.
        assert_eq!(pill_spot(Some((400, 300)), area, d, 0.).unwrap().0, default);
        // At the bottom, over the Dock: above the Dock, the tip room above.
        let (w, side) = pill_spot(Some((100, 1040)), area, d, 70.).unwrap();
        assert_eq!((w.y + w.h, side), (1050. - 70., TipSide::Above));
    }

    #[test]
    fn sources_are_found_on_screen() {
        let displays = [(1, r(0., 0., 1512., 982.)), (2, r(1512., 0., 1920., 1080.))];
        let area = Source::Area {
            display: 2,
            rect: r(1600., 10., 100., 100.),
        };
        assert_eq!(
            source_frame(&area, None, &displays),
            Some(r(1600., 10., 100., 100.))
        );
        let f = source_frame(&Source::Display { id: 2 }, None, &displays).unwrap();
        assert_eq!(display_for(f, &displays).map(|(id, _)| id), Some(2));
        let window = Source::Window {
            id: 9,
            title: "x".into(),
        };
        assert_eq!(source_frame(&window, None, &displays), None);
        let picked = r(5., 5., 10., 10.);
        assert_eq!(source_frame(&window, Some(picked), &displays), Some(picked));
        assert_eq!(display_for(picked, &displays).map(|(id, _)| id), Some(1));
    }

    fn capture(kind: CaptureKind, secs: i64) -> CaptureRecord {
        CaptureRecord {
            request_id: None,
            kind,
            path: PathBuf::from("/x"),
            mime: "image/png".into(),
            bytes: 0,
            captured_at: chrono::DateTime::from_timestamp(secs, 0).unwrap(),
            prompt: None,
            origin: crate::store::Origin::Owner,
            name: None,
            media: None,
        }
    }

    #[test]
    fn edit_last_capture_opens_the_newest() {
        let shot = capture(CaptureKind::Screenshot, 100);
        let rec_old = capture(CaptureKind::Recording, 50);
        let rec_new = capture(CaptureKind::Recording, 200);
        assert!(!edit_last_is_recording(Some(&shot), None));
        assert!(!edit_last_is_recording(None, None));
        assert!(edit_last_is_recording(Some(&rec_old), None));
        assert!(!edit_last_is_recording(Some(&shot), Some(&rec_old)));
        assert!(edit_last_is_recording(Some(&shot), Some(&rec_new)));
        assert!(edit_last_is_recording(None, Some(&rec_old)));
    }

    #[test]
    fn payloads_have_the_documented_shape() {
        let st = StatePayload {
            phase: Phase::Recording,
            elapsed_ms: 1,
            disk_warning: false,
            mic: true,
            mic_wanted: true,
            mic_missing: false,
            mic_muted: false,
            mic_permission: "allowed",
            computer_audio: false,
            computer_audio_muted: false,
            audio_note: None,
            show_clicks: true,
            clicks: true,
            video_label: "MP4",
            start: StartMode::Countdown,
            countdown_s: 3,
            shortcut: "CmdOrCtrl+Shift+2".into(),
            source: Some(Source::Display { id: 1 }),
            frame: None,
            overlay: None,
            display: None,
            dock: 70.,
            pill: None,
            pill_tip: None,
        };
        let v = serde_json::to_value(st).unwrap();
        assert_eq!(v["dock"], 70.);
        assert_eq!(v["phase"], "recording");
        assert_eq!(v["source"], serde_json::json!({ "display": { "id": 1 } }));
        for k in [
            "elapsed_ms",
            "disk_warning",
            "mic",
            "mic_wanted",
            "mic_missing",
            "mic_muted",
            "mic_permission",
            "computer_audio",
            "computer_audio_muted",
            "audio_note",
        ] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }

    #[test]
    fn the_record_shortcut_parses() {
        let s: Shortcut = crate::recording::settings::DEFAULT_SHORTCUT
            .parse()
            .unwrap();
        assert_eq!(s.key, tauri_plugin_global_shortcut::Code::Digit2);
    }

    /// Linux hands GNOME the parsed shortcut's `into_string` (`shift+alt+Digit2`).
    #[test]
    fn a_parsed_shortcut_becomes_a_gnome_binding() {
        use crate::screenshot::linux_rules::gnome_binding;
        let s: Shortcut = "Alt+Shift+2".parse().unwrap();
        assert_eq!(gnome_binding(&s.into_string()).as_deref(), Some("<Shift><Alt>2"));
        let s: Shortcut = "CmdOrCtrl+Shift+KeyR".parse().unwrap();
        assert!(gnome_binding(&s.into_string()).is_some());
        let s: Shortcut = "Super+Alt+F9".parse().unwrap();
        assert_eq!(gnome_binding(&s.into_string()).as_deref(), Some("<Alt><Super>F9"));
    }

    #[test]
    fn every_recording_window_has_a_capability() {
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let windows: Vec<&str> = caps["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap())
            .collect();
        for l in [READY_LABEL, PILL_LABEL, OUTLINE_LABEL, &next_editor_label()] {
            assert!(
                windows
                    .iter()
                    .any(|w| w.strip_suffix('*').map_or(*w == l, |p| l.starts_with(p))),
                "{l} has no capability in {windows:?}"
            );
        }
    }

    #[test]
    fn editor_view_adds_the_url_settings_and_folder() {
        let caps = std::path::PathBuf::from("/data/captures");
        let init = EditorInit {
            id: "abc".into(),
            take: caps.join("rec_abc/take.mov"),
            duration_ms: 21_400,
            trim: Trim { start_ms: 0, end_ms: 21_400 },
            reopened: false,
            mic: true,
            muted: Muted::default(),
            gif: true,
        };
        let cfg = RecordingConfig {
            format: Format::Gif,
            ..RecordingConfig::default()
        };
        let v = editor_view(init.clone(), &cfg, Some(Path::new("/Users/x/Receipts")), "MP4");
        let url = v.video_url.clone().unwrap();
        assert!(url.ends_with("/rec_abc/take.mov"), "{url}");
        assert_eq!(
            crate::recording::serve::rec_path(&url).as_deref(),
            Some("rec_abc/take.mov")
        );
        assert_eq!(v.folder_name, "Receipts");
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["id"], "abc");
        assert_eq!(json["duration_ms"], 21_400);
        assert_eq!(json["format"], "gif");
        assert_eq!(json["trim"]["end_ms"], 21_400);
        assert_eq!(json["failed"], serde_json::Value::Null);
        // No take on disk here: its size is unknown.
        assert_eq!(json["take_bytes"], 0);
        assert_eq!(editor_view(init, &cfg, None, "MP4").folder_name, "Downloads");
    }

    /// The take's size on disk goes to the editor, for the MP4 estimate.
    #[test]
    fn editor_view_carries_the_takes_bytes() {
        let d = tempfile::tempdir().unwrap();
        let take = d.path().join("rec_abc/take.mov");
        std::fs::create_dir_all(take.parent().unwrap()).unwrap();
        std::fs::write(&take, vec![0u8; 1234]).unwrap();
        let init = EditorInit {
            id: "abc".into(),
            take,
            duration_ms: 21_400,
            trim: Trim { start_ms: 0, end_ms: 21_400 },
            reopened: false,
            mic: false,
            muted: Muted::default(),
            gif: true,
        };
        assert_eq!(
            editor_view(init, &RecordingConfig::default(), None, "MP4").take_bytes,
            1234
        );
    }

    /// Open in editor after a failed export: the editor gets the cause for its red pill; a
    /// cancelled export is no failure.
    #[test]
    fn editor_view_carries_a_failed_exports_cause() {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        recorder.fail_export.store(true, Ordering::SeqCst);
        let s = session(d.path(), recorder.clone());
        recording(&s);
        s.stop().unwrap();
        let dir = recorder.dir.lock().unwrap().clone().unwrap();
        std::fs::write(dir.join("take.mov"), b"mov").unwrap();
        s.done(Format::Mp4).unwrap();
        s.wait_export();
        let init = s.reopen_last().unwrap();
        let v = editor_view(init, &RecordingConfig::default(), None, "MP4");
        assert_eq!(v.failed.as_deref(), Some("disk full"));
        s.esc();
        // A fresh take has none.
        recording(&s);
        let init = s.stop().unwrap().editing();
        assert_eq!(
            editor_view(init, &RecordingConfig::default(), None, "MP4").failed,
            None
        );
    }

    fn take_with_sidecars(
        files: &[&str],
    ) -> (tempfile::TempDir, Arc<FakeRecorder>, Arc<RecSession>) {
        let d = tempfile::tempdir().unwrap();
        let recorder = Arc::new(FakeRecorder::default());
        let s = session(d.path(), recorder.clone());
        recording(&s);
        s.stop().unwrap();
        let dir = recorder.dir.lock().unwrap().clone().unwrap();
        std::fs::write(dir.join("take.mov"), b"mov").unwrap();
        for f in files {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        (d, recorder, s)
    }

    #[test]
    fn sidecar_urls_need_both_files() {
        let (_d, _rec, s) = take_with_sidecars(&["mic.m4a"]);
        let take = s.editor_init().unwrap().take;
        assert_eq!(sidecar_urls(&take), None);
        std::fs::write(take.parent().unwrap().join("computer.m4a"), b"x").unwrap();
        assert!(sidecar_urls(&take).is_some());
    }

    #[test]
    fn editor_view_lists_both_sidecars() {
        let (_d, rec, s) = take_with_sidecars(&["mic.m4a", "computer.m4a"]);
        let init = s.editor_init().unwrap();
        let v = editor_view(init, &RecordingConfig::default(), None, "MP4");
        let dir = rec.dir.lock().unwrap().clone().unwrap();
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        let urls = v.sidecars.clone().expect("both sidecars");
        assert!(
            urls.mic.ends_with(&format!("/{name}/mic.m4a")),
            "{}",
            urls.mic
        );
        assert_eq!(
            crate::recording::serve::rec_path(&urls.computer),
            Some(format!("{name}/computer.m4a"))
        );
        assert_eq!(v.init.muted, Muted::default());
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["muted"]["mic"], false);
        assert!(json["sidecars"]["computer"].is_string());

        let (_d, _rec, s) = take_with_sidecars(&["mic.m4a"]);
        let init = s.editor_init().unwrap();
        let v = editor_view(init, &RecordingConfig::default(), None, "MP4");
        assert_eq!(v.sidecars, None);
        assert!(serde_json::to_value(&v).unwrap()["sidecars"].is_null());
    }

    /// A mute set in this editing session (saved only at Done) still shows when the page
    /// asks for its init again (a reload).
    #[test]
    fn editor_view_shows_a_mute_not_yet_saved() {
        let (_d, _rec, s) = take_with_sidecars(&["mic.m4a", "computer.m4a"]);
        s.set_muted(Muted {
            mic: false,
            computer: true,
        })
        .unwrap();
        let v = editor_view(
            s.editor_init().unwrap(),
            &RecordingConfig::default(),
            None,
            "MP4",
        );
        assert!(!v.init.muted.mic && v.init.muted.computer);
        assert_eq!(serde_json::to_value(&v).unwrap()["muted"]["computer"], true);
    }

    /// Reopened after a failed export: the lanes come back with the same mutes.
    #[test]
    fn editor_view_keeps_the_mutes() {
        let (_d, rec, s) = take_with_sidecars(&["mic.m4a", "computer.m4a"]);
        rec.fail_export.store(true, Ordering::SeqCst);
        s.set_muted(Muted {
            mic: true,
            computer: false,
        })
        .unwrap();
        s.done(Format::Mp4).unwrap();
        s.wait_export();
        let init = s.reopen_last().unwrap();
        let v = editor_view(init, &RecordingConfig::default(), None, "MP4");
        assert!(v.init.muted.mic && !v.init.muted.computer);
        assert!(v.sidecars.is_some());
    }
}
