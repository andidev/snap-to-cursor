//! The Linux recorder: the ScreenCast portal's PipeWire stream through GStreamer
//! (`linux_capture`), queued (at most 4 frames, the newest kept) for a writer thread, which
//! owns the GStreamer take writer (`take.webm`, VP8 + Opus) and the Pulse audio. One writer for
//! the whole take: pausing leaves the paused time out of the take clock, as on Windows. A take
//! with both sources also gets each source alone beside it (`mic.webm`, `computer.webm`), at
//! the mix's take time.
//!
//! Threads: GStreamer's streaming thread (frames), the writer (also the audio, a lost mic and
//! the tap while the screen is still) and, on X11, the click thread. Never calls back into the
//! session (which holds its lock while calling in): results go back through the event channel
//! only. Starting and stopping block on D-Bus, so they must not run on the async runtime (the
//! session calls in from blocking threads).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};

use super::capture_rules::{
    cursor_box, downscale_bgra, draw_ring, fit_frame, recording_size, Pacer, SidecarSink, Sidecars, Split,
    TakeClock, MIX_RATE, RING_MS, TAP_FPS, TAP_MAX_EDGE,
};
use super::linux_audio::{self, AudioCapture};
use super::linux_capture::{portal_available, refused_here, wait_for_portal, Capture};
use super::linux_clicks::ClickHook;
use super::linux_gst::{self, has, temp_path, AudioFileWriter, TakeWriter};
use crate::recording::model::{Audio, Source, Trim};
use crate::recording::sidecar::{stem, ExportAudio, Track};
use crate::recording::recorder::{Opened, Permission, Recorder, RecorderEvent, StartOptions, TakeInfo};
use crate::recording::tap::TapFrame;
use crate::screenshot::linux_grab;
use crate::screenshot::linux_rules::Display;
use crate::screenshot::{Point, Rect};

/// The take's file in the recording's folder.
const TAKE: &str = "take.webm";

/// Removes the take's sidecars, finished or not (a take discarded or failed to start).
fn remove_sidecars(dir: &Path) {
    for t in [Track::Mic, Track::Computer] {
        let done = dir.join(format!("{}.webm", stem(t)));
        let _ = std::fs::remove_file(temp_path(&done));
        let _ = std::fs::remove_file(done);
    }
}

/// Frames waiting for the writer; past that the oldest waiting one is dropped.
const VIDEO_QUEUE: usize = 4;
/// How often the writer hands the mix to the encoder.
const AUDIO_EVERY: Duration = Duration::from_millis(20);
/// The GStreamer elements a take needs.
const ELEMENTS: [&str; 5] = ["pipewiresrc", "vp8enc", "webmmux", "vp8dec", "opusenc"];
/// How long a start waits for the ScreenCast portal's first answer.
const PORTAL_WAIT: Duration = Duration::from_secs(10);
/// How long a source turned on mid-take may take to open.
const ADD_TIMEOUT: Duration = Duration::from_secs(5);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `t` in seconds on one clock for frames, clicks and ticks (from the first call).
fn secs(t: Instant) -> f64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(|| {
        let now = Instant::now();
        now.checked_sub(Duration::from_secs(1)).unwrap_or(now)
    });
    t.saturating_duration_since(epoch).as_secs_f64()
}

fn now_secs() -> f64 {
    secs(Instant::now())
}

/// A desktop session that can share the screen (not KDE Plasma on X11: `refused_here`) and
/// GStreamer with `pipewiresrc`, `vp8enc`, `webmmux` and `vp8dec`.
fn session_and_plugins() -> bool {
    linux_grab::os_supported() && refused_here().is_none() && ELEMENTS.iter().all(|e| has(e))
}

/// A desktop session, the ScreenCast portal, and GStreamer with `pipewiresrc`, `vp8enc`,
/// `webmmux` and `vp8dec`. Never waits on the portal: false until it has answered (see
/// [`wait_supported`]).
pub fn os_supported() -> bool {
    session_and_plugins() && portal_available()
}

/// `os_supported`, waiting up to `limit` for the portal's answer; None while it gives none
/// (at login it may still be starting).
pub fn wait_supported(limit: Duration) -> Option<bool> {
    if !session_and_plugins() {
        return Some(false);
    }
    wait_for_portal(limit)
}

/// The microphones, as (Pulse source name, description).
pub fn mic_devices() -> Vec<(String, String)> {
    linux_audio::mic_devices()
}

/// Where the source is on screen and how it maps to recording px.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    /// Global points.
    rect: Rect,
    /// Recording px per point; set by the first frame.
    scale: f64,
}

/// A tap frame's pixels, kept to send again while the screen doesn't change.
struct TapPixels {
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    stride: usize,
}

/// State shared by the recorder, the frame callback, the writer and the click thread.
struct Shared {
    events: Sender<RecorderEvent>,
    /// Events held back while the take starts (`Some`): sent once it has started, dropped if it
    /// fails, so a failed start sends nothing.
    held: Mutex<Option<Vec<RecorderEvent>>>,
    stopping: AtomicBool,
    lost: AtomicBool,
    failed: AtomicBool,
    clock: Mutex<TakeClock>,
    geometry: Mutex<Geometry>,
    /// The take's size and the long edge frames are shrunk to first, if any.
    size: Mutex<Option<((u32, u32), Option<u32>)>>,
    /// Recent clicks as (x, y) recording px and take ms, for the ring.
    clicks: Mutex<VecDeque<(i32, i32, u64)>>,
    last_tap: Mutex<Option<(Arc<TapPixels>, Instant)>>,
    show_clicks: bool,
}

impl Shared {
    fn new(events: Sender<RecorderEvent>, rect: Rect, show_clicks: bool) -> Arc<Shared> {
        Arc::new(Shared {
            events,
            held: Mutex::new(Some(Vec::new())),
            stopping: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            clock: Mutex::new(TakeClock::new()),
            geometry: Mutex::new(Geometry { rect, scale: 1.0 }),
            size: Mutex::new(None),
            clicks: Mutex::new(VecDeque::new()),
            last_tap: Mutex::new(None),
            show_clicks,
        })
    }

    /// Sends unless the take is being stopped or discarded; held back until it has started.
    fn send(&self, ev: RecorderEvent) {
        if self.stopping() {
            return;
        }
        let mut held = lock(&self.held);
        match held.as_mut() {
            Some(waiting) => waiting.push(ev),
            None => {
                let _ = self.events.send(ev);
            }
        }
    }

