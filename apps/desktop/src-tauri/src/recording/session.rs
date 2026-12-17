//! The recording session: one recording at a time, from the ready frame through the editor
//! to the background export. Driven by the UI (later tasks) and by the recorder's events.
//!
//! Click mapping: the recorder sends `RecorderEvent::Bounds { rect, scale }` (source rect in
//! points, recording px per point) on start and when a followed window moves. Clicks are
//! mapped with the latest one; the first one also sizes the tap. Clicks before any `Bounds`
//! are dropped.
//!
//! Time: every time in a take (clicks, tap frames and so motion, trim, the drill-down) counts
//! from the video's first frame, with paused stretches left out. The recorder stamps each
//! click on that clock when it happens; the session's own clock only runs the pill's timer.

use crate::i18n::t;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::Serialize;
use tokio::sync::watch;

use crate::delivery::{folder_display_name, History, LatestCapture};
use crate::recording::deliver::Deliver;
use crate::recording::model::{Audio, Click, Export, Format, Media, Muted, Source, Trim};
use crate::recording::recorder::{
    FreeSpace, Permission, Recorder, RecorderEvent, StartOptions, RECORDING_CONTROLS_TITLE,
};
use crate::recording::settings::RecordingSettings;
use crate::recording::sidecar;
use crate::recording::tap::TapWriter;
use crate::recording::{contact, events, gif, motion, tap};
use crate::screenshot::Rect;
use crate::store::{CaptureKind, CaptureRecord, Origin, Store};

/// Discard, Restart and Esc on a fresh take ask first past this.
pub const CONFIRM_PAST_MS: u64 = 10_000;
/// How long a second Esc in the editor discards; later, Esc asks again (as the screenshot
/// editor's `ESC_AGAIN_MS`).
pub const ESC_AGAIN_MS: u64 = 3_000;
/// The pill warns below this much free space.
pub const DISK_WARN_BYTES: u64 = 2_000_000_000;
/// The recording stops on its own below this much free space.
pub const DISK_STOP_BYTES: u64 = 500_000_000;
pub const MIN_KEPT_MS: u64 = 1_000;
pub const MAX_GIF_MS: u64 = 30_000;
/// The take's frame rate.
const FPS: u32 = 30;
/// The title of the notification a failed export shows.
pub fn failure_title() -> String {
    t("rec-save-failed-title", &[])
}

/// What a failed export's end says: the title, and why.
fn failure_note(reason: &str) -> (String, String) {
    (
        failure_title(),
        t("rec-save-failed-because", &[("reason", reason.into())]),
    )
}

/// Why recording isn't available here, in Settings and from the record shortcut.
pub fn unsupported() -> String {
    let id = if cfg!(target_os = "macos") {
        "rec-unsupported-macos"
    } else if cfg!(target_os = "windows") {
        "rec-unsupported-windows"
    } else {
        "rec-unsupported-linux"
    };
    t(id, &[])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Ready,
    Countdown,
    Recording,
    Paused,
    Editing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    None,
    ConfirmDiscard,
    ConfirmRestart,
    /// Back to the waiting screen, throwing the take away (⌃⌘Esc past 10 s).
    ConfirmBack,
    EscAgain,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditorInit {
    pub id: String,
    pub take: PathBuf,
    pub duration_ms: u64,
    pub trim: Trim,
    pub reopened: bool,
    pub mic: bool,
    /// What is muted for the export: the take's own, as set in this editing session (saved in
    /// its record only at Done; a reopened take brings its saved ones).
    pub muted: Muted,
    /// A GIF can be made: false for a video opened from a card ([`RecSession::open_video`]),
    /// which has no frames for one.
    pub gif: bool,
}

/// A video file's length and size, read before it opens in the editor ([`RecSession::open_video`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoProbe {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
}

/// What Stop led to: the editor, or (a take picked with ⌥) its export, at once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopOutcome {
    Editing(EditorInit),
    Exporting(JobId),
}

#[cfg(test)]
impl StopOutcome {
    /// The editor's init; panics on an export.
    pub fn editing(self) -> EditorInit {
        match self {
            StopOutcome::Editing(init) => init,
            StopOutcome::Exporting(id) => panic!("expected the editor, got export {id}"),
        }
    }
}

/// No thread could start for job `id`'s export ([`RecSession::done`]): the record says it
/// failed and its end was sent.
#[derive(Debug)]
struct SpawnFailed {
    id: JobId,
    error: std::io::Error,
}

impl std::fmt::Display for SpawnFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.error)
    }
}

impl std::error::Error for SpawnFailed {}

/// Milliseconds from any fixed point; injectable so tests don't sleep.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

pub struct SystemClock(Instant);

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
}

/// What a press of the pill's Mic or Speaker button (or the mic hotkey) did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pressed {
    /// The source was off and is on now.
    On,
    Muted,
    Unmuted,
    /// A turn-on of that source is already under way: the press does nothing.
    Opening,
    /// The mic's permission is being asked for.
    Asking,
}

/// Why a source the owner pressed stayed off: the pill's tip says so for [`AUDIO_NOTE_MS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioNote {
    MicFailed,
    ComputerFailed,
    MicDenied,
}

/// How long an [`AudioNote`] shows (ms).
pub const AUDIO_NOTE_MS: u64 = 4_000;

/// The sources a restarted take starts with beyond the settings' (what the take had turned on).
struct StartAudio {
    mic_device: Option<String>,
    computer_audio: bool,
}

/// A source's dates as they were before its latest turn-on: an undo of that turn-on (the
/// recorder couldn't start it with the resume) puts them back, so a take that never had the
/// source still hasn't.
#[derive(Clone, Copy, Default)]
struct BeforeOn {
    had: bool,
    started_ms: Option<u64>,
    stopped_ms: Option<u64>,
}

/// A sound source of a take.
#[derive(Clone, Copy)]
enum Sound {
    Mic,
    Computer,
}

/// The take being recorded or edited.
struct Take {
    id: String,
    dir: PathBuf,
    /// `record.json` as last written (or, in the editor, about to be): its `media` holds the
    /// duration, trim, audio and clicks.
    record: CaptureRecord,
    /// Recording time before the current run (ms), and when the current run began.
    run_ms: u64,
    running_since: Option<u64>,
    bounds: Option<(Rect, f64)>,
    /// The mic is being recorded: on now (on, allowed, opened, not lost).
    mic: bool,
    /// The take has had the mic on at some point.
    had_mic: bool,
    /// The mic is being turned on, off the session lock (see [`RecSession::turn_on`]).
    mic_opening: Option<u64>,
    /// The mic was lost while it was being turned on: when (take time).
    mic_lost_opening: Option<u64>,
    /// The mic's permission was asked for by a press and the answer is awaited (the ticker
    /// turns the mic on once it is allowed).
    mic_asking: bool,
    /// The latest reason a pressed source stayed off, and when (session clock, ms).
    note: Option<(AudioNote, u64)>,
    /// The take's mic device (`"default"` the system's), while it has one.
    mic_device: Option<String>,
    /// The mic is muted (the pill's Mic button): the take goes on with silence.
    mic_muted: bool,
    /// Computer audio is being recorded: on now (on, opened).
    computer_audio: bool,
    /// The take has had computer audio on at some point.
    had_computer: bool,
    /// Computer audio is being turned on, off the session lock.
    computer_opening: Option<u64>,
    /// Computer audio is muted (the pill's Speaker button): the take goes on with silence.
    computer_audio_muted: bool,
    /// The mic and computer audio before their latest turn-on (see [`BeforeOn`]).
    mic_before_on: BeforeOn,
    computer_before_on: BeforeOn,
    /// The recorder's computer audio was muted for an earlier take's turn-on that reached this
    /// take (see [`RecSession::undo_for_other_take`]): this take's own turn-on unmutes it.
    computer_muted_for_other: bool,
    /// The tap's writer, under its own lock: a frame is converted and written without the
    /// session's, so the pill's ticker never waits on one. Emptied when the take stops.
    tap: Option<Arc<Mutex<Option<TapWriter>>>>,
    reopened: bool,
    /// Picked with ⌥: Stop exports at once in the last format, with no editor.
    skip_editor: bool,
    /// The mic's level while it recorded, one byte (0–255) per [`LEVEL_SLOT_MS`] of take time;
    /// saved as [`LEVELS_FILE`] when the take stops, for the editor's waveform.
    levels: Vec<u8>,
}

/// The take time one mic level stands for, in ms (the meter reads every 50 ms).
pub const LEVEL_SLOT_MS: u64 = 50;
/// The take's mic levels beside its video (see [`Take::levels`]).
pub const LEVELS_FILE: &str = "levels.bin";

impl Take {
    fn media(&mut self) -> &mut Media {
        self.record
            .media
            .as_mut()
            .expect("a recording record has media")
    }

    /// A video opened from a card's Edit (the record's [`Media::opened_from`]): Done saves
    /// `<stem> edited.<ext>` beside this file (and copies it) instead of saving to the save
    /// folder.
    fn save_as(&self) -> Option<&Path> {
        self.record.media.as_ref()?.opened_from.as_deref()
    }

    /// Made by [`RecSession::open_video`] and not exported since ([`Media::scratch`]).
    fn scratch(&self) -> bool {
        self.record.media.as_ref().is_some_and(|m| m.scratch)
    }

    fn elapsed(&self, now: u64) -> u64 {
        self.run_ms + self.running_since.map_or(0, |s| now.saturating_sub(s))
    }

    fn init(&self) -> EditorInit {
        let m = self
            .record
            .media
            .as_ref()
            .expect("a recording record has media");
        EditorInit {
            id: self.id.clone(),
            take: crate::recording::take_path(&self.dir),
            duration_ms: m.duration_ms,
            trim: m.trim,
            reopened: self.reopened,
            mic: matches!(m.audio, Audio::Mic | Audio::Both),
            muted: m.muted,
            gif: self.save_as().is_none(),
        }
    }
}

/// A take starting (the recorder's start can wait on the portal's dialog on Linux), and
/// whether a stop asked meanwhile cancels it. Not under the state lock, which start holds.
#[derive(Default)]
struct Starting {
    starting: bool,
    cancel: bool,
}

struct State {
    phase: Phase,
    /// Bumped per take, so a stale event pump or ticker leaves a newer take alone.
    gen: u64,
    source: Option<Source>,
    take: Option<Take>,
    ask: Ask,
    /// When the editor's Esc last asked for a second Esc (session clock, ms).
    esc_at: u64,
    disk_warning: bool,
    /// The exports running, oldest first. A job leaves the list when it ends or is cancelled.
    /// Changed only through [`RecSession::change_jobs`], which keeps the count in step.
    jobs: Vec<Job>,
    /// The id the next export gets.
    next_job: JobId,
    /// The folder of the last recording sent to export, for Edit Last Capture.
    last: Option<PathBuf>,
    /// Every export thread not yet joined, a cancelled one still running included.
    exports: Vec<JoinHandle<()>>,
    /// Back from a take: this waiting screen waits for a key whatever Start says (Countdown only).
    key_wait: bool,
    /// Takes started so far: a restart is a new take even where no other phase shows between.
    takes: u64,
    /// The pick was made with ⌥: the next take skips the editor. Moves into that take when it
    /// starts, and is cleared whenever the session goes Idle.
    skip_editor: bool,
}

/// One export, from Done until it ends. Its id also names its part files.
pub type JobId = u64;

/// An export still running (see [`State::jobs`]).
struct Job {
    id: JobId,
    dir: PathBuf,
    format: Format,
    /// 0–100.
    pct: u8,
    /// The display the take was on ([`source_display`]).
    display: Option<u32>,
    /// The take skipped the editor ([`JobEnd::skipped_editor`]).
    skipped_editor: bool,
}

/// An export still running, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportStatus {
    pub id: JobId,
    pub format: Format,
    /// 0–100.
    pub pct: u8,
    /// The take's folder.
    pub dir: PathBuf,
    /// The display the take was on, when its source names one ([`source_display`]).
    pub display: Option<u32>,
}

/// The display a take of `source` was on: a display's own, or an area's. A window's isn't
/// known here (`None`).
pub fn source_display(source: &Source) -> Option<u32> {
    match source {
        Source::Display { id } => Some(*id),
        Source::Area { display, .. } => Some(*display),
        Source::Window { .. } => None,
    }
}

/// One export's end, as sent to each subscriber of [`RecSession::export_ends`]. `gen` counts
/// the ends from 1, in the order they were sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportEnd {
    pub gen: u64,
    pub job: Option<JobEnd>,
}

/// The subscribers to export ends, and how many ends were sent so far.
#[derive(Default)]
struct EndSubscribers {
    gen: u64,
    subs: Vec<mpsc::Sender<ExportEnd>>,
}

/// One export's end: done, failed or cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobEnd {
    pub id: JobId,
    /// The take's folder.
    pub dir: PathBuf,
    pub format: Format,
    pub export: Export,
    /// What to tell the owner (title, body); `None` for a cancel, which says nothing. The
    /// session never shows it itself: the UI reports every end.
    pub note: Option<(String, String)>,
    /// The saved copy, which the user can reveal; `None` when it wasn't saved.
    pub file: Option<PathBuf>,
    /// Ready, but only half delivered: copied and not saved, or saved and not copied (the note
    /// says which).
    pub partial: bool,
    /// The display the take was on ([`source_display`]).
    pub display: Option<u32>,
    /// The take was picked with ⌥ and went straight to export: its Done card offers Edit.
    pub skipped_editor: bool,
}

pub struct RecSession {
    me: Weak<RecSession>,
    store: Arc<Store>,
    settings: Arc<RecordingSettings>,
    recorder: Arc<dyn Recorder>,
    disk: Arc<dyn FreeSpace>,
    latest: Arc<LatestCapture>,
    deliver: Arc<dyn Deliver>,
    clock: Arc<dyn Clock>,
    /// How often the disk check runs while recording; `None` runs no ticker thread.
    ticker: Option<Duration>,
    state: Mutex<State>,
    starting: Mutex<Starting>,
    phase_tx: watch::Sender<Phase>,
    /// How many jobs [`State::jobs`] holds, read without the lock ([`Self::exports_running`]).
    jobs_running: AtomicUsize,
    /// Every end goes to every subscriber, none dropped (two jobs can end close together).
    export_subs: Mutex<EndSubscribers>,
    /// Held through a mute or unmute, taken before the state: presses reach the recorder in
    /// the order they changed the state, while the state itself is free meanwhile.
    muting: Mutex<()>,
    /// True while a stop finishes the take's file (before the editor opens), for the pill.
    stopping_tx: watch::Sender<bool>,
    /// The per-source sound files each stopped take still has to write, off the lock.
    sidecars: super::sidecar_jobs::SidecarJobs,
}

/// Says the stop is over when dropped, however it ended.
struct Stopping<'a>(&'a watch::Sender<bool>);

impl Drop for Stopping<'_> {
    fn drop(&mut self) {
        self.0.send_replace(false);
    }
}