    /// The take has started: what was held back goes out, in order, and later events go
    /// straight through.
    fn started(&self) {
        let mut held = lock(&self.held);
        for ev in held.take().unwrap_or_default() {
            if !self.stopping() {
                let _ = self.events.send(ev);
            }
        }
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// From here on nothing more is sent, and nothing held back.
    fn stop_sending(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(waiting) = lock(&self.held).as_mut() {
            waiting.clear();
        }
    }

    /// The stream ended (the share was stopped, the display unplugged): one `SourceLost`.
    fn source_lost(&self) {
        if !self.lost.swap(true, Ordering::SeqCst) {
            self.send(RecorderEvent::SourceLost);
        }
    }

    /// Writing the take failed: one `Failed`.
    fn fail(&self, why: String) {
        eprintln!("recording: {why}");
        if !self.failed.swap(true, Ordering::SeqCst) {
            self.send(RecorderEvent::Failed(why));
        }
    }

    fn size(&self) -> Option<(u32, u32)> {
        lock(&self.size).map(|(size, _)| size)
    }

    fn downscale(&self) -> Option<u32> {
        lock(&self.size).and_then(|(_, edge)| edge)
    }

    /// The take's size. The first frame `w`×`h` (the crop, in the stream's px) sets it: even,
    /// or less when that is past `recording_size`, and then frames are shrunk first. Sends the
    /// one `Bounds` then, before any tap frame.
    fn size_for(&self, w: u32, h: u32) -> (u32, u32) {
        let mut size = lock(&self.size);
        if let Some((s, _)) = *size {
            return s;
        }
        let even = ((w.max(2) & !1), (h.max(2) & !1));
        let (taken, event) = {
            let mut g = lock(&self.geometry);
            let points = (g.rect.w.max(1.0), g.rect.h.max(1.0));
            let (capped, capped_scale) = recording_size(points, even.0 as f64 / points.0);
            let (s, edge) = if capped.0 < even.0 || capped.1 < even.1 {
                (capped, Some(capped.0.max(capped.1)))
            } else {
                (even, None)
            };
            g.scale = if edge.is_some() {
                capped_scale
            } else {
                s.0 as f64 / points.0
            };
            *size = Some((s, edge));
            let event = RecorderEvent::Bounds {
                rect: g.rect,
                scale: g.scale,
            };
            (s, event)
        };
        // Still holding `size`: no other thread's tap frame goes before the bounds.
        self.send(event);
        taken
    }

    /// A mouse-down at `at` (points) when `when`: a `Click` in take time (none while paused),
    /// and a ring in the video.
    fn click(&self, at: Point, when: Instant) {
        if self.stopping() {
            return;
        }
        let Some(t_ms) = lock(&self.clock).event_time(secs(when)) else {
            return;
        };
        self.send(RecorderEvent::Click { at, t_ms });
        if self.show_clicks {
            let g = *lock(&self.geometry);
            let px = |v: f64, o: f64| ((v - o) * g.scale).round() as i32;
            let mut clicks = lock(&self.clicks);
            clicks.push_back((px(at.x, g.rect.x), px(at.y, g.rect.y), t_ms));
            while clicks.len() > 16 {
                clicks.pop_front();
            }
        }
    }

    /// Whether a ring shows at take time `t_ms` (Show clicks on, a click under 400 ms old).
    fn rings_at(&self, t_ms: u64) -> bool {
        self.show_clicks && lock(&self.clicks).iter().any(|&(_, _, at)| at + RING_MS > t_ms)
    }

    /// Draws the rings of the clicks younger than 400 ms at take time `t_ms`; false when
    /// there are none (the frame is untouched).
    fn draw_clicks(&self, bgra: &mut [u8], w: u32, h: u32, t_ms: u64) -> bool {
        let scale = lock(&self.geometry).scale;
        let mut clicks = lock(&self.clicks);
        clicks.retain(|&(_, _, at)| at + RING_MS > t_ms);
        for &(x, y, at) in clicks.iter() {
            draw_ring(bgra, w, h, w as usize * 4, x, y, scale, t_ms.saturating_sub(at));
        }
        !clicks.is_empty()
    }

    fn send_tap(&self, t_ms: u64, frame: &TapPixels, size: (u32, u32)) {
        let g = *lock(&self.geometry);
        // Only X11 says where the pointer is.
        let cursor = linux_grab::mouse_location().and_then(|at| cursor_box(at, None, g.rect, g.scale, size));
        self.send(RecorderEvent::Frame(TapFrame {
            t_ms,
            width: frame.width,
            height: frame.height,
            stride: frame.stride,
            bgra: frame.bgra.clone(),
            cursor,
        }));
    }

    /// A tap frame from the take frame at `t_ms`, at most [`TAP_FPS`] a second. The frame
    /// callback and the writer's repeats both send tap frames: each decides and sends while
    /// holding `last_tap`, so their times reach the session in order.
    fn tap(&self, t_ms: u64, bgra: &[u8], w: u32, h: u32) {
        let mut last = lock(&self.last_tap);
        if !lock(&self.clock).should_send(t_ms) {
            return;
        }
        let Some((bgra, width, height, stride)) =
            downscale_bgra(bgra, w as usize, h as usize, w as usize * 4, TAP_MAX_EDGE)
        else {
            return;
        };
        let frame = TapPixels {
            bgra,
            width,
            height,
            stride,
        };
        self.send_tap(t_ms, &frame, (w, h));
        *last = Some((Arc::new(frame), Instant::now()));
    }

    /// The last tap frame again, at the take time now, while the screen doesn't change
    /// (Mutter only sends a frame when something changes).
    fn repeat_tap(&self) {
        if self.stopping() {
            return;
        }
        let mut last = lock(&self.last_tap);
        let Some((frame, sent)) = last.as_mut() else {
            return;
        };
        // A little under the tap interval: the 20 ms tick lands late, and `should_send` keeps
        // the rate.
        if sent.elapsed() < Duration::from_secs_f64(0.75 / TAP_FPS) {
            return;
        }
        let t_ms = {
            let mut clock = lock(&self.clock);
            match clock.event_time(now_secs()) {
                Some(t) if clock.should_send(t) => t,
                _ => return,
            }
        };
        *sent = Instant::now();
        if let Some(size) = self.size() {
            self.send_tap(t_ms, frame, size);
        }
    }
}

/// One frame from the stream (on GStreamer's thread): take time, fitted to the take's size,
/// a tap frame at ≤15 fps, and queued for the writer (which draws the rings).
fn on_frame(shared: &Shared, queue: &Queue, bgra: &[u8], w: u32, h: u32, stride: u32, arrival: Instant) {
    if shared.stopping() {
        return;
    }
    let Some(t_ms) = lock(&shared.clock).frame_time(secs(arrival), true) else {
        // Paused.
        return;
    };
    let (tw, th) = shared.size_for(w, h);
    let mut px = Vec::new();
    match shared.downscale() {
        Some(edge) => {
            let Some((small, sw, sh, ss)) = downscale_bgra(bgra, w as usize, h as usize, stride as usize, edge)
            else {
                return;
            };
            fit_frame(&small, sw, sh, ss, tw, th, &mut px);
        }
        None => fit_frame(bgra, w, h, stride as usize, tw, th, &mut px),
    }
    shared.tap(t_ms, &px, tw, th);
    queue.push_frame(t_ms, px);
}

/// What the writer thread is told.
enum WriterMsg {
    /// A take frame at take ms, BGRA at the take's size.
    Frame(u64, Vec<u8>),
    /// Paused at take ms: the last frame is written again there.
    Pause(u64),
    DropMic,
    /// Turns the mic on from this device (a mic id as in `StartOptions`) and answers with the
    /// result.
    AddMic(String, Sender<anyhow::Result<()>>),
    /// Turns computer audio on and answers with the result.
    AddComputer(Sender<anyhow::Result<()>>),
    /// The mic muted (`true`) or unmuted: muted stretches are silent.
    MuteMic(bool),
    /// Computer audio muted (`true`) or unmuted: muted stretches are silent.
    MuteComputer(bool),
    /// Ends the take at take ms and answers with what was written.
    Stop(u64, Sender<anyhow::Result<Written>>),
}

/// The writer's queue: in order, at most [`VIDEO_QUEUE`] frames (a new one drops the oldest
/// waiting), closed by a discard or when the writer ends.
struct Queue {
    state: Mutex<(VecDeque<WriterMsg>, bool)>,
    ready: Condvar,
}

enum Recv {
    Msg(WriterMsg),
    Timeout,
    Closed,
}

impl Queue {
    fn new() -> Arc<Queue> {
        Arc::new(Queue {
            state: Mutex::new((VecDeque::new(), false)),
            ready: Condvar::new(),
        })
    }

    /// False when the queue is closed (the writer is gone).
    fn push(&self, msg: WriterMsg) -> bool {
        let mut state = lock(&self.state);
        if state.1 {
            return false;
        }
        state.0.push_back(msg);
        self.ready.notify_all();
        true
    }

    fn push_frame(&self, t_ms: u64, bgra: Vec<u8>) {
        let mut state = lock(&self.state);
        if state.1 {
            return;
        }
        let frames = state.0.iter().filter(|m| matches!(m, WriterMsg::Frame(..))).count();
        if frames >= VIDEO_QUEUE {
            // The encoder lags: the oldest waiting frame goes, the newest content stays.
            if let Some(i) = state.0.iter().position(|m| matches!(m, WriterMsg::Frame(..))) {
                state.0.remove(i);
            }
        }
        state.0.push_back(WriterMsg::Frame(t_ms, bgra));
        self.ready.notify_all();
    }

    fn recv_timeout(&self, timeout: Duration) -> Recv {
        let deadline = Instant::now() + timeout;
        let mut state = lock(&self.state);
        loop {
            if state.1 {
                return Recv::Closed;
            }
            if let Some(msg) = state.0.pop_front() {
                return Recv::Msg(msg);
            }
            let now = Instant::now();
            if now >= deadline {
                return Recv::Timeout;
            }
            state = self
                .ready
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Closed: what waits is dropped (a stop waiting for an answer gets an error).
    fn close(&self) {
        let mut state = lock(&self.state);
        state.1 = true;
        state.0.clear();
        self.ready.notify_all();
    }
}

/// Closes the queue when the writer thread ends, however it ends.
struct CloseOnDrop(Arc<Queue>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// What a finished take holds.
struct Written {
    size: (u32, u32),
    /// Whether the take has an audio track (silent while no source was on).
    audio: bool,
    /// Each source that was on at any point of the take.
    opened: Opened,
}

/// The take file the writer writes: GStreamer's [`TakeWriter`], or a test's.
trait TakeSink {
    fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()>;
    fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()>;
    fn finish(self, end_ms: u64) -> anyhow::Result<()>;
}

impl TakeSink for TakeWriter {
    fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()> {
        TakeWriter::video(self, t_ms, bgra)
    }

    fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
        TakeWriter::audio(self, t_ms, pcm)
    }

    fn finish(self, end_ms: u64) -> anyhow::Result<()> {
        TakeWriter::finish(self, end_ms)
    }
}

impl SidecarSink for AudioFileWriter {
    fn write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
        AudioFileWriter::write(self, start_ms, pcm)
    }

    fn finish(self, end_ms: u64) -> anyhow::Result<()> {
        AudioFileWriter::finish(self, end_ms)
    }

    fn path(&self) -> &Path {
        AudioFileWriter::path(self)
    }
}

/// The audio the writer mixes in: Pulse's [`AudioCapture`], or a test's.
trait MixSource {
    fn pull(&mut self, t_ms: u64, paused: bool) -> Split;
    fn mic_lost(&self) -> bool;
    fn drop_mic(&mut self);
    /// Turns the mic on from `id` (as the settings name it) from now on.
    fn add_mic(&mut self, id: &str) -> anyhow::Result<()>;
    /// Turns computer audio on from now on.
    fn add_computer(&mut self) -> anyhow::Result<()>;
    /// Each source that was on at any point.
    fn opened(&self) -> Opened;
    /// Closes a mic just turned on that nobody waits for; `was_opened`: it had been on before.
    fn cancel_mic(&mut self, was_opened: bool);
    /// Closes computer audio just turned on that nobody waits for.
    fn cancel_computer(&mut self);
    /// Mutes or unmutes the mic (a test's audio may ignore it).
    fn set_mic_muted(&mut self, _muted: bool) {}
    /// Mutes or unmutes computer audio (a test's audio may ignore it).
    fn set_computer_audio_muted(&mut self, _muted: bool) {}
}

impl MixSource for AudioCapture {
    fn pull(&mut self, t_ms: u64, paused: bool) -> Split {
        AudioCapture::pull(self, t_ms, paused)
    }

    fn mic_lost(&self) -> bool {
        AudioCapture::mic_lost(self)
    }

    fn drop_mic(&mut self) {
        AudioCapture::drop_mic(self)
    }

    fn add_mic(&mut self, id: &str) -> anyhow::Result<()> {
        AudioCapture::add_mic(self, id)
    }

    fn add_computer(&mut self) -> anyhow::Result<()> {
        AudioCapture::add_computer(self)
    }

    fn opened(&self) -> Opened {
        AudioCapture::opened(self)
    }

    fn cancel_mic(&mut self, was_opened: bool) {
        AudioCapture::cancel_mic(self, was_opened)
    }

    fn cancel_computer(&mut self) {
        AudioCapture::cancel_computer(self)
    }

    fn set_mic_muted(&mut self, muted: bool) {
        AudioCapture::set_mic_muted(self, muted)
    }

    fn set_computer_audio_muted(&mut self, muted: bool) {
        AudioCapture::set_computer_audio_muted(self, muted)
    }
}

/// Makes the take file at the take's size, with an audio track or not.
type MakeTake<T> = Box<dyn FnMut((u32, u32), bool) -> anyhow::Result<T>>;
/// Makes a source's sidecar.
type MakeSidecar<S> = Box<dyn FnMut(Track) -> anyhow::Result<S>>;

/// The mic and computer audio, as far as they open: a source that can't open is logged and
/// left closed (it can be turned on later), so the take still has its audio track. None only
/// when GStreamer can't start the capture.
fn open_audio(mic: Option<&str>, computer: bool) -> (Option<AudioCapture>, Opened) {
    match AudioCapture::start(mic, computer) {
        Ok(a) => {
            let opened = a.opened();
            (Some(a), opened)
        }
        Err(e) => {
            eprintln!("recording: audio can't be recorded ({e:#}); going on without it");
            (None, Opened::default())
        }
    }
}

/// The writer thread's state: owns the take writer, the sidecars and the audio capture.
struct Writer<T: TakeSink = TakeWriter, A: MixSource = AudioCapture, S: SidecarSink = AudioFileWriter>
{
    make: MakeTake<T>,
    make_sidecar: MakeSidecar<S>,
    shared: Arc<Shared>,
    audio: Option<A>,
    /// Each source alone, beside the take, made with it.
    sidecars: Sidecars<S>,
    /// Audio frames handed to the writer so far.
    audio_frames: u64,
    last_pull: Instant,
    mic_reported: bool,
    take: Option<T>,
    /// Why writing stopped, once it has.
    broken: Option<String>,
    pacer: Pacer,
    /// The newest frame, without rings: the last one written, or one the pacer held back.
    last: Option<Vec<u8>>,
    /// The take time of `last` while it was held back and isn't in the take yet.
    held: Option<u64>,
    /// Whether the last frame written had a ring in it.
    ringed: bool,
    fallback: (u32, u32),
}

impl<T: TakeSink, A: MixSource, S: SidecarSink + Send> Writer<T, A, S> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        make: MakeTake<T>,
        make_sidecar: MakeSidecar<S>,
        fps: u32,
        audio: Option<A>,
        mic_reported: bool,
        fallback: (u32, u32),
        shared: Arc<Shared>,
    ) -> Self {
        Writer {
            make,
            make_sidecar,
            shared,
            audio,
            sidecars: Sidecars::default(),
            audio_frames: 0,
            last_pull: Instant::now(),
            mic_reported,
            take: None,
            broken: None,
            pacer: Pacer::new(fps),
            last: None,
            held: None,
            ringed: false,
            fallback,
        }
    }

    fn size(&self) -> (u32, u32) {
        self.shared.size().unwrap_or(self.fallback)
    }

    fn break_with(&mut self, e: anyhow::Error) {
        let why = format!("writing the recording failed: {e:#}");
        self.shared.fail(why.clone());
        self.broken = Some(why);
        self.take = None;
        // Dropped unfinished: their part files go.
        self.sidecars = Sidecars::default();
    }

    /// The take writer, made with the take's size on first use.
    fn ensure(&mut self) -> bool {
        if self.broken.is_some() {
            return false;
        }
        if self.take.is_none() {
            let (size, audio) = (self.size(), self.audio.is_some());
            match (self.make)(size, audio) {
                Ok(t) => {
                    self.take = Some(t);
                    // Both sidecars from the start: one source turned on late would have left the
                    // other's earlier sound out of its own file. Kept at the end only if both were on.
                    self.sidecars = Sidecars::open(audio, audio, &mut self.make_sidecar);
                }
                Err(e) => {
                    self.break_with(e);
                    return false;
                }
            }
        }
        true
    }

    fn frame(&mut self, t_ms: u64, bgra: Vec<u8>) {
        if !self.ensure() {
            return;
        }
        if self.pacer.admit(t_ms) {
            self.write(t_ms, bgra);
        } else {
            // Too soon after the last one, but it is what the screen shows now: it goes in
            // at the next slot (`catch_up`), at a pause or at the end.
            self.last = Some(bgra);
            self.held = Some(t_ms);
        }
    }

    /// Writes `clean` at `t_ms` with the click rings of that time drawn on a copy.
    fn write(&mut self, t_ms: u64, clean: Vec<u8>) {
        let (w, h) = self.size();
        let mut ringed = None;
        if self.shared.rings_at(t_ms) {
            let mut px = clean.clone();
            if self.shared.draw_clicks(&mut px, w, h, t_ms) {
                ringed = Some(px);
            }
        }
        let written = self
            .take
            .as_mut()
            .map(|wr| wr.video(t_ms, ringed.as_deref().unwrap_or(&clean)));
        match written {
            Some(Err(e)) => self.break_with(e),
            _ => {
                self.last = Some(clean);
                self.held = None;
                self.ringed = ringed.is_some();
            }
        }
    }

    /// On each tick, at take time `t_ms`, once the pacer has a slot: a frame it held back,
    /// and the last frame again while a ring fades and once after it has gone (Mutter sends
    /// no frame for a click on a still screen).
    fn catch_up(&mut self, t_ms: u64) {
        let due = self.held.is_some() || self.ringed || self.shared.rings_at(t_ms);
        if !due || self.last.is_none() {
            return;
        }
        if !self.ensure() || !self.pacer.admit(t_ms) {
            return;
        }
        if let Some(clean) = self.last.take() {
            self.write(t_ms, clean);
        }
    }