impl RecSession {
    pub fn new(
        store: Arc<Store>,
        settings: Arc<RecordingSettings>,
        recorder: Arc<dyn Recorder>,
        disk: Arc<dyn FreeSpace>,
        latest: Arc<LatestCapture>,
        deliver: Arc<dyn Deliver>,
    ) -> Arc<Self> {
        Self::with_hooks(
            store,
            settings,
            recorder,
            disk,
            latest,
            deliver,
            Arc::new(SystemClock(Instant::now())),
            Some(Duration::from_secs(1)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_hooks(
        store: Arc<Store>,
        settings: Arc<RecordingSettings>,
        recorder: Arc<dyn Recorder>,
        disk: Arc<dyn FreeSpace>,
        latest: Arc<LatestCapture>,
        deliver: Arc<dyn Deliver>,
        clock: Arc<dyn Clock>,
        ticker: Option<Duration>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| RecSession {
            me: me.clone(),
            store,
            settings,
            recorder,
            disk,
            latest,
            deliver,
            clock,
            ticker,
            state: Mutex::new(State {
                phase: Phase::Idle,
                gen: 0,
                source: None,
                take: None,
                ask: Ask::None,
                esc_at: 0,
                disk_warning: false,
                jobs: Vec::new(),
                next_job: 1,
                last: None,
                exports: Vec::new(),
                key_wait: false,
                takes: 0,
                skip_editor: false,
            }),
            starting: Mutex::new(Starting::default()),
            phase_tx: watch::channel(Phase::Idle).0,
            jobs_running: AtomicUsize::new(0),
            export_subs: Mutex::new(EndSubscribers::default()),
            muting: Mutex::new(()),
            stopping_tx: watch::channel(false).0,
            sidecars: super::sidecar_jobs::SidecarJobs::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn starting(&self) -> MutexGuard<'_, Starting> {
        self.starting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// While a take starts: it is thrown away once started, and true. Never waits on the
    /// state lock, which the start holds (on Linux while the portal's dialog is up).
    pub fn cancel_start(&self) -> bool {
        let mut s = self.starting();
        if s.starting {
            s.cancel = true;
        }
        s.starting
    }

    fn set_phase(&self, st: &mut State, phase: Phase) {
        st.phase = phase;
        if phase != Phase::Countdown {
            st.key_wait = false;
        }
        if phase != Phase::Editing {
            st.ask = Ask::None;
        }
        if phase == Phase::Idle {
            st.skip_editor = false;
        }
        self.phase_tx.send_replace(phase);
    }

    pub fn phase(&self) -> Phase {
        self.lock().phase
    }

    /// The phase as last published; never waits on a recorder start or stop.
    pub fn current_phase(&self) -> Phase {
        *self.phase_tx.borrow()
    }

    /// Every export's end (done, failed or cancelled) from now on, each exactly once, sent
    /// once its job has left [`Self::exports`]. The phase is whatever the session is doing
    /// meanwhile.
    pub fn export_ends(&self) -> Receiver<ExportEnd> {
        let (tx, rx) = mpsc::channel();
        self.export_subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .subs
            .push(tx);
        rx
    }

    /// Sends `job`'s end to every subscriber; one that has gone is forgotten.
    fn export_ended(&self, job: JobEnd) {
        let mut ends = self.export_subs.lock().unwrap_or_else(|e| e.into_inner());
        ends.gen += 1;
        let end = ExportEnd {
            gen: ends.gen,
            job: Some(job),
        };
        ends.subs.retain(|tx| tx.send(end.clone()).is_ok());
    }

    /// A new export's id.
    fn new_job_id(st: &mut State) -> JobId {
        let id = st.next_job;
        st.next_job += 1;
        id
    }

    /// Every phase change, for the UI.
    pub fn subscribe(&self) -> watch::Receiver<Phase> {
        self.phase_tx.subscribe()
    }

    /// Whether a stop is finishing the take's file: true from the stop's start until the
    /// session has moved on (the editor, an export or Idle).
    pub fn subscribe_stopping(&self) -> watch::Receiver<bool> {
        self.stopping_tx.subscribe()
    }

    /// Moves once each time a take's per-source files are written (or their job ends).
    pub fn subscribe_sidecars(&self) -> watch::Receiver<u64> {
        self.sidecars.subscribe()
    }

    /// Recorded time so far, paused time left out.
    pub fn elapsed_ms(&self) -> u64 {
        let st = self.lock();
        let now = self.clock.now_ms();
        st.take.as_ref().map_or(0, |t| t.elapsed(now))
    }

    /// The meter read the take's mic at `db` (dBFS): kept at the take's time now, for the
    /// editor's waveform. Only while recording the mic unmuted; the gaps (paused, muted) stay 0.
    pub fn note_level(&self, db: f32) {
        let level = crate::recording::meter::wave_level_of_db(db);
        let mut st = self.lock();
        if st.phase != Phase::Recording {
            return;
        }
        let now = self.clock.now_ms();
        let Some(t) = st.take.as_mut() else { return };
        if !t.mic || t.mic_muted {
            return;
        }
        let slot = (t.elapsed(now) / LEVEL_SLOT_MS) as usize;
        // A take of hours is still small: 72 KB an hour.
        if slot > 4 * 3600 * 1000 / LEVEL_SLOT_MS as usize {
            return;
        }
        if t.levels.len() <= slot {
            t.levels.resize(slot + 1, 0);
        }
        let v = (level.clamp(0.0, 1.0) * 255.0).round() as u8;
        t.levels[slot] = t.levels[slot].max(v);
    }

    pub fn disk_warning(&self) -> bool {
        self.lock().disk_warning
    }

    /// The exports running, oldest first.
    pub fn exports(&self) -> Vec<ExportStatus> {
        self.lock()
            .jobs
            .iter()
            .map(|j| ExportStatus {
                id: j.id,
                format: j.format,
                pct: j.pct,
                dir: j.dir.clone(),
                display: j.display,
            })
            .collect()
    }

    /// Whether any export runs; never waits on the session.
    pub fn exports_running(&self) -> bool {
        self.jobs_running.load(Ordering::SeqCst) > 0
    }

    /// `f` on the jobs, under the session lock; the count [`Self::exports_running`] reads
    /// follows. Every change to the list goes through here.
    fn change_jobs<R>(&self, st: &mut State, f: impl FnOnce(&mut Vec<Job>) -> R) -> R {
        let r = f(&mut st.jobs);
        self.jobs_running.store(st.jobs.len(), Ordering::SeqCst);
        r
    }

    /// False while a recording or its editor is open, or when unsupported. Exports running
    /// don't count: Record never waits for them.
    pub fn can_start(&self) -> bool {
        self.recorder.supported() && self.lock().phase == Phase::Idle
    }

    /// The source picked (Ready, Countdown) or being recorded.
    pub fn source(&self) -> Option<Source> {
        self.lock().source.clone()
    }

    /// Where the source is on screen (points), from the recorder, while recording.
    pub fn bounds(&self) -> Option<Rect> {
        let st = self.lock();
        st.take.as_ref().and_then(|t| t.bounds).map(|(r, _)| r)
    }

    /// Whether the take being recorded has the mic: `None` with no take recording.
    pub fn recording_mic(&self) -> Option<bool> {
        let st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused => st.take.as_ref().map(|t| t.mic),
            _ => None,
        }
    }

    /// Whether the take being recorded has its mic muted (false with no take, or no mic).
    pub fn recording_mic_muted(&self) -> bool {
        let st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused => {
                st.take.as_ref().is_some_and(|t| t.mic && t.mic_muted)
            }
            _ => false,
        }
    }

    /// The mic the level meter may open while recording: the take's, while it records the mic
    /// unmuted (not paused).
    pub fn metered_mic(&self) -> Option<String> {
        let st = self.lock();
        if st.phase != Phase::Recording {
            return None;
        }
        let t = st.take.as_ref()?;
        (t.mic && !t.mic_muted).then(|| t.mic_device.clone()).flatten()
    }

    /// The pill's Mic button (and hotkey), while recording or paused: mutes the take's mic or
    /// unmutes it, or, with the mic off (or lost), turns it on from the settings' mic.
    pub fn toggle_mic(&self) -> anyhow::Result<Pressed> {
        let muting = self.muting.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = self.lock();
        anyhow::ensure!(
            matches!(st.phase, Phase::Recording | Phase::Paused),
            "Nothing is recording"
        );
        let t = st.take.as_mut().ok_or_else(|| anyhow::anyhow!("Nothing is recording"))?;
        if !t.mic {
            drop(muting);
            return self.press_mic_on(st);
        }
        self.mute(st, Sound::Mic)
    }

    /// Mutes or unmutes `sound`, which the take has. The state says so at once and the
    /// recorder follows without the session held (on macOS a mute ends the file's segment and
    /// starts the next, which takes a moment): the pill, the meter and the ticker go on
    /// meanwhile. If the recorder refuses, the state goes back. The caller holds `muting`.
    fn mute(&self, mut st: MutexGuard<'_, State>, sound: Sound) -> anyhow::Result<Pressed> {
        let gen = st.gen;
        let t = st.take.as_mut().ok_or_else(|| anyhow::anyhow!("Nothing is recording"))?;
        let flag = match sound {
            Sound::Mic => &mut t.mic_muted,
            Sound::Computer => &mut t.computer_audio_muted,
        };
        let muted = !*flag;
        *flag = muted;
        drop(st);
        let mut timing = super::timing::Timing::new(match (sound, muted) {
            (Sound::Mic, true) => "mute mic",
            (Sound::Mic, false) => "unmute mic",
            (Sound::Computer, true) => "mute computer audio",
            (Sound::Computer, false) => "unmute computer audio",
        });
        let done = match sound {
            Sound::Mic => self.recorder.set_mic_muted(muted),
            Sound::Computer => self.recorder.set_computer_audio_muted(muted),
        };
        timing.step("recorder");
        if let Err(e) = done {
            let mut st = self.lock();
            // `gen` doesn't change on Stop, so this may flip the flag on a stopped take; harmless:
            // nothing reads it after Stop.
            if let (true, Some(t)) = (st.gen == gen, st.take.as_mut()) {
                let flag = match sound {
                    Sound::Mic => &mut t.mic_muted,
                    Sound::Computer => &mut t.computer_audio_muted,
                };
                // Unless something else set it since (a lost source unmutes).
                if *flag == muted {
                    *flag = !muted;
                }
            }
            return Err(e);
        }
        Ok(if muted { Pressed::Muted } else { Pressed::Unmuted })
    }

    /// A press on an off mic: by the permission, turns it on, asks for it (once; the ticker
    /// turns the mic on when it is allowed) or says it is denied. Decided here, under the lock,
    /// so no device is opened without it being allowed. Takes the lock the caller holds.
    fn press_mic_on(&self, mut st: MutexGuard<'_, State>) -> anyhow::Result<Pressed> {
        let now = self.clock.now_ms();
        let permission = self.recorder.mic_permission();
        let t = st.take.as_mut().ok_or_else(|| anyhow::anyhow!("Nothing is recording"))?;
        match permission {
            Permission::Allowed => {
                t.mic_asking = false;
                self.turn_on(st, Sound::Mic)
            }
            Permission::NotAsked => {
                if !t.mic_asking {
                    t.mic_asking = true;
                    self.recorder.request_mic();
                }
                Ok(Pressed::Asking)
            }
            Permission::Denied => {
                t.mic_asking = false;
                t.note = Some((AudioNote::MicDenied, now));
                anyhow::bail!("Microphone access is off")
            }
        }
    }

    /// The reason the latest press on a source did nothing, while it is younger than
    /// [`AUDIO_NOTE_MS`]; `None` with no take recording.
    pub fn audio_note(&self) -> Option<AudioNote> {
        let st = self.lock();
        if !matches!(st.phase, Phase::Recording | Phase::Paused) {
            return None;
        }
        let (note, at) = st.take.as_ref()?.note?;
        (self.clock.now_ms().saturating_sub(at) < AUDIO_NOTE_MS).then_some(note)
    }

    /// Turns `sound` on mid-take, without holding the session while the recorder opens it
    /// (a device can take seconds): the pill's state, the meter and the ticker go on meanwhile.
    /// A press while the same source is already opening does nothing (`Opening`). If the take
    /// ended meanwhile, nothing is touched and it fails. Takes the lock the caller holds.
    fn turn_on(&self, mut st: MutexGuard<'_, State>, sound: Sound) -> anyhow::Result<Pressed> {
        let gen = st.gen;
        let now = self.clock.now_ms();
        let t = st.take.as_mut().ok_or_else(|| anyhow::anyhow!("Nothing is recording"))?;
        let at = t.elapsed(now);
        let opening = match sound {
            Sound::Mic => &mut t.mic_opening,
            Sound::Computer => &mut t.computer_opening,
        };
        if opening.is_some() {
            return Ok(Pressed::Opening);
        }
        // Kept on the take while it opens: a stop that wins the race dates the source from it.
        *opening = Some(at);
        if matches!(sound, Sound::Mic) {
            t.mic_lost_opening = None;
        }
        drop(st);
        let opened = match sound {
            Sound::Mic => {
                let device = self.settings.get().mic_for_take();
                self.recorder.add_mic(&device).map(|()| Some(device))
            }
            Sound::Computer => self.recorder.add_computer_audio().map(|()| None),
        };
        let mut st = self.lock();
        let recording = matches!(st.phase, Phase::Recording | Phase::Paused);
        if st.gen != gen {
            if let (true, Ok(_), Some(t)) = (recording, &opened, st.take.as_mut()) {
                self.undo_for_other_take(t, sound);
            }
            anyhow::bail!("The recording ended");
        }
        let t = match st.take.as_mut() {
            Some(t) if recording => t,
            _ => anyhow::bail!("The recording ended"),
        };
        match sound {
            Sound::Mic => t.mic_opening = None,
            Sound::Computer => t.computer_opening = None,
        }
        let lost = t.mic_lost_opening.take();
        let device = match opened {
            Ok(device) => device,
            Err(e) => {
                let note = match sound {
                    Sound::Mic => AudioNote::MicFailed,
                    Sound::Computer => AudioNote::ComputerFailed,
                };
                t.note = Some((note, self.clock.now_ms()));
                return Err(e);
            }
        };
        match sound {
            Sound::Mic => {
                t.mic = true;
                t.mic_device = device;
                t.mic_muted = false;
                let had = t.had_mic;
                t.had_mic = true;
                let m = t.media();
                let before = BeforeOn {
                    had,
                    started_ms: m.mic_started_ms,
                    stopped_ms: m.mic_stopped_ms,
                };
                m.mic_stopped_ms = None;
                if !had {
                    m.mic_started_ms = Some(at);
                }
                t.mic_before_on = before;
            }
            Sound::Computer => {
                if std::mem::take(&mut t.computer_muted_for_other) {
                    if let Err(e) = self.recorder.set_computer_audio_muted(false) {
                        eprintln!("unmuting computer audio failed: {e:#}");
                    }
                }
                t.computer_audio = true;
                t.computer_audio_muted = false;
                let first = !t.had_computer;
                t.computer_before_on = BeforeOn {
                    had: t.had_computer,
                    started_ms: t.media().computer_started_ms,
                    stopped_ms: None,
                };
                t.had_computer = true;
                if first {
                    t.media().computer_started_ms = Some(at);
                }
            }
        }
        // The stream died while it was opening (the event came before this lock): it is
        // lost now, as a MicLost on a mic that was on.
        if let (Sound::Mic, Some(lost)) = (sound, lost) {
            t.mic = false;
            t.media().mic_stopped_ms = Some(lost);
            if let Err(e) = self.recorder.drop_mic() {
                eprintln!("going on without the mic failed: {e:#}");
                if let Err(e) = self.stop_locked(&mut st) {
                    eprintln!("stopping after a lost mic failed: {e:#}");
                }
            }
        }
        Ok(Pressed::On)
    }

    /// A turn-on pressed in an earlier take whose `add_*` came back after a Restart's new take
    /// started: the recorder can't tell takes apart, so the source may be on in the new take,
    /// which shows it off. Off again there (computer audio, which has no drop, muted), unless
    /// the new take has that source on or opening itself.
    fn undo_for_other_take(&self, t: &mut Take, sound: Sound) {
        match sound {
            Sound::Mic if !t.mic && t.mic_opening.is_none() => {
                if let Err(e) = self.recorder.drop_mic() {
                    eprintln!("dropping a mic turned on for the last take failed: {e:#}");
                }
            }
            Sound::Computer if !t.computer_audio && t.computer_opening.is_none() => {
                match self.recorder.set_computer_audio_muted(true) {
                    Ok(()) => t.computer_muted_for_other = true,
                    Err(e) => {
                        eprintln!("muting computer audio turned on for the last take failed: {e:#}")
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether the take being recorded has computer audio: `None` with no take recording.
    pub fn recording_computer_audio(&self) -> Option<bool> {
        let st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused => st.take.as_ref().map(|t| t.computer_audio),
            _ => None,
        }
    }

    /// Whether the take being recorded has its computer audio muted (false with no take, or
    /// none recorded).
    pub fn recording_computer_audio_muted(&self) -> bool {
        let st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused => st
                .take
                .as_ref()
                .is_some_and(|t| t.computer_audio && t.computer_audio_muted),
            _ => false,
        }
    }

    /// The pill's Speaker button, while recording or paused: mutes the take's computer audio
    /// or unmutes it, or, with it off, turns it on.
    pub fn toggle_computer_audio(&self) -> anyhow::Result<Pressed> {
        let muting = self.muting.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = self.lock();
        anyhow::ensure!(
            matches!(st.phase, Phase::Recording | Phase::Paused),
            "Nothing is recording"
        );
        let t = st.take.as_mut().ok_or_else(|| anyhow::anyhow!("Nothing is recording"))?;
        if !t.computer_audio {
            drop(muting);
            return self.turn_on(st, Sound::Computer);
        }
        self.mute(st, Sound::Computer)
    }

    /// The ready state's area resized (Ready or Countdown only).
    pub fn set_source(&self, source: Source) -> anyhow::Result<()> {
        let mut st = self.lock();
        anyhow::ensure!(
            matches!(st.phase, Phase::Ready | Phase::Countdown),
            "Nothing is ready to record"
        );
        st.source = Some(source);
        Ok(())
    }

    /// The record of the last recording sent to export (or stopped with an error), as last
    /// written: its export state says how the export ended.
    pub fn last_recording(&self) -> Option<CaptureRecord> {
        let dir = self.lock().last.clone()?;
        Store::read_recording_record(&dir).ok()
    }

    /// The pick was made with ⌥ (or not): the take it starts skips the editor. Cleared when the
    /// take starts and whenever the session goes Idle, so every other start opens the editor.
    pub fn set_skip_editor(&self, skip: bool) {
        self.lock().skip_editor = skip;
    }

    /// A pick in Video mode: shows the ready state for `source`.
    pub fn ready(&self, source: Source) -> anyhow::Result<()> {
        anyhow::ensure!(self.recorder.supported(), unsupported());
        let mut st = self.lock();
        anyhow::ensure!(st.phase == Phase::Idle, t("error-recording-open", &[]));
        st.source = Some(source);
        self.set_phase(&mut st, Phase::Ready);
        Ok(())
    }

    /// From Ready: starts recording, or the countdown when one is set. From Countdown (its
    /// end): starts recording.
    pub fn record(&self) -> anyhow::Result<()> {
        let mut st = self.lock();
        match st.phase {
            // A countdown, or the key: the countdown screen shows until its end or the key.
            Phase::Ready if self.settings.get().waits() => {
                self.set_phase(&mut st, Phase::Countdown);
                return Ok(());
            }
            Phase::Ready | Phase::Countdown => {}
            _ => anyhow::bail!("Nothing is ready to record"),
        }
        let source = st.source.clone().expect("a source while ready");
        self.start_take(&mut st, source, None)
    }

    /// The screenshot or record shortcut while waiting for the start key or counting down:
    /// back to nothing, as Esc does (true). Any other phase is left alone (false).
    pub fn cancel_waiting(&self) -> bool {
        let mut st = self.lock();
        if !matches!(st.phase, Phase::Ready | Phase::Countdown) {
            return false;
        }
        st.source = None;
        self.set_phase(&mut st, Phase::Idle);
        true
    }

    /// A key during the countdown: nothing is recorded, as Esc in the picker.
    pub fn cancel_countdown(&self) {
        let mut st = self.lock();
        if st.phase == Phase::Countdown {
            st.source = None;
            self.set_phase(&mut st, Phase::Idle);
        }
    }

    /// A fresh `rec_` folder with a Pending record, then the recorder. On failure the folder
    /// goes and the session is Ready again.
    fn start_take(
        &self,
        st: &mut State,
        source: Source,
        carry: Option<StartAudio>,
    ) -> anyhow::Result<()> {
        st.source = Some(source.clone());
        st.takes += 1;
        self.set_phase(st, Phase::Ready);
        let cfg = self.settings.get();
        let (id, dir) = self.store.new_recording_dir()?;
        let mut record = new_record(&dir, &source, cfg.format);
        record.media.as_mut().expect("media").clicks_unseen = !self.recorder.sees_clicks();
        // A mic not allowed (denied, or not asked yet) is left off: the recording still works.
        // A restart carries what the take had turned on (`carry`) beyond the settings.
        let (carried_mic, carried_computer) =
            carry.map_or((None, false), |c| (c.mic_device, c.computer_audio));
        let mic_device = cfg
            .mic_device
            .or(carried_mic)
            .filter(|_| self.recorder.mic_permission() == Permission::Allowed);
        let mic_asked = mic_device.is_some();
        let opts = StartOptions {
            source,
            fps: FPS,
            mic_device: mic_device.clone(),
            computer_audio: cfg.computer_audio || carried_computer,
            show_clicks: cfg.show_clicks,
            // The controls and the capture card. The ⌘⇧1 picker is in the video: a screenshot
            // taken meanwhile is part of what is shown.
            exclude_window_titles: vec![
                RECORDING_CONTROLS_TITLE.into(),
                crate::card::CARD_TITLE.into(),
            ],
        };
        let (tx, rx) = mpsc::channel();
        *self.starting() = Starting {
            starting: true,
            cancel: false,
        };
        let started = self
            .store
            .write_recording_record(&dir, &record)
            .map_err(anyhow::Error::from)
            .and_then(|()| self.recorder.start(&dir, opts, tx));
        let cancelled = std::mem::take(&mut *self.starting()).cancel;
        if let Err(e) = started {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        if cancelled {
            // Stopped while it started: no take of a fraction of a second, and no editor.
            self.recorder.discard();
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                eprintln!("removing {} failed: {e}", dir.display());
            }
            st.source = None;
            self.set_phase(st, Phase::Idle);
            return Ok(());
        }
        // A source the recorder couldn't open is off, as one that was never asked for.
        let opened = self.recorder.opened();
        let mic = mic_asked && opened.is_none_or(|o| o.mic);
        let computer_audio =
            (cfg.computer_audio || carried_computer) && opened.is_none_or(|o| o.computer);
        let mic_device = mic_device.filter(|_| mic);
        st.gen += 1;
        st.disk_warning = false;
        st.take = Some(Take {
            id,
            dir,
            record,
            run_ms: 0,
            running_since: Some(self.clock.now_ms()),
            bounds: None,
            mic,
            had_mic: mic,
            mic_opening: None,
            mic_lost_opening: None,
            mic_asking: false,
            note: None,
            mic_device,
            mic_muted: false,
            computer_audio,
            had_computer: computer_audio,
            computer_opening: None,
            computer_audio_muted: false,
            mic_before_on: BeforeOn { had: mic, ..BeforeOn::default() },
            computer_before_on: BeforeOn { had: computer_audio, ..BeforeOn::default() },
            computer_muted_for_other: false,
            tap: None,
            reopened: false,
            skip_editor: std::mem::take(&mut st.skip_editor),
            levels: Vec::new(),
        });
        self.set_phase(st, Phase::Recording);
        self.spawn_threads(st.gen, rx);
        Ok(())
    }

    /// The event pump (until the recorder drops its sender) and the disk ticker.
    fn spawn_threads(&self, gen: u64, rx: Receiver<RecorderEvent>) {
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("rec-events".into())
            .spawn(move || {
                for ev in rx {
                    let Some(s) = me.upgrade() else { break };
                    s.event(gen, ev);
                }
            });
        if let Some(every) = self.ticker {
            let me = self.me.clone();
            let _ = std::thread::Builder::new()
                .name("rec-disk".into())
                .spawn(move || loop {
                    std::thread::sleep(every);
                    match me.upgrade() {
                        Some(s) if s.tick_gen(gen) => {}
                        _ => break,
                    }
                });
        }
    }

    pub fn pause(&self) {
        let mut st = self.lock();
        if st.phase != Phase::Recording {
            return;
        }
        if let Err(e) = self.recorder.pause() {
            eprintln!("pausing the recording failed: {e:#}");
            return;
        }
        let now = self.clock.now_ms();
        if let Some(t) = st.take.as_mut() {
            t.run_ms = t.elapsed(now);
            t.running_since = None;
        }
        self.set_phase(&mut st, Phase::Paused);
    }

    pub fn resume(&self) {
        let mut st = self.lock();
        if st.phase != Phase::Paused {
            return;
        }
        if let Err(e) = self.recorder.resume() {
            eprintln!("resuming the recording failed: {e:#}");
            return;
        }
        let now = self.clock.now_ms();
        if let Some(t) = st.take.as_mut() {
            t.running_since = Some(now);
        }
        self.set_phase(&mut st, Phase::Recording);
    }

    /// Ends the take and opens the editor (or, picked with ⌥, exports it); a take still
    /// starting is cancelled instead.
    pub fn stop(&self) -> anyhow::Result<StopOutcome> {
        anyhow::ensure!(!self.cancel_start(), "The recording hadn't started yet: it's cancelled");
        let mut st = self.lock();
        self.stop_locked(&mut st)
    }

    /// Ends the take and opens the editor, or for a take picked with ⌥ exports it at once in
    /// the last format (MP4 for a GIF over [`MAX_GIF_MS`]). If the recorder can't stop, the
    /// record says why and the session is Idle.
    fn stop_locked(&self, st: &mut State) -> anyhow::Result<StopOutcome> {
        anyhow::ensure!(
            matches!(st.phase, Phase::Recording | Phase::Paused),
            "Nothing is recording"
        );
        self.stopping_tx.send_replace(true);
        let _stopping = Stopping(&self.stopping_tx);
        let mut take = st.take.take().expect("a take while recording");
        let mut timing = super::timing::Timing::new("stop");
        let stopped = self.recorder.stop();
        timing.step("recorder");
        let info = match stopped {
            Ok(info) => info,
            Err(e) => {
                // Never silent: the record, the toast and the tray all say it failed.
                let reason = format!("{e:#}");
                let failed = Export::Failed {
                    reason: reason.clone(),
                };
                take.media().export = failed.clone();
                self.write_record(&take.dir, &take.record);
                st.last = Some(take.dir.clone());
                st.disk_warning = false;
                self.set_phase(st, Phase::Idle);
                // An end of its own, so the tray offers Try again and the UI says it failed.
                let id = Self::new_job_id(st);
                let format = take.media().format;
                let display = source_display(&take.media().source);
                self.export_ended(JobEnd {
                    id,
                    dir: take.dir.clone(),
                    format,
                    export: failed,
                    note: Some(failure_note(&reason)),
                    file: None,
                    partial: false,
                    display,
                    skipped_editor: false,
                });
                return Err(e);
            }
        };
        // The per-source files are written off the stop (and off the session lock): the
        // editor opens without them, a mute waits until they are there, Esc hands the folder
        // over to the job. Every pending take gets its job, whatever happens next.
        if info.sidecars_pending {
            let recorder = self.recorder.clone();
            let dir = take.dir.clone();
            self.sidecars
                .start(dir.clone(), move |cancel| recorder.write_sidecars(&dir, cancel));
            timing.step("sidecars");
        }
        // Waits for a frame being written, then no more go in.
        let writer = take
            .tap
            .take()
            .and_then(|t| t.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(w) = writer {
            if let Err(e) = w.finish() {
                eprintln!("writing the tap index failed: {e}");
            }
        }
        timing.step("tap");
        let audio = info.audio;
        // A source whose turn-on the stop overtook: the recorder has it, the session never saw
        // it open. It counts from the press.
        let mic_pressed = take.mic_opening.filter(|_| audio.has_mic() && !take.had_mic);
        let computer_pressed = take
            .computer_opening
            .filter(|_| audio.has_computer() && !take.had_computer);
        let bytes = std::fs::metadata(&info.path).map_or(0, |m| m.len());
        take.record.mime = crate::recording::take_mime(&info.path).into();
        take.record.path = info.path.clone();
        take.record.bytes = bytes;
        let m = take.media();
        m.duration_ms = info.duration_ms;
        m.width = info.width;
        m.height = info.height;
        m.fps = info.fps;
        m.audio = audio;
        if mic_pressed.is_some() {
            m.mic_started_ms = mic_pressed;
        }
        if computer_pressed.is_some() {
            m.computer_started_ms = computer_pressed;
        }
        m.trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        let clicks = &take.record.media.as_ref().expect("media").clicks;
        if let Err(e) = events::write_events(&take.dir, clicks, &[]) {
            eprintln!("writing events.json failed: {e}");
        }
        self.write_record(&take.dir, &take.record);
        if !take.levels.is_empty() {
            if let Err(e) = std::fs::write(take.dir.join(LEVELS_FILE), &take.levels) {
                eprintln!("writing {LEVELS_FILE} failed: {e}");
            }
        }
        timing.step("record");
        st.disk_warning = false;
        if take.skip_editor {
            let mut format = self.settings.get().format;
            if format == Format::Gif && info.duration_ms > MAX_GIF_MS {
                format = Format::Mp4;
            }
            st.take = Some(take);
            // Editing without telling anyone: the editor never opens (done_locked goes Idle).
            st.phase = Phase::Editing;
            match self.done_locked(st, format) {
                Ok(id) => return Ok(StopOutcome::Exporting(id)),
                // The take went to export, and its end, failed, was the one report: the stop
                // itself worked.
                Err(e) => match e.downcast::<SpawnFailed>() {
                    Ok(failed) => {
                        eprintln!("recording: {failed:#}");
                        return Ok(StopOutcome::Exporting(failed.id));
                    }
                    Err(e) => {
                        // done_locked fails only in its checks, before it takes the take: the
                        // take is still here and the phase still the unpublished Editing. The
                        // editor opens instead (set_phase below publishes it), never a hidden
                        // Editing.
                        eprintln!("exporting the take at once failed, opening the editor: {e:#}");
                        take = st
                            .take
                            .take()
                            .expect("done_locked keeps the take when it fails");
                        take.skip_editor = false;
                    }
                },
            }
        }
        // Ready to paste at once, as the take is; Done copies the trimmed export over it. Only
        // Done's copy goes to clipboard history: this one is transient.
        if let Err(e) = self.deliver.clipboard_file(&info.path, History::Skip) {
            eprintln!("copying the take failed: {e:#}");
        }
        timing.step("clipboard");
        let init = take.init();
        st.take = Some(take);
        self.set_phase(st, Phase::Editing);
        timing.step("editing");
        Ok(StopOutcome::Editing(init))
    }

    /// The editor's state while Editing (after an automatic stop too).
    pub fn editor_init(&self) -> Option<EditorInit> {
        let st = self.lock();
        match (st.phase, &st.take) {
            (Phase::Editing, Some(t)) => Some(t.init()),
            _ => None,
        }
    }

    /// Ready or Countdown: closes. Recording or Paused: discards, asking first past 10 s.
    pub fn discard(&self) -> Ask {
        let mut st = self.lock();
        match st.phase {
            Phase::Ready | Phase::Countdown => {
                st.source = None;
                self.set_phase(&mut st, Phase::Idle);
                Ask::None
            }
            Phase::Recording | Phase::Paused => self.ask_or(&mut st, Ask::ConfirmDiscard),
            _ => Ask::None,
        }
    }

    /// Recording or Paused: throws the take away and records again on the same source,
    /// asking first past 10 s.
    pub fn restart(&self) -> Ask {
        let mut st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused => self.ask_or(&mut st, Ask::ConfirmRestart),
            _ => Ask::None,
        }
    }

    /// ⌃⌘Esc, or Esc in a take's first seconds. Recording or Paused: throws the take away and
    /// goes back to the waiting screen on the same source, asking first past 10 s (a second
    /// press says yes). There it waits for a key whatever Start says, so a countdown doesn't
    /// run again before you're ready; the setting stays. Ready or Countdown: closes.
    pub fn back(&self) -> Ask {
        let mut st = self.lock();
        match st.phase {
            Phase::Recording | Phase::Paused if st.ask == Ask::ConfirmBack => {
                st.ask = Ask::None;
                self.apply(&mut st, Ask::ConfirmBack);
                Ask::None
            }
            Phase::Recording | Phase::Paused => self.ask_or(&mut st, Ask::ConfirmBack),
            Phase::Ready | Phase::Countdown => {
                st.source = None;
                self.set_phase(&mut st, Phase::Idle);
                Ask::None
            }
            _ => Ask::None,
        }
    }

    /// The question open while recording (the pill's, or the tray's dialog), if any.
    pub fn open_ask(&self) -> Ask {
        self.lock().ask
    }

    /// The waiting screen waits for a key whatever Start says (back from a take).
    /// Takes started so far (see [`State::takes`]).
    pub fn takes(&self) -> u64 {
        self.lock().takes
    }

    pub fn key_wait(&self) -> bool {
        self.lock().key_wait
    }

    fn ask_or(&self, st: &mut State, ask: Ask) -> Ask {
        let elapsed = st
            .take
            .as_ref()
            .map_or(0, |t| t.elapsed(self.clock.now_ms()));
        if elapsed > CONFIRM_PAST_MS {
            st.ask = ask;
            return ask;
        }
        self.apply(st, ask);
        Ask::None
    }

    /// Yes to the open question.
    pub fn confirm(&self) {
        let mut st = self.lock();
        let ask = std::mem::replace(&mut st.ask, Ask::None);
        self.apply(&mut st, ask);
    }

    /// Yes to `ask`, if it is still the open question (a dialog shown for it may have been
    /// overtaken by another ask). Returns whether it acted.
    pub fn confirm_ask(&self, ask: Ask) -> bool {
        let mut st = self.lock();
        if ask == Ask::None || st.ask != ask {
            return false;
        }
        st.ask = Ask::None;
        self.apply(&mut st, ask);
        true
    }

    fn apply(&self, st: &mut State, ask: Ask) {
        match (ask, st.phase) {
            (Ask::ConfirmDiscard, Phase::Recording | Phase::Paused) => {
                self.recorder.discard();
                self.drop_take(st);
            }
            (Ask::ConfirmRestart, Phase::Recording | Phase::Paused) => {
                self.recorder.discard();
                let source = st.take.as_ref().map(|t| t.record.media.as_ref());
                let source = source.flatten().map(|m| m.source.clone());
                // Every source the take had stays on in the take Restart starts (also through a
                // second Restart: the new take opens them at its start).
                let carry = st.take.as_ref().map(|t| StartAudio {
                    mic_device: t.mic_device.clone().filter(|_| t.had_mic),
                    computer_audio: t.had_computer,
                });
                self.drop_take(st);
                if let Some(source) = source {
                    if let Err(e) = self.start_take(st, source, carry) {
                        eprintln!("restarting the recording failed: {e:#}");
                    }
                }
            }
            (Ask::ConfirmBack, Phase::Recording | Phase::Paused) => {
                self.recorder.discard();
                let source = st.take.as_ref().map(|t| t.record.media.as_ref());
                let source = source.flatten().map(|m| m.source.clone());
                let Some(source) = source else {
                    return self.drop_take(st);
                };
                // Straight to the waiting screen: no Idle in between to close the windows.
                if let Some(t) = st.take.take() {
                    if let Err(e) = std::fs::remove_dir_all(&t.dir) {
                        eprintln!("removing {} failed: {e}", t.dir.display());
                    }
                }
                st.disk_warning = false;
                st.source = Some(source);
                self.set_phase(st, Phase::Countdown);
                st.key_wait = true;
            }
            (Ask::EscAgain, Phase::Editing) => self.drop_take(st),
            _ => {}
        }
    }

    /// Deletes the take's folder (at once, or when its per-source files' job ends: never
    /// waits for it); Idle.
    fn drop_take(&self, st: &mut State) {
        if let Some(t) = st.take.take() {
            self.sidecars.remove_dir(&t.dir);
        }
        st.source = None;
        st.disk_warning = false;
        self.set_phase(st, Phase::Idle);
    }

    pub fn on_event(&self, ev: RecorderEvent) {
        let gen = self.lock().gen;
        self.event(gen, ev);
    }

    fn event(&self, gen: u64, ev: RecorderEvent) {
        let ev = match ev {
            RecorderEvent::Frame(f) => return self.tap_frame(gen, &f),
            ev => ev,
        };
        let mut st = self.lock();
        if st.gen != gen || !matches!(st.phase, Phase::Recording | Phase::Paused) {
            return;
        }
        let take = st.take.as_mut().expect("a take while recording");
        match ev {
            RecorderEvent::Frame(_) => unreachable!("frames go to tap_frame"),
            RecorderEvent::Click { at, t_ms } => {
                // The recorder stamped it while recording (it sends none while paused), so
                // a click handled just after a pause still counts.
                let px = take
                    .bounds
                    .and_then(|(r, s)| events::to_recording_px(at, r, s));
                if let Some((x, y)) = px {
                    take.media().clicks.push(Click { t_ms, x, y });
                }
            }
            RecorderEvent::Bounds { rect, scale } => take.bounds = Some((rect, scale)),
            RecorderEvent::MicTurnOnUndone => {
                // The recorder went on without it already. Not a loss: the turn-on failed.
                if !take.mic {
                    return;
                }
                take.mic = false;
                take.mic_muted = false;
                take.note = Some((AudioNote::MicFailed, self.clock.now_ms()));
                let before = take.mic_before_on;
                take.had_mic = before.had;
                let m = take.media();
                m.mic_started_ms = before.started_ms;
                m.mic_stopped_ms = before.stopped_ms;
            }
            RecorderEvent::MicLost => {
                // The recording goes on without the mic, in a new segment.
                if take.mic_opening.is_some() && !take.mic {
                    // Lost while it opens: [`RecSession::turn_on`] applies it.
                    let at = take.elapsed(self.clock.now_ms());
                    take.mic_lost_opening = Some(at);
                    return;
                }
                if !take.mic {
                    return;
                }
                take.mic = false;
                let now = self.clock.now_ms();
                let at = take.elapsed(now);
                take.media().mic_stopped_ms = Some(at);
                if let Err(e) = self.recorder.drop_mic() {
                    eprintln!("going on without the mic failed: {e:#}");
                    if let Err(e) = self.stop_locked(&mut st) {
                        eprintln!("stopping after a lost mic failed: {e:#}");
                    }
                }
            }
            RecorderEvent::ComputerAudioLost => {
                // The recorder went on without it already; the take has it as before the turn-on.
                take.computer_audio = false;
                take.computer_audio_muted = false;
                take.note = Some((AudioNote::ComputerFailed, self.clock.now_ms()));
                let before = take.computer_before_on;
                take.had_computer = before.had;
                take.media().computer_started_ms = before.started_ms;
            }
            RecorderEvent::SourceLost | RecorderEvent::Failed(_) => {
                if let RecorderEvent::Failed(why) = &ev {
                    eprintln!("the recorder failed: {why}");
                }
                if let Err(e) = self.stop_locked(&mut st) {
                    eprintln!("stopping after a lost source failed: {e:#}");
                }
            }
        }
    }

    /// A frame for the tap: the session is held only to find the writer (the first frame makes
    /// it), not while the frame is converted and written.
    fn tap_frame(&self, gen: u64, f: &crate::recording::tap::TapFrame) {
        let tap = {
            let mut st = self.lock();
            if st.gen != gen || !matches!(st.phase, Phase::Recording | Phase::Paused) {
                return;
            }
            let take = st.take.as_mut().expect("a take while recording");
            if take.tap.is_none() {
                let size = take.bounds.map_or((f.width, f.height), |(r, s)| {
                    ((r.w * s).round() as u32, (r.h * s).round() as u32)
                });
                match TapWriter::new(&take.dir, size) {
                    Ok(w) => take.tap = Some(Arc::new(Mutex::new(Some(w)))),
                    Err(e) => eprintln!("starting the tap failed: {e}"),
                }
            }
            take.tap.clone()
        };
        let Some(tap) = tap else { return };
        let mut writer = tap.lock().unwrap_or_else(|e| e.into_inner());
        // None: the take stopped meanwhile.
        if let Some(Err(e)) = writer.as_mut().map(|w| w.push(f)) {
            eprintln!("writing a tap frame failed: {e}");
        }
    }

    /// The disk check (the ticker thread calls it every second while recording).
    pub fn tick(&self) {
        let gen = self.lock().gen;
        self.tick_gen(gen);
    }

    /// False once this take is no longer recording, which ends its ticker.
    fn tick_gen(&self, gen: u64) -> bool {
        let mut st = self.lock();
        if st.gen != gen || !matches!(st.phase, Phase::Recording | Phase::Paused) {
            return false;
        }
        let dir = st
            .take
            .as_ref()
            .expect("a take while recording")
            .dir
            .clone();
        let free = self.disk.free_bytes(&dir);
        st.disk_warning = free < DISK_WARN_BYTES;
        if free < DISK_STOP_BYTES {
            if let Err(e) = self.stop_locked(&mut st) {
                eprintln!("stopping on low disk failed: {e:#}");
            }
            return false;
        }
        // A press asked for the mic's permission: the answer turns the mic on, or says no.
        if st.take.as_ref().is_some_and(|t| t.mic_asking) {
            let now = self.clock.now_ms();
            match self.recorder.mic_permission() {
                Permission::NotAsked => {}
                Permission::Allowed => {
                    if let Some(t) = st.take.as_mut() {
                        t.mic_asking = false;
                    }
                    // A failure sets its own note.
                    if let Err(e) = self.turn_on(st, Sound::Mic) {
                        eprintln!("turning the mic on failed: {e:#}");
                    }
                    return true;
                }
                Permission::Denied => {
                    if let Some(t) = st.take.as_mut() {
                        t.mic_asking = false;
                        t.note = Some((AudioNote::MicDenied, now));
                    }
                }
            }
        }
        true
    }

    /// Clamped to the take, at least 1 s long, start before end.
    pub fn set_trim(&self, trim: Trim) -> Trim {
        let mut st = self.lock();
        if st.phase != Phase::Editing {
            return trim;
        }
        st.ask = Ask::None;
        let take = st.take.as_mut().expect("a take while editing");
        let m = take.media();
        m.trim = clamp_trim(trim, m.duration_ms);
        m.trim
    }

    /// Mutes the mic and/or computer audio for the whole take; what the export uses. Only in
    /// the editor, and only for a take with both sidecars beside it. Returns what is saved.
    pub fn set_muted(&self, m: Muted) -> anyhow::Result<Muted> {
        let mut st = self.lock();
        anyhow::ensure!(st.phase == Phase::Editing, "Nothing is open in the editor");
        let dir = st
            .take
            .as_ref()
            .expect("a take while editing")
            .record
            .path
            .parent()
            .map(Path::to_path_buf);
        anyhow::ensure!(
            dir.is_some_and(|d| sidecar::both(&d)),
            "This recording's sources can't be muted separately"
        );
        st.ask = Ask::None;
        let take = st.take.as_mut().expect("a take while editing");
        take.media().muted = m;
        Ok(m)
    }

    /// Esc (or the close button) in the editor. A video just opened from a card goes, with its
    /// folder (the file itself is left alone). A reopened recording just closes. A fresh
    /// take is discarded at once when 10 s or shorter and untrimmed; otherwise on a second Esc
    /// within [`ESC_AGAIN_MS`].
    pub fn esc(&self) -> Ask {
        let mut st = self.lock();
        if st.phase != Phase::Editing {
            return Ask::None;
        }
        let take = st.take.as_ref().expect("a take while editing");
        if take.scratch() {
            self.drop_take(&mut st);
            return Ask::None;
        }
        if take.reopened {
            st.take = None;
            self.set_phase(&mut st, Phase::Idle);
            return Ask::None;
        }
        let m = take
            .record
            .media
            .as_ref()
            .expect("a recording record has media");
        let untrimmed = m.trim.start_ms == 0 && m.trim.end_ms == m.duration_ms;
        let now = self.clock.now_ms();
        let again = st.ask == Ask::EscAgain && now.saturating_sub(st.esc_at) < ESC_AGAIN_MS;
        if again || (m.duration_ms <= CONFIRM_PAST_MS && untrimmed) {
            self.drop_take(&mut st);
            return Ask::None;
        }
        st.ask = Ask::EscAgain;
        st.esc_at = now;
        Ask::EscAgain
    }

    /// Done in the editor: the export runs on its own thread as a job, and the session is Idle
    /// at once, so a new recording can start while it runs.
    pub fn done(&self, format: Format) -> anyhow::Result<JobId> {
        self.done_opened(format).map(|(id, _)| id)
    }

    /// [`Self::done`], and whether the take was a video opened from a file (whose format is
    /// not the owner's choice for later recordings), read under the same lock.
    pub fn done_opened(&self, format: Format) -> anyhow::Result<(JobId, bool)> {
        let mut st = self.lock();
        let opened = st.take.as_ref().is_some_and(|t| t.save_as().is_some());
        self.done_locked(&mut st, format).map(|id| (id, opened))
    }

    fn done_locked(&self, st: &mut State, format: Format) -> anyhow::Result<JobId> {
        anyhow::ensure!(st.phase == Phase::Editing, "No recording is open");
        let take = st.take.as_mut().expect("a take while editing");
        let trim = take.media().trim;
        if format == Format::Gif && take.save_as().is_some() {
            anyhow::bail!(t("rec-gif-only-screen", &[]));
        }
        if format == Format::Gif && trim.end_ms - trim.start_ms > MAX_GIF_MS {
            anyhow::bail!(t("rec-gif-too-long", &[]));
        }
        let mut take = st.take.take().expect("a take while editing");
        let skip_editor = take.skip_editor;
        let m = take.media();
        m.format = format;
        m.export = Export::Pending;
        // Exported now: no longer a scratch copy, and a later Try again of a take that skipped
        // the editor still offers Edit on its Done card.
        m.scratch = false;
        m.skipped_editor = skip_editor;
        take.record.captured_at = Utc::now();
        self.write_record(&take.dir, &take.record);
        // Agents see it at once, as still being saved (the record on disk says how it ends).
        self.latest.set(take.record.clone());
        let id = Self::new_job_id(st);
        let display = source_display(&take.media().source);
        let skipped_editor = take.skip_editor;
        let save_as = take.save_as().map(Path::to_path_buf);
        self.change_jobs(st, |jobs| {
            jobs.push(Job {
                id,
                dir: take.dir.clone(),
                format,
                pct: 0,
                display,
                skipped_editor,
            })
        });
        st.last = Some(take.dir.clone());
        self.set_phase(st, Phase::Idle);
        let me = self.me.clone();
        let (dir, record) = (take.dir, take.record);
        st.exports.retain(|h| !h.is_finished());
        let spawned = std::thread::Builder::new()
            .name("rec-export".into())
            .spawn({
                let (dir, record) = (dir.clone(), record.clone());
                move || {
                    if let Some(s) = me.upgrade() {
                        s.run_export(id, dir, record, save_as.as_deref());
                    }
                }
            });
        match spawned {
            Ok(handle) => {
                st.exports.push(handle);
                Ok(id)
            }
            Err(e) => {
                // No export runs: the record says so and the job is gone.
                let mut record = record;
                let reason = format!("{e}");
                let failed = Export::Failed {
                    reason: reason.clone(),
                };
                if let Some(m) = record.media.as_mut() {
                    m.export = failed.clone();
                }
                self.write_record(&dir, &record);
                self.latest.set(record);
                self.change_jobs(st, |jobs| jobs.retain(|j| j.id != id));
                self.export_ended(JobEnd {
                    id,
                    dir,
                    format,
                    export: failed,
                    note: Some(failure_note(&reason)),
                    file: None,
                    partial: false,
                    display,
                    skipped_editor,
                });
                Err(SpawnFailed { id, error: e }.into())
            }
        }
    }

    /// Makes `rec` the latest capture after a cancel or failure, unless a take of another
    /// folder has become the latest meanwhile (it must not be pushed aside by an older one).
    fn set_latest_unless_newer(&self, dir: &Path, rec: &CaptureRecord) {
        let own = self
            .latest
            .get()
            .is_none_or(|l| l.path.parent() == Some(dir));
        if own {
            self.latest.set(rec.clone());
        }
    }

    /// One job's export, on its own thread: the record says how it ended, the job leaves the
    /// list and its end is sent. A cancelled job's late result is dropped (Cancel did all that).
    fn run_export(&self, id: JobId, dir: PathBuf, mut rec: CaptureRecord, save_as: Option<&Path>) {
        let result = self.produce(id, &dir, &mut rec, save_as);
        // Whatever this export left under its own part names (all of it when it failed or
        // was cancelled; nothing once committed).
        for part in part_names(id, self.recorder.video_ext()) {
            let _ = std::fs::remove_file(dir.join(part));
        }
        let mut st = self.lock();
        let Some(i) = st.jobs.iter().position(|j| j.id == id) else {
            return; // cancelled; Cancel wrote the record
        };
        let job = self.change_jobs(&mut st, |jobs| jobs.remove(i));
        let (note, file, partial) = match result {
            Ok((title, body, file, partial)) => {
                rec.media.as_mut().expect("media").export = Export::Ready;
                // Ready now: a long recording or a slow export still counts as just captured.
                rec.captured_at = Utc::now();
                self.write_record(&dir, &rec);
                self.latest.set(rec.clone());
                ((title, body), file, partial)
            }
            Err(e) => {
                let reason = format!("{e:#}");
                rec.media.as_mut().expect("media").export = Export::Failed {
                    reason: reason.clone(),
                };
                self.write_record(&dir, &rec);
                self.set_latest_unless_newer(&dir, &rec);
                (failure_note(&reason), None, false)
            }
        };
        drop(st);
        // Outside the session lock: clearing the clipboard can wait on it a second or two.
        let media = rec.media.as_ref().expect("media");
        if matches!(media.export, Export::Failed { .. }) {
            self.forget_muted_take(&dir, media);
        }
        let export = rec.media.map(|m| m.export).unwrap_or(Export::Ready);
        self.export_ended(JobEnd {
            id,
            dir,
            format: job.format,
            export,
            note: Some(note),
            file,
            partial,
            display: job.display,
            skipped_editor: job.skipped_editor,
        });
    }

    /// A take with a source muted ([`Media::effective_muted`]) whose export didn't reach the
    /// clipboard (failed, cancelled, or not copied): the clipboard gives up the untrimmed take
    /// copied at Stop (if it still holds it), which has every sound in it. Called outside the
    /// session lock.
    fn forget_muted_take(&self, dir: &Path, media: &Media) {
        if media.effective_muted().is_none() {
            return;
        }
        if let Err(e) = self
            .deliver
            .clear_clipboard_file(&crate::recording::take_path(dir))
        {
            eprintln!("taking the muted take off the clipboard failed: {e:#}");
        }
    }

    /// Export, then motion and the contact sheet, then delivery (beside `save_as` when given,
    /// else to the save folder). Returns the toast, the saved copy if saved, and whether only
    /// half of the delivery worked. Files are written under this job's own part names and renamed to
    /// `video.<ext>` and `contact.jpg` only while the job still runs, so a cancelled export
    /// that finishes late never touches a newer one's files.
    fn produce(
        &self,
        id: JobId,
        dir: &Path,
        rec: &mut CaptureRecord,
        save_as: Option<&Path>,
    ) -> anyhow::Result<(String, String, Option<PathBuf>, bool)> {
        let media = rec.media.as_mut().expect("media");
        let (trim, format) = (media.trim, media.format);
        let video_ext = self.recorder.video_ext();
        let (ext, mime) = match format {
            Format::Mp4 if video_ext == "webm" => ("webm", "video/webm"),
            Format::Mp4 => ("mp4", "video/mp4"),
            Format::Gif => ("gif", "image/gif"),
        };
        let out = dir.join(format!("video.{ext}"));
        let [part_mp4, part_gif, part_contact] = part_names(id, video_ext).map(|n| dir.join(n));
        let part = if format == Format::Mp4 {
            part_mp4
        } else {
            part_gif
        };
        let index = tap::read_index(dir).ok().filter(|i| !i.frames.is_empty());
        let progress = |p: u8| {
            if let Some(job) = self.lock().jobs.iter_mut().find(|j| j.id == id) {
                job.pct = p;
            }
        };
        match (format, &index) {
            (Format::Gif, Some(index)) => gif::encode(index, trim, &part, &progress)?,
            (Format::Gif, None) => anyhow::bail!("the recording has no frames for a GIF"),
            (Format::Mp4, _) => {
                // A video opened from a file has its own sound whatever `audio` says (the app
                // didn't record it): only a take the app recorded can be known to be silent.
                let audio = if media.opened_from.is_some() {
                    Audio::Both
                } else {
                    media.audio
                };
                // A muted source must never reach the export: the per-source files it is
                // made from must be whole first. Without a mute the take's own sound does.
                // (On the export thread, outside the session lock.)
                if media.muted.mic || media.muted.computer {
                    self.sidecars.wait(dir).map_err(anyhow::Error::msg)?;
                }
                let audio = sidecar::export_audio(dir, audio, media.muted)?;
                self.recorder.export_mp4(
                    &crate::recording::take_path(dir),
                    trim,
                    &audio,
                    &part,
                    &progress,
                )?
            }
        }
        self.still_exporting(id)?;
        if let Some(index) = &index {
            media.motion = motion::motion(index)?;
            let picks = contact::pick(index, &media.motion, trim);
            contact::build(index, &picks, trim, &part_contact)?;
        }
        if let Err(e) = events::write_events(dir, &media.clicks, &media.motion) {
            eprintln!("writing events.json failed: {e}");
        }
        {
            let st = self.lock();
            anyhow::ensure!(st.jobs.iter().any(|j| j.id == id), "cancelled");
            for old in ["video.mp4", "video.webm", "video.gif", "contact.jpg"] {
                let _ = std::fs::remove_file(dir.join(old));
            }
            std::fs::rename(&part, &out)?;
            if part_contact.exists() {
                std::fs::rename(&part_contact, dir.join("contact.jpg"))?;
            }
        }
        // Both: copied as a file, ready to paste, and saved, ready to use. A failed half is said
        // in the note; only both failing fails the export.
        let copied = self.deliver.clipboard_file(&out, History::Record);
        if copied.is_err() {
            self.forget_muted_take(dir, rec.media.as_ref().expect("media"));
        }
        let saved = match save_as {
            Some(original) => self.deliver.to_folder_as(
                &out,
                original.parent().unwrap_or(Path::new("")),
                &edited_name(original, ext),
            ),
            None => self.deliver.to_folder(&out),
        };
        let partial = copied.is_ok() != saved.is_ok();
        let (title, body, file) = match (copied, saved) {
            (Ok(()), Ok(saved)) => {
                let folder = folder_display_name(saved.parent().unwrap_or(Path::new("")));
                let file = saved.file_name().unwrap_or_default().to_string_lossy();
                (
                    t("rec-copied-and-saved", &[]),
                    t("rec-copied-and-saved-text", &[("folder", folder.as_str().into()), ("file", file.as_ref().into())]),
                    Some(saved.clone()),
                )
            }
            (Ok(()), Err(e)) => (
                t("rec-copied-not-saved", &[]),
                t("rec-save-it-failed", &[("error", format!("{e:#}").into())]),
                None,
            ),
            (Err(e), Ok(saved)) => {
                let folder = folder_display_name(saved.parent().unwrap_or(Path::new("")));
                (
                    t("rec-saved-not-copied", &[]),
                    t("rec-saved-not-copied-text", &[("folder", folder.as_str().into()), ("error", format!("{e:#}").into())]),
                    Some(saved),
                )
            }
            (Err(c), Err(_)) => return Err(c),
        };
        rec.bytes = std::fs::metadata(&out).map_or(0, |m| m.len());
        rec.path = out;
        rec.mime = mime.into();
        Ok((title, body, file, partial))
    }

    /// Whether job `id` still runs (listed: not ended, not cancelled).
    fn still_exporting(&self, id: JobId) -> anyhow::Result<()> {
        anyhow::ensure!(self.lock().jobs.iter().any(|j| j.id == id), "cancelled");
        Ok(())
    }

    /// Cancel one export: its job ends at once; the record says cancelled and the take stays,
    /// so Edit Last Capture can reopen it. The export thread's result is ignored. The phase,
    /// and every other job, are left alone.
    pub fn cancel_export(&self, id: JobId) {
        let mut st = self.lock();
        let Some(i) = st.jobs.iter().position(|j| j.id == id) else {
            return;
        };
        let job = self.change_jobs(&mut st, |jobs| jobs.remove(i));
        let cancelled = Export::Failed {
            reason: "cancelled".into(),
        };
        let mut media = None;
        if let Ok(mut rec) = Store::read_recording_record(&job.dir) {
            if let Some(m) = rec.media.as_mut() {
                m.export = cancelled.clone();
            }
            self.write_record(&job.dir, &rec);
            self.set_latest_unless_newer(&job.dir, &rec);
            media = rec.media;
        }
        drop(st);
        // Cancelled counts as failed: a muted take leaves the clipboard. The export thread's
        // late result is dropped, so this is the only time.
        if let Some(m) = &media {
            self.forget_muted_take(&job.dir, m);
        }
        self.export_ended(JobEnd {
            id,
            dir: job.dir,
            format: job.format,
            export: cancelled,
            note: None,
            file: None,
            partial: false,
            display: job.display,
            skipped_editor: job.skipped_editor,
        });
    }

    /// Try again after a failed (or cancelled) export: the take in `dir`, with its trim and
    /// format, exported again without opening the editor.
    pub fn retry_export(&self, dir: &Path) -> anyhow::Result<JobId> {
        self.reexport(dir, None)
    }

    /// Try again as MP4 (a GIF that failed): the take in `dir`, with its trim, exported as MP4.
    pub fn retry_as_mp4(&self, dir: &Path) -> anyhow::Result<JobId> {
        self.reexport(dir, Some(Format::Mp4))
    }

    /// Reopens the take in `dir` and exports it at once, in `format` or else its own.
    fn reexport(&self, dir: &Path, format: Option<Format>) -> anyhow::Result<JobId> {
        let mut st = self.lock();
        self.reopen_locked(&mut st, dir.to_path_buf())?;
        // Not edited this time either: a take that skipped the editor keeps its Edit.
        if let Some(t) = st.take.as_mut() {
            t.skip_editor = t.record.media.as_ref().is_some_and(|m| m.skipped_editor);
        }
        let format = format.unwrap_or_else(|| {
            st.take
                .as_ref()
                .and_then(|t| t.record.media.as_ref())
                .map_or(Format::Mp4, |m| m.format)
        });
        let done = self.done_locked(&mut st, format);
        if done.is_err() && st.phase == Phase::Editing {
            st.take = None;
            self.set_phase(&mut st, Phase::Idle);
        }
        done
    }

    /// Blocks until every export thread (a cancelled one still running included) ends.
    pub fn wait_export(&self) {
        let handles = std::mem::take(&mut self.lock().exports);
        for h in handles {
            let _ = h.join();
        }
    }

    /// Edit Last Capture for a recording: the last one exported here, else the latest
    /// capture when it's a recording. Opens the untrimmed take with its trim.
    pub fn reopen_last(&self) -> anyhow::Result<EditorInit> {
        let mut st = self.lock();
        let latest = self
            .latest
            .get()
            .filter(|r| r.kind == CaptureKind::Recording)
            .and_then(|r| r.path.parent().map(Path::to_path_buf));
        let dir = st
            .last
            .clone()
            .or(latest)
            .ok_or_else(|| anyhow::anyhow!("There's no recording to reopen"))?;
        self.reopen_locked(&mut st, dir)
    }

    /// Opens the recording in `dir` in the editor (Open in editor after a failed export).
    pub fn reopen(&self, dir: &Path) -> anyhow::Result<EditorInit> {
        let mut st = self.lock();
        self.reopen_locked(&mut st, dir.to_path_buf())
    }

    /// Opens the untrimmed take in `dir` with its trim; not while it is being saved.
    fn reopen_locked(&self, st: &mut State, dir: PathBuf) -> anyhow::Result<EditorInit> {
        anyhow::ensure!(st.phase == Phase::Idle, t("error-recording-open", &[]));
        anyhow::ensure!(
            !st.jobs.iter().any(|j| j.dir == dir),
            t("error-recording-still-saving", &[])
        );
        let record = Store::read_recording_record(&dir)?;
        anyhow::ensure!(record.media.is_some(), "That capture isn't a recording");
        anyhow::ensure!(
            crate::recording::take_path(&dir).exists(),
            "The recording's take is gone"
        );
        let id = dir
            .file_name()
            .map(|n| n.to_string_lossy().trim_start_matches("rec_").to_string())
            .unwrap_or_default();
        let take = Take {
            id,
            dir,
            record,
            run_ms: 0,
            running_since: None,
            bounds: None,
            mic: false,
            had_mic: false,
            mic_opening: None,
            mic_lost_opening: None,
            mic_asking: false,
            note: None,
            mic_device: None,
            mic_muted: false,
            computer_audio: false,
            had_computer: false,
            computer_opening: None,
            computer_audio_muted: false,
            mic_before_on: BeforeOn::default(),
            computer_before_on: BeforeOn::default(),
            computer_muted_for_other: false,
            tap: None,
            reopened: true,
            skip_editor: false,
            levels: Vec::new(),
        };
        let init = take.init();
        st.take = Some(take);
        self.set_phase(st, Phase::Editing);
        Ok(init)
    }

    /// Edit on a phone video's card: `file` opens in the editor as a reopened take, so Esc
    /// leaves everything as it was and Done saves `<stem> edited.<ext>` beside it. The take is
    /// a new folder in the store holding `file` hard-linked (copied where that fails) as
    /// `take.mp4` or `take.mov`; `file` itself is never moved or changed.
    pub fn open_video(&self, file: &Path, probe: VideoProbe) -> anyhow::Result<EditorInit> {
        self.ensure_idle()?;
        anyhow::ensure!(file.is_file(), t("card-capture-gone", &[]));
        // Linked, or copied, without the lock: a copy of a long video must not stall the pill.
        let (id, dir) = self.store.new_recording_dir()?;
        let record = match self.make_take(&dir, file, probe) {
            Ok(record) => record,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let mut st = self.lock();
        // Something else opened meanwhile: this folder goes.
        if st.phase != Phase::Idle {
            drop(st);
            let _ = std::fs::remove_dir_all(&dir);
            anyhow::bail!(t("error-recording-open", &[]));
        }
        let take = Take {
            id,
            dir,
            record,
            run_ms: 0,
            running_since: None,
            bounds: None,
            mic: false,
            had_mic: false,
            mic_opening: None,
            mic_lost_opening: None,
            mic_asking: false,
            note: None,
            mic_device: None,
            mic_muted: false,
            computer_audio: false,
            had_computer: false,
            computer_opening: None,
            computer_audio_muted: false,
            mic_before_on: BeforeOn::default(),
            computer_before_on: BeforeOn::default(),
            computer_muted_for_other: false,
            tap: None,
            reopened: true,
            skip_editor: false,
            levels: Vec::new(),
        };
        let init = take.init();
        st.take = Some(take);
        self.set_phase(&mut st, Phase::Editing);
        Ok(init)
    }

    /// Fails with the "recording is already open" error unless the session is Idle (Edit on a card
    /// checks this before reading the file).
    pub fn ensure_idle(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.lock().phase == Phase::Idle,
            t("error-recording-open", &[])
        );
        Ok(())
    }

    /// `file` as the take in `dir`, and its record: the whole video kept.
    fn make_take(
        &self,
        dir: &Path,
        file: &Path,
        probe: VideoProbe,
    ) -> anyhow::Result<CaptureRecord> {
        let mp4 = file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("m4v"));
        let take = dir.join(if mp4 { "take.mp4" } else { "take.mov" });
        if std::fs::hard_link(file, &take).is_err() {
            std::fs::copy(file, &take)?;
        }
        // The display a phone's video was on isn't known: a window's source says so.
        let source = Source::Window {
            id: 0,
            title: file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let mut record = new_record(dir, &source, Format::Mp4);
        record.mime = crate::recording::take_mime(&take).into();
        record.bytes = std::fs::metadata(&take).map_or(0, |m| m.len());
        record.path = take;
        let m = record.media.as_mut().expect("media");
        m.duration_ms = probe.duration_ms;
        m.width = probe.width;
        m.height = probe.height;
        m.trim = Trim {
            start_ms: 0,
            end_ms: probe.duration_ms,
        };
        m.opened_from = Some(file.to_path_buf());
        m.scratch = true;
        self.store.write_recording_record(dir, &record)?;
        Ok(record)
    }

    fn write_record(&self, dir: &Path, rec: &CaptureRecord) {
        if let Err(e) = self.store.write_recording_record(dir, rec) {
            eprintln!("writing {}/record.json failed: {e}", dir.display());
        }
    }
}

fn new_record(dir: &Path, source: &Source, format: Format) -> CaptureRecord {
    CaptureRecord {
        request_id: None,
        kind: CaptureKind::Recording,
        // A placeholder until stop(), which sets the real path and mime (take.mp4 on Windows).
        path: dir.join("take.mov"),
        mime: "video/quicktime".into(),
        bytes: 0,
        captured_at: Utc::now(),
        prompt: None,
        origin: Origin::Owner,
        name: None,
        media: Some(Media {
            source: source.clone(),
            duration_ms: 0,
            width: 0,
            height: 0,
            fps: FPS,
            audio: Audio::None,
            mic_stopped_ms: None,
            mic_started_ms: None,
            computer_started_ms: None,
            format,
            trim: Trim {
                start_ms: 0,
                end_ms: 0,
            },
            export: Export::Pending,
            clicks: vec![],
            motion: vec![],
            clicks_unseen: false,
            muted: Muted::default(),
            opened_from: None,
            scratch: false,
            skipped_editor: false,
        }),
    }
}

/// `<stem> edited.<ext>`: the name the edited copy of an opened video gets beside it.
fn edited_name(original: &Path, ext: &str) -> String {
    let stem = original
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{stem} edited.{ext}")
}

/// The files job `id` writes before it commits: video (MP4 or WebM), GIF, contact sheet.
fn part_names(id: JobId, video_ext: &str) -> [String; 3] {
    [
        format!("video.{id}.part.{video_ext}"),
        format!("video.{id}.part.gif"),
        format!("contact.{id}.part.jpg"),
    ]
}

/// Both ends within the take; when the range is under 1 s (or reversed) the end moves to
/// start + 1 s (within the take) and the start to end - 1 s.
fn clamp_trim(trim: Trim, duration_ms: u64) -> Trim {
    let mut start = trim.start_ms.min(duration_ms);
    let mut end = trim.end_ms.min(duration_ms);
    if end < start + MIN_KEPT_MS {
        end = (start + MIN_KEPT_MS).min(duration_ms);
        start = end.saturating_sub(MIN_KEPT_MS);
    }
    Trim {
        start_ms: start,
        end_ms: end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::recorder::{Opened, Permission, TakeInfo};
    use crate::recording::settings::StartMode;
    use crate::recording::sidecar::ExportAudio;
    use crate::recording::tap::test_support::frame;
    use crate::screenshot::Point;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Sender};

    #[derive(Default)]
    struct FakeRecorder {
        dir: Mutex<Option<PathBuf>>,
        opts: Mutex<Option<StartOptions>>,
        sender: Mutex<Option<Sender<RecorderEvent>>>,
        duration_ms: AtomicU64,
        fail_export: Mutex<Option<String>>,
        /// Each export waits on the next gate, if any.
        gates: Mutex<std::collections::VecDeque<mpsc::Receiver<()>>>,
        discarded: AtomicUsize,
        /// The mic permission; `None` is Allowed.
        mic: Mutex<Option<Permission>>,
        fail_stop: Mutex<Option<String>>,
        fail_drop_mic: Mutex<Option<String>>,
        dropped_mic: AtomicUsize,
        /// Each `set_mic_muted` call, in order.
        muted: Mutex<Vec<bool>>,
        /// Each `set_computer_audio_muted` call, in order.
        computer_muted: Mutex<Vec<bool>>,
        /// Write `take.mp4` (the Windows recorder) instead of `take.mov`.
        mp4: std::sync::atomic::AtomicBool,
        /// Export WebM (`video_ext` is `webm`).
        webm: std::sync::atomic::AtomicBool,
        /// `sees_clicks` answer; true unless `unseen` is set.
        unseen: std::sync::atomic::AtomicBool,
        /// The take path the last export was asked to read.
        exported_from: Mutex<Option<PathBuf>>,
        /// The sound the last export was asked to use.
        exported_audio: Mutex<Option<ExportAudio>>,
        /// The next start says so on the first, then waits on the second (a portal dialog).
        start_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        /// The device of each `add_mic` call, in order.
        added_mic: Mutex<Vec<String>>,
        /// How many `add_computer_audio` calls succeeded.
        added_computer: AtomicUsize,
        /// How many `request_mic` calls there were.
        requested: AtomicUsize,
        /// `add_mic` and `add_computer_audio` fail with this.
        fail_add: Mutex<Option<String>>,
        /// What `opened` says after start; `None` is all of them.
        opened: Mutex<Option<Opened>>,
        /// `add_mic` and `add_computer_audio` first say so on the first, then wait on the second.
        add_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        /// A mute or unmute first says so on the first, then waits on the second.
        mute_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        /// `set_mic_muted` and `set_computer_audio_muted` fail with this.
        fail_mute: Mutex<Option<String>>,
        /// `stop` says the per-source files are pending (the Mac recorder).
        pending_sidecars: std::sync::atomic::AtomicBool,
        /// `write_sidecars` first says so on the first, then waits on the second.
        sidecar_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    }

    impl FakeRecorder {
        /// A mute's wait (see `mute_gate`), then its failure if set.
        fn muting(&self) -> anyhow::Result<()> {
            let gate = self.mute_gate.lock().unwrap().take();
            if let Some((entered, go)) = gate {
                let _ = entered.send(());
                let _ = go.recv();
            }
            if let Some(why) = self.fail_mute.lock().unwrap().clone() {
                anyhow::bail!("{why}");
            }
            Ok(())
        }

        /// A turn-on's wait (see `add_gate`), then its failure if set.
        fn adding(&self) -> anyhow::Result<()> {
            let gate = self.add_gate.lock().unwrap().take();
            if let Some((entered, go)) = gate {
                let _ = entered.send(());
                let _ = go.recv();
            }
            if let Some(why) = self.fail_add.lock().unwrap().clone() {
                anyhow::bail!("{why}");
            }
            Ok(())
        }
    }

    impl Recorder for FakeRecorder {
        /// A turn-on counts as done once the recorder is entered (a stop meanwhile has it),
        /// unless it is set to fail.
        fn add_mic(&self, device: &str) -> anyhow::Result<()> {
            if self.fail_add.lock().unwrap().is_none() {
                self.added_mic.lock().unwrap().push(device.to_string());
            }
            self.adding()
        }
        fn add_computer_audio(&self) -> anyhow::Result<()> {
            if self.fail_add.lock().unwrap().is_none() {
                self.added_computer.fetch_add(1, Ordering::SeqCst);
            }
            self.adding()
        }
        fn opened(&self) -> Option<Opened> {
            *self.opened.lock().unwrap()
        }
        fn supported(&self) -> bool {
            true
        }
        fn mic_permission(&self) -> Permission {
            self.mic.lock().unwrap().unwrap_or(Permission::Allowed)
        }
        fn request_mic(&self) {
            self.requested.fetch_add(1, Ordering::SeqCst);
        }
        fn start(
            &self,
            dir: &Path,
            opts: StartOptions,
            events: Sender<RecorderEvent>,
        ) -> anyhow::Result<()> {
            *self.dir.lock().unwrap() = Some(dir.to_path_buf());
            *self.opts.lock().unwrap() = Some(opts);
            *self.sender.lock().unwrap() = Some(events);
            let gate = self.start_gate.lock().unwrap().take();
            if let Some((entered, go)) = gate {
                let _ = entered.send(());
                let _ = go.recv();
            }
            Ok(())
        }
        fn pause(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn resume(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn drop_mic(&self) -> anyhow::Result<()> {
            if let Some(why) = self.fail_drop_mic.lock().unwrap().clone() {
                anyhow::bail!("{why}");
            }
            self.dropped_mic.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn set_mic_muted(&self, muted: bool) -> anyhow::Result<()> {
            self.muting()?;
            self.muted.lock().unwrap().push(muted);
            Ok(())
        }
        fn set_computer_audio_muted(&self, muted: bool) -> anyhow::Result<()> {
            self.muting()?;
            self.computer_muted.lock().unwrap().push(muted);
            Ok(())
        }
        fn stop(&self) -> anyhow::Result<TakeInfo> {
            if let Some(why) = self.fail_stop.lock().unwrap().clone() {
                self.sender.lock().unwrap().take();
                anyhow::bail!("{why}");
            }
            let dir = self.dir.lock().unwrap().clone().unwrap();
            let opts = self.opts.lock().unwrap().clone().unwrap();
            self.sender.lock().unwrap().take();
            let path = dir.join(if self.webm.load(Ordering::SeqCst) {
                "take.webm"
            } else if self.mp4.load(Ordering::SeqCst) {
                "take.mp4"
            } else {
                "take.mov"
            });
            std::fs::write(&path, b"take")?;
            let audio = Audio::of(
                opts.mic_device.is_some() || !self.added_mic.lock().unwrap().is_empty(),
                opts.computer_audio || self.added_computer.load(Ordering::SeqCst) > 0,
            );
            Ok(TakeInfo {
                path,
                duration_ms: self.duration_ms.load(Ordering::SeqCst),
                width: 640,
                height: 400,
                fps: 30,
                audio,
                sidecars_pending: self.pending_sidecars.load(Ordering::SeqCst),
            })
        }
        /// Waits on `sidecar_gate`, then writes both files unless cancelled meanwhile.
        fn write_sidecars(
            &self,
            dir: &Path,
            cancel: &std::sync::atomic::AtomicBool,
        ) -> anyhow::Result<()> {
            let gate = self.sidecar_gate.lock().unwrap().take();
            if let Some((entered, go)) = gate {
                let _ = entered.send(());
                let _ = go.recv();
            }
            anyhow::ensure!(!cancel.load(Ordering::SeqCst), "cancelled");
            std::fs::write(dir.join("mic.m4a"), b"x")?;
            std::fs::write(dir.join("computer.m4a"), b"x")?;
            Ok(())
        }
        fn video_ext(&self) -> &'static str {
            if self.webm.load(Ordering::SeqCst) {
                "webm"
            } else {
                "mp4"
            }
        }
        fn sees_clicks(&self) -> bool {
            !self.unseen.load(Ordering::SeqCst)
        }
        fn discard(&self) {
            self.sender.lock().unwrap().take();
            self.discarded.fetch_add(1, Ordering::SeqCst);
        }
        fn export_mp4(
            &self,
            take: &Path,
            _trim: Trim,
            audio: &ExportAudio,
            out: &Path,
            progress: &dyn Fn(u8),
        ) -> anyhow::Result<()> {
            *self.exported_from.lock().unwrap() = Some(take.to_path_buf());
            *self.exported_audio.lock().unwrap() = Some(audio.clone());
            let gate = self.gates.lock().unwrap().pop_front();
            if let Some(rx) = gate {
                let _ = rx.recv();
            }
            if let Some(reason) = self.fail_export.lock().unwrap().clone() {
                anyhow::bail!("{reason}");
            }
            progress(100);
            std::fs::write(out, b"mp4")?;
            Ok(())
        }
    }

    struct FakeDisk(AtomicU64);
    impl FreeSpace for FakeDisk {
        fn free_bytes(&self, _dir: &Path) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[derive(Default)]
    struct FakeClock(AtomicU64);
    impl FakeClock {
        fn advance(&self, ms: u64) {
            self.0.fetch_add(ms, Ordering::SeqCst);
        }
    }
    impl Clock for FakeClock {
        fn now_ms(&self) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[derive(Default)]
    struct FakeDeliver {
        clipboard: Mutex<Vec<PathBuf>>,
        /// The files copied for clipboard history to keep (not marked transient).
        remembered: Mutex<Vec<PathBuf>>,
        folder: Mutex<Vec<PathBuf>>,
        fail_copy: std::sync::atomic::AtomicBool,
        fail_save: std::sync::atomic::AtomicBool,
        /// The files asked to be taken off the clipboard (if it still held them).
        cleared: Mutex<Vec<PathBuf>>,
    }
    impl Deliver for FakeDeliver {
        fn clear_clipboard_file(&self, path: &Path) -> anyhow::Result<()> {
            self.cleared.lock().unwrap().push(path.to_path_buf());
            Ok(())
        }
        fn clipboard_file(&self, path: &Path, history: History) -> anyhow::Result<()> {
            anyhow::ensure!(!self.fail_copy.load(Ordering::SeqCst), "no clipboard");
            self.clipboard.lock().unwrap().push(path.to_path_buf());
            if history == History::Record {
                self.remembered.lock().unwrap().push(path.to_path_buf());
            }
            Ok(())
        }
        fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf> {
            anyhow::ensure!(!self.fail_save.load(Ordering::SeqCst), "disk full");
            self.folder.lock().unwrap().push(path.to_path_buf());
            Ok(path.to_path_buf())
        }
        fn to_folder_as(&self, path: &Path, dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
            anyhow::ensure!(!self.fail_save.load(Ordering::SeqCst), "disk full");
            Ok(crate::delivery::copy_to_folder_as(path, dir, name)?)
        }
    }

    struct Rig {
        _d: tempfile::TempDir,
        s: Arc<RecSession>,
        rec: Arc<FakeRecorder>,
        disk: Arc<FakeDisk>,
        clock: Arc<FakeClock>,
        deliver: Arc<FakeDeliver>,
        latest: Arc<LatestCapture>,
        settings: Arc<RecordingSettings>,
    }

    fn rig() -> Rig {
        let d = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(d.path().join("captures")));
        let settings = RecordingSettings::load(&d.path().join("recording.json"));
        // Record starts the take at once; the countdown has its own test.
        settings.update(|c| c.start = StartMode::Now).unwrap();
        let rec = Arc::new(FakeRecorder::default());
        let disk = Arc::new(FakeDisk(AtomicU64::new(100_000_000_000)));
        let clock = Arc::new(FakeClock::default());
        let deliver = Arc::new(FakeDeliver::default());
        let latest = Arc::new(LatestCapture::default());
        let s = RecSession::with_hooks(
            store,
            settings.clone(),
            rec.clone(),
            disk.clone(),
            latest.clone(),
            deliver.clone(),
            clock.clone(),
            None,
        );
        Rig {
            _d: d,
            s,
            rec,
            disk,
            clock,
            deliver,
            latest,
            settings,
        }
    }

    fn src() -> Source {
        Source::Display { id: 1 }
    }

    /// Ready, then record; the take's folder.
    fn start(r: &Rig) -> PathBuf {
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
        r.rec.dir.lock().unwrap().clone().unwrap()
    }

    /// A stopped take of `ms`, in the editor.
    fn take(r: &Rig, ms: u64) -> (PathBuf, EditorInit) {
        r.rec.duration_ms.store(ms, Ordering::SeqCst);
        let dir = start(r);
        r.clock.advance(ms);
        let init = r.s.stop().unwrap().editing();
        assert_eq!(r.s.phase(), Phase::Editing);
        (dir, init)
    }

    fn record(dir: &Path) -> CaptureRecord {
        Store::read_recording_record(dir).unwrap()
    }

    /// Starts recording on another thread with the recorder's start held (as the portal's
    /// dialog holds it on Linux); returns the thread and the sender that lets start finish.
    fn start_held(r: &Rig) -> (std::thread::JoinHandle<anyhow::Result<()>>, mpsc::Sender<()>) {
        let (entered_tx, entered) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        *r.rec.start_gate.lock().unwrap() = Some((entered_tx, go_rx));
        r.s.ready(src()).unwrap();
        let s = r.s.clone();
        let t = std::thread::spawn(move || s.record());
        entered.recv().unwrap();
        (t, go)
    }

    /// Alt+Shift+2 (or Stop) while the portal's dialog was up waited for the take to start,
    /// then stopped it: a 0.2 s take and the editor. Now it cancels the starting take.
    #[test]
    fn stop_while_the_take_starts_cancels_it() {
        let r = rig();
        let (t, go) = start_held(&r);
        assert!(r.s.stop().is_err());
        go.send(()).unwrap();
        t.join().unwrap().unwrap();
        assert_eq!(r.s.phase(), Phase::Idle);
        assert_eq!(r.rec.discarded.load(Ordering::SeqCst), 1);
        assert!(!r.rec.dir.lock().unwrap().clone().unwrap().exists());
        // Nothing lingers: the next take records and stops as usual.
        let dir = start(&r);
        assert!(r.s.stop().is_ok());
        assert_eq!(r.s.phase(), Phase::Editing);
        assert!(dir.exists());
    }

    /// Asked with no take starting, nothing is cancelled.
    #[test]
    fn cancel_start_only_while_a_take_starts() {
        let r = rig();
        assert!(!r.s.cancel_start());
        let dir = start(&r);
        assert!(!r.s.cancel_start());
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(dir.exists());
    }

    #[test]
    fn a_shortcut_while_waiting_goes_back_to_nothing_and_leaves_a_take_alone() {
        let r = rig();
        r.s.ready(src()).unwrap();
        assert!(r.s.cancel_waiting());
        assert_eq!(r.s.phase(), Phase::Idle);
        assert_eq!(r.s.source(), None);
        // A take that is running is not touched.
        let _dir = start(&r);
        assert!(!r.s.cancel_waiting());
        assert_eq!(r.s.phase(), Phase::Recording);
    }

    #[test]
    fn back_from_a_take_started_at_once_waits_for_a_key_on_the_same_source() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(2_000);
        assert_eq!(r.s.back(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Countdown);
        assert!(r.s.key_wait());
        assert_eq!(r.s.source(), Some(src()));
        assert_eq!(r.rec.discarded.load(Ordering::SeqCst), 1);
        assert!(!dir.exists());
        // Start stays Now for the next recording.
        assert_eq!(r.settings.get().start, StartMode::Now);
        // The key starts a new take on the same source.
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(!r.s.key_wait());
        assert_eq!(r.rec.opts.lock().unwrap().as_ref().unwrap().source, src());
    }

    #[test]
    fn back_with_a_countdown_waits_for_a_key_and_twice_closes() {
        let r = rig();
        r.settings.update(|c| c.start = StartMode::Countdown).unwrap();
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
        assert_eq!(r.s.back(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Countdown);
        // No new countdown: the key starts the next take, this once.
        assert!(r.s.key_wait());
        assert_eq!(r.settings.get().start, StartMode::Countdown);
        // Again on the waiting screen: the whole flow closes.
        assert_eq!(r.s.back(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert_eq!(r.s.source(), None);
    }

    #[test]
    fn back_past_ten_seconds_asks_and_a_second_press_says_yes() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(42_000);
        assert_eq!(r.s.back(), Ask::ConfirmBack);
        assert_eq!(r.s.open_ask(), Ask::ConfirmBack);
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(dir.exists());
        assert_eq!(r.s.back(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Countdown);
        assert!(!dir.exists());
        // Or the pill's yes.
        let r = rig();
        start(&r);
        r.clock.advance(42_000);
        assert_eq!(r.s.back(), Ask::ConfirmBack);
        r.s.confirm();
        assert_eq!(r.s.phase(), Phase::Countdown);
    }

    #[test]
    fn discard_asks_only_after_ten_seconds() {
        let r = rig();
        let dir = start(&r);
        assert_eq!(record(&dir).media.unwrap().export, Export::Pending);
        r.clock.advance(9_000);
        assert_eq!(r.s.elapsed_ms(), 9_000);
        assert_eq!(r.s.discard(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(!dir.exists());

        let dir = start(&r);
        r.clock.advance(42_000);
        assert_eq!(r.s.discard(), Ask::ConfirmDiscard);
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(dir.exists());
        r.s.confirm();
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(!dir.exists());
        assert_eq!(r.rec.discarded.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn paused_time_is_not_counted() {
        let r = rig();
        start(&r);
        r.clock.advance(4_000);
        r.s.pause();
        assert_eq!(r.s.phase(), Phase::Paused);
        r.clock.advance(60_000);
        assert_eq!(r.s.elapsed_ms(), 4_000);
        assert_eq!(r.s.discard(), Ask::None);
    }

    #[test]
    fn esc_rules_in_editor() {
        let r = rig();
        let (dir, init) = take(&r, 8_000);
        assert_eq!(
            init.trim,
            Trim {
                start_ms: 0,
                end_ms: 8_000
            }
        );
        assert!(!init.reopened);
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(!dir.exists());

        let (dir, _) = take(&r, 8_000);
        r.s.set_trim(Trim {
            start_ms: 1_000,
            end_ms: 8_000,
        });
        assert_eq!(r.s.esc(), Ask::EscAgain);
        assert_eq!(r.s.phase(), Phase::Editing);
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(!dir.exists());

        let (dir, init) = take(&r, 21_000);
        assert_eq!(r.s.esc(), Ask::EscAgain);
        assert_eq!(r.s.phase(), Phase::Editing);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let again = r.s.reopen_last().unwrap();
        assert!(again.reopened);
        assert_eq!(again.id, init.id);
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(dir.join("take.mov").exists());
        assert!(dir.join("video.mp4").exists());
    }

    #[test]
    fn source_lost_stops_and_keeps_take() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(5_000);
        r.s.on_event(RecorderEvent::SourceLost);
        assert_eq!(r.s.phase(), Phase::Editing);
        assert!(dir.join("take.mov").exists());
        assert!(r.s.editor_init().is_some());
    }

    #[test]
    fn recording_excludes_the_card() {
        let r = rig();
        start(&r);
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert!(opts
            .exclude_window_titles
            .contains(&crate::card::CARD_TITLE.to_string()));
    }

    #[test]
    fn recording_shows_the_screenshot_picker() {
        let r = rig();
        start(&r);
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert!(!opts
            .exclude_window_titles
            .contains(&crate::screenshot::OVERLAY_TITLE.to_string()));
    }

    #[test]
    fn mic_lost_keeps_recording_without_audio() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("default".into()))
            .unwrap();
        let dir = start(&r);
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert_eq!(opts.mic_device.as_deref(), Some("default"));
        assert_eq!(r.s.recording_mic(), Some(true));
        // Our controls and the card are never in the video; the ⌘⇧1 picker is.
        assert_eq!(
            opts.exclude_window_titles,
            vec![
                RECORDING_CONTROLS_TITLE.to_string(),
                crate::card::CARD_TITLE.to_string()
            ]
        );
        r.clock.advance(1_500);
        r.s.on_event(RecorderEvent::MicLost);
        // A new segment without the mic, and the recording goes on.
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 1);
        assert_eq!(r.s.phase(), Phase::Recording);
        assert_eq!(r.s.recording_mic(), Some(false));
        r.clock.advance(3_000);
        let init = r.s.stop().unwrap().editing();
        // The take holds the mic up to the unplug; the record says when it stopped.
        assert!(init.mic);
        let m = record(&dir).media.unwrap();
        assert_eq!(m.audio, Audio::Mic);
        assert_eq!(m.mic_stopped_ms, Some(1_500));
    }

    #[test]
    fn the_mic_mutes_and_unmutes_while_recording_and_the_meter_follows() {
        let r = rig();
        // No take: nothing to mute.
        assert!(r.s.toggle_mic().is_err());
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        start(&r);
        assert!(!r.s.recording_mic_muted());
        assert_eq!(r.s.metered_mic().as_deref(), Some("usb-1"));
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Muted);
        assert!(r.s.recording_mic_muted());
        // Muted: the meter closes; the take still has the mic.
        assert_eq!(r.s.metered_mic(), None);
        assert_eq!(r.s.recording_mic(), Some(true));
        // Paused: no meter, but it can be unmuted for the resume.
        r.s.pause();
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Unmuted);
        assert_eq!(r.s.metered_mic(), None);
        r.s.resume();
        assert_eq!(r.s.metered_mic().as_deref(), Some("usb-1"));
        assert_eq!(*r.rec.muted.lock().unwrap(), vec![true, false]);
        // Lost: the button turns it on again.
        r.s.on_event(RecorderEvent::MicLost);
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.metered_mic(), None);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        assert_eq!(r.s.recording_mic(), Some(true));
        assert!(!r.s.recording_mic_muted());
        r.s.stop().unwrap();
        assert!(!r.s.recording_mic_muted());
    }

    #[test]
    fn computer_audio_mutes_and_unmutes_while_recording() {
        let r = rig();
        // No take: nothing to mute.
        assert!(r.s.toggle_computer_audio().is_err());
        assert_eq!(r.s.recording_computer_audio(), None);
        // A take without computer audio turns it on instead.
        let plain = rig();
        start(&plain);
        assert_eq!(plain.s.recording_computer_audio(), Some(false));
        assert_eq!(plain.s.toggle_computer_audio().unwrap(), Pressed::On);
        assert_eq!(plain.s.recording_computer_audio(), Some(true));
        assert!(plain.rec.computer_muted.lock().unwrap().is_empty());
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings.update(|c| c.mic_device = Some("usb-1".into())).unwrap();
        start(&r);
        assert_eq!(r.s.recording_computer_audio(), Some(true));
        assert!(!r.s.recording_computer_audio_muted());
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::Muted);
        assert!(r.s.recording_computer_audio_muted());
        // The mic is its own: still unmuted and metered.
        assert!(!r.s.recording_mic_muted());
        assert_eq!(r.s.metered_mic().as_deref(), Some("usb-1"));
        // Paused: it can be unmuted for the resume.
        r.s.pause();
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::Unmuted);
        r.s.resume();
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::Muted);
        assert_eq!(*r.rec.computer_muted.lock().unwrap(), vec![true, false, true]);
        assert!(r.rec.muted.lock().unwrap().is_empty());
        r.s.stop().unwrap();
        assert!(!r.s.recording_computer_audio_muted());
        assert_eq!(r.s.recording_computer_audio(), None);
    }

    #[test]
    fn the_mic_levels_follow_the_take_clock_and_are_saved_for_the_editor() {
        let r = rig();
        r.settings.update(|c| c.mic_device = Some("usb-1".into())).unwrap();
        let dir = start(&r);
        r.s.note_level(-33.0);
        r.clock.advance(100);
        r.s.note_level(-6.0);
        // Muted: not kept.
        r.s.toggle_mic().unwrap();
        r.clock.advance(100);
        r.s.note_level(-6.0);
        r.s.toggle_mic().unwrap();
        // Paused: not kept, and the take's clock stands still.
        r.s.pause();
        r.clock.advance(5_000);
        r.s.note_level(-6.0);
        r.s.resume();
        r.clock.advance(100);
        r.s.note_level(-60.0 + 54.0 * 0.2);
        r.s.stop().unwrap();
        let levels = std::fs::read(dir.join(LEVELS_FILE)).unwrap();
        // -33 dB is half way up the waveform's -60…-6 dB; speech no longer fills it.
        assert_eq!(levels, vec![128, 0, 255, 0, 0, 0, 51]);
    }

    #[test]
    fn a_take_without_the_mic_has_no_levels() {
        let r = rig();
        let dir = start(&r);
        r.s.note_level(-6.0);
        r.s.stop().unwrap();
        assert!(!dir.join(LEVELS_FILE).exists());
    }

    #[test]
    fn a_take_without_the_mic_turns_it_on() {
        let r = rig();
        start(&r);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["default".to_string()]);
        assert_eq!(r.s.metered_mic().as_deref(), Some("default"));
        assert!(r.rec.muted.lock().unwrap().is_empty());
    }

    #[test]
    fn an_off_mic_turns_on_then_mutes_and_unmutes() {
        let r = rig();
        r.settings
            .update(|c| c.last_mic_device = Some("usb-1".into()))
            .unwrap();
        let dir = start(&r);
        assert_eq!(r.s.recording_mic(), Some(false));
        r.clock.advance(2_000);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["usb-1".to_string()]);
        assert_eq!(r.s.recording_mic(), Some(true));
        assert_eq!(r.s.metered_mic().as_deref(), Some("usb-1"));
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Muted);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Unmuted);
        assert_eq!(*r.rec.muted.lock().unwrap(), vec![true, false]);
        let init = r.s.stop().unwrap().editing();
        assert!(init.mic);
        let m = record(&dir).media.unwrap();
        assert_eq!((m.audio, m.mic_started_ms), (Audio::Mic, Some(2_000)));
        // The settings are untouched.
        assert_eq!(r.settings.get().mic_device, None);
    }

    #[test]
    fn an_off_computer_audio_turns_on_beside_the_mic() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        let dir = start(&r);
        r.clock.advance(4_000);
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        assert_eq!(r.rec.added_computer.load(Ordering::SeqCst), 1);
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::Muted);
        assert_eq!(*r.rec.computer_muted.lock().unwrap(), vec![true]);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!(m.audio, Audio::Both);
        assert_eq!(m.computer_started_ms, Some(4_000));
        assert_eq!(m.mic_started_ms, None);
        assert!(!r.settings.get().computer_audio);
    }