    /// The newest frame again at the pause, so the stretch keeps its length.
    fn pause(&mut self, t_ms: u64) {
        if let (Some(w), Some(last)) = (self.take.as_mut(), self.last.as_ref()) {
            self.held = None;
            if let Err(e) = w.video(t_ms, last) {
                self.break_with(e);
            }
        }
    }

    /// Hands the mix up to take time `t_ms` to the writer. Paused (`None`), or before the
    /// stretch's first frame, take time stands still: what was captured is dropped.
    fn pull(&mut self, t_ms: Option<u64>) {
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        let started = lock(&self.shared.clock).started();
        let Some(t_ms) = t_ms.filter(|_| started) else {
            audio.pull(0, true);
            return;
        };
        // The first frame is in but the take writer isn't made yet: the audio waits.
        let Some(take) = self.take.as_mut() else {
            return;
        };
        let start_ms = self.audio_frames * 1000 / MIX_RATE;
        let split = audio.pull(t_ms, false);
        if split.mix.is_empty() {
            return;
        }
        self.audio_frames += split.mix.len() as u64 / 2;
        if let Err(e) = take.audio(start_ms, &split.mix) {
            self.break_with(e);
            return;
        }
        // Each source alone, at the same take time.
        self.sidecars.write(start_ms, &split);
    }

    /// Every 20 ms: held frames and rings, audio, a lost mic, and the tap while the screen is
    /// still.
    fn tick(&mut self) {
        let (now, started) = {
            let clock = lock(&self.shared.clock);
            (clock.event_time(now_secs()), clock.started())
        };
        if let Some(t) = now.filter(|_| started) {
            self.catch_up(t);
        }
        // Until take time runs, the mix is dropped on every tick, so little of it waits.
        if !started || self.last_pull.elapsed() >= AUDIO_EVERY {
            self.last_pull = Instant::now();
            self.pull(now);
        }
        if !self.mic_reported && self.audio.as_ref().is_some_and(|a| a.mic_lost()) {
            self.mic_reported = true;
            eprintln!("recording: the microphone went away");
            self.shared.send(RecorderEvent::MicLost);
        }
        self.shared.repeat_tap();
    }

    fn drop_mic(&mut self) {
        self.mic_reported = true;
        if let Some(a) = self.audio.as_mut() {
            a.drop_mic();
        }
    }

    /// Turns the mic on from `id` mid-take; a mic reported lost earlier is reported again if it
    /// is lost again.
    fn add_mic(&mut self, id: &str) -> anyhow::Result<()> {
        let a = self.audio.as_mut().ok_or_else(|| anyhow!("this take has no audio track"))?;
        a.add_mic(id)?;
        self.mic_reported = false;
        Ok(())
    }

    /// Turns computer audio on mid-take.
    fn add_computer(&mut self) -> anyhow::Result<()> {
        let a = self.audio.as_mut().ok_or_else(|| anyhow!("this take has no audio track"))?;
        a.add_computer()
    }

    /// `add_mic`, answering on `reply`. When the asker has gone (it timed out) and the mic did
    /// turn on, it is closed again: a turn-on the session was told failed must not record.
    fn answer_add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>) {
        let was = self.audio.as_ref().is_some_and(|a| a.opened().mic);
        let result = self.add_mic(id);
        let on = result.is_ok();
        if reply.send(result).is_err() && on {
            eprintln!("recording: the microphone opened too late; closing it");
            if let Some(a) = self.audio.as_mut() {
                a.cancel_mic(was);
            }
            self.mic_reported = true;
        }
    }

    /// As `answer_add_mic`, for computer audio.
    fn answer_add_computer(&mut self, reply: Sender<anyhow::Result<()>>) {
        let was = self.audio.as_ref().is_some_and(|a| a.opened().computer);
        let result = self.add_computer();
        let on = result.is_ok();
        if reply.send(result).is_err() && on && !was {
            eprintln!("recording: computer audio opened too late; closing it");
            if let Some(a) = self.audio.as_mut() {
                a.cancel_computer();
            }
        }
    }

    fn set_mic_muted(&mut self, muted: bool) {
        if let Some(a) = self.audio.as_mut() {
            a.set_mic_muted(muted);
        }
    }

    fn set_computer_audio_muted(&mut self, muted: bool) {
        if let Some(a) = self.audio.as_mut() {
            a.set_computer_audio_muted(muted);
        }
    }

    fn finish(&mut self, end_ms: u64) -> anyhow::Result<Written> {
        let written = self.finish_take(end_ms);
        let sidecars = std::mem::take(&mut self.sidecars);
        // The sources apart mean something only when both were on at some point.
        if written.as_ref().is_ok_and(|w| w.opened.mic && w.opened.computer) {
            // Both at once: stop waits on one encoder's end, not on each in turn.
            sidecars.finish_at_once(end_ms);
        } else {
            // A take that failed, or had one source or none, keeps no sidecars: dropped now,
            // their part files with them.
            drop(sidecars);
        }
        written
    }

    /// Ends the take file at `end_ms`; the sidecars are left to `finish`.
    fn finish_take(&mut self, end_ms: u64) -> anyhow::Result<Written> {
        if let Some(why) = &self.broken {
            bail!("{why}");
        }
        if !self.ensure() {
            bail!("{}", self.broken.clone().unwrap_or_default());
        }
        let size = self.size();
        if self.last.is_none() {
            // No frame came (an instant stop): a black one, so the take is still a video.
            let mut black = vec![0u8; size.0 as usize * size.1 as usize * 4];
            black.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            if let Some(take) = self.take.as_mut() {
                take.video(0, &black)?;
            }
            self.last = Some(black);
        }
        // A frame the pacer held back is the last thing on screen: in at its own time.
        if let (Some(t), Some(take), Some(last)) = (self.held.take(), self.take.as_mut(), self.last.as_ref()) {
            take.video(t.min(end_ms), last)?;
        }
        if !lock(&self.shared.clock).is_paused() {
            self.pull(Some(end_ms));
            if let Some(why) = &self.broken {
                bail!("{why}");
            }
        }
        let take = self.take.take().context("no take writer")?;
        take.finish(end_ms)?;
        Ok(Written {
            size,
            audio: self.audio.is_some(),
            opened: self.audio.as_ref().map(MixSource::opened).unwrap_or_default(),
        })
    }
}

/// Starts the writer thread, which opens the audio first. Returns its thread and the audio
/// that opened. The take is made at the take's size once the first frame (or the capture)
/// gives it, else at `fallback`.
fn spawn_writer(
    path: PathBuf,
    fps: u32,
    mic: Option<String>,
    computer: bool,
    fallback: (u32, u32),
    shared: Arc<Shared>,
    queue: Arc<Queue>,
) -> anyhow::Result<(JoinHandle<()>, Opened)> {
    let (opened_tx, opened_rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("recording-writer".into())
        .spawn(move || {
            let _close = CloseOnDrop(queue.clone());
            let (audio, opened) = open_audio(mic.as_deref(), computer);
            let _ = opened_tx.send(opened);
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let make: MakeTake<TakeWriter> =
                Box::new(move |(w, h), audio| TakeWriter::create(&path, w, h, fps, audio));
            let make_sidecar: MakeSidecar<AudioFileWriter> = Box::new(move |t| {
                AudioFileWriter::create(&dir.join(format!("{}.webm", stem(t))))
            });
            // A mic asked for that didn't open has nothing to report lost (the session reads
            // `opened()`); one turned on later is reported lost like any.
            let mut w: Writer = Writer::new(
                make,
                make_sidecar,
                fps,
                audio,
                !opened.mic,
                fallback,
                shared,
            );
            loop {
                match queue.recv_timeout(AUDIO_EVERY) {
                    Recv::Msg(WriterMsg::Frame(t, bgra)) => w.frame(t, bgra),
                    Recv::Msg(WriterMsg::Pause(t)) => w.pause(t),
                    Recv::Msg(WriterMsg::DropMic) => w.drop_mic(),
                    Recv::Msg(WriterMsg::AddMic(id, reply)) => {
                        w.answer_add_mic(&id, reply);
                    }
                    Recv::Msg(WriterMsg::AddComputer(reply)) => {
                        w.answer_add_computer(reply);
                    }
                    Recv::Msg(WriterMsg::MuteMic(muted)) => w.set_mic_muted(muted),
                    Recv::Msg(WriterMsg::MuteComputer(muted)) => w.set_computer_audio_muted(muted),
                    Recv::Msg(WriterMsg::Stop(end, reply)) => {
                        let _ = reply.send(w.finish(end));
                        return;
                    }
                    Recv::Timeout => {}
                    // Discarded: the take writer is dropped unfinished.
                    Recv::Closed => return,
                }
                w.tick();
            }
        })
        .context("starting the recording writer")?;
    let opened = opened_rx
        .recv()
        .map_err(|_| anyhow!("the recording writer ended"))?;
    Ok((thread, opened))
}

/// A take in progress.
struct Active {
    dir: PathBuf,
    fps: u32,
    shared: Arc<Shared>,
    /// Dropped on shutdown: stops the pipeline and closes the portal session.
    capture: Option<Capture>,
    queue: Arc<Queue>,
    writer: Option<JoinHandle<()>>,
    hook: Option<ClickHook>,
    /// The sources that were on when the take started; later ones are the writer's to say.
    opened: Opened,
    /// Take time where the current stretch of recording started.
    stretch_start: u64,
    /// Take time of the pause, while paused.
    paused_at: Option<u64>,
}

impl Active {
    /// The take time now (the pause's while paused).
    fn now_ms(&self) -> u64 {
        match self.paused_at {
            Some(t) => t,
            None => lock(&self.shared.clock)
                .event_time(now_secs())
                .unwrap_or(self.stretch_start),
        }
    }

    /// No more events, frames or clicks; the portal session is closed. The writer is left to
    /// the caller.
    fn shut_down(&mut self) {
        self.shared.stop_sending();
        // Blocks on D-Bus and on the pipeline reaching Null: from this thread, never from a
        // GStreamer one.
        drop(self.capture.take());
        drop(self.hook.take());
    }
}

impl Drop for Active {
    /// A take dropped without stop or discard (the recorder dropped mid-take): the capture
    /// stops, the writer sees its queue close and ends, so no thread or pipeline is left.
    fn drop(&mut self) {
        self.shut_down();
        self.queue.close();
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

pub struct LinuxRecorder {
    token_file: PathBuf,
    /// The displays to record from; `None` asks GTK (through the app) each time.
    displays: Option<Vec<Display>>,
    active: Mutex<Option<Active>>,
}

impl LinuxRecorder {
    /// `token_file`: the ScreenCast restore token for this launch context
    /// (`linux_capture::launch_token_file`).
    pub fn new(token_file: PathBuf) -> LinuxRecorder {
        LinuxRecorder {
            token_file,
            displays: None,
            active: Mutex::new(None),
        }
    }

    /// With a fixed display list, for tests (there is no app to ask GTK through).
    #[cfg(test)]
    fn with_displays(token_file: PathBuf, displays: Vec<Display>) -> LinuxRecorder {
        LinuxRecorder {
            displays: Some(displays),
            ..LinuxRecorder::new(token_file)
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        lock(&self.active)
    }

    /// Sends the writer a message that asks it for something and waits for its answer (at most
    /// [`ADD_TIMEOUT`]). The recorder's lock is let go before the wait, so a stop isn't held up.
    fn ask_writer(
        &self,
        msg: impl FnOnce(Sender<anyhow::Result<()>>) -> WriterMsg,
    ) -> anyhow::Result<()> {
        let queue = {
            let guard = self.lock();
            let a = guard.as_ref().ok_or_else(|| anyhow!("Nothing is recording"))?;
            a.queue.clone()
        };
        let (tx, rx) = mpsc::channel();
        anyhow::ensure!(queue.push(msg(tx)), "the recording writer ended");
        match rx.recv_timeout(ADD_TIMEOUT) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => bail!("the audio source took too long to open"),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("the recording writer ended"),
        }
    }

    fn display(&self, id: u32) -> anyhow::Result<Display> {
        let displays = match &self.displays {
            Some(d) => d.clone(),
            None => linux_grab::displays(),
        };
        displays
            .into_iter()
            .find(|d| d.id == id)
            .ok_or_else(|| anyhow!("display {id} isn't available"))
    }

    fn start_take(&self, dir: &Path, opts: StartOptions, events: Sender<RecorderEvent>) -> anyhow::Result<Active> {
        let (display, area) = match &opts.source {
            Source::Display { id } => (self.display(*id)?, None),
            Source::Area { display, rect } => (self.display(*display)?, Some(*rect)),
            Source::Window { .. } => bail!("Window recording isn't available on Linux"),
        };
        let rect = area.unwrap_or(display.frame);
        let shared = Shared::new(events, rect, opts.show_clicks);
        let queue = Queue::new();
        let path = dir.join(TAKE);
        let fallback = recording_size((rect.w, rect.h), linux_grab::display_scale(display.id)).0;
        let (writer, opened) = spawn_writer(
            path.clone(),
            opts.fps,
            opts.mic_device.clone(),
            opts.computer_audio,
            fallback,
            shared.clone(),
            queue.clone(),
        )?;
        let (frames, frame_queue, lost) = (shared.clone(), queue.clone(), shared.clone());
        let capture = Capture::start(
            &self.token_file,
            display,
            area,
            move |bgra, w, h, stride, arrival| on_frame(&frames, &frame_queue, bgra, w, h, stride, arrival),
            move || lost.source_lost(),
        );
        let capture = match capture {
            Ok(c) => c,
            Err(e) => {
                shared.stop_sending();
                queue.close();
                let _ = writer.join();
                let _ = std::fs::remove_file(&path);
                remove_sidecars(dir);
                return Err(e);
            }
        };
        // The take's size from the stream, if no frame has come yet (a still screen).
        let (w, h) = capture.size();
        if w > 0 && h > 0 {
            shared.size_for(w, h);
        }
        let clicks = shared.clone();
        let hook = ClickHook::start(move |at, when| clicks.click(at, when));
        // Started: the bounds, tap frames and events held back so far go out.
        shared.started();
        Ok(Active {
            dir: dir.to_path_buf(),
            fps: opts.fps,
            shared,
            capture: Some(capture),
            queue,
            writer: Some(writer),
            hook,
            opened,
            stretch_start: 0,
            paused_at: None,
        })
    }
}

impl Recorder for LinuxRecorder {
    fn supported(&self) -> bool {
        os_supported()
    }

    /// Linux has no mic permission to ask for.
    fn mic_permission(&self) -> Permission {
        Permission::Allowed
    }

    fn request_mic(&self) {}

    fn unsupported_reason(&self) -> Option<&'static str> {
        refused_here()
    }

    fn start(
        &self,
        dir: &Path,
        opts: StartOptions,
        events: Sender<RecorderEvent>,
    ) -> anyhow::Result<()> {
        if matches!(opts.source, Source::Window { .. }) {
            bail!("Window recording isn't available on Linux");
        }
        // The portal is asked in the background: a start soon after launch waits for it.
        if wait_supported(PORTAL_WAIT) != Some(true) {
            bail!("{}", refused_here().map(str::to_string).unwrap_or_else(crate::recording::session::unsupported));
        }
        let mut active = self.lock();
        anyhow::ensure!(active.is_none(), "A recording is already running");
        *active = Some(self.start_take(dir, opts, events)?);
        Ok(())
    }

    fn pause(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        if a.paused_at.is_some() {
            return Ok(());
        }
        let t = {
            let mut clock = lock(&a.shared.clock);
            let t = clock.event_time(now_secs()).unwrap_or(a.stretch_start);
            clock.pause();
            // The stretch lasted until now, frames or not (a still screen sends none).
            clock.set_segment_length(Some(t.saturating_sub(a.stretch_start) as f64));
            t
        };
        a.paused_at = Some(t);
        a.stretch_start = t;
        // The last frame lasts until the pause.
        anyhow::ensure!(a.queue.push(WriterMsg::Pause(t)), "the recording writer ended");
        Ok(())
    }

    fn resume(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        if a.paused_at.take().is_none() {
            return Ok(());
        }
        let mut clock = lock(&a.shared.clock);
        clock.resume();
        // The take goes on from now, whenever the next frame comes.
        clock.frame_time(now_secs(), true);
        Ok(())
    }

    fn drop_mic(&self) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // The mix goes on without the mic; the take keeps one writer, so nothing restarts.
        anyhow::ensure!(a.queue.push(WriterMsg::DropMic), "the recording writer ended");
        Ok(())
    }

    fn set_mic_muted(&self, muted: bool) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        anyhow::ensure!(a.queue.push(WriterMsg::MuteMic(muted)), "the recording writer ended");
        Ok(())
    }

    fn set_computer_audio_muted(&self, muted: bool) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        anyhow::ensure!(a.queue.push(WriterMsg::MuteComputer(muted)), "the recording writer ended");
        Ok(())
    }

    fn add_mic(&self, device: &str) -> anyhow::Result<()> {
        self.ask_writer(|reply| WriterMsg::AddMic(device.to_string(), reply))
    }

    fn add_computer_audio(&self) -> anyhow::Result<()> {
        self.ask_writer(WriterMsg::AddComputer)
    }

    fn opened(&self) -> Option<Opened> {
        self.lock().as_ref().map(|a| a.opened)
    }

    fn stop(&self) -> anyhow::Result<TakeInfo> {
        let mut a = self
            .lock()
            .take()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // After the capture has stopped: every frame written was stamped before `end`, so the
        // take never runs past its `duration_ms`.
        a.shut_down();
        let end = a.now_ms();
        let (tx, rx) = mpsc::channel();
        let written = if a.queue.push(WriterMsg::Stop(end, tx)) {
            rx.recv().unwrap_or_else(|_| Err(anyhow!("the recording writer ended")))
        } else {
            Err(anyhow!("the recording writer ended"))
        };
        if let Some(w) = a.writer.take() {
            let _ = w.join();
        }
        let written = written?;
        Ok(TakeInfo {
            path: a.dir.join(TAKE),
            duration_ms: end,
            width: written.size.0,
            height: written.size.1,
            fps: a.fps,
            audio: if written.audio {
                Audio::of(written.opened.mic, written.opened.computer)
            } else {
                Audio::None
            },
            sidecars_pending: false,
        })
    }

    fn discard(&self) {
        let Some(mut a) = self.lock().take() else {
            return;
        };
        a.shut_down();
        // The writer sees its queue close and drops the take unfinished.
        a.queue.close();
        if let Some(w) = a.writer.take() {
            let _ = w.join();
        }
        let _ = std::fs::remove_file(a.dir.join(TAKE));
        remove_sidecars(&a.dir);
    }

    fn video_ext(&self) -> &'static str {
        linux_gst::video_ext()
    }

    /// X11 with XInput 2.1 (the click hook starts there); never on Wayland.
    fn sees_clicks(&self) -> bool {
        ClickHook::available()
    }

    fn export_mp4(
        &self,
        take: &Path,
        trim: Trim,
        audio: &ExportAudio,
        out: &Path,
        progress: &dyn Fn(u8),
    ) -> anyhow::Result<()> {
        linux_gst::export_range(take, trim, audio, out, progress)
    }
}