    #[test]
    fn a_failed_turn_on_leaves_the_source_off_and_the_take_going() {
        let r = rig();
        let dir = start(&r);
        *r.rec.fail_add.lock().unwrap() = Some("no such device".into());
        assert!(r.s.toggle_mic().is_err());
        assert!(r.s.toggle_computer_audio().is_err());
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.recording_computer_audio(), Some(false));
        assert_eq!(r.s.phase(), Phase::Recording);
        // Not stuck opening: a press once the device is back works.
        *r.rec.fail_add.lock().unwrap() = None;
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!(m.audio, Audio::Computer);
        assert_eq!((m.mic_started_ms, m.computer_started_ms), (None, Some(0)));
    }

    #[test]
    fn a_take_whose_turn_ons_failed_has_no_audio() {
        let r = rig();
        let dir = start(&r);
        *r.rec.fail_add.lock().unwrap() = Some("no such device".into());
        assert!(r.s.toggle_mic().is_err());
        assert!(r.s.toggle_computer_audio().is_err());
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!(m.audio, Audio::None);
        assert_eq!((m.mic_started_ms, m.computer_started_ms), (None, None));
    }

    #[test]
    fn a_lost_mic_turns_on_again_and_is_lost_again() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("default".into()))
            .unwrap();
        let dir = start(&r);
        r.clock.advance(1_000);
        r.s.on_event(RecorderEvent::MicLost);
        r.clock.advance(1_000);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["default".to_string()]);
        assert_eq!(r.s.recording_mic(), Some(true));
        r.clock.advance(1_000);
        r.s.on_event(RecorderEvent::MicLost);
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 2);
        assert_eq!(r.s.recording_mic(), Some(false));
        // An ordinary loss (unplugged) says nothing in the pill.
        assert_eq!(r.s.audio_note(), None);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!((m.mic_started_ms, m.mic_stopped_ms), (None, Some(3_000)));
    }

    #[test]
    fn an_unasked_mic_asks_and_turns_on_once_allowed() {
        let r = rig();
        *r.rec.mic.lock().unwrap() = Some(Permission::NotAsked);
        start(&r);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Asking);
        // A second press asks once.
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Asking);
        assert_eq!(r.rec.requested.load(Ordering::SeqCst), 1);
        r.s.tick();
        assert_eq!(r.s.recording_mic(), Some(false));
        *r.rec.mic.lock().unwrap() = Some(Permission::Allowed);
        r.s.tick();
        assert_eq!(r.s.recording_mic(), Some(true));
        assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["default".to_string()]);
    }

    #[test]
    fn a_denied_answer_leaves_the_mic_off_with_its_note() {
        let r = rig();
        *r.rec.mic.lock().unwrap() = Some(Permission::NotAsked);
        start(&r);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Asking);
        *r.rec.mic.lock().unwrap() = Some(Permission::Denied);
        r.s.tick();
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.audio_note(), Some(AudioNote::MicDenied));
        assert!(r.rec.added_mic.lock().unwrap().is_empty());
        r.clock.advance(AUDIO_NOTE_MS);
        assert_eq!(r.s.audio_note(), None);
    }

    #[test]
    fn a_denied_mic_says_so_and_asks_nothing() {
        let r = rig();
        *r.rec.mic.lock().unwrap() = Some(Permission::Denied);
        start(&r);
        assert!(r.s.toggle_mic().is_err());
        assert_eq!(r.s.audio_note(), Some(AudioNote::MicDenied));
        assert_eq!(r.rec.requested.load(Ordering::SeqCst), 0);
        assert!(r.rec.added_mic.lock().unwrap().is_empty());
    }

    #[test]
    fn a_failed_turn_on_shows_its_note_for_four_seconds() {
        let r = rig();
        start(&r);
        assert_eq!(r.s.audio_note(), None);
        *r.rec.fail_add.lock().unwrap() = Some("no device".into());
        assert!(r.s.toggle_mic().is_err());
        assert_eq!(r.s.audio_note(), Some(AudioNote::MicFailed));
        r.clock.advance(3_999);
        assert_eq!(r.s.audio_note(), Some(AudioNote::MicFailed));
        r.clock.advance(1);
        assert_eq!(r.s.audio_note(), None);
        assert!(r.s.toggle_computer_audio().is_err());
        assert_eq!(r.s.audio_note(), Some(AudioNote::ComputerFailed));
        assert_eq!(r.s.recording_mic(), Some(false));
        r.s.stop().unwrap();
        assert_eq!(r.s.audio_note(), None);
    }

    #[test]
    fn computer_audio_the_resume_couldnt_start_is_off_again() {
        let r = rig();
        start(&r);
        r.s.pause();
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        assert_eq!(r.s.recording_computer_audio(), Some(true));
        r.s.resume();
        r.s.on_event(RecorderEvent::ComputerAudioLost);
        assert_eq!(r.s.recording_computer_audio(), Some(false));
        assert_eq!(r.s.audio_note(), Some(AudioNote::ComputerFailed));
        // Pressed again, it is turned on again.
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        assert_eq!(r.rec.added_computer.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_mic_the_resume_couldnt_start_is_off_with_its_note() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(3_000);
        r.s.pause();
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        r.s.resume();
        r.s.on_event(RecorderEvent::MicTurnOnUndone);
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.audio_note(), Some(AudioNote::MicFailed));
        // The recorder dropped it already.
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 0);
        // The take never had it: a real turn-on later dates it from then, not from the pause.
        r.clock.advance(2_000);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!((m.mic_started_ms, m.mic_stopped_ms), (Some(5_000), None));
    }

    #[test]
    fn a_mic_the_take_had_before_an_undone_turn_on_keeps_its_dates() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(1_000);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        r.clock.advance(1_000);
        r.s.on_event(RecorderEvent::MicLost);
        r.clock.advance(1_000);
        r.s.pause();
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        r.s.resume();
        r.s.on_event(RecorderEvent::MicTurnOnUndone);
        assert_eq!(r.s.recording_mic(), Some(false));
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!((m.mic_started_ms, m.mic_stopped_ms), (Some(1_000), Some(2_000)));
    }

    #[test]
    fn computer_audio_the_resume_couldnt_start_was_never_on() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(3_000);
        r.s.pause();
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        r.s.resume();
        r.s.on_event(RecorderEvent::ComputerAudioLost);
        r.clock.advance(2_000);
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        r.s.stop().unwrap();
        assert_eq!(record(&dir).media.unwrap().computer_started_ms, Some(5_000));
    }

    #[test]
    fn a_turn_on_a_restart_overtook_is_undone_on_the_new_take() {
        let r = rig();
        start(&r);
        // The add reaches the recorder after the Restart's new take started.
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        assert_eq!(r.s.restart(), Ask::None);
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 1);
        assert_eq!(r.s.recording_mic(), Some(false));
        let (t, go) = press_held(&r, RecSession::toggle_computer_audio);
        assert_eq!(r.s.restart(), Ask::None);
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        assert_eq!(*r.rec.computer_muted.lock().unwrap(), vec![true]);
        assert_eq!(r.s.recording_computer_audio(), Some(false));
        // Turned on in the new take itself, it isn't left muted.
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        assert_eq!(*r.rec.computer_muted.lock().unwrap(), vec![true, false]);
        assert!(!r.s.recording_computer_audio_muted());
    }

    #[test]
    fn a_turn_on_a_restart_overtook_stays_when_the_new_take_has_the_source() {
        let r = rig();
        start(&r);
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        r.settings
            .update(|c| c.mic_device = Some("default".into()))
            .unwrap();
        assert_eq!(r.s.restart(), Ask::None);
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 0);
        assert_eq!(r.s.recording_mic(), Some(true));
        let r = rig();
        start(&r);
        let (t, go) = press_held(&r, RecSession::toggle_computer_audio);
        r.settings.update(|c| c.computer_audio = true).unwrap();
        assert_eq!(r.s.restart(), Ask::None);
        assert_eq!(r.s.recording_computer_audio(), Some(true));
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        assert!(r.rec.computer_muted.lock().unwrap().is_empty());
        assert_eq!(r.s.recording_computer_audio(), Some(true));
    }

    #[test]
    fn restart_keeps_a_source_turned_on_mid_take() {
        let r = rig();
        r.settings
            .update(|c| c.last_mic_device = Some("usb-1".into()))
            .unwrap();
        start(&r);
        r.s.toggle_mic().unwrap();
        r.s.toggle_computer_audio().unwrap();
        r.clock.advance(3_000);
        assert_eq!(r.s.restart(), Ask::None);
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert_eq!(
            (opts.mic_device.as_deref(), opts.computer_audio),
            (Some("usb-1"), true)
        );
        r.s.discard();
        start(&r);
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert_eq!((opts.mic_device, opts.computer_audio), (None, false));
    }

    #[test]
    fn a_second_restart_still_keeps_the_source() {
        let r = rig();
        r.settings
            .update(|c| c.last_mic_device = Some("usb-1".into()))
            .unwrap();
        start(&r);
        r.s.toggle_mic().unwrap();
        for _ in 0..2 {
            r.clock.advance(3_000);
            assert_eq!(r.s.restart(), Ask::None);
            assert_eq!(r.s.recording_mic(), Some(true));
        }
        let opts = r.rec.opts.lock().unwrap().clone().unwrap();
        assert_eq!(opts.mic_device.as_deref(), Some("usb-1"));
        assert!(!opts.computer_audio);
        // A next take follows the settings.
        r.s.discard();
        start(&r);
        assert_eq!(r.s.recording_mic(), Some(false));
    }

    #[test]
    fn restart_without_the_device_any_more_records_without_it() {
        let r = rig();
        start(&r);
        r.s.toggle_mic().unwrap();
        r.s.toggle_computer_audio().unwrap();
        *r.rec.opened.lock().unwrap() = Some(Opened {
            mic: false,
            computer: true,
        });
        r.clock.advance(3_000);
        assert_eq!(r.s.restart(), Ask::None);
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.recording_computer_audio(), Some(true));
    }

    #[test]
    fn a_take_without_sound_exports_silent() {
        let r = rig();
        take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_audio.lock().unwrap().clone(),
            Some(ExportAudio::Silent)
        );
    }

    /// Holds the recorder's next turn-on; a press runs on its own thread. Returns the thread
    /// and the sender that lets the turn-on finish.
    fn press_held(
        r: &Rig,
        press: fn(&RecSession) -> anyhow::Result<Pressed>,
    ) -> (std::thread::JoinHandle<anyhow::Result<Pressed>>, mpsc::Sender<()>) {
        let (entered_tx, entered) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        *r.rec.add_gate.lock().unwrap() = Some((entered_tx, go_rx));
        let s = r.s.clone();
        let t = std::thread::spawn(move || press(&s));
        entered.recv().unwrap();
        (t, go)
    }

    /// Starts `press` on another thread and waits until the recorder is muting (`mute_gate`);
    /// returns the press and the sender that lets the mute finish.
    fn mute_held(
        r: &Rig,
        press: fn(&RecSession) -> anyhow::Result<Pressed>,
    ) -> (std::thread::JoinHandle<anyhow::Result<Pressed>>, mpsc::Sender<()>) {
        let (entered_tx, entered) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        *r.rec.mute_gate.lock().unwrap() = Some((entered_tx, go_rx));
        let s = r.s.clone();
        let t = std::thread::spawn(move || press(&s));
        entered.recv().unwrap();
        (t, go)
    }

    #[test]
    fn the_session_is_not_held_while_a_source_mutes() {
        let r = rig();
        r.settings
            .update(|c| {
                c.mic_device = Some("usb-1".into());
                c.computer_audio = true;
            })
            .unwrap();
        start(&r);
        let (t, go) = mute_held(&r, RecSession::toggle_mic);
        // The state says muted at once, and reads don't wait on the recorder.
        assert!(r.s.recording_mic_muted());
        let _ = r.s.elapsed_ms();
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap().unwrap(), Pressed::Muted);
        assert!(r.s.recording_mic_muted());
        let (t, go) = mute_held(&r, RecSession::toggle_computer_audio);
        assert!(r.s.recording_computer_audio_muted());
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap().unwrap(), Pressed::Muted);
        assert_eq!(*r.rec.muted.lock().unwrap(), vec![true]);
        assert_eq!(*r.rec.computer_muted.lock().unwrap(), vec![true]);
    }

    #[test]
    fn a_stop_says_it_is_stopping_until_it_is_done() {
        let r = rig();
        let mut rx = r.s.subscribe_stopping();
        start(&r);
        assert!(!*rx.borrow_and_update());
        r.s.stop().unwrap();
        // It went true, then false again.
        assert!(rx.has_changed().unwrap());
        assert!(!*rx.borrow_and_update());
        // A failed stop ends it too.
        r.s.done(Format::Mp4).ok();
        start(&r);
        *r.rec.fail_stop.lock().unwrap() = Some("no".into());
        assert!(r.s.stop().is_err());
        assert!(!*rx.borrow());
    }

    #[test]
    fn a_mute_the_recorder_refuses_is_undone() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        start(&r);
        *r.rec.fail_mute.lock().unwrap() = Some("no".into());
        assert!(r.s.toggle_mic().is_err());
        assert!(!r.s.recording_mic_muted());
    }

    #[test]
    fn presses_in_a_row_reach_the_recorder_in_order() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        start(&r);
        let (first, go) = mute_held(&r, RecSession::toggle_mic);
        let s = r.s.clone();
        let second = std::thread::spawn(move || s.toggle_mic());
        // The second waits for the first, so the recorder ends as the session says.
        std::thread::sleep(Duration::from_millis(50));
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap().unwrap(), Pressed::Muted);
        assert_eq!(second.join().unwrap().unwrap(), Pressed::Unmuted);
        assert_eq!(*r.rec.muted.lock().unwrap(), vec![true, false]);
        assert!(!r.s.recording_mic_muted());
    }

    #[test]
    fn the_session_is_not_held_while_a_source_opens() {
        let r = rig();
        start(&r);
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        // State reads don't wait on the device.
        assert_eq!(r.s.recording_mic(), Some(false));
        // A second press does nothing.
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Opening);
        // Computer audio is its own source.
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap().unwrap(), Pressed::On);
        assert_eq!(r.rec.added_mic.lock().unwrap().len(), 1);
        assert_eq!(r.s.recording_mic(), Some(true));
    }

    #[test]
    fn a_take_that_ended_while_a_source_opened_is_left_alone() {
        let r = rig();
        let dir = start(&r);
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        r.s.discard();
        assert_eq!(r.s.phase(), Phase::Idle);
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        assert!(!dir.exists());
        assert_eq!(r.s.phase(), Phase::Idle);
        assert_eq!(r.s.recording_mic(), None);
    }


    #[test]
    fn a_mic_lost_while_it_opens_is_lost_once_it_is_on() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(1_000);
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        r.clock.advance(500);
        r.s.on_event(RecorderEvent::MicLost);
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap().unwrap(), Pressed::On);
        // The pill shows it off, the recorder went on without it.
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.metered_mic(), None);
        assert_eq!(r.rec.dropped_mic.load(Ordering::SeqCst), 1);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!((m.mic_started_ms, m.mic_stopped_ms), (Some(1_000), Some(1_500)));
    }

    #[test]
    fn a_stop_that_wins_over_a_turn_on_still_dates_the_source() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(2_000);
        let (t, go) = press_held(&r, RecSession::toggle_mic);
        r.clock.advance(1_000);
        r.s.stop().unwrap();
        go.send(()).unwrap();
        assert!(t.join().unwrap().is_err());
        let m = record(&dir).media.unwrap();
        assert_eq!((m.audio, m.mic_started_ms), (Audio::Mic, Some(2_000)));
    }
    #[test]
    fn turning_on_while_paused_counts_from_the_pause() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(3_000);
        r.s.pause();
        r.clock.advance(5_000);
        assert_eq!(r.s.toggle_computer_audio().unwrap(), Pressed::On);
        r.s.resume();
        r.s.stop().unwrap();
        assert_eq!(record(&dir).media.unwrap().computer_started_ms, Some(3_000));
    }

    #[test]
    fn what_did_not_open_at_start_is_off() {
        let r = rig();
        r.settings
            .update(|c| {
                c.mic_device = Some("usb-1".into());
                c.computer_audio = true;
            })
            .unwrap();
        *r.rec.opened.lock().unwrap() = Some(Opened {
            mic: false,
            computer: false,
        });
        let dir = start(&r);
        assert_eq!(r.s.recording_mic(), Some(false));
        assert_eq!(r.s.recording_computer_audio(), Some(false));
        assert_eq!(r.s.metered_mic(), None);
        assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
        assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["usb-1".to_string()]);
        r.s.stop().unwrap();
        let m = record(&dir).media.unwrap();
        assert_eq!(m.mic_stopped_ms, None);
    }

    #[test]
    fn mic_lost_that_cannot_go_on_stops_and_keeps_the_take() {
        let r = rig();
        r.settings
            .update(|c| c.mic_device = Some("default".into()))
            .unwrap();
        let dir = start(&r);
        *r.rec.fail_drop_mic.lock().unwrap() = Some("the stream won't start".into());
        r.clock.advance(2_000);
        r.s.on_event(RecorderEvent::MicLost);
        assert_eq!(r.s.phase(), Phase::Editing);
        assert!(dir.join("take.mov").exists());
        assert_eq!(record(&dir).media.unwrap().mic_stopped_ms, Some(2_000));
    }

    #[test]
    fn denied_mic_records_without_it() {
        for perm in [Permission::Denied, Permission::NotAsked] {
            let r = rig();
            r.settings
                .update(|c| c.mic_device = Some("default".into()))
                .unwrap();
            *r.rec.mic.lock().unwrap() = Some(perm);
            let dir = start(&r);
            let opts = r.rec.opts.lock().unwrap().clone().unwrap();
            assert_eq!(opts.mic_device, None, "{perm:?}");
            assert_eq!(r.s.recording_mic(), Some(false));
            r.clock.advance(3_000);
            let init = r.s.stop().unwrap().editing();
            assert!(!init.mic);
            assert_eq!(record(&dir).media.unwrap().audio, Audio::None);
            // The setting stays on, for when the permission is given.
            assert!(r.settings.get().mic_device.is_some());
        }
    }

    #[test]
    fn a_failed_stop_is_never_silent() {
        let r = rig();
        let ends = r.s.export_ends();
        let dir = start(&r);
        *r.rec.fail_stop.lock().unwrap() = Some("joining failed".into());
        r.clock.advance(5_000);
        r.s.on_event(RecorderEvent::SourceLost);
        assert_eq!(r.s.phase(), Phase::Idle);
        // The end carries the toast (the session has no notifier): the UI shows it once.
        let job = ends.try_recv().unwrap().job.unwrap();
        let note = job.note.clone().unwrap();
        assert_eq!(note.0, failure_title());
        assert!(note.1.contains("joining failed"), "{}", note.1);
        assert!(matches!(job.export, Export::Failed { .. }));
        assert_eq!(job.dir, dir);
        assert_eq!(job.display, Some(1));
        assert!(matches!(
            record(&dir).media.unwrap().export,
            Export::Failed { .. }
        ));
    }

    #[test]
    fn low_disk_warns_then_stops() {
        let r = rig();
        let dir = start(&r);
        r.s.tick();
        assert!(!r.s.disk_warning());
        r.disk.0.store(1_500_000_000, Ordering::SeqCst);
        r.s.tick();
        assert!(r.s.disk_warning());
        assert_eq!(r.s.phase(), Phase::Recording);
        r.disk.0.store(400_000_000, Ordering::SeqCst);
        r.s.tick();
        assert_eq!(r.s.phase(), Phase::Editing);
        assert!(dir.join("take.mov").exists());
    }

    /// The pill's time froze for seconds: each tap frame was converted and written with the
    /// session held, so the ticker waited on it.
    #[test]
    fn a_tap_frame_is_written_without_holding_the_session() {
        let r = rig();
        let dir = start(&r);
        // A big frame: converting and writing it takes a while.
        let big = frame(0, 2400, 1600, &[]);
        let s = r.s.clone();
        let writing = std::thread::spawn(move || {
            let t = Instant::now();
            s.on_event(RecorderEvent::Frame(big));
            t.elapsed()
        });
        let mut worst = Duration::ZERO;
        while !writing.is_finished() {
            let t = Instant::now();
            let _ = r.s.elapsed_ms();
            worst = worst.max(t.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        let took = writing.join().unwrap();
        assert!(took > Duration::from_millis(40), "the frame was too quick to tell: {took:?}");
        assert!(worst < took / 4, "the session waited {worst:?} on a frame that took {took:?}");
        let jpgs = std::fs::read_dir(dir.join("tap"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "jpg"))
            .count();
        assert_eq!(jpgs, 1);
    }

    #[test]
    fn done_exports_in_background_and_sets_latest() {
        let r = rig();
        let (open, gate) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate);
        r.rec.duration_ms.store(1_000, Ordering::SeqCst);
        let dir = start(&r);
        r.s.on_event(RecorderEvent::Bounds {
            rect: Rect {
                x: 100.,
                y: 100.,
                w: 32.,
                h: 20.,
            },
            scale: 2.0,
        });
        for i in 0..10u64 {
            let x = i as u32 * 4;
            r.s.on_event(RecorderEvent::Frame(frame(
                i * 100,
                64,
                40,
                &[(x, 0, 8, 8)],
            )));
        }
        r.clock.advance(500);
        r.s.on_event(RecorderEvent::Click {
            at: Point { x: 110., y: 105. },
            t_ms: 500,
        });
        r.clock.advance(500);
        r.s.stop().unwrap();
        let id = r.s.done(Format::Mp4).unwrap();
        assert_eq!(r.s.phase(), Phase::Idle);
        let ids: Vec<JobId> = r.s.exports().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![id]);
        assert_eq!(record(&dir).media.unwrap().export, Export::Pending);
        // Agents see it at once, as still being saved.
        let pending = r.latest.get().unwrap();
        assert_eq!(pending.path.parent(), Some(dir.as_path()));
        assert_eq!(pending.media.unwrap().export, Export::Pending);
        open.send(()).unwrap();
        r.s.wait_export();
        assert!(r.s.exports().is_empty());
        let rec = record(&dir);
        let media = rec.media.clone().unwrap();
        assert_eq!(media.export, Export::Ready);
        assert_eq!(
            media.clicks,
            vec![Click {
                t_ms: 500,
                x: 20,
                y: 10
            }]
        );
        assert_eq!(rec.path, dir.join("video.mp4"));
        assert!(dir.join("contact.jpg").exists());
        // events.json has the clicks and the motion the export found.
        let ev = events::read_events(&dir).unwrap();
        assert_eq!(ev.clicks, media.clicks);
        assert!(!media.motion.is_empty());
        assert_eq!(ev.motion, media.motion);
        assert_eq!(r.latest.get(), Some(rec));
        // The take was copied at the stop, ready to paste; Done copies and saves the export.
        assert_eq!(
            *r.deliver.clipboard.lock().unwrap(),
            vec![dir.join("take.mov"), dir.join("video.mp4")]
        );
        // Clipboard history keeps one entry, the export: the take's copy was transient.
        assert_eq!(*r.deliver.remembered.lock().unwrap(), vec![dir.join("video.mp4")]);
        assert_eq!(*r.deliver.folder.lock().unwrap(), vec![dir.join("video.mp4")]);
    }

    /// The recorder's first frame came 300 ms after `record()` and clicks reach the session
    /// late (queued behind tap frames): a click keeps the take time it was stamped with, on
    /// the video's clock, not when the session got it or the session's own clock.
    #[test]
    fn clicks_keep_the_video_time_they_were_stamped_with() {
        let r = rig();
        let dir = start(&r);
        r.s.on_event(RecorderEvent::Bounds {
            rect: Rect {
                x: 0.,
                y: 0.,
                w: 100.,
                h: 100.,
            },
            scale: 1.0,
        });
        r.clock.advance(2_820);
        r.s.on_event(RecorderEvent::Click {
            at: Point { x: 10., y: 20. },
            t_ms: 2_020,
        });
        // Stamped just before a pause, handled after it: still a click.
        r.clock.advance(1_000);
        r.s.pause();
        r.s.on_event(RecorderEvent::Click {
            at: Point { x: 30., y: 40. },
            t_ms: 2_990,
        });
        r.s.resume();
        r.rec.duration_ms.store(5_000, Ordering::SeqCst);
        r.s.stop().unwrap();
        let want = vec![
            Click {
                t_ms: 2_020,
                x: 10,
                y: 20,
            },
            Click {
                t_ms: 2_990,
                x: 30,
                y: 40,
            },
        ];
        assert_eq!(record(&dir).media.unwrap().clicks, want);
        assert_eq!(events::read_events(&dir).unwrap().clicks, want);
    }

    /// A long recording, or a slow export, still counts as just captured once it is ready,
    /// and again after a re-export.
    #[test]
    fn latest_is_stamped_when_the_export_ends() {
        let r = rig();
        let (dir, _) = take(&r, 5_000);
        // The take began two hours ago.
        if let Some(t) = r.s.lock().take.as_mut() {
            t.record.captured_at = Utc::now() - chrono::Duration::hours(2);
        }
        let before = Utc::now();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let latest = r.latest.get().unwrap();
        assert!(latest.captured_at >= before);
        assert_eq!(record(&dir).captured_at, latest.captured_at);
        // Reopened and exported again, two hours later.
        let mut rec = record(&dir);
        rec.captured_at = Utc::now() - chrono::Duration::hours(2);
        r.s.write_record(&dir, &rec);
        r.s.reopen_last().unwrap();
        let before = Utc::now();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(r.latest.get().unwrap().captured_at >= before);
    }

    #[test]
    fn failed_export_keeps_take_and_reopens() {
        let r = rig();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            record(&dir).media.unwrap().export,
            Export::Failed {
                reason: "disk full".into()
            }
        );
        assert!(dir.join("take.mov").exists());
        // Agents are told it failed.
        let latest = r.latest.get().unwrap();
        assert_eq!(latest.path.parent(), Some(dir.as_path()));
        assert_eq!(
            latest.media.unwrap().export,
            Export::Failed {
                reason: "disk full".into()
            }
        );
        assert!(r.deliver.folder.lock().unwrap().is_empty());
        let init = r.s.reopen_last().unwrap();
        assert!(init.reopened);
        assert_eq!(init.take, dir.join("take.mov"));
        assert_eq!(r.s.phase(), Phase::Editing);
    }

    #[test]
    fn set_muted_needs_both_sidecars() {
        let r = rig();
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        let (dir, _) = take(&r, 5_000);
        let m = Muted {
            mic: true,
            computer: false,
        };
        assert!(r.s.set_muted(m).is_err());
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        assert_eq!(r.s.set_muted(m).unwrap(), m);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_audio.lock().unwrap().clone(),
            Some(ExportAudio::Only(dir.join("computer.m4a")))
        );
        assert_eq!(record(&dir).media.unwrap().muted, m);
    }

    /// A take with both sources and both sidecars beside it, in the editor.
    fn both_sources_take(r: &Rig) -> PathBuf {
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        let (dir, _) = take(r, 5_000);
        assert_eq!(record(&dir).media.unwrap().audio, Audio::Both);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        dir
    }

    /// A muted take whose export fails: the clipboard (holding the untrimmed take since Stop,
    /// with every sound in it) gives the take up; the failure is said as ever.
    #[test]
    fn a_muted_takes_failed_export_takes_it_off_the_clipboard() {
        let r = rig();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let dir = both_sources_take(&r);
        assert_eq!(
            *r.deliver.clipboard.lock().unwrap(),
            vec![dir.join("take.mov")]
        );
        r.s.set_muted(Muted {
            mic: true,
            computer: false,
        })
        .unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            *r.deliver.cleared.lock().unwrap(),
            vec![dir.join("take.mov")]
        );
        assert_eq!(
            record(&dir).media.unwrap().export,
            Export::Failed {
                reason: "disk full".into()
            }
        );
    }

    /// The export worked but couldn't be copied: the clipboard still holds the take, so a
    /// muted take gives it up there too.
    #[test]
    fn a_muted_takes_failed_copy_takes_it_off_the_clipboard() {
        let r = rig();
        let dir = both_sources_take(&r);
        r.s.set_muted(Muted {
            mic: false,
            computer: true,
        })
        .unwrap();
        r.deliver.fail_copy.store(true, Ordering::SeqCst);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            *r.deliver.cleared.lock().unwrap(),
            vec![dir.join("take.mov")]
        );
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
    }

    /// A cancelled export counts as failed: a muted take gives the clipboard's take up too.
    #[test]
    fn a_muted_takes_cancelled_export_takes_it_off_the_clipboard() {
        let r = rig();
        let (open, gate) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate);
        let dir = both_sources_take(&r);
        r.s.set_muted(Muted {
            mic: true,
            computer: false,
        })
        .unwrap();
        let id = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(id);
        assert_eq!(
            *r.deliver.cleared.lock().unwrap(),
            vec![dir.join("take.mov")]
        );
        open.send(()).unwrap();
        r.s.wait_export();
        // Once: the late result is dropped.
        assert_eq!(r.deliver.cleared.lock().unwrap().len(), 1);
    }

    /// A mute of a source the take never had is a stray (as the agent is told): the clipboard
    /// keeps the take.
    #[test]
    fn a_stray_mute_keeps_the_clipboard() {
        let r = rig();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        let (dir, _) = take(&r, 5_000);
        assert_eq!(record(&dir).media.unwrap().audio, Audio::Mic);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        r.s.set_muted(Muted {
            mic: false,
            computer: true,
        })
        .unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(r.deliver.cleared.lock().unwrap().is_empty());
    }

    /// Nothing muted: a failed export leaves the clipboard's take, as before.
    #[test]
    fn an_unmuted_takes_failed_export_keeps_the_clipboard() {
        let r = rig();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(r.deliver.cleared.lock().unwrap().is_empty());
        assert_eq!(
            *r.deliver.clipboard.lock().unwrap(),
            vec![dir.join("take.mov")]
        );
    }

    /// A take reopened after a failed export keeps its saved mute: the next Done exports
    /// without that source, and the editor opens showing it.
    #[test]
    fn a_reopened_take_exports_with_its_saved_mute() {
        let r = rig();
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        let m = Muted {
            mic: false,
            computer: true,
        };
        r.s.set_muted(m).unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        *r.rec.fail_export.lock().unwrap() = None;
        *r.rec.exported_audio.lock().unwrap() = None;
        let init = r.s.reopen_last().unwrap();
        assert_eq!(init.muted, m);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_audio.lock().unwrap().clone(),
            Some(ExportAudio::Only(dir.join("mic.m4a")))
        );
    }

    #[test]
    fn set_muted_is_refused_with_only_one_sidecar() {
        let r = rig();
        let (dir, _) = take(&r, 5_000);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        assert!(r
            .s
            .set_muted(Muted {
                mic: true,
                computer: false
            })
            .is_err());
        assert_eq!(record(&dir).media.unwrap().muted, Muted::default());
    }

    /// Changing a mute answers an open "Esc again?" as a trim does.
    #[test]
    fn set_muted_clears_a_pending_ask() {
        let r = rig();
        let (dir, _) = take(&r, 20_000);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        assert_eq!(r.s.esc(), Ask::EscAgain);
        r.s.set_muted(Muted {
            mic: true,
            computer: false,
        })
        .unwrap();
        // The second Esc asks again instead of discarding.
        assert_eq!(r.s.esc(), Ask::EscAgain);
        assert_eq!(r.s.phase(), Phase::Editing);
    }

    /// A second Esc counts only within [`ESC_AGAIN_MS`], as in the screenshot editor: a late
    /// one asks again instead of discarding.
    #[test]
    fn esc_again_expires() {
        let r = rig();
        let (dir, _) = take(&r, 20_000);
        assert_eq!(r.s.esc(), Ask::EscAgain);
        r.clock.advance(ESC_AGAIN_MS);
        assert_eq!(r.s.esc(), Ask::EscAgain);
        assert_eq!(r.s.phase(), Phase::Editing);
        r.clock.advance(ESC_AGAIN_MS - 1);
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(!dir.exists());
    }

    /// A kept sidecar that has gone missing by Done is a failed export, not a panic.
    #[test]
    fn a_missing_kept_sidecar_fails_the_export() {
        let r = rig();
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
        let (dir, _) = take(&r, 5_000);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        r.s.set_muted(Muted {
            mic: true,
            computer: false,
        })
        .unwrap();
        std::fs::remove_file(dir.join("computer.m4a")).unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let Export::Failed { reason } = record(&dir).media.unwrap().export else {
            panic!("the export should have failed");
        };
        assert!(reason.contains("computer"), "{reason}");
        assert!(dir.join("take.mov").exists());
    }

    #[test]
    fn set_muted_is_refused_when_not_editing() {
        let r = rig();
        assert!(r.s.set_muted(Muted::default()).is_err());
        let (dir, _) = take(&r, 5_000);
        std::fs::write(dir.join("mic.m4a"), b"x").unwrap();
        std::fs::write(dir.join("computer.m4a"), b"x").unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(r.s.set_muted(Muted::default()).is_err());
    }

    #[test]
    fn editor_init_uses_the_takes_real_path() {
        let r = rig();
        r.rec.mp4.store(true, Ordering::SeqCst);
        let (dir, init) = take(&r, 5_000);
        assert_eq!(init.take, dir.join("take.mp4"));
        let rec = record(&dir);
        assert_eq!(rec.path, dir.join("take.mp4"));
        assert_eq!(rec.mime, "video/mp4");
    }

    #[test]
    fn webm_recorder_exports_video_webm() {
        let r = rig();
        r.rec.webm.store(true, Ordering::SeqCst);
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_from.lock().unwrap().clone(),
            Some(dir.join("take.webm"))
        );
        let rec = record(&dir);
        assert_eq!(rec.path, dir.join("video.webm"));
        assert_eq!(rec.mime, "video/webm");
        assert!(!dir.join("video.mp4").exists());
    }

    #[test]
    fn unseen_clicks_are_recorded_in_the_media() {
        let r = rig();
        r.rec.unseen.store(true, Ordering::SeqCst);
        let (dir, _) = take(&r, 5_000);
        assert!(record(&dir).media.unwrap().clicks_unseen);
    }

    #[test]
    fn export_reads_the_mp4_take() {
        let r = rig();
        r.rec.mp4.store(true, Ordering::SeqCst);
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_from.lock().unwrap().clone(),
            Some(dir.join("take.mp4"))
        );
    }

    #[test]
    fn reopen_finds_an_mp4_take() {
        let r = rig();
        r.rec.mp4.store(true, Ordering::SeqCst);
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let init = r.s.reopen_last().unwrap();
        assert_eq!(init.take, dir.join("take.mp4"));
    }

    #[test]
    fn try_again_reexports_with_the_last_choice() {
        let r = rig();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(matches!(
            record(&dir).media.unwrap().export,
            Export::Failed { .. }
        ));
        *r.rec.fail_export.lock().unwrap() = None;
        r.s.retry_export(&dir).unwrap();
        r.s.wait_export();
        assert_eq!(r.s.phase(), Phase::Idle);
        let media = record(&dir).media.unwrap();
        assert_eq!(media.export, Export::Ready);
        assert_eq!(media.format, Format::Mp4);
        assert_eq!(r.deliver.folder.lock().unwrap().len(), 1);
        assert_eq!(r.latest.get().unwrap().path.parent(), Some(dir.as_path()));
        // Nothing to retry while a recording is open.
        take(&r, 2_000);
        assert!(r.s.retry_export(&dir).is_err());
        assert_eq!(r.s.phase(), Phase::Editing);
    }

    #[test]
    fn every_export_end_is_published_once_idle() {
        let r = rig();
        let ends = r.s.export_ends();
        assert!(ends.try_recv().is_err());
        take(&r, 2_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap();
        assert_eq!(end.gen, 1);
        assert_eq!(end.job.unwrap().export, Export::Ready);
        assert_eq!(r.s.current_phase(), Phase::Idle);
        // A cancel ends one too.
        let (tx, gate) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate);
        take(&r, 2_000);
        let id = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(id);
        let end = ends.try_recv().unwrap();
        assert_eq!(end.gen, 2);
        assert_eq!(
            end.job.unwrap().export,
            Export::Failed {
                reason: "cancelled".into()
            }
        );
        tx.send(()).unwrap();
        r.s.wait_export();
        // The cancelled export finishing late publishes nothing.
        assert!(ends.try_recv().is_err());
    }

    #[test]
    fn restart_starts_a_fresh_take() {
        let r = rig();
        let first = start(&r);
        r.clock.advance(3_000);
        assert_eq!(r.s.restart(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Recording);
        assert_eq!(r.s.elapsed_ms(), 0);
        let second = r.rec.dir.lock().unwrap().clone().unwrap();
        assert!(!first.exists());
        assert!(second.exists() && second != first);
        r.clock.advance(11_000);
        assert_eq!(r.s.restart(), Ask::ConfirmRestart);
        r.s.confirm();
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(!second.exists());
    }

    #[test]
    fn a_stale_dialog_does_not_confirm_the_newer_ask() {
        let r = rig();
        let dir = start(&r);
        r.clock.advance(42_000);
        // Discard's dialog shows, then Restart asks too: yes to the first dialog does nothing.
        assert_eq!(r.s.discard(), Ask::ConfirmDiscard);
        assert_eq!(r.s.restart(), Ask::ConfirmRestart);
        assert!(!r.s.confirm_ask(Ask::ConfirmDiscard));
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(dir.exists());
        assert_eq!(r.rec.discarded.load(Ordering::SeqCst), 0);
        // Yes to the shown ask acts.
        assert!(r.s.confirm_ask(Ask::ConfirmRestart));
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(!dir.exists());
        assert!(!r.s.confirm_ask(Ask::ConfirmRestart));
        // A restart is a new take: Esc goes back again for its first seconds.
        assert!(r.s.takes() >= 2);
    }

    /// Export output in the folder: `video*` and `contact*` names.
    fn outputs(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("video") || n.starts_with("contact"))
            .collect();
        names.sort();
        names
    }

    fn cancelled() -> Export {
        Export::Failed {
            reason: "cancelled".into(),
        }
    }

    #[test]
    fn cancel_then_late_completion_stays_cancelled() {
        let r = rig();
        let (open, gate) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate);
        let (dir, _) = take(&r, 5_000);
        let id = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(id);
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(r.s.exports().is_empty());
        assert_eq!(record(&dir).media.unwrap().export, cancelled());
        open.send(()).unwrap();
        r.s.wait_export();
        assert_eq!(record(&dir).media.unwrap().export, cancelled());
        assert_eq!(r.latest.get().unwrap().media.unwrap().export, cancelled());
        // Only the stop's copy of the take: no export reached the clipboard.
        assert_eq!(*r.deliver.clipboard.lock().unwrap(), vec![dir.join("take.mov")]);
        assert!(outputs(&dir).is_empty(), "{:?}", outputs(&dir));
        assert!(dir.join("take.mov").exists());
    }

    #[test]
    fn reexport_after_cancel_succeeds() {
        let r = rig();
        let (open_old, gate_old) = mpsc::channel();
        let (open_new, gate_new) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate_old);
        r.rec.gates.lock().unwrap().push_back(gate_new);
        let (dir, _) = take(&r, 5_000);
        let old = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(old);
        let init = r.s.reopen_last().unwrap();
        assert!(init.reopened);
        let new = r.s.done(Format::Mp4).unwrap();
        let ids: Vec<JobId> = r.s.exports().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![new]);
        open_new.send(()).unwrap();
        open_old.send(()).unwrap();
        r.s.wait_export();
        assert_eq!(r.s.phase(), Phase::Idle);
        let rec = record(&dir);
        assert_eq!(rec.media.clone().unwrap().export, Export::Ready);
        assert_eq!(outputs(&dir), vec!["video.mp4".to_string()]);
        assert_eq!(
            *r.deliver.folder.lock().unwrap(),
            vec![dir.join("video.mp4")]
        );
        assert_eq!(r.latest.get(), Some(rec));
    }

    #[test]
    fn the_countdown_runs_first_and_a_key_cancels_the_recording() {
        let r = rig();
        r.settings.update(|c| c.start = StartMode::Countdown).unwrap();
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Countdown);
        // A key: nothing is recorded and nothing is left open, as Esc in the picker.
        r.s.cancel_countdown();
        assert_eq!((r.s.phase(), r.s.source()), (Phase::Idle, None));
        assert!(r.s.can_start());
        // The countdown's end starts the take.
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
    }

    #[test]
    fn start_on_key_waits_in_the_countdown_phase() {
        let r = rig();
        r.settings.update(|c| c.start = StartMode::Key).unwrap();
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Countdown);
        // The key.
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
        // Now: no wait.
        let r = rig();
        r.settings.update(|c| c.start = StartMode::Now).unwrap();
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
    }

    #[test]
    fn a_window_resized_while_waiting_records_the_new_area() {
        let r = rig();
        r.settings.update(|c| c.start = StartMode::Key).unwrap();
        r.s.ready(Source::Window {
            id: 9,
            title: "Acme".into(),
        })
        .unwrap();
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Countdown);
        let area = Source::Area {
            display: 1,
            rect: Rect {
                x: 400.,
                y: 250.,
                w: 500.,
                h: 366.,
            },
        };
        r.s.set_source(area.clone()).unwrap();
        // The key.
        r.s.record().unwrap();
        assert_eq!(r.s.phase(), Phase::Recording);
        assert_eq!(r.rec.opts.lock().unwrap().as_ref().unwrap().source, area);
        assert_eq!(r.s.source(), Some(area));
    }

    #[test]
    fn only_one_recording() {
        let r = rig();
        start(&r);
        assert!(!r.s.can_start());
        assert!(r.s.ready(src()).is_err());
        assert_eq!(r.s.phase(), Phase::Recording);
    }

    /// The next export waits until the returned sender sends (or drops).
    fn hold(r: &Rig) -> mpsc::Sender<()> {
        let (open, gate) = mpsc::channel();
        r.rec.gates.lock().unwrap().push_back(gate);
        open
    }

    /// Every file in `dir` an export leaves while it runs.
    fn parts(dir: &Path) -> Vec<String> {
        outputs(dir)
            .into_iter()
            .filter(|n| n.contains(".part"))
            .collect()
    }

    #[test]
    fn done_returns_to_idle_at_once() {
        let r = rig();
        let open = hold(&r);
        let (dir, _) = take(&r, 5_000);
        let id = r.s.done(Format::Mp4).unwrap();
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(r.s.can_start());
        let exports = r.s.exports();
        assert_eq!(exports.len(), 1);
        assert_eq!((exports[0].id, exports[0].format), (id, Format::Mp4));
        assert_eq!(exports[0].dir, dir);
        // The take being saved can't be opened meanwhile.
        assert!(r.s.reopen(&dir).is_err());
        assert_eq!(r.s.phase(), Phase::Idle);
        open.send(()).unwrap();
        r.s.wait_export();
        assert!(r.s.exports().is_empty());
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
    }

    #[test]
    fn a_recording_starts_while_an_export_runs() {
        let r = rig();
        let open = hold(&r);
        take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        let (second, _) = take(&r, 3_000);
        assert_eq!(r.s.phase(), Phase::Editing);
        assert_eq!(r.s.exports().len(), 1);
        assert_ne!(r.s.exports()[0].dir, second);
        open.send(()).unwrap();
        r.s.wait_export();
        assert_eq!(r.s.phase(), Phase::Editing);
    }

    #[test]
    fn an_export_ending_mid_recording_leaves_the_phase() {
        let r = rig();
        let ends = r.s.export_ends();
        let open = hold(&r);
        take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        start(&r);
        open.send(()).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap();
        assert_eq!(end.job.unwrap().export, Export::Ready);
        assert_eq!(r.s.phase(), Phase::Recording);
        assert_eq!(r.s.current_phase(), Phase::Recording);
    }

    #[test]
    fn cancel_stops_only_that_job() {
        let r = rig();
        let ends = r.s.export_ends();
        let (open_1, open_2) = (hold(&r), hold(&r));
        let (dir_a, _) = take(&r, 5_000);
        let a = r.s.done(Format::Mp4).unwrap();
        let (dir_b, _) = take(&r, 5_000);
        let b = r.s.done(Format::Mp4).unwrap();
        assert_eq!(r.s.exports().len(), 2);
        r.s.cancel_export(a);
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!((end.id, end.dir.clone()), (a, dir_a.clone()));
        assert_eq!(end.export, cancelled());
        assert_eq!(end.note, None);
        let left: Vec<JobId> = r.s.exports().iter().map(|e| e.id).collect();
        assert_eq!(left, vec![b]);
        open_1.send(()).unwrap();
        open_2.send(()).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!((end.id, end.dir.clone()), (b, dir_b.clone()));
        assert_eq!(end.export, Export::Ready);
        assert_eq!(record(&dir_a).media.unwrap().export, cancelled());
        assert_eq!(record(&dir_b).media.unwrap().export, Export::Ready);
        assert!(dir_b.join("video.mp4").exists());
        assert!(!dir_a.join("video.mp4").exists());
        assert!(parts(&dir_a).is_empty(), "{:?}", outputs(&dir_a));
        assert!(parts(&dir_b).is_empty(), "{:?}", outputs(&dir_b));
        assert!(r.s.exports().is_empty());
    }

    /// Waits until `done`, polling every 5 ms; fails after 5 s, naming `what`.
    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out after 5 s waiting for {what}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// A cancel doesn't push a newer take aside: B ended Ready, then A (older) is cancelled.
    #[test]
    fn cancelling_an_older_job_leaves_the_newer_take_the_latest() {
        let r = rig();
        let open_a = hold(&r);
        let (dir_a, _) = take(&r, 5_000);
        let a = r.s.done(Format::Mp4).unwrap();
        // A's export has taken the gate, so B's runs free.
        wait_for("A's export to take the gate", || {
            r.rec.gates.lock().unwrap().is_empty()
        });
        let (dir_b, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        wait_for("B's export to end", || r.s.exports().len() <= 1);
        assert_eq!(r.latest.get().unwrap().path.parent(), Some(dir_b.as_path()));
        r.s.cancel_export(a);
        let latest = r.latest.get().unwrap();
        assert_eq!(latest.path.parent(), Some(dir_b.as_path()));
        assert_eq!(latest.media.unwrap().export, Export::Ready);
        assert_eq!(record(&dir_a).media.unwrap().export, cancelled());
        open_a.send(()).unwrap();
        r.s.wait_export();
    }

    /// Cancelling the newest job still makes its (cancelled) take the latest.
    #[test]
    fn cancelling_the_latest_job_keeps_it_the_latest() {
        let r = rig();
        let open = hold(&r);
        let (dir, _) = take(&r, 5_000);
        let id = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(id);
        let latest = r.latest.get().unwrap();
        assert_eq!(latest.path.parent(), Some(dir.as_path()));
        assert_eq!(latest.media.unwrap().export, cancelled());
        open.send(()).unwrap();
        r.s.wait_export();
    }

    /// Try again (as it was or as MP4) waits for the folder's own job to end.
    #[test]
    fn retry_refuses_while_that_folders_job_runs() {
        let r = rig();
        let open = hold(&r);
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        assert!(r.s.retry_export(&dir).is_err());
        assert!(r.s.retry_as_mp4(&dir).is_err());
        assert_eq!(r.s.phase(), Phase::Idle);
        assert_eq!(r.s.exports().len(), 1);
        open.send(()).unwrap();
        r.s.wait_export();
    }

    #[test]
    fn two_ends_close_together_both_arrive() {
        let r = rig();
        let ends = r.s.export_ends();
        let (open_1, open_2) = (hold(&r), hold(&r));
        take(&r, 5_000);
        let a = r.s.done(Format::Mp4).unwrap();
        take(&r, 5_000);
        let b = r.s.done(Format::Mp4).unwrap();
        open_1.send(()).unwrap();
        open_2.send(()).unwrap();
        r.s.wait_export();
        let got: Vec<ExportEnd> = ends.try_iter().collect();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got.iter().map(|e| e.gen).collect::<Vec<_>>(), vec![1, 2]);
        let mut ids: Vec<JobId> = got
            .iter()
            .map(|e| {
                let job = e.job.as_ref().unwrap();
                assert_eq!(job.export, Export::Ready);
                job.id
            })
            .collect();
        ids.sort();
        assert_eq!(ids, vec![a, b]);
        // A subscriber that joins later gets only what ends after.
        assert!(r.s.export_ends().try_recv().is_err());
    }

    #[test]
    fn export_end_names_job_dir_and_note() {
        let r = rig();
        let ends = r.s.export_ends();
        let (dir, _) = take(&r, 5_000);
        let id = r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap();
        assert_eq!(end.gen, 1);
        let job = end.job.unwrap();
        assert_eq!(
            (job.id, job.dir.clone(), job.format),
            (id, dir.clone(), Format::Mp4)
        );
        assert_eq!(job.export, Export::Ready);
        let note = job.note.unwrap();
        assert_eq!(note.0, "Recording copied and saved");
        assert!(
            note.1.starts_with("Ready to paste, and saved to "),
            "{note:?}"
        );
        assert_eq!(job.file, Some(dir.join("video.mp4")));
        assert!(!job.partial);
        assert_eq!(job.display, Some(1));
    }

    #[test]
    fn half_a_delivery_is_partial() {
        let r = rig();
        let ends = r.s.export_ends();
        // Copied, not saved.
        r.deliver.fail_save.store(true, Ordering::SeqCst);
        take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let job = ends.try_recv().unwrap().job.unwrap();
        assert_eq!(job.export, Export::Ready);
        assert!(job.partial);
        assert_eq!(job.note.unwrap().0, "Recording copied, not saved");
        assert_eq!(job.file, None);
        // Saved, not copied.
        r.deliver.fail_save.store(false, Ordering::SeqCst);
        r.deliver.fail_copy.store(true, Ordering::SeqCst);
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let job = ends.try_recv().unwrap().job.unwrap();
        assert!(job.partial);
        assert_eq!(job.note.unwrap().0, "Recording saved, not copied");
        assert_eq!(job.file, Some(dir.join("video.mp4")));
    }

    #[test]
    fn exports_running_follows_the_jobs() {
        let r = rig();
        assert!(!r.s.exports_running());
        // Runs until it ends.
        let open = hold(&r);
        take(&r, 2_000);
        r.s.done(Format::Mp4).unwrap();
        assert!(r.s.exports_running());
        open.send(()).unwrap();
        r.s.wait_export();
        assert!(r.s.exports().is_empty());
        assert!(!r.s.exports_running());
        // Two at once: one cancelled leaves the other running.
        let open_a = hold(&r);
        let open_b = hold(&r);
        take(&r, 2_000);
        let a = r.s.done(Format::Mp4).unwrap();
        take(&r, 2_000);
        let b = r.s.done(Format::Mp4).unwrap();
        r.s.cancel_export(a);
        assert!(r.s.exports_running());
        r.s.cancel_export(b);
        assert!(!r.s.exports_running());
        open_a.send(()).unwrap();
        open_b.send(()).unwrap();
        r.s.wait_export();
        assert!(!r.s.exports_running());
    }

    #[test]
    fn running_exports_and_ends_name_the_takes_display() {
        assert_eq!(source_display(&Source::Display { id: 4 }), Some(4));
        let area = Source::Area {
            display: 2,
            rect: Rect {
                x: 0.,
                y: 0.,
                w: 10.,
                h: 10.,
            },
        };
        assert_eq!(source_display(&area), Some(2));
        let window = Source::Window {
            id: 9,
            title: "Notes".into(),
        };
        assert_eq!(source_display(&window), None);
        let r = rig();
        let open = hold(&r);
        take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        assert_eq!(r.s.exports()[0].display, Some(1));
        open.send(()).unwrap();
        r.s.wait_export();
    }

    #[test]
    fn retry_export_by_dir() {
        let r = rig();
        let ends = r.s.export_ends();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        let failed = ends.try_recv().unwrap().job.unwrap();
        assert_eq!(
            failed.export,
            Export::Failed {
                reason: "disk full".into()
            }
        );
        assert!(failed
            .note
            .unwrap()
            .0
            .starts_with("Couldn't save the recording"));
        assert_eq!(failed.file, None);
        *r.rec.fail_export.lock().unwrap() = None;
        let id = r.s.retry_export(&failed.dir).unwrap();
        assert_ne!(id, failed.id);
        assert_eq!(r.s.phase(), Phase::Idle);
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!(
            (end.id, end.dir, end.export),
            (id, dir.clone(), Export::Ready)
        );
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
    }

    #[test]
    fn retry_as_mp4_exports_mp4() {
        let r = rig();
        let ends = r.s.export_ends();
        // No frames: the GIF fails.
        let (dir, _) = take(&r, 5_000);
        r.s.done(Format::Gif).unwrap();
        r.s.wait_export();
        let failed = ends.try_recv().unwrap().job.unwrap();
        assert_eq!(failed.format, Format::Gif);
        assert!(matches!(failed.export, Export::Failed { .. }));
        r.s.retry_as_mp4(&dir).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!((end.format, end.export), (Format::Mp4, Export::Ready));
        assert_eq!(record(&dir).media.unwrap().format, Format::Mp4);
        assert!(dir.join("video.mp4").exists());
    }

    #[test]
    fn trim_keeps_one_second_and_order() {
        let r = rig();
        take(&r, 21_000);
        let t = |s, e| {
            r.s.set_trim(Trim {
                start_ms: s,
                end_ms: e,
            })
        };
        assert_eq!(
            t(18_000, 3_000),
            Trim {
                start_ms: 18_000,
                end_ms: 19_000
            }
        );
        assert_eq!(
            t(20_500, 3_000),
            Trim {
                start_ms: 20_000,
                end_ms: 21_000
            }
        );
        assert_eq!(
            t(5_000, 5_200),
            Trim {
                start_ms: 5_000,
                end_ms: 6_000
            }
        );
        assert_eq!(
            t(0, 99_000),
            Trim {
                start_ms: 0,
                end_ms: 21_000
            }
        );
        assert_eq!(
            r.s.editor_init().unwrap().trim,
            Trim {
                start_ms: 0,
                end_ms: 21_000
            }
        );
    }

    /// The next take's per-source files are pending, and their job waits until the returned
    /// sender sends (or drops); the receiver says the job has begun.
    fn sidecars_held(r: &Rig) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        r.rec.pending_sidecars.store(true, Ordering::SeqCst);
        let (entered_tx, entered) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        *r.rec.sidecar_gate.lock().unwrap() = Some((entered_tx, go_rx));
        (entered, go)
    }

    /// Both sources on, so a take has both per-source files once written.
    fn both_sources(r: &Rig) {
        r.settings.update(|c| c.computer_audio = true).unwrap();
        r.settings
            .update(|c| c.mic_device = Some("usb-1".into()))
            .unwrap();
    }

    /// The take's sidecar job has begun (bounded, so a job that never starts fails the test
    /// rather than hanging it).
    fn began(entered: &mpsc::Receiver<()>) {
        entered
            .recv_timeout(Duration::from_secs(10))
            .expect("the per-source files' job never began");
    }

    /// Waits until the sidecar counter moves past what `rx` has seen.
    fn job_ended(rx: &mut watch::Receiver<u64>) {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(rx.changed())
            .unwrap();
    }

    #[test]
    fn stop_doesnt_wait_for_the_per_source_files() {
        let r = rig();
        both_sources(&r);
        let (entered, go) = sidecars_held(&r);
        let (dir, _) = take(&r, 5_000);
        began(&entered);
        assert!(r.s.sidecars.running(&dir));
        assert!(r.s.editor_init().is_some());
        assert!(!dir.join("mic.m4a").exists());
        go.send(()).unwrap();
        assert_eq!(r.s.sidecars.wait(&dir), Ok(()));
        assert!(dir.join("mic.m4a").exists());
        assert!(dir.join("computer.m4a").exists());
    }

    #[test]
    fn mutes_are_refused_until_the_files_are_there() {
        let r = rig();
        both_sources(&r);
        let (entered, go) = sidecars_held(&r);
        let (dir, _) = take(&r, 5_000);
        began(&entered);
        let m = Muted {
            mic: true,
            computer: false,
        };
        assert!(r.s.set_muted(m).is_err());
        go.send(()).unwrap();
        assert_eq!(r.s.sidecars.wait(&dir), Ok(()));
        assert_eq!(r.s.set_muted(m).unwrap(), m);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            r.rec.exported_audio.lock().unwrap().clone(),
            Some(ExportAudio::Only(dir.join("computer.m4a")))
        );
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
    }

    #[test]
    fn an_export_without_a_mute_doesnt_wait() {
        let r = rig();
        both_sources(&r);
        let (entered, go) = sidecars_held(&r);
        let (dir, _) = take(&r, 5_000);
        began(&entered);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
        assert!(r.s.sidecars.running(&dir));
        go.send(()).unwrap();
        assert_eq!(r.s.sidecars.wait(&dir), Ok(()));
    }

    #[test]
    fn esc_while_the_files_are_written_doesnt_wait_and_leaves_nothing() {
        let r = rig();
        both_sources(&r);
        let (entered, go) = sidecars_held(&r);
        let mut ended = r.s.subscribe_sidecars();
        let (dir, _) = take(&r, 21_000);
        began(&entered);
        assert_eq!(r.s.esc(), Ask::EscAgain);
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        // The job still has the folder; it goes when the job ends.
        assert!(r.s.sidecars.running(&dir));
        go.send(()).unwrap();
        job_ended(&mut ended);
        assert!(!dir.exists());
    }

    #[test]
    fn a_take_sent_straight_to_export_still_gets_its_files() {
        let r = rig();
        both_sources(&r);
        let (entered, go) = sidecars_held(&r);
        let (dir, _) = skipped_take(&r, 5_000);
        began(&entered);
        r.s.wait_export();
        assert_eq!(record(&dir).media.unwrap().export, Export::Ready);
        assert!(r.s.sidecars.running(&dir));
        go.send(()).unwrap();
        assert_eq!(r.s.sidecars.wait(&dir), Ok(()));
        assert!(dir.join("mic.m4a").exists());
        assert!(dir.join("computer.m4a").exists());
    }

    /// A stopped take of `ms` held with ⌥ at pick time: exported at once; the job's id.
    fn skipped_take(r: &Rig, ms: u64) -> (PathBuf, JobId) {
        r.rec.duration_ms.store(ms, Ordering::SeqCst);
        r.s.set_skip_editor(true);
        let dir = start(r);
        r.clock.advance(ms);
        let StopOutcome::Exporting(id) = r.s.stop().unwrap() else {
            panic!("a skipped take opened the editor");
        };
        (dir, id)
    }

    #[test]
    fn a_skipped_take_exports_at_stop_in_the_last_format() {
        let r = rig();
        let ends = r.s.export_ends();
        let (dir, id) = skipped_take(&r, 5_000);
        assert_eq!(r.s.phase(), Phase::Idle);
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!((end.id, end.dir.clone()), (id, dir.clone()));
        assert_eq!(end.format, r.settings.get().format);
        assert_eq!(end.export, Export::Ready);
        assert!(end.skipped_editor);
        // Only the export is copied, not the untrimmed take first.
        assert_eq!(
            *r.deliver.clipboard.lock().unwrap(),
            vec![dir.join("video.mp4")]
        );
        // The next take, from anywhere else, opens the editor again.
        take(&r, 5_000);
    }

    #[test]
    fn skip_survives_a_countdown() {
        for mode in [StartMode::Countdown, StartMode::Key] {
            let r = rig();
            r.settings.update(|c| c.start = mode).unwrap();
            r.rec.duration_ms.store(5_000, Ordering::SeqCst);
            r.s.set_skip_editor(true);
            r.s.ready(src()).unwrap();
            r.s.record().unwrap();
            assert_eq!(r.s.phase(), Phase::Countdown);
            r.s.record().unwrap();
            assert_eq!(r.s.phase(), Phase::Recording);
            assert!(matches!(r.s.stop().unwrap(), StopOutcome::Exporting(_)));
            r.s.wait_export();
        }
    }

    #[test]
    fn a_normal_take_still_opens_the_editor() {
        let r = rig();
        let ends = r.s.export_ends();
        r.rec.duration_ms.store(5_000, Ordering::SeqCst);
        start(&r);
        assert!(matches!(r.s.stop().unwrap(), StopOutcome::Editing(_)));
        assert_eq!(r.s.phase(), Phase::Editing);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(!ends.try_recv().unwrap().job.unwrap().skipped_editor);
    }

    #[test]
    fn a_skipped_gif_over_30s_exports_mp4() {
        let r = rig();
        r.settings.update(|c| c.format = Format::Gif).unwrap();
        let ends = r.s.export_ends();
        skipped_take(&r, 31_000);
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!((end.format, end.export), (Format::Mp4, Export::Ready));
        // The setting is left alone.
        assert_eq!(r.settings.get().format, Format::Gif);
    }

    /// ⌥ is for the take picked with it: a pick cancelled, a take discarded or restarted
    /// leaves the next take to the editor.
    #[test]
    fn skip_is_reset_when_the_pick_or_take_ends() {
        let r = rig();
        r.rec.duration_ms.store(5_000, Ordering::SeqCst);
        // Cancelled while counting down.
        r.settings
            .update(|c| c.start = StartMode::Countdown)
            .unwrap();
        r.s.set_skip_editor(true);
        r.s.ready(src()).unwrap();
        r.s.record().unwrap();
        r.s.cancel_countdown();
        r.settings.update(|c| c.start = StartMode::Now).unwrap();
        start(&r);
        assert!(matches!(r.s.stop().unwrap(), StopOutcome::Editing(_)));
        r.s.esc();
        assert_eq!(r.s.phase(), Phase::Idle);
        // A restart is a new take, which opens the editor.
        r.s.set_skip_editor(true);
        start(&r);
        r.s.restart();
        assert_eq!(r.s.phase(), Phase::Recording);
        assert!(matches!(r.s.stop().unwrap(), StopOutcome::Editing(_)));
    }

    #[test]
    fn stop_outcome_reaches_the_page_as_editing_or_exporting() {
        let r = rig();
        let (_, init) = take(&r, 5_000);
        let editing = serde_json::to_value(StopOutcome::Editing(init.clone())).unwrap();
        assert_eq!(editing, serde_json::json!({ "editing": init }));
        let exporting = serde_json::to_value(StopOutcome::Exporting(4)).unwrap();
        assert_eq!(exporting, serde_json::json!({ "exporting": 4 }));
    }

    /// A phone video in its own folder, as the phone server saves one; its path.
    fn phone_video(r: &Rig, name: &str) -> PathBuf {
        let dir = r._d.path().join("phone");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, b"phone video").unwrap();
        file
    }

    fn probe() -> VideoProbe {
        VideoProbe {
            duration_ms: 3_000,
            width: 640,
            height: 360,
        }
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        n.sort();
        n
    }

    #[test]
    fn open_video_makes_a_reopened_take_and_done_saves_beside_it() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        let init = r.s.open_video(&file, probe()).unwrap();
        assert_eq!(r.s.phase(), Phase::Editing);
        assert!(init.reopened);
        assert!(!init.mic);
        assert_eq!(init.duration_ms, 3_000);
        assert_eq!(
            init.trim,
            Trim {
                start_ms: 0,
                end_ms: 3_000
            }
        );
        let dir = init.take.parent().unwrap().to_path_buf();
        assert_eq!(init.take, dir.join("take.mov"));
        let m = record(&dir).media.unwrap();
        assert_eq!((m.width, m.height, m.duration_ms), (640, 360, 3_000));
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        // The phone video keeps its own sound.
        assert_eq!(
            r.rec.exported_audio.lock().unwrap().clone(),
            Some(ExportAudio::Take)
        );
        let phone = file.parent().unwrap();
        assert_eq!(names(phone), ["IMG_2 edited.mp4", "IMG_2.MOV"]);
        assert_eq!(std::fs::read(&file).unwrap(), b"phone video");
        assert_eq!(
            std::fs::read(phone.join("IMG_2 edited.mp4")).unwrap(),
            b"mp4"
        );
        // Copied, and not saved to the save folder.
        assert_eq!(r.deliver.clipboard.lock().unwrap().len(), 1);
        assert!(r.deliver.folder.lock().unwrap().is_empty());
        // Edited again: a second copy, the first untouched.
        r.s.open_video(&file, probe()).unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert_eq!(
            names(phone),
            ["IMG_2 edited (2).mp4", "IMG_2 edited.mp4", "IMG_2.MOV"]
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"phone video");
    }

    #[test]
    fn open_video_names_its_take_by_extension() {
        let r = rig();
        let init =
            r.s.open_video(&phone_video(&r, "clip.m4v"), probe())
                .unwrap();
        assert_eq!(init.take.file_name().unwrap(), "take.mp4");
        assert_eq!(record(init.take.parent().unwrap()).mime, "video/mp4");
    }

    #[test]
    fn open_video_while_recording_says_one_is_open() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        start(&r);
        let e = r.s.open_video(&file, probe()).unwrap_err();
        assert_eq!(format!("{e}"), t("error-recording-open", &[]));
        assert_eq!(r.s.phase(), Phase::Recording);
    }

    #[test]
    fn open_video_of_a_missing_file_says_it_is_gone() {
        let r = rig();
        let e =
            r.s.open_video(&r._d.path().join("phone/gone.mov"), probe())
                .unwrap_err();
        assert_eq!(e.to_string(), t("card-capture-gone", &[]));
        assert_eq!(r.s.phase(), Phase::Idle);
        assert!(names(&r._d.path().join("captures")).is_empty());
    }

    #[test]
    fn esc_on_an_opened_video_leaves_everything() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        r.s.open_video(&file, probe()).unwrap();
        assert_eq!(r.s.esc(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        r.s.wait_export();
        assert!(r.s.exports().is_empty());
        assert!(r.rec.exported_from.lock().unwrap().is_none());
        assert_eq!(names(file.parent().unwrap()), ["IMG_2.MOV"]);
        assert_eq!(std::fs::read(&file).unwrap(), b"phone video");
        // Its take folder held only a link to the file: it goes.
        assert!(names(&r._d.path().join("captures")).is_empty());
    }

    #[test]
    fn an_opened_video_offers_no_gif() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        let init = r.s.open_video(&file, probe()).unwrap();
        assert!(!init.gif);
        let e = r.s.done(Format::Gif).unwrap_err();
        assert_eq!(e.to_string(), t("rec-gif-only-screen", &[]));
        assert_eq!(e.to_string(), "GIFs are made from screen recordings only");
        assert_eq!(r.s.phase(), Phase::Editing);
        // Screen recordings, fresh or reopened, still offer one.
        r.s.esc();
        let (_, init) = take(&r, 5_000);
        assert!(init.gif);
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(r.s.reopen_last().unwrap().gif);
    }

    #[test]
    fn try_again_on_an_opened_video_still_saves_beside_it() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        *r.rec.fail_export.lock().unwrap() = Some("no encoder".into());
        let dir =
            r.s.open_video(&file, probe())
                .unwrap()
                .take
                .parent()
                .unwrap()
                .to_path_buf();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        *r.rec.fail_export.lock().unwrap() = None;
        r.s.retry_export(&dir).unwrap();
        r.s.wait_export();
        assert_eq!(
            names(file.parent().unwrap()),
            ["IMG_2 edited.mp4", "IMG_2.MOV"]
        );
        assert!(r.deliver.folder.lock().unwrap().is_empty());
    }

    #[test]
    fn a_gif_over_30s_is_refused_in_the_owners_language() {
        let r = rig();
        take(&r, 31_000);
        let e = r.s.done(Format::Gif).unwrap_err();
        assert_eq!(e.to_string(), t("rec-gif-too-long", &[]));
        assert_eq!(e.to_string(), "GIFs are kept under 30 s; trim to enable");
        assert_eq!(r.s.phase(), Phase::Editing);
    }

    /// The app quit and started again: a new session on the same captures.
    fn relaunched(r: &Rig) -> Arc<RecSession> {
        RecSession::with_hooks(
            Arc::new(Store::new(r._d.path().join("captures"))),
            r.settings.clone(),
            r.rec.clone(),
            r.disk.clone(),
            Arc::new(LatestCapture::default()),
            r.deliver.clone(),
            r.clock.clone(),
            None,
        )
    }

    #[test]
    fn an_opened_video_still_saves_beside_it_after_a_restart() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        *r.rec.fail_export.lock().unwrap() = Some("no encoder".into());
        let dir =
            r.s.open_video(&file, probe())
                .unwrap()
                .take
                .parent()
                .unwrap()
                .to_path_buf();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        *r.rec.fail_export.lock().unwrap() = None;
        let s = relaunched(&r);
        // Edit Last Capture after the restart: still no GIF.
        assert!(!s.reopen(&dir).unwrap().gif);
        s.esc();
        // Try again: beside the original, not in the save folder.
        s.retry_export(&dir).unwrap();
        s.wait_export();
        assert_eq!(
            names(file.parent().unwrap()),
            ["IMG_2 edited.mp4", "IMG_2.MOV"]
        );
        assert!(r.deliver.folder.lock().unwrap().is_empty());
    }

    #[test]
    fn try_again_on_a_failed_skipped_take_still_offers_edit() {
        let r = rig();
        let ends = r.s.export_ends();
        *r.rec.fail_export.lock().unwrap() = Some("disk full".into());
        let (dir, _) = skipped_take(&r, 5_000);
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert!(matches!(end.export, Export::Failed { .. }));
        assert!(end.skipped_editor);
        *r.rec.fail_export.lock().unwrap() = None;
        r.s.retry_export(&dir).unwrap();
        r.s.wait_export();
        let end = ends.try_recv().unwrap().job.unwrap();
        assert_eq!(end.export, Export::Ready);
        assert!(end.skipped_editor);
        // Done in the editor: it was edited after all.
        r.s.reopen(&dir).unwrap();
        r.s.done(Format::Mp4).unwrap();
        r.s.wait_export();
        assert!(!ends.try_recv().unwrap().job.unwrap().skipped_editor);
    }

    #[test]
    fn done_says_whether_the_take_was_opened_from_a_file() {
        let r = rig();
        let file = phone_video(&r, "IMG_2.MOV");
        r.s.open_video(&file, probe()).unwrap();
        assert!(r.s.done_opened(Format::Mp4).unwrap().1);
        r.s.wait_export();
        take(&r, 5_000);
        assert!(!r.s.done_opened(Format::Mp4).unwrap().1);
        r.s.wait_export();
    }

    /// ⌥ is also reset by Back from the waiting screen and by the tray's Discard.
    #[test]
    fn skip_is_reset_by_back_and_the_trays_discard() {
        let r = rig();
        r.rec.duration_ms.store(5_000, Ordering::SeqCst);
        let editor_next = || {
            start(&r);
            assert!(matches!(r.s.stop().unwrap(), StopOutcome::Editing(_)));
            r.s.esc();
            assert_eq!(r.s.phase(), Phase::Idle);
        };
        // Back from Ready.
        r.s.set_skip_editor(true);
        r.s.ready(src()).unwrap();
        assert_eq!(r.s.back(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        editor_next();
        // The tray's Discard from Ready.
        r.s.set_skip_editor(true);
        r.s.ready(src()).unwrap();
        assert_eq!(r.s.discard(), Ask::None);
        editor_next();
        // The tray's Discard of a take in its first seconds.
        r.s.set_skip_editor(true);
        start(&r);
        assert_eq!(r.s.discard(), Ask::None);
        assert_eq!(r.s.phase(), Phase::Idle);
        editor_next();
    }

    #[test]
    fn is_video_file_takes_phone_videos() {
        use crate::recording::is_video_file;
        for p in ["/a/b.mp4", "/a/IMG_2.MOV", "/a/c.M4v"] {
            assert!(is_video_file(Path::new(p)), "{p}");
        }
        for p in ["/a/b.webm", "/a/c.jpg", "/a/noext", "/a/mov"] {
            assert!(!is_video_file(Path::new(p)), "{p}");
        }
    }
}