#[cfg(test)]
mod writer_tests {
    use super::*;
    use crate::recording::capture_rules::{frames_due, Mixer, Split};

    /// What a fake take file was given.
    #[derive(Default)]
    struct Log {
        /// (take ms, first byte) of each video frame.
        video: Vec<(u64, u8)>,
        audio: Vec<(u64, usize)>,
        end: Option<u64>,
        /// The take's finish fails.
        fail_finish: bool,
        /// Whether the take file was made with an audio track.
        made_with_audio: Option<bool>,
    }

    struct FakeTake(Arc<Mutex<Log>>);

    impl TakeSink for FakeTake {
        fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()> {
            self.0.lock().unwrap().video.push((t_ms, bgra[0]));
            Ok(())
        }

        fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
            self.0.lock().unwrap().audio.push((t_ms, pcm.len()));
            Ok(())
        }

        fn finish(self, end_ms: u64) -> anyhow::Result<()> {
            let mut log = self.0.lock().unwrap();
            anyhow::ensure!(!log.fail_finish, "the disk is full");
            log.end = Some(end_ms);
            Ok(())
        }
    }

    struct FakeAudio {
        mixer: Mixer,
        emitted: u64,
        dropped: bool,
        /// What `mic_lost` says.
        lost: bool,
        /// A mic turned on fails.
        fail_mic: bool,
        mic_open: bool,
        computer_open: bool,
        /// Which sources are open: what the take began with and what was added.
        opened: Opened,
    }

    impl FakeAudio {
        fn new(channels: usize, opened: Opened) -> FakeAudio {
            FakeAudio {
                mixer: Mixer::new(channels),
                emitted: 0,
                dropped: false,
                lost: false,
                fail_mic: false,
                mic_open: false,
                computer_open: false,
                opened,
            }
        }
    }

    impl MixSource for FakeAudio {
        fn pull(&mut self, t_ms: u64, paused: bool) -> Split {
            if paused {
                self.mixer.clear();
                return Split::default();
            }
            let n = frames_due(t_ms, self.emitted);
            self.emitted += n as u64;
            self.mixer.take_split(n, 1)
        }

        fn mic_lost(&self) -> bool {
            self.lost
        }

        fn add_mic(&mut self, _id: &str) -> anyhow::Result<()> {
            anyhow::ensure!(!self.fail_mic, "no such microphone");
            self.opened.mic = true;
            self.mic_open = true;
            self.lost = false;
            Ok(())
        }

        fn add_computer(&mut self) -> anyhow::Result<()> {
            self.opened.computer = true;
            self.computer_open = true;
            Ok(())
        }

        fn opened(&self) -> Opened {
            self.opened
        }

        fn cancel_mic(&mut self, was_opened: bool) {
            self.mic_open = false;
            self.opened.mic = was_opened;
        }

        fn cancel_computer(&mut self) {
            self.computer_open = false;
            self.opened.computer = false;
        }

        fn drop_mic(&mut self) {
            self.dropped = true;
        }
    }

    const SIZE: (u32, u32) = (4, 2);

    fn frame(v: u8) -> Vec<u8> {
        vec![v; (SIZE.0 * SIZE.1 * 4) as usize]
    }

    fn shared(show_clicks: bool) -> (Arc<Shared>, mpsc::Receiver<RecorderEvent>) {
        let (tx, rx) = mpsc::channel();
        let s = Shared::new(tx, Rect { x: 0.0, y: 0.0, w: 4.0, h: 2.0 }, show_clicks);
        s.started();
        s.size_for(SIZE.0, SIZE.1);
        (s, rx)
    }

    /// A fake sidecar: its part file (as `AudioFileWriter` names it) while written, renamed by
    /// `finish`, removed when dropped unfinished; writes logged, failing when told to.
    struct FakeSidecar {
        path: PathBuf,
        part: PathBuf,
        log: SidecarLog,
        track: Track,
        fail: bool,
    }

    impl SidecarSink for FakeSidecar {
        fn write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
            anyhow::ensure!(!self.fail, "the disk is full");
            self.log.lock().unwrap().push((self.track, start_ms, pcm.to_vec()));
            Ok(())
        }

        fn finish(self, _end_ms: u64) -> anyhow::Result<()> {
            std::fs::rename(&self.part, &self.path)?;
            Ok(())
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for FakeSidecar {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.part);
        }
    }

    /// What the fake sidecars in a folder were given.
    type SidecarLog = Arc<Mutex<Vec<(Track, u64, Vec<i16>)>>>;

    /// Fake sidecars in `dir`, the `fail` one failing on write.
    fn fake_sidecars(dir: &Path, fail: Option<Track>) -> (MakeSidecar<FakeSidecar>, SidecarLog) {
        let log = SidecarLog::default();
        let to = log.clone();
        let dir = dir.to_path_buf();
        let make: MakeSidecar<FakeSidecar> = Box::new(move |t| {
            let path = dir.join(format!("{}.webm", stem(t)));
            let part = temp_path(&path);
            std::fs::write(&part, b"")?;
            Ok(FakeSidecar { path, part, log: to.clone(), track: t, fail: fail == Some(t) })
        });
        (make, log)
    }

    fn writer<A: MixSource>(
        audio: Option<A>,
        show_clicks: bool,
    ) -> (Writer<FakeTake, A, FakeSidecar>, Arc<Mutex<Log>>, Arc<Shared>) {
        let (make_sidecar, _) = fake_sidecars(&std::env::temp_dir(), None);
        writer_with(audio, show_clicks, make_sidecar)
    }

    fn writer_with<A: MixSource>(
        audio: Option<A>,
        show_clicks: bool,
        make_sidecar: MakeSidecar<FakeSidecar>,
    ) -> (Writer<FakeTake, A, FakeSidecar>, Arc<Mutex<Log>>, Arc<Shared>) {
        let (w, log, shared, _) = writer_events(audio, show_clicks, true, make_sidecar);
        (w, log, shared)
    }

    /// A test writer, what its take file was given, its shared state and the events it sends.
    type WithEvents<A> = (
        Writer<FakeTake, A, FakeSidecar>,
        Arc<Mutex<Log>>,
        Arc<Shared>,
        mpsc::Receiver<RecorderEvent>,
    );

    /// As `writer_with`, with the events the writer sends, and whether a mic that is lost has
    /// already been reported.
    fn writer_events<A: MixSource>(
        audio: Option<A>,
        show_clicks: bool,
        mic_reported: bool,
        make_sidecar: MakeSidecar<FakeSidecar>,
    ) -> WithEvents<A> {
        let log = Arc::new(Mutex::new(Log::default()));
        let to = log.clone();
        let make: MakeTake<FakeTake> = Box::new(move |_, audio| {
            to.lock().unwrap().made_with_audio = Some(audio);
            Ok(FakeTake(to.clone()))
        });
        let (shared, rx) = shared(show_clicks);
        let w = Writer::new(make, make_sidecar, 30, audio, mic_reported, SIZE, shared.clone());
        (w, log, shared, rx)
    }

    /// The files in `dir`, sorted.
    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// 100 ms of `v` on both channels.
    fn tone(v: f32) -> Vec<f32> {
        vec![v; 4800 * 2]
    }

    /// Records 100 ms of the mic at 0.5 and computer audio at 0.25 into a writer with the
    /// sources `opened`, and finishes the take at 120 ms.
    fn record_both(
        opened: Opened,
        make_sidecar: MakeSidecar<FakeSidecar>,
    ) -> (anyhow::Result<Written>, Arc<Mutex<Log>>) {
        // Source 0 is computer audio, 1 the mic (as `FakeAudio` splits).
        let audio = FakeAudio::new(2, opened);
        let (mut w, log, shared) = writer_with(Some(audio), false, make_sidecar);
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        let mixer = &mut w.audio.as_mut().unwrap().mixer;
        mixer.push(1, &tone(0.5));
        mixer.push(0, &tone(0.25));
        w.pull(Some(100));
        (w.finish(120), log)
    }

    /// A take with both sources writes each alone beside it, at the mix's take time; one with
    /// one source writes neither.
    #[test]
    fn writer_writes_sidecars_for_both() {
        let dir = tempfile::tempdir().unwrap();
        let (make, sidecars) = fake_sidecars(dir.path(), None);
        let both = Opened { mic: true, computer: true };
        let (written, log) = record_both(both, make);
        assert!(written.unwrap().audio);
        assert_eq!(files(dir.path()), ["computer.webm", "mic.webm"]);
        let log = log.lock().unwrap();
        let sidecars = sidecars.lock().unwrap();
        let (h, q) = (16384, 8192);
        // The 100 ms pulled, then the rest to the end, each where the mix went.
        assert_eq!(log.audio, [(0, 4800 * 2), (100, 960 * 2)]);
        assert_eq!(sidecars.len(), 4);
        for ((track, at, pcm), level) in sidecars.iter().zip([h, q]) {
            assert_eq!((*at, pcm.len()), log.audio[0], "{track:?}");
            assert!(pcm.iter().all(|s| *s == level), "{track:?} is only itself");
        }
        for (_, at, pcm) in &sidecars[2..] {
            assert_eq!((*at, pcm.len()), log.audio[1]);
            assert!(pcm.iter().all(|s| *s == 0));
        }
        let tracks: Vec<_> = sidecars.iter().map(|s| s.0).collect();
        assert_eq!(tracks, [Track::Mic, Track::Computer, Track::Mic, Track::Computer]);

        for opened in [
            Opened { mic: true, computer: false },
            Opened { mic: false, computer: true },
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (make, _) = fake_sidecars(dir.path(), None);
            let (written, _) = record_both(opened, make);
            assert!(written.unwrap().audio);
            assert!(files(dir.path()).is_empty(), "{opened:?}: {:?}", files(dir.path()));
        }
    }

    /// A sidecar that can't be written leaves both out; the take is written as ever.
    #[test]
    fn a_failed_sidecar_keeps_the_take() {
        for fail in [Track::Mic, Track::Computer] {
            let dir = tempfile::tempdir().unwrap();
            let (make, _) = fake_sidecars(dir.path(), Some(fail));
            let both = Opened { mic: true, computer: true };
            let (written, log) = record_both(both, make);
            assert!(written.expect("the take").audio);
            let log = log.lock().unwrap();
            assert_eq!(log.end, Some(120));
            assert_eq!(log.audio.len(), 2, "the mix to 100 ms and to the end");
            assert!(files(dir.path()).is_empty(), "{fail:?}: {:?}", files(dir.path()));
        }
    }

    /// A take that can't be finished takes its sidecars' part files with it right then, not
    /// when the writer goes.
    #[test]
    fn a_failed_take_removes_the_sidecar_parts_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let both = Opened { mic: true, computer: true };
        let audio = FakeAudio::new(2, both);
        let (mut w, log, shared) = writer_with(Some(audio), false, make);
        log.lock().unwrap().fail_finish = true;
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        assert_eq!(files(dir.path()), [".computer.webm.part", ".mic.webm.part"]);
        assert!(w.finish(120).is_err());
        // The writer is still here; its sidecars' parts are gone.
        assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));
        drop(w);
    }

    /// The take has its audio track whatever opened, silent when nothing did; no sidecar is
    /// left.
    #[test]
    fn a_take_with_no_source_still_has_its_audio_track() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let audio = FakeAudio::new(2, Opened::default());
        let (mut w, log, shared) = writer_with(Some(audio), false, make);
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        let written = w.finish(120).unwrap();
        assert!(written.audio);
        assert_eq!(written.opened, Opened::default());
        assert_eq!(log.lock().unwrap().made_with_audio, Some(true));
        assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));
    }

    /// A source turned on mid-take is in the take, and with both on the sidecars are kept, each
    /// written for the whole take.
    #[test]
    fn writer_turns_a_source_on_mid_take() {
        let dir = tempfile::tempdir().unwrap();
        let (make, sidecars) = fake_sidecars(dir.path(), None);
        let audio = FakeAudio::new(2, Opened::default());
        let (mut w, _, shared) = writer_with(Some(audio), false, make);
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        assert!(w.add_mic("vmic").is_ok());
        assert!(w.add_computer().is_ok());
        w.pull(Some(100));
        let written = w.finish(120).unwrap();
        assert_eq!(written.opened, Opened { mic: true, computer: true });
        assert_eq!(files(dir.path()), ["computer.webm", "mic.webm"]);
        for track in [Track::Mic, Track::Computer] {
            let frames: usize = sidecars
                .lock()
                .unwrap()
                .iter()
                .filter(|(t, ..)| *t == track)
                .map(|(_, _, pcm)| pcm.len() / 2)
                .sum();
            assert_eq!(frames, 120 * 48, "{track:?} lasts as the take");
        }
    }

    /// The sources apart only mean something with both on: with one, none is kept.
    #[test]
    fn sidecars_are_kept_only_when_both_sources_were_on() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let audio = FakeAudio::new(2, Opened::default());
        let (mut w, _, shared) = writer_with(Some(audio), false, make);
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        assert!(w.add_mic("vmic").is_ok());
        let written = w.finish(120).unwrap();
        assert_eq!(written.opened, Opened { mic: true, computer: false });
        assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));
    }

    /// A source that can't be turned on answers with the error; it is not a lost mic.
    #[test]
    fn a_failed_turn_on_answers_with_the_error_and_sends_no_mic_lost() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let mut audio = FakeAudio::new(2, Opened::default());
        audio.fail_mic = true;
        // The source reads as lost: a MicLost could go out if the failed add counted as on.
        audio.lost = true;
        let (mut w, _, _shared, rx) = writer_events(Some(audio), false, true, make);
        assert!(w.add_mic("no such source").is_err());
        w.tick();
        assert!(rx.try_iter().all(|e| !matches!(e, RecorderEvent::MicLost)));
        assert_eq!(w.audio.as_ref().unwrap().opened, Opened::default());

        // A take without an audio track says so.
        let (mut w, _, _, _) = writer_events(None::<FakeAudio>, false, true, fake_sidecars(dir.path(), None).0);
        assert_eq!(w.add_mic("vmic").unwrap_err().to_string(), "this take has no audio track");
        assert!(w.add_computer().is_err());
    }

    /// A turn-on that finishes after its asker gave up (the session was told it failed) is
    /// closed again and not counted as on; a source that was on before stays counted.
    #[test]
    fn a_turn_on_nobody_waits_for_is_rolled_back() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let audio = FakeAudio::new(2, Opened::default());
        let (mut w, _, shared) = writer_with(Some(audio), false, make);
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        let gone = || mpsc::channel::<anyhow::Result<()>>().0;
        w.answer_add_mic("vmic", gone());
        w.answer_add_computer(gone());
        let a = w.audio.as_ref().unwrap();
        assert!(!a.mic_open && !a.computer_open);
        assert_eq!(a.opened, Opened::default());
        let written = w.finish(120).unwrap();
        assert_eq!(written.opened, Opened::default());

        // Answered in time, the same turn-ons stay on.
        let (make, _) = fake_sidecars(dir.path(), None);
        let (mut w, _, _) = writer_with(Some(FakeAudio::new(2, Opened::default())), false, make);
        let (tx, rx) = mpsc::channel();
        w.answer_add_mic("vmic", tx);
        assert!(rx.recv().unwrap().is_ok());
        assert!(w.audio.as_ref().unwrap().mic_open);

        // A mic that was on before, dropped and turned on again too late: closed, still counted.
        w.drop_mic();
        w.answer_add_mic("vmic", gone());
        let a = w.audio.as_ref().unwrap();
        assert!(!a.mic_open);
        assert!(a.opened.mic);
        // Computer audio already on is left running by a late answer to a second turn-on.
        let (tx, rx) = mpsc::channel();
        w.answer_add_computer(tx);
        assert!(rx.recv().unwrap().is_ok());
        w.answer_add_computer(gone());
        assert!(w.audio.as_ref().unwrap().computer_open);
    }

    /// A mic lost, dropped, turned on again and lost again is reported both times.
    #[test]
    fn a_mic_turned_on_again_is_reported_lost_again() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let audio = FakeAudio::new(2, Opened::default());
        let (mut w, _, _shared, rx) = writer_events(Some(audio), false, true, make);
        let lost = |rx: &mpsc::Receiver<RecorderEvent>| {
            rx.try_iter().filter(|e| matches!(e, RecorderEvent::MicLost)).count()
        };
        assert!(w.add_mic("vmic").is_ok());
        w.audio.as_mut().unwrap().lost = true;
        w.tick();
        assert_eq!(lost(&rx), 1);
        // Reported once, not on every tick.
        w.tick();
        assert_eq!(lost(&rx), 0);

        w.drop_mic();
        assert!(w.add_mic("vmic").is_ok());
        w.audio.as_mut().unwrap().lost = true;
        w.tick();
        assert_eq!(lost(&rx), 1, "the second loss");
    }

    /// The first frame sets the take's size and sends the one `Bounds`, with recording px per
    /// point from the frame; later frames of another size keep it.
    #[test]
    fn the_first_frame_sizes_the_take() {
        let (tx, rx) = mpsc::channel();
        let rect = Rect { x: 100.0, y: 50.0, w: 400.0, h: 300.0 };
        let s = Shared::new(tx, rect, false);
        s.started();
        assert_eq!(s.size_for(801, 601), (800, 600));
        assert_eq!(s.size_for(1000, 1000), (800, 600));
        let bounds: Vec<_> = rx.try_iter().collect();
        assert!(matches!(bounds[..], [RecorderEvent::Bounds { rect: r, scale }] if r == rect && (scale - 2.0).abs() < 1e-9));
        assert_eq!(s.downscale(), None);

        // Past recording_size's limits: smaller, frames shrunk first.
        let (tx, rx) = mpsc::channel();
        let s = Shared::new(tx, Rect { x: 0.0, y: 0.0, w: 5120.0, h: 1440.0 }, false);
        s.started();
        assert_eq!(s.size_for(5120, 1440), (4096, 1152));
        assert_eq!(s.downscale(), Some(4096));
        assert!(matches!(rx.try_iter().next(), Some(RecorderEvent::Bounds { scale, .. }) if (scale - 0.8).abs() < 1e-9));
    }

    /// Until the take has started, events wait: a failed start (stop_sending) sends none of them,
    /// a started one sends them in order and the rest straight through.
    #[test]
    fn events_wait_for_the_start() {
        let rect = Rect { x: 0.0, y: 0.0, w: 4.0, h: 2.0 };
        let (tx, rx) = mpsc::channel();
        let s = Shared::new(tx, rect, false);
        s.size_for(4, 2);
        s.send(RecorderEvent::MicLost);
        assert!(rx.try_iter().next().is_none());
        s.stop_sending();
        s.started();
        assert!(rx.try_iter().next().is_none(), "a failed start sent events");

        let (tx, rx) = mpsc::channel();
        let s = Shared::new(tx, rect, false);
        s.size_for(4, 2);
        s.started();
        s.send(RecorderEvent::MicLost);
        let got: Vec<_> = rx.try_iter().collect();
        assert!(matches!(got[..], [RecorderEvent::Bounds { .. }, RecorderEvent::MicLost]));
    }

    /// The queue keeps at most four frames, dropping the oldest, and never a control message.
    #[test]
    fn the_queue_keeps_the_newest_frames() {
        let q = Queue::new();
        q.push(WriterMsg::Pause(1));
        for t in 0..6 {
            q.push_frame(t, frame(t as u8));
        }
        let mut got = Vec::new();
        while let Recv::Msg(m) = q.recv_timeout(Duration::ZERO) {
            got.push(match m {
                WriterMsg::Frame(t, _) => t as i64,
                WriterMsg::Pause(_) => -1,
                _ => -2,
            });
        }
        assert_eq!(got, [-1, 2, 3, 4, 5]);
        q.close();
        assert!(!q.push(WriterMsg::DropMic));
        assert!(matches!(q.recv_timeout(Duration::ZERO), Recv::Closed));
    }

    #[test]
    fn a_held_back_frame_is_written_at_the_next_slot() {
        let (mut w, log, _) = writer(None::<FakeAudio>, false);
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        w.catch_up(12);
        w.catch_up(30);
        w.catch_up(70);
        w.finish(1000).unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.video, [(0, 1), (30, 2)]);
        assert_eq!(log.end, Some(1000));
    }

    #[test]
    fn pause_and_finish_write_the_newest_frame() {
        let (mut w, log, _) = writer(None::<FakeAudio>, false);
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        w.pause(300);
        assert_eq!(log.lock().unwrap().video, [(0, 1), (300, 2)]);

        let (mut w, log, _) = writer(None::<FakeAudio>, false);
        w.finish(500).unwrap();
        // No frame came: a black one, so the take is still a video.
        assert_eq!(log.lock().unwrap().video, [(0, 0)]);
    }

    /// A click on a still screen: the last frame is written again with the ring while it
    /// fades, and once clean after it has gone.
    #[test]
    fn a_ring_repeats_the_last_frame() {
        let (mut w, log, shared) = writer(None::<FakeAudio>, true);
        lock(&shared.clock).frame_time(now_secs(), true);
        w.frame(0, frame(1));
        shared.click(Point { x: 2.0, y: 1.0 }, Instant::now());
        let t = lock(&shared.clock).event_time(now_secs()).unwrap();
        w.catch_up(t + 40);
        w.catch_up(t + 80);
        w.catch_up(t + RING_MS + 40);
        w.catch_up(t + RING_MS + 80);
        let log = log.lock().unwrap();
        assert_eq!(log.video.len(), 4, "{:?}", log.video);
    }

    /// Audio: none before the first frame; after it, the mix up to take time; a dropped mic is
    /// passed on.
    #[test]
    fn audio_follows_take_time() {
        let audio = FakeAudio::new(1, Opened::default());
        let (mut w, log, shared) = writer(Some(audio), false);
        w.pull(Some(100));
        assert!(log.lock().unwrap().audio.is_empty());
        lock(&shared.clock).frame_time(10.0, true);
        w.frame(0, frame(1));
        w.pull(Some(100));
        assert_eq!(log.lock().unwrap().audio, [(0, 4800 * 2)]);
        w.drop_mic();
        assert!(w.audio.as_ref().unwrap().dropped);
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
pub(crate) mod tests;
