//! The macOS recorder (macOS 15): one `SCStream` per segment, each with an
//! `SCRecordingOutput` writing `segment_<n>.mov`. Pause finishes the segment and stops its
//! stream; resume starts a new stream on the same filter and settings for the next segment
//! (a running stream only sends a frame when the screen changes, so a segment added to it
//! would start late). Stop joins the segments into `take.mov`. The streams' own frames feed
//! the tap. AVFoundation does the passthrough export.
//!
//! A take started with both the mic and computer audio also writes each source alone per
//! segment from the stream's sample buffers (`mic_<n>.m4a`, `computer_<n>.m4a`); stop joins
//! them, with silence where a segment has none, into `mic.m4a` and `computer.m4a` beside the
//! take, so a source can be muted afterwards. Those failing never fails the take.
//!
//! A window's computer audio comes from a second stream over its display: a window's own
//! filter hears only the app that owns the window. Its sound is written apart the same way and
//! joined into the take as an audio track of its own at stop.
//!
//! Built on `objc2-screen-capture-kit` directly: Cap's MIT `scap-screencapturekit` wraps the
//! same stream through `cidre` and has no `SCRecordingOutput`, so it isn't used.
//!
//! Never calls back into the session (which holds its lock while calling in): results go
//! back through the event channel only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::anyhow;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::{autoreleasepool, Retained};
use objc2_core_graphics::CGMainDisplayID;
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo, NSString};
use objc2_screen_capture_kit::SCStream;

use super::macos_export::{self as export, SoundFormat};
use super::macos_rules::{segment_name, sidecar_join_plan, JoinStep, TakeClock};
use super::macos_stream::{
    capture_for, new_sound_stream, new_stream, shareable_content, sound_capture, wait_for, Capture,
    ClickMonitor, Segment, SegmentAudio, Shared, StreamHandler, TIMEOUT,
};
use crate::recording::model::{Audio, Trim};
use crate::recording::recorder::{
    Opened, Permission, Recorder, RecorderEvent, StartOptions, TakeInfo,
};
use crate::recording::sidecar::{stem, ExportAudio, Track};

/// macOS 15 or later (`SCRecordingOutput`), checked at run time.
pub fn os_supported() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 15,
        minorVersion: 0,
        patchVersion: 0,
    })
}

/// The microphones, as (id, name).
pub fn mic_devices() -> Vec<(String, String)> {
    export::mic_devices()
}

/// Whether `device` ("default" the system's, else a device id) can be recorded from: a
/// named device must be connected, as ScreenCaptureKit records no mic, without any error,
/// from one that isn't.
fn mic_is_connected(device: &str) -> bool {
    mic_connected_in(device, &mic_devices())
}

/// [`mic_is_connected`] among `devices`, as (id, name).
fn mic_connected_in(device: &str, devices: &[(String, String)]) -> bool {
    device == "default" || devices.iter().any(|(id, _)| id == device)
}

/// One stream writing one segment. Pausing stops both: a running stream only sends a frame
/// when the screen changes, and a segment file starts at its first frame, so a segment added
/// to an idle stream would start late; a new stream sends its first frame at once.
struct Running {
    stream: Retained<SCStream>,
    /// A window's computer audio, while it is on (see [`Capture::sound`]).
    sound: Option<Retained<SCStream>>,
    segment: Segment,
    /// Each source's sound of the segment couldn't be set up.
    audio_failed: bool,
}

/// A finished segment: its movie and each source's sound apart, (mic, computer). `audio` is
/// `None` when that sound failed to write.
struct Done {
    video: PathBuf,
    audio: Option<[Option<PathBuf>; 2]>,
}

impl Done {
    /// Removes the segment's sound files.
    fn remove_audio(&self) {
        for p in self.audio.iter().flatten().flatten() {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Running {
    fn start(a: &Active, n: u32) -> anyhow::Result<Running> {
        let path = a.dir.join(segment_name(n));
        let audio_failed = writes_sources_apart(a) && {
            let f = sound_format(&a.capture);
            match SegmentAudio::new(&a.dir, n, f.rate, f.channels) {
                Ok(audio) => {
                    *a.shared.audio.lock().unwrap_or_else(|e| e.into_inner()) = Some(audio);
                    false
                }
                Err(e) => {
                    eprintln!("recording: the sources apart can't be written: {e:#}");
                    true
                }
            }
        };
        // The sound stream runs before the picture's first frame, which starts the sound files.
        let sound = match start_sound(a) {
            Ok(s) => s,
            Err(e) => {
                drop_audio(&a.shared);
                return Err(e);
            }
        };
        let stream = match new_stream(&a.capture, &a.handler, &a.queue, &a.opts) {
            Ok(s) => s,
            Err(e) => {
                stop_sound(sound);
                drop_audio(&a.shared);
                return Err(e);
            }
        };
        let segment = match Segment::start(&stream, &path, &a.shared) {
            Ok(s) => s,
            Err(e) => {
                stop_sound(sound);
                drop_audio(&a.shared);
                return Err(e);
            }
        };
        let started = wait_for("starting the screen recording", TIMEOUT, |h| unsafe {
            stream.startCaptureWithCompletionHandler(Some(h))
        })
        .and_then(|()| segment.wait_started());
        let running = Running {
            stream,
            sound,
            segment,
            audio_failed,
        };
        match started {
            Ok(()) => Ok(running),
            Err(e) => {
                let (done, _) = running.finish(&a.shared);
                done.remove_audio();
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    /// Completes the segment file and stops the stream, then completes the sources' sound
    /// files. The segment's path comes back even when finishing it failed.
    fn finish(self, shared: &Shared) -> (Done, Option<anyhow::Error>) {
        let path = self.segment.path.clone();
        // A stream that died may never confirm the file; the session waits on this.
        let timeout = Duration::from_secs(if shared.was_lost() { 2 } else { 15 });
        let error = self.segment.finish(&self.stream, timeout).err();
        let stream = self.stream;
        if let Err(e) = wait_for("stopping the screen recording", TIMEOUT, |h| unsafe {
            stream.stopCaptureWithCompletionHandler(Some(h))
        }) {
            // Already stopped (a lost source) is fine.
            eprintln!("recording: {e:#}");
        }
        stop_sound(self.sound);
        let audio = shared
            .audio
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let audio = match audio.map(SegmentAudio::finish) {
            _ if self.audio_failed => None,
            Some(Ok(parts)) => Some(parts),
            Some(Err(e)) => {
                eprintln!("recording: {e:#}");
                None
            }
            None => Some([None, None]),
        };
        (Done { video: path, audio }, error)
    }
}

/// Whether the segment starting now writes each source's sound apart: any segment with sound,
/// as a source may come on later in the take and its sidecars must cover the whole take (a
/// window's computer audio, from its own stream, is always one of them).
fn writes_sources_apart(a: &Active) -> bool {
    a.opts.mic_device.is_some() || a.opts.computer_audio
}

/// Starts a window's sound stream when its computer audio is on now; `None` otherwise.
fn start_sound(a: &Active) -> anyhow::Result<Option<Retained<SCStream>>> {
    let Some(sound) = a.capture.sound.as_ref().filter(|_| a.opts.computer_audio) else {
        return Ok(None);
    };
    let stream = new_sound_stream(sound, &a.handler, &a.queue)?;
    wait_for("starting the computer audio", TIMEOUT, |h| unsafe {
        stream.startCaptureWithCompletionHandler(Some(h))
    })?;
    Ok(Some(stream))
}

/// Stops a window's sound stream.
fn stop_sound(sound: Option<Retained<SCStream>>) {
    let Some(stream) = sound else { return };
    if let Err(e) = wait_for("stopping the computer audio", TIMEOUT, |h| unsafe {
        stream.stopCaptureWithCompletionHandler(Some(h))
    }) {
        eprintln!("recording: {e:#}");
    }
}

/// Forgets the sources' sound files set up for a segment that didn't start.
fn drop_audio(shared: &Shared) {
    let audio = shared
        .audio
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(Ok(parts)) = audio.map(SegmentAudio::finish) {
        for p in parts.iter().flatten() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The sample rate and channels the stream's sound has (ScreenCaptureKit's defaults: 48 kHz
/// stereo, which is also what the take's own sound is written as).
fn sound_format(capture: &Capture) -> SoundFormat {
    let rate = unsafe { capture.config.sampleRate() };
    let channels = unsafe { capture.config.channelCount() };
    SoundFormat {
        rate: if rate > 0 { rate as f64 } else { 48_000.0 },
        channels: if channels > 0 { channels as usize } else { 2 },
    }
}

/// Joins each source's per-segment sound into `mic.m4a` and `computer.m4a` in `dir`, each
/// lasting as the take (`lengths`: each segment's length as the video join had it). Written
/// beside and renamed; on any failure neither is left. Gaps are silence in `format`, the
/// sound format the parts were written in.
fn write_sidecars(dir: &Path, segments: &[Done], lengths: &[u64], format: SoundFormat) {
    write_sidecars_with(dir, segments, lengths, &|steps, out| {
        export::join_sidecar(steps, format, out)
    });
}

/// [`write_sidecars`], joining each source with `join`. Each is a whole-take re-encode: the two
/// are joined at once, each on its own thread. Failures are logged, not returned.
fn write_sidecars_with(
    dir: &Path,
    segments: &[Done],
    lengths: &[u64],
    join: &(dyn Fn(&[JoinStep], &Path) -> anyhow::Result<()> + Sync),
) {
    let never = AtomicBool::new(false);
    if let Err(e) = try_write_sidecars(dir, segments, lengths, &never, join) {
        eprintln!("recording: the sources apart weren't kept: {e:#}");
        remove_sidecars(dir);
    }
}

/// Removes `mic.m4a`, `computer.m4a` and their `.part`s from `dir`.
fn remove_sidecars(dir: &Path) {
    for t in [Track::Mic, Track::Computer] {
        let _ = std::fs::remove_file(dir.join(format!("{}.m4a", stem(t))));
        let _ = std::fs::remove_file(dir.join(format!("{}.m4a.part", stem(t))));
    }
}

/// Joins both sources, giving up with an error when `cancel` is set (checked before each join
/// starts and after both are done). What was written is left for the caller to remove.
fn try_write_sidecars(
    dir: &Path,
    segments: &[Done],
    lengths: &[u64],
    cancel: &AtomicBool,
    join: &(dyn Fn(&[JoinStep], &Path) -> anyhow::Result<()> + Sync),
) -> anyhow::Result<()> {
    let plan = |i: usize| -> anyhow::Result<Vec<JoinStep>> {
        // A segment of no length (an empty pause, or one the video join couldn't read) is left
        // out of the take, so its sound is too, before its sound is asked for: such a segment
        // whose sound failed to write doesn't cost the take its sidecars.
        let parts = segments
            .iter()
            .zip(lengths)
            .filter(|(_, ms)| **ms > 0)
            .map(|(d, ms)| {
                let audio = d
                    .audio
                    .as_ref()
                    .ok_or_else(|| anyhow!("a segment's sound wasn't written"))?;
                Ok((audio[i].clone(), *ms))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(sidecar_join_plan(&parts))
    };
    let write = |t: Track, steps: &[JoinStep]| -> anyhow::Result<()> {
        anyhow::ensure!(!cancel.load(Ordering::SeqCst), "cancelled");
        let out = dir.join(format!("{}.m4a", stem(t)));
        let part = dir.join(format!("{}.m4a.part", stem(t)));
        autoreleasepool(|_| join(steps, &part))
            .map_err(|e| e.context(format!("joining the {} sound", stem(t))))?;
        std::fs::rename(&part, &out)?;
        Ok(())
    };
    let (mic, computer) = (plan(0)?, plan(1)?);
    anyhow::ensure!(!cancel.load(Ordering::SeqCst), "cancelled");
    std::thread::scope(|s| {
        let joins = [(Track::Mic, mic), (Track::Computer, computer)]
            .map(|(t, steps)| s.spawn(move || write(t, &steps)));
        // Both are waited for, whichever fails first.
        let results: Vec<anyhow::Result<()>> = joins
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(anyhow!("a sidecar's join panicked")))
            })
            .collect();
        results.into_iter().collect::<anyhow::Result<()>>()
    })?;
    anyhow::ensure!(!cancel.load(Ordering::SeqCst), "cancelled");
    Ok(())
}

/// What a stopped take's per-source files are made from, kept until [`Recorder::write_sidecars`].
struct PendingSidecars {
    segments: Vec<Done>,
    lengths: Vec<u64>,
    format: SoundFormat,
}

/// Writes a pending take's per-source files into `dir`, then removes the pieces' sound whatever
/// happened. On error or cancel, neither file nor `.part` is left.
fn finish_pending(
    dir: &Path,
    p: PendingSidecars,
    cancel: &AtomicBool,
    join: &(dyn Fn(&[JoinStep], &Path) -> anyhow::Result<()> + Sync),
) -> anyhow::Result<()> {
    let result = try_write_sidecars(dir, &p.segments, &p.lengths, cancel, join);
    if result.is_err() {
        remove_sidecars(dir);
    }
    for d in &p.segments {
        d.remove_audio();
    }
    result
}

/// Whether a stopped take gets its sources apart: it has had both, it joined, and its own
/// video has sound (else there is nothing to mute).
fn wants_sidecars(had: Audio, joined: bool, has_audio: bool) -> bool {
    had == Audio::Both && joined && has_audio
}

/// A take in progress.
struct Active {
    dir: PathBuf,
    opts: StartOptions,
    capture: Capture,
    handler: Retained<StreamHandler>,
    queue: DispatchRetained<DispatchQueue>,
    shared: Arc<Shared>,
    /// The stream and segment being written; `None` while paused.
    running: Option<Running>,
    /// Finished segments, in order.
    done: Vec<Done>,
    /// Every source the take has had: one turned on joins it, and a mic lost (or a source
    /// muted) later is still in the earlier segments.
    audio: Audio,
    /// The mic while it is muted: later segments leave it out until it is unmuted.
    muted_mic: Option<String>,
    /// Computer audio is muted: later segments leave it out until it is unmuted.
    muted_computer: bool,
    next: u32,
    clicks: ClickMonitor,
    /// Which sources asked for at the start opened.
    opened: Opened,
    /// Sources turned on while paused, which come on with the resume, in the order turned on.
    paused_turn_ons: Vec<PausedTurnOn>,
    /// Segment starts left to fail, for tests of what follows a failed one.
    #[cfg(test)]
    fail_starts: u32,
}

/// A source turned on while paused, until the resume starts it.
struct PausedTurnOn {
    source: Audio,
    /// The take had the source before it was turned on (muted, or lost, since).
    had: bool,
    /// Puts the settings back as they were before it was turned on.
    undo: Box<dyn FnOnce(&mut Active)>,
}

// SAFETY: ScreenCaptureKit objects may be messaged from any thread; the take is only used
// behind the recorder's mutex.
unsafe impl Send for Active {}

impl Active {
    fn clock(&self) -> MutexGuard<'_, TakeClock> {
        self.shared.clock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ends the take: no more events, the segment being written finished. Returns every
    /// segment, and the error from finishing the last one.
    fn shut_down(&mut self) -> (Vec<Done>, Option<anyhow::Error>) {
        self.shared.stop_sending();
        self.clicks.remove();
        let mut error = None;
        if let Some(running) = self.running.take() {
            let (done, e) = running.finish(&self.shared);
            if let Some(e) = e {
                eprintln!("recording: {e:#}");
                error = Some(e);
            }
            self.done.push(done);
        }
        (std::mem::take(&mut self.done), error)
    }
}

/// Ends the segment being written and starts the next one with the stream as `a.opts` and
/// `a.capture.config` say now, as a pause then a resume would: the segment so far is kept (when
/// it can be read). Paused, nothing: resume starts with the new settings. `why` is for the log.
fn next_segment(a: &mut Active, why: &str) -> anyhow::Result<()> {
    let Some(running) = a.running.take() else {
        return Ok(());
    };
    let mut timing = super::timing::Timing::new("next segment");
    a.clock().pause();
    let (done, error) = autoreleasepool(|_| running.finish(&a.shared));
    timing.step("finish");
    if let Some(e) = error {
        eprintln!("recording: finishing the segment before {why}: {e:#}");
    }
    let ms = export::duration_ms(&done.video);
    timing.step("length");
    a.clock().set_segment_length(ms.map(|m| m as f64));
    if ms.is_some() {
        a.done.push(done);
    } else {
        let _ = std::fs::remove_file(&done.video);
        done.remove_audio();
    }
    a.shared.clear_lost();
    let started = start_segment(a);
    timing.step("start");
    started
}

/// Undoes the sources turned on while paused, latest first, and takes those the take hadn't
/// had out of what it has had (they never recorded). Returns them.
fn undo_paused_turn_ons(a: &mut Active) -> Audio {
    let mut undone = Audio::None;
    while let Some(t) = a.paused_turn_ons.pop() {
        (t.undo)(a);
        if !t.had {
            a.audio = without(a.audio, t.source);
        }
        undone = with(undone, t.source);
    }
    undone
}

/// Starts the next segment of a take that has none running; on failure it stays paused.
fn start_segment(a: &mut Active) -> anyhow::Result<()> {
    // A named mic unplugged since the last segment would record nothing, without an error:
    // the take goes on without it, as for a mic lost while recording. One turned on while
    // paused that the take hadn't had never recorded: its turn-on is undone instead.
    if let Some(d) = a.opts.mic_device.clone().filter(|d| !mic_is_connected(d)) {
        eprintln!("recording: the mic {d} isn't connected any more: going on without it");
        a.opts.mic_device = None;
        unsafe { a.capture.config.setCaptureMicrophone(false) };
        let turned_on = a
            .paused_turn_ons
            .iter()
            .position(|t| t.source.has_mic() && !t.had);
        match turned_on {
            Some(i) => {
                a.paused_turn_ons.remove(i);
                a.audio = without(a.audio, Audio::Mic);
                a.shared.send(RecorderEvent::MicTurnOnUndone);
            }
            None => a.shared.send(RecorderEvent::MicLost),
        }
    }
    let n = a.next;
    a.next += 1;
    a.clock().resume();
    #[cfg(test)]
    if a.fail_starts > 0 {
        a.fail_starts -= 1;
        a.clock().pause();
        anyhow::bail!("a segment start the test failed");
    }
    match autoreleasepool(|_| Running::start(a, n)) {
        Ok(r) => {
            a.running = Some(r);
            Ok(())
        }
        Err(e) => {
            a.clock().pause();
            Err(e)
        }
    }
}

/// `audio` with `source` added.
fn with(audio: Audio, source: Audio) -> Audio {
    Audio::of(
        audio.has_mic() || source.has_mic(),
        audio.has_computer() || source.has_computer(),
    )
}

/// `audio` with `source` taken out.
fn without(audio: Audio, source: Audio) -> Audio {
    Audio::of(
        audio.has_mic() && !source.has_mic(),
        audio.has_computer() && !source.has_computer(),
    )
}

/// Turns a source on that `turn_on` set in `a.opts` (and the stream's settings), from a new
/// segment, and adds `source` to what the take has had. Paused, the source comes on with the
/// resume, which undoes it if its segment can't start (see `paused_turn_ons`). When the new
/// segment can't start, `undo` puts the settings back and the take goes on without the source;
/// the error is returned.
fn turn_on(
    a: &mut Active,
    source: Audio,
    why: &str,
    undo: impl FnOnce(&mut Active) + 'static,
) -> anyhow::Result<()> {
    let was_running = a.running.is_some();
    match next_segment(a, why) {
        Ok(()) => {
            if !was_running {
                a.paused_turn_ons.push(PausedTurnOn {
                    source,
                    had: with(a.audio, source) == a.audio,
                    undo: Box::new(undo),
                });
            }
            a.audio = with(a.audio, source);
            Ok(())
        }
        Err(e) => {
            undo(a);
            if was_running && a.running.is_none() {
                if let Err(again) = start_segment(a) {
                    eprintln!("recording: going on without the source failed too: {again:#}");
                }
            }
            Err(e)
        }
    }
}

pub struct MacRecorder {
    active: Mutex<Option<Active>>,
    /// Stopped takes whose per-source files are yet to be written, by take folder.
    pending: Mutex<HashMap<PathBuf, PendingSidecars>>,
}

impl MacRecorder {
    pub fn new() -> MacRecorder {
        MacRecorder {
            active: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for MacRecorder {
    fn default() -> Self {
        MacRecorder::new()
    }
}

fn audio_of(opts: &StartOptions) -> Audio {
    match (opts.mic_device.is_some(), opts.computer_audio) {
        (true, true) => Audio::Both,
        (true, false) => Audio::Mic,
        (false, true) => Audio::Computer,
        (false, false) => Audio::None,
    }
}

fn start_take(
    dir: &Path,
    mut opts: StartOptions,
    events: Sender<RecorderEvent>,
) -> anyhow::Result<Active> {
    // A mic that isn't connected (the one used last, not here today) is off, as on the other
    // platforms, where it fails to open: `opened` tells the session.
    if let Some(d) = opts.mic_device.as_deref().filter(|d| !mic_is_connected(d)) {
        eprintln!("recording: the mic {d} isn't connected: starting without it");
        opts.mic_device = None;
    }
    let opened = Opened {
        mic: opts.mic_device.is_some(),
        computer: opts.computer_audio,
    };
    // Connects this process to the window server before ScreenCaptureKit is used.
    let _ = CGMainDisplayID();
    let content = shareable_content()?;
    let capture = capture_for(&content, &opts)?;
    let shared = Shared::new(events, capture.geometry);
    let handler = StreamHandler::new(shared.clone());
    let queue = DispatchQueue::new("com.snaptocursor.recording", None);
    let clicks = ClickMonitor::new();
    let audio = audio_of(&opts);
    let mut a = Active {
        dir: dir.to_path_buf(),
        opts,
        capture,
        handler,
        queue,
        shared,
        running: None,
        done: Vec::new(),
        audio,
        muted_mic: None,
        muted_computer: false,
        next: 2,
        clicks,
        opened,
        paused_turn_ons: Vec::new(),
        #[cfg(test)]
        fail_starts: 0,
    };
    a.running = Some(Running::start(&a, 1)?);
    a.shared.send(a.shared.bounds_event());
    a.clicks.install(a.shared.clone());
    Ok(a)
}

impl Recorder for MacRecorder {
    fn supported(&self) -> bool {
        os_supported()
    }

    fn mic_permission(&self) -> Permission {
        export::mic_permission()
    }

    fn request_mic(&self) {
        export::request_mic()
    }

    fn start(
        &self,
        dir: &Path,
        opts: StartOptions,
        events: Sender<RecorderEvent>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            os_supported(),
            crate::recording::session::unsupported()
        );
        let mut active = self.lock();
        anyhow::ensure!(active.is_none(), "A recording is already running");
        let take = autoreleasepool(|_| start_take(dir, opts, events))?;
        *active = Some(take);
        Ok(())
    }

    fn pause(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        let Some(running) = a.running.take() else {
            return Ok(());
        };
        // Frames from here on are dropped; the segment's own length sets the take time.
        a.clock().pause();
        let (done, error) = autoreleasepool(|_| running.finish(&a.shared));
        let ms = export::duration_ms(&done.video);
        a.clock().set_segment_length(ms.map(|m| m as f64));
        a.done.push(done);
        error.map_or(Ok(()), Err)
    }

    fn resume(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        if a.running.is_some() {
            return Ok(());
        }
        let Err(e) = start_segment(a) else {
            a.paused_turn_ons.clear();
            return Ok(());
        };
        if a.paused_turn_ons.is_empty() {
            return Err(e);
        }
        // A source turned on while paused may be what can't start: the take resumes without
        // it, and the session hears it went off.
        eprintln!("recording: resuming with the sources turned on while paused: {e:#}");
        let undone = undo_paused_turn_ons(a);
        if undone.has_mic() {
            a.shared.send(RecorderEvent::MicTurnOnUndone);
        }
        if undone.has_computer() {
            a.shared.send(RecorderEvent::ComputerAudioLost);
        }
        start_segment(a).map_err(|_| e)
    }

    fn drop_mic(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // Off already (a turn-on the resume undid): nothing to drop.
        if a.opts.mic_device.is_none() && a.muted_mic.is_none() {
            return Ok(());
        }
        // Every later segment's stream leaves the mic out.
        a.opts.mic_device = None;
        a.muted_mic = None;
        unsafe { a.capture.config.setCaptureMicrophone(false) };
        next_segment(a, "the mic was lost")
    }

    fn set_mic_muted(&self, muted: bool) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        if muted {
            let Some(mic) = a.opts.mic_device.take() else {
                return Ok(());
            };
            a.muted_mic = Some(mic);
        } else {
            let Some(mic) = a.muted_mic.take() else {
                return Ok(());
            };
            a.opts.mic_device = Some(mic);
        }
        // ScreenCaptureKit writes the file itself: the mic goes in or out with a new segment
        // (the device chosen at the start stays set). The join leaves silence where it was out.
        unsafe { a.capture.config.setCaptureMicrophone(!muted) };
        next_segment(a, if muted { "the mic was muted" } else { "the mic was unmuted" })
    }

    fn set_computer_audio_muted(&self, muted: bool) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // Nothing to mute or unmute: already so, or off (turning it on is `add_computer_audio`).
        if muted == a.muted_computer || (muted && !a.opts.computer_audio) {
            return Ok(());
        }
        a.muted_computer = muted;
        a.opts.computer_audio = !muted;
        // As the mic: a new segment without (or with) the audio output; the join leaves
        // silence where it was out. A window's computer audio is its sound stream, started
        // with the segment while it is on.
        if a.capture.sound.is_none() {
            unsafe { a.capture.config.setCapturesAudio(!muted) };
        }
        next_segment(
            a,
            if muted { "computer audio was muted" } else { "computer audio was unmuted" },
        )
    }

    fn add_mic(&self, device: &str) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // On or muted: nothing to turn on.
        if a.opts.mic_device.is_some() || a.muted_mic.is_some() {
            return Ok(());
        }
        anyhow::ensure!(mic_is_connected(device), "the mic isn't connected");
        a.opts.mic_device = Some(device.to_string());
        let id = (device != "default").then(|| NSString::from_str(device));
        unsafe {
            a.capture.config.setMicrophoneCaptureDeviceID(id.as_deref());
            a.capture.config.setCaptureMicrophone(true);
        }
        turn_on(a, Audio::Mic, "the mic was turned on", |a| {
            a.opts.mic_device = None;
            a.muted_mic = None;
            unsafe { a.capture.config.setCaptureMicrophone(false) };
        })
    }

    fn add_computer_audio(&self) -> anyhow::Result<()> {
        let mut guard = self.lock();
        let a = guard
            .as_mut()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        if a.opts.computer_audio || a.muted_computer {
            return Ok(());
        }
        // A window's computer audio is a stream of its own over the display it is on now,
        // started with each segment while it is on; a display's or an area's is its stream's.
        let made_sound = a.capture.geometry.follows_window && a.capture.sound.is_none();
        if made_sound {
            let near = a
                .shared
                .geometry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .rect;
            let content = shareable_content()?;
            a.capture.sound = Some(sound_capture(
                &content,
                near,
                &a.opts.exclude_window_titles,
            )?);
        } else if a.capture.sound.is_none() {
            unsafe { a.capture.config.setCapturesAudio(true) };
        }
        a.opts.computer_audio = true;
        turn_on(
            a,
            Audio::Computer,
            "computer audio was turned on",
            move |a| {
                a.opts.computer_audio = false;
                a.muted_computer = false;
                if made_sound {
                    a.capture.sound = None;
                } else if a.capture.sound.is_none() {
                    unsafe { a.capture.config.setCapturesAudio(false) };
                }
            },
        )
    }

    fn opened(&self) -> Option<Opened> {
        self.lock().as_ref().map(|a| a.opened)
    }

    fn stop(&self) -> anyhow::Result<TakeInfo> {
        let mut a = self
            .lock()
            .take()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // Turned on while paused and never resumed: they never recorded.
        for t in std::mem::take(&mut a.paused_turn_ons) {
            if !t.had {
                a.audio = without(a.audio, t.source);
            }
        }
        autoreleasepool(|_| {
            let mut timing = super::timing::Timing::new("recorder stop");
            let (segments, error) = a.shut_down();
            timing.step("finish");
            let take = a.dir.join("take.mov");
            // Each segment's length, read once before the join removes them: the join and the
            // sidecars both go by it.
            let listed: Vec<(PathBuf, Option<u64>)> = segments
                .iter()
                .map(|d| (d.video.clone(), export::duration_ms(&d.video)))
                .collect();
            timing.step("lengths");
            let lengths: Vec<u64> = listed.iter().map(|(_, ms)| ms.unwrap_or(0)).collect();
            // A window's computer audio was written apart from its picture: its sidecar is
            // joined first and goes into the take (its sound stream is only made once the
            // take has computer audio).
            let apart = a.capture.sound.is_some();
            if apart {
                write_sidecars(&a.dir, &segments, &lengths, sound_format(&a.capture));
                timing.step("window sound");
            }
            let computer = a.dir.join(format!("{}.m4a", stem(Track::Computer)));
            let sound = (apart && computer.is_file()).then_some(computer.as_path());
            eprintln!("recording: joining {} segment(s)", listed.len());
            let joined = export::join_segments(&listed, &take, sound);
            timing.step("join");
            let has_audio = joined.is_ok() && export::has_audio(&take);
            let keep = wants_sidecars(a.audio, joined.is_ok(), has_audio);
            if apart && !keep {
                for t in [Track::Mic, Track::Computer] {
                    let _ = std::fs::remove_file(a.dir.join(format!("{}.m4a", stem(t))));
                }
            }
            let deferred = !apart && keep;
            if deferred {
                // The pieces' sound stays for `write_sidecars`, which removes it.
                let p = PendingSidecars {
                    segments,
                    lengths,
                    format: sound_format(&a.capture),
                };
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(a.dir.clone(), p);
                timing.step("sidecars deferred");
            } else {
                for d in &segments {
                    d.remove_audio();
                }
                timing.step("clean up");
            }
            let duration_ms = match joined {
                Ok(ms) => ms,
                Err(e) => return Err(error.map_or(e, |first| first.context("joining failed"))),
            };
            let audio = if has_audio { a.audio } else { Audio::None };
            let size = a.capture.geometry.size;
            Ok(TakeInfo {
                path: take,
                duration_ms,
                width: size.0,
                height: size.1,
                fps: a.opts.fps,
                audio,
                sidecars_pending: deferred,
            })
        })
    }

    fn write_sidecars(&self, dir: &Path, cancel: &AtomicBool) -> anyhow::Result<()> {
        let Some(p) = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(dir)
        else {
            return Ok(());
        };
        let mut timing = super::timing::Timing::new("sidecars");
        let format = p.format;
        let result = autoreleasepool(|_| {
            finish_pending(dir, p, cancel, &|steps, out| {
                export::join_sidecar(steps, format, out)
            })
        });
        timing.step("join");
        timing.step("clean up");
        result
    }

    fn discard(&self) {
        let Some(mut a) = self.lock().take() else {
            return;
        };
        autoreleasepool(|_| {
            let (segments, _) = a.shut_down();
            for d in segments {
                let _ = std::fs::remove_file(&d.video);
                d.remove_audio();
            }
        });
    }

    fn export_mp4(
        &self,
        take: &Path,
        trim: Trim,
        audio: &ExportAudio,
        out: &Path,
        progress: &dyn Fn(u8),
    ) -> anyhow::Result<()> {
        autoreleasepool(|_| export::export_mp4(take, trim, audio, out, progress))
    }

    fn audio_only(&self, take: &Path, out: &Path) -> anyhow::Result<()> {
        autoreleasepool(|_| export::audio_m4a(take, out))
    }
}

/// Run by hand on a Mac with Screen Recording permission:
/// `cargo test --lib recording::macos -- --ignored --nocapture`.
#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::recording::model::Source;
    use crate::recording::recorder::RECORDING_CONTROLS_TITLE;

    fn main_display() -> StartOptions {
        StartOptions {
            source: Source::Display {
                id: CGMainDisplayID(),
            },
            fps: 30,
            mic_device: None,
            computer_audio: false,
            show_clicks: true,
            exclude_window_titles: vec![RECORDING_CONTROLS_TITLE.into()],
        }
    }

    /// (frames, bounds events, other events) so far, checking each frame on the way.
    fn drain(rx: &Receiver<RecorderEvent>) -> (Vec<u64>, usize, Vec<String>) {
        let (mut frames, mut bounds, mut other) = (Vec::new(), 0, Vec::new());
        for ev in rx.try_iter() {
            match ev {
                RecorderEvent::Frame(f) => {
                    assert!(f.width.max(f.height) <= 960, "{}x{}", f.width, f.height);
                    assert!(f.stride >= f.width as usize * 4);
                    assert!(
                        f.bgra.len() >= f.stride * (f.height as usize - 1) + f.width as usize * 4
                    );
                    frames.push(f.t_ms);
                }
                RecorderEvent::Bounds { rect, scale } => {
                    eprintln!("bounds {rect:?} at {scale} px/pt");
                    bounds += 1;
                }
                RecorderEvent::Click { at, t_ms } => {
                    other.push(format!("click {at:?} at {t_ms} ms"))
                }
                RecorderEvent::SourceLost => other.push("source lost".into()),
                RecorderEvent::MicLost => other.push("mic lost".into()),
                RecorderEvent::MicTurnOnUndone => other.push("mic turn-on undone".into()),
                RecorderEvent::ComputerAudioLost => other.push("computer audio lost".into()),
                RecorderEvent::Failed(why) => other.push(format!("failed: {why}")),
            }
        }
        (frames, bounds, other)
    }

    fn record(r: &MacRecorder, dir: &Path, spans: &[(u64, bool)]) -> (TakeInfo, Vec<u64>, usize) {
        let (tx, rx) = mpsc::channel();
        r.start(dir, main_display(), tx).expect("start");
        for &(ms, paused) in spans {
            if paused {
                r.pause().expect("pause");
            } else {
                r.resume().expect("resume");
            }
            std::thread::sleep(Duration::from_millis(ms));
        }
        let info = stop_and_write(&r);
        let (frames, bounds, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        eprintln!(
            "take {:?}: {} ms, {}x{}, {} frames ({:?}..{:?})",
            info.path,
            info.duration_ms,
            info.width,
            info.height,
            frames.len(),
            frames.first(),
            frames.last()
        );
        (info, frames, bounds)
    }

    #[test]
    #[ignore]
    fn mac_records_two_seconds_of_main_display() {
        let dir = tempfile::tempdir().unwrap();
        let r = MacRecorder::new();
        assert!(r.supported());
        // Resume on a running take does nothing: this is just 2 s of recording.
        let (info, frames, bounds) = record(&r, dir.path(), &[(2000, false)]);
        assert_eq!(info.path, dir.path().join("take.mov"));
        assert!(info.path.is_file());
        assert!(
            (1700..=2600).contains(&info.duration_ms),
            "duration {} ms",
            info.duration_ms
        );
        assert!(frames.len() >= 20, "only {} frames", frames.len());
        assert!(
            frames.windows(2).all(|w| w[1] > w[0]),
            "frame times go back"
        );
        assert!(*frames.last().unwrap() <= info.duration_ms + 100);
        assert_eq!(bounds, 1);
        assert_eq!(info.fps, 30);
        assert_eq!(info.audio, Audio::None);
        assert!(info.width > 0 && info.height > 0);
        // No segment files are left over.
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("take.mov")]);
    }

    #[test]
    #[ignore]
    fn mac_pause_joins_segments() {
        let dir = tempfile::tempdir().unwrap();
        let r = MacRecorder::new();
        let (info, frames, _) = record(
            &r,
            dir.path(),
            &[(1000, false), (1000, true), (1000, false)],
        );
        assert!(info.path.is_file());
        assert!(
            (1700..=2600).contains(&info.duration_ms),
            "duration {} ms",
            info.duration_ms
        );
        // Take time skips the pause: no gap of a second between frames.
        assert!(
            frames.windows(2).all(|w| w[1] > w[0]),
            "frame times go back"
        );
        let gap = frames.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
        assert!(gap < 600, "a {gap} ms gap in take time");
        assert!(*frames.last().unwrap() <= info.duration_ms + 100);
        assert!(!dir.path().join("segment_1.mov").exists());
        assert!(!dir.path().join("segment_2.mov").exists());
    }

    /// A 440 Hz tone of `secs` as a 48 kHz mono 16-bit WAV.
    fn tone_wav(path: &Path, secs: u32) {
        let n = 48_000 * secs;
        let mut b = Vec::with_capacity(44 + n as usize * 2);
        b.extend(b"RIFF");
        b.extend((36 + n * 2).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(48_000u32.to_le_bytes());
        b.extend(96_000u32.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((n * 2).to_le_bytes());
        for i in 0..n {
            let v = (i as f64 * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 12_000.0;
            b.extend((v as i16).to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    /// Plays a tone with `afplay` while recording computer audio: 2 s on, 2 s muted, 2 s on.
    /// The take is kept and its path printed, to check with
    /// `ffmpeg -i take.mov -map 0:a -af astats=reset=1,ametadata=print:key=lavfi.astats.Overall.RMS_level -f null -`.
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_computer_audio_mutes_into_silence() {
        let dir = tempfile::tempdir().unwrap().keep();
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 9);
        let mut play = std::process::Command::new("afplay").arg(&wav).spawn().expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(2000));
        r.set_computer_audio_muted(true).expect("mute");
        // Again is nothing.
        r.set_computer_audio_muted(true).expect("mute again");
        std::thread::sleep(Duration::from_millis(2000));
        r.set_computer_audio_muted(false).expect("unmute");
        std::thread::sleep(Duration::from_millis(2000));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        assert_eq!(info.audio, Audio::Computer);
        eprintln!("take {} ({} ms)", info.path.display(), info.duration_ms);
    }

    /// Plays a ping with `afplay` every 700 ms until `stop` is set.
    fn pings(stop: Arc<std::sync::atomic::AtomicBool>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = std::process::Command::new("afplay")
                    .arg("/System/Library/Sounds/Ping.aiff")
                    .status();
            }
        })
    }

    /// A take with both sources whose mic is muted at 2 s and unmuted at 4 s has one audio
    /// track per sound format; its MP4 has one, mixed, over the whole kept range. The files
    /// are kept and their paths printed, to check the pings after the switch with
    /// `ffmpeg -i video.mp4 -map 0:a -af astats=metadata=1:reset=1,ametadata=print:key=lavfi.astats.Overall.RMS_level -f null -`.
    #[test]
    #[ignore = "uses the mic, plays pings and records the Mac's audio output"]
    fn mac_export_mixes_a_switched_take_into_one_track() {
        let dir = tempfile::tempdir().unwrap().keep();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let player = pings(stop.clone());
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.mic_device = Some("default".into());
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(2000));
        r.set_mic_muted(true).expect("mute");
        std::thread::sleep(Duration::from_millis(2000));
        r.set_mic_muted(false).expect("unmute");
        std::thread::sleep(Duration::from_millis(2000));
        let info = stop_and_write(&r);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = player.join();
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        let take_tracks = export::audio_track_spans(&info.path);
        eprintln!(
            "take {} ({} ms): audio {take_tracks:?}",
            info.path.display(),
            info.duration_ms
        );
        assert!(
            take_tracks.len() > 1,
            "the take has one audio track: nothing to mix"
        );

        let trim = Trim {
            start_ms: 500,
            end_ms: info.duration_ms - 300,
        };
        let out = dir.join("video.mp4");
        let seen = std::sync::Mutex::new(Vec::new());
        r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|p| {
            seen.lock().unwrap().push(p)
        })
        .expect("export");
        let video = export::duration_ms(&out).expect("an mp4");
        let tracks = export::audio_track_spans(&out);
        eprintln!("export {} ({video} ms): audio {tracks:?}", out.display());
        assert_eq!(tracks.len(), 1, "audio tracks {tracks:?}");
        let (_, start, end) = tracks[0];
        let kept = trim.end_ms - trim.start_ms;
        assert!(start <= 100, "the sound starts at {start} ms");
        assert!(
            end + 150 >= kept && end <= kept + 150,
            "the sound ends at {end} of {kept} ms"
        );
        assert!(video.abs_diff(kept) <= 150, "exported {video} of {kept} ms");
        assert_eq!(seen.lock().unwrap().last(), Some(&100));
        // The mixed sound beside the export is gone.
        assert!(!out.with_extension("mix.m4a").exists());
        assert!(!out.with_extension("mix.m4a.part").exists());
    }

    /// A take that kept both sources throughout has one audio track, copied as it is.
    #[test]
    #[ignore = "uses the mic and records the Mac's audio output"]
    fn mac_export_passes_an_untouched_take_through() {
        let dir = tempfile::tempdir().unwrap();
        let r = MacRecorder::new();
        let (tx, _rx) = mpsc::channel();
        let mut opts = main_display();
        opts.mic_device = Some("default".into());
        opts.computer_audio = true;
        r.start(dir.path(), opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(2000));
        let info = stop_and_write(&r);
        let take_tracks = export::audio_track_spans(&info.path);
        assert_eq!(take_tracks.len(), 1, "take audio {take_tracks:?}");
        let out = dir.path().join("video.mp4");
        let trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|_| {})
            .expect("export");
        let tracks = export::audio_track_spans(&out);
        eprintln!("take audio {take_tracks:?}, export audio {tracks:?}");
        // Passthrough: the very same samples, not re-encoded.
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].0, take_tracks[0].0, "the sound was re-encoded");
    }

    #[test]
    #[ignore]
    fn mac_export_trims_to_range() {
        let dir = tempfile::tempdir().unwrap();
        let r = MacRecorder::new();
        let (info, _, _) = record(&r, dir.path(), &[(2000, false)]);
        let out = dir.path().join("video.mp4");
        let seen = std::sync::Mutex::new(Vec::new());
        r.export_mp4(
            &info.path,
            Trim {
                start_ms: 500,
                end_ms: 1500,
            },
            &ExportAudio::Take,
            &out,
            &|p| seen.lock().unwrap().push(p),
        )
        .expect("export");
        let ms = export::duration_ms(&out).expect("an mp4");
        eprintln!("export: {ms} ms, progress {:?}", seen.lock().unwrap());
        assert!((850..=1150).contains(&ms), "exported {ms} ms");
        assert_eq!(seen.lock().unwrap().last(), Some(&100));
        // A failure carries the export's own error text.
        let err = r
            .export_mp4(
                &dir.path().join("missing.mov"),
                Trim {
                    start_ms: 0,
                    end_ms: 1000,
                },
                &ExportAudio::Take,
                &out,
                &|_| {},
            )
            .unwrap_err();
        assert!(!err.to_string().is_empty());
    }

    /// Records the frontmost ordinary window of another app for a second: the bounds the
    /// frames report are the window's frame (global points, top-left origin).
    #[test]
    #[ignore]
    fn mac_window_bounds_match_the_window() {
        let content = shareable_content().unwrap();
        let own = std::process::id() as i32;
        let window = unsafe { content.windows() }
            .iter()
            .find(|w| unsafe {
                w.isOnScreen()
                    && w.windowLayer() == 0
                    && w.frame().size.width > 200.0
                    && w.owningApplication().is_some_and(|a| a.processID() != own)
            })
            .expect("an on-screen window");
        let frame = unsafe { window.frame() };
        let mut opts = main_display();
        opts.source = Source::Window {
            id: unsafe { window.windowID() },
            title: String::new(),
        };
        let dir = tempfile::tempdir().unwrap();
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(dir.path(), opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(1000));
        let info = stop_and_write(&r);
        let bounds: Vec<_> = rx
            .try_iter()
            .filter_map(|e| match e {
                RecorderEvent::Bounds { rect, scale } => Some((rect, scale)),
                _ => None,
            })
            .collect();
        eprintln!(
            "window {frame:?}; take {}x{}; bounds {bounds:?}",
            info.width, info.height
        );
        let (last, scale) = *bounds.last().expect("bounds");
        assert!((last.x - frame.origin.x).abs() < 2.0 && (last.y - frame.origin.y).abs() < 2.0);
        assert!(
            (last.w * scale - info.width as f64).abs() < 4.0,
            "scale {scale}"
        );
    }

    /// An on-screen window of another app, as a source.
    fn other_window() -> Source {
        let content = shareable_content().unwrap();
        let own = std::process::id() as i32;
        let window = unsafe { content.windows() }
            .iter()
            .find(|w| unsafe {
                w.isOnScreen()
                    && w.windowLayer() == 0
                    && w.frame().size.width > 200.0
                    && w.owningApplication().is_some_and(|a| a.processID() != own)
            })
            .expect("an on-screen window");
        Source::Window {
            id: unsafe { window.windowID() },
            title: String::new(),
        }
    }

    /// The bytes a second of each audio track holds over its span: AAC of silence is a few
    /// hundred, of a tone some thousands.
    fn bytes_per_second(path: &Path) -> Vec<u64> {
        export::audio_track_spans(path)
            .iter()
            .map(|(bytes, start, end)| *bytes as u64 * 1000 / (end - start).max(1))
            .collect()
    }

    /// Records another app's window with computer audio only while `afplay` plays a tone (no
    /// app of the window's): the take has the tone. Computer audio muted for the middle second
    /// and a half is silence there. No sidecar is left for a take without both sources.
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_window_keeps_other_apps_sound() {
        let dir = tempfile::tempdir().unwrap().keep();
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 8);
        let mut play = std::process::Command::new("afplay")
            .arg(&wav)
            .spawn()
            .expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.source = other_window();
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(1500));
        r.set_computer_audio_muted(true).expect("mute");
        std::thread::sleep(Duration::from_millis(1500));
        r.set_computer_audio_muted(false).expect("unmute");
        std::thread::sleep(Duration::from_millis(1500));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        let spans = export::audio_track_spans(&info.path);
        let rates = bytes_per_second(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}, {rates:?} B/s",
            info.path.display(),
            info.duration_ms
        );
        assert_eq!(info.audio, Audio::Computer);
        assert_eq!(spans.len(), 1, "audio tracks {spans:?}");
        let (_, start, end) = spans[0];
        assert!(start <= 100, "the sound starts at {start} ms");
        assert!(
            end + 200 >= info.duration_ms,
            "the sound ends at {end} of {} ms",
            info.duration_ms
        );
        assert!(
            rates[0] > 2000,
            "the take's sound is silence: {rates:?} B/s"
        );
        for f in ["mic.m4a", "computer.m4a"] {
            assert!(!dir.join(f).exists(), "{f} was left");
        }
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().contains('_'))
            .collect();
        assert!(left.is_empty(), "segment files left: {left:?}");
    }

    /// Another app's window with both sources keeps the mic in the picture's movie and the
    /// computer audio as a track of its own, both sidecars, and an MP4 with one track.
    #[test]
    #[ignore = "uses the mic, plays a tone and records the Mac's audio output"]
    fn mac_window_with_both_sources_keeps_each() {
        let dir = tempfile::tempdir().unwrap().keep();
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 5);
        let mut play = std::process::Command::new("afplay")
            .arg(&wav)
            .spawn()
            .expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        let r = MacRecorder::new();
        let (tx, _rx) = mpsc::channel();
        let mut opts = main_display();
        opts.source = other_window();
        opts.computer_audio = true;
        opts.mic_device = Some("default".into());
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(3000));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let spans = export::audio_track_spans(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}, {:?} B/s",
            info.path.display(),
            info.duration_ms,
            bytes_per_second(&info.path)
        );
        assert_eq!(info.audio, Audio::Both);
        assert_eq!(spans.len(), 2, "audio tracks {spans:?}");
        let computer = dir.join("computer.m4a");
        assert!(dir.join("mic.m4a").is_file() && computer.is_file());
        assert!(
            bytes_per_second(&computer)[0] > 2000,
            "the computer sidecar is silence"
        );
        let out = dir.join("video.mp4");
        let trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|_| {})
            .expect("export");
        let tracks = export::audio_track_spans(&out);
        eprintln!("export {}: audio {tracks:?}", out.display());
        assert_eq!(tracks.len(), 1, "export audio {tracks:?}");
    }

    /// When the first audio track of `path` has sound (above -50 dB), in take ms: after the
    /// track's leading empty edit (ffmpeg starts the stream there) and any silence. `None` when
    /// ffmpeg isn't installed or the track is silence throughout.
    fn sound_from_ms(path: &Path) -> Option<u64> {
        let probe = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "a:0", "-show_entries"])
            .args(["stream=start_time", "-of", "csv=p=0"])
            .arg(path)
            .output()
            .ok()?;
        let start: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().ok()?;
        let out = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(path)
            .args([
                "-map",
                "0:a:0",
                "-af",
                "silencedetect=n=-50dB:d=0.3",
                "-f",
                "null",
                "-",
            ])
            .output()
            .ok()?;
        let log = String::from_utf8_lossy(&out.stderr);
        let first = |key: &str| {
            log.split(key)
                .nth(1)
                .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        };
        let from = match first("silence_start: ") {
            // Silent from the stream's start: sound from where the silence ends.
            Some(s) if s <= start + 0.05 => first("silence_end: ")?,
            _ => start,
        };
        Some((from * 1000.0) as u64)
    }

    /// Segment files left in `dir` (their names have a `_`).
    fn segment_files(dir: &Path) -> Vec<std::ffi::OsString> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().contains('_'))
            .collect()
    }

    /// A take started with no sound gets the mic at 2 s and computer audio at 4 s, while a
    /// tone plays: the take has both, silence before 2 s, both sidecars as long as the take
    /// (each silent until its source came on), and an MP4 with one audio track.
    #[test]
    #[ignore = "uses the mic, plays a tone and records the Mac's audio output"]
    fn mac_sources_turned_on_mid_take_are_in_the_take() {
        let dir = tempfile::tempdir().unwrap().keep();
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 9);
        let mut play = std::process::Command::new("afplay")
            .arg(&wav)
            .spawn()
            .expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(&dir, main_display(), tx).expect("start");
        std::thread::sleep(Duration::from_millis(2000));
        r.add_mic("default").expect("mic on");
        // Again is nothing.
        r.add_mic("default").expect("mic on again");
        std::thread::sleep(Duration::from_millis(2000));
        r.add_computer_audio().expect("computer audio on");
        r.add_computer_audio().expect("computer audio on again");
        std::thread::sleep(Duration::from_millis(3000));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        let spans = export::audio_track_spans(&info.path);
        let rates = bytes_per_second(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}, {rates:?} B/s",
            info.path.display(),
            info.duration_ms
        );
        assert_eq!(info.audio, Audio::Both);
        assert!(!spans.is_empty(), "the take has no sound");
        // A track starts with an empty edit where its sound wasn't on yet: the first track's
        // sound (the mic's) is silent until the mic came on.
        let from = sound_from_ms(&info.path);
        eprintln!("take sound from {from:?} ms");
        if let Some(from) = from {
            assert!(
                from >= 1_800,
                "the take has sound from {from} ms, before the mic was on"
            );
        }
        // The segment with both sources has the tone.
        assert!(
            rates.iter().any(|r| *r > 2000),
            "the sound with both sources is silence: {rates:?} B/s"
        );
        for (f, on_ms) in [("mic.m4a", 1_800), ("computer.m4a", 3_800)] {
            let p = dir.join(f);
            assert!(p.is_file(), "{f} is missing");
            let ms = export::duration_ms(&p).expect("a sidecar");
            assert!(
                ms.abs_diff(info.duration_ms) <= 200,
                "{f} lasts {ms} of {} ms",
                info.duration_ms
            );
            let from = sound_from_ms(&p);
            eprintln!("{f}: {ms} ms, sound from {from:?} ms");
            if let Some(from) = from {
                assert!(from >= on_ms, "{f} has sound from {from} ms");
            }
        }
        let from = sound_from_ms(&dir.join("computer.m4a"));
        if let Some(from) = from {
            assert!(
                from <= 4_800,
                "the computer sidecar is silent until {from} ms"
            );
        }
        let left = segment_files(&dir);
        assert!(left.is_empty(), "segment files left: {left:?}");
        let out = dir.join("video.mp4");
        let trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|_| {})
            .expect("export");
        assert_eq!(
            export::audio_tracks(&out),
            1,
            "export audio {:?}",
            export::audio_track_spans(&out)
        );
    }

    /// Another app's window started with no sound gets computer audio at 2 s while a tone
    /// plays: the take has one audio track, silent before then and the tone after, and no
    /// sidecar (it never had the mic).
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_window_turns_computer_audio_on_mid_take() {
        let dir = tempfile::tempdir().unwrap().keep();
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 7);
        let mut play = std::process::Command::new("afplay")
            .arg(&wav)
            .spawn()
            .expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.source = other_window();
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(2000));
        r.add_computer_audio().expect("computer audio on");
        std::thread::sleep(Duration::from_millis(3000));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        let spans = export::audio_track_spans(&info.path);
        let rates = bytes_per_second(&info.path);
        let from = sound_from_ms(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}, {rates:?} B/s, sound from {from:?} ms",
            info.path.display(),
            info.duration_ms
        );
        assert_eq!(info.audio, Audio::Computer);
        assert_eq!(spans.len(), 1, "audio tracks {spans:?}");
        assert!(
            rates[0] > 2000,
            "the take's sound is silence: {rates:?} B/s"
        );
        let (_, start, end) = spans[0];
        assert!(
            end + 200 >= info.duration_ms,
            "the sound ends at {end} of {} ms",
            info.duration_ms
        );
        // The sound track is the whole-take computer sound, silent before it came on.
        match from {
            Some(from) => assert!(
                (1_800..=2_800).contains(&from.max(start)),
                "the tone starts at {from} ms (track from {start} ms)"
            ),
            None => assert!(start >= 1_800, "the sound starts at {start} ms"),
        }
        for f in ["mic.m4a", "computer.m4a"] {
            assert!(!dir.join(f).exists(), "{f} was left");
        }
        let left = segment_files(&dir);
        assert!(left.is_empty(), "segment files left: {left:?}");
    }

    /// The mic turned on while paused comes on with the resume.
    #[test]
    #[ignore = "uses the mic"]
    fn mac_mic_turned_on_while_paused_comes_on_with_the_resume() {
        let dir = tempfile::tempdir().unwrap().keep();
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(&dir, main_display(), tx).expect("start");
        std::thread::sleep(Duration::from_millis(1000));
        r.pause().expect("pause");
        r.add_mic("default").expect("mic on while paused");
        r.resume().expect("resume");
        std::thread::sleep(Duration::from_millis(2000));
        let info = stop_and_write(&r);
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        let spans = export::audio_track_spans(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}",
            info.path.display(),
            info.duration_ms
        );
        assert_eq!(info.audio, Audio::Mic);
        assert_eq!(spans.len(), 1, "audio tracks {spans:?}");
        // Silent through the paused-on first second (a quiet room may stay below the
        // threshold, which says nothing).
        let from = sound_from_ms(&info.path);
        eprintln!("take sound from {from:?} ms");
        if let Some(from) = from {
            assert!(
                from >= 800,
                "the take has sound from {from} ms, before the resume"
            );
        }
        let left = segment_files(&dir);
        assert!(left.is_empty(), "segment files left: {left:?}");
    }

    /// Fails the take's next `n` segment starts.
    fn fail_starts(r: &MacRecorder, n: u32) {
        r.lock().as_mut().expect("a take").fail_starts = n;
    }

    /// Plays a tone of `secs` with `afplay`; kill it when done.
    fn play_tone(dir: &Path, secs: u32) -> std::process::Child {
        let wav = dir.join("tone.wav");
        tone_wav(&wav, secs);
        let play = std::process::Command::new("afplay")
            .arg(&wav)
            .spawn()
            .expect("afplay");
        std::thread::sleep(Duration::from_millis(300));
        play
    }

    /// A mic turned on while paused whose segment can't start: the resume goes on without it
    /// (the session hears `MicTurnOnUndone`, and a drop is nothing), and the take keeps its computer
    /// audio and doesn't name the mic.
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_a_paused_turn_on_that_cannot_start_lets_the_take_resume() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut play = play_tone(&dir, 5);
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(1000));
        r.pause().expect("pause");
        r.add_mic("default").expect("mic on while paused");
        fail_starts(&r, 1);
        r.resume().expect("resume without the mic");
        std::thread::sleep(Duration::from_millis(1500));
        r.drop_mic().expect("drop the lost mic");
        std::thread::sleep(Duration::from_millis(500));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        let spans = export::audio_track_spans(&info.path);
        let rates = bytes_per_second(&info.path);
        eprintln!(
            "take {} ({} ms): audio {spans:?}, {rates:?} B/s, events {other:?}",
            info.path.display(),
            info.duration_ms
        );
        assert_eq!(other, vec!["mic turn-on undone".to_string()]);
        assert_eq!(info.audio, Audio::Computer);
        assert_eq!(spans.len(), 1, "audio tracks {spans:?}");
        assert!(
            rates[0] > 2000,
            "the take's sound is silence: {rates:?} B/s"
        );
        assert!(
            info.duration_ms >= 2_700,
            "the take is {} ms",
            info.duration_ms
        );
        for f in ["mic.m4a", "computer.m4a"] {
            assert!(!dir.join(f).exists(), "{f} was left");
        }
        let left = segment_files(&dir);
        assert!(left.is_empty(), "segment files left: {left:?}");
    }

    /// Computer audio turned on while paused whose segment can't start: the resume goes on
    /// without it (`ComputerAudioLost`), and it can be turned on again later.
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_computer_audio_that_cannot_start_on_resume_can_be_turned_on_again() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut play = play_tone(&dir, 6);
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(&dir, main_display(), tx).expect("start");
        std::thread::sleep(Duration::from_millis(1000));
        r.pause().expect("pause");
        r.add_computer_audio()
            .expect("computer audio on while paused");
        fail_starts(&r, 1);
        r.resume().expect("resume without computer audio");
        std::thread::sleep(Duration::from_millis(1000));
        r.add_computer_audio().expect("computer audio on again");
        std::thread::sleep(Duration::from_millis(2000));
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        let (_, _, other) = drain(&rx);
        let from = sound_from_ms(&info.path);
        eprintln!(
            "take {} ({} ms): audio {:?}, {:?} B/s, sound from {from:?} ms, events {other:?}",
            info.path.display(),
            info.duration_ms,
            export::audio_track_spans(&info.path),
            bytes_per_second(&info.path)
        );
        assert_eq!(other, vec!["computer audio lost".to_string()]);
        assert_eq!(info.audio, Audio::Computer);
        if let Some(from) = from {
            assert!(from >= 1_800, "the take has sound from {from} ms");
        }
    }

    /// A source turned on while paused and the take stopped without a resume never recorded,
    /// so the take doesn't name it.
    #[test]
    #[ignore = "plays a tone and records the Mac's audio output"]
    fn mac_a_source_turned_on_while_paused_and_stopped_is_not_in_the_take() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut play = play_tone(&dir, 3);
        let r = MacRecorder::new();
        let (tx, _rx) = mpsc::channel();
        let mut opts = main_display();
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        std::thread::sleep(Duration::from_millis(1500));
        r.pause().expect("pause");
        r.add_mic("default").expect("mic on while paused");
        let info = stop_and_write(&r);
        let _ = play.kill();
        let _ = play.wait();
        assert_eq!(info.audio, Audio::Computer);
        for f in ["mic.m4a", "computer.m4a"] {
            assert!(!dir.join(f).exists(), "{f} was left");
        }
    }

    /// A mic that isn't connected isn't turned on: ScreenCaptureKit would record nothing from
    /// it without an error. The take goes on as it was.
    #[test]
    #[ignore = "records the screen"]
    fn mac_a_mic_that_is_not_connected_stays_off() {
        let dir = tempfile::tempdir().unwrap().keep();
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(&dir, main_display(), tx).expect("start");
        std::thread::sleep(Duration::from_millis(800));
        let e = r
            .add_mic("no-such-mic")
            .expect_err("a mic that isn't there");
        assert!(e.to_string().contains("isn't connected"), "{e:#}");
        std::thread::sleep(Duration::from_millis(800));
        let info = stop_and_write(&r);
        let (_, _, other) = drain(&rx);
        assert!(other.is_empty(), "unexpected events: {other:?}");
        assert_eq!(info.audio, Audio::None);
        assert!(
            info.duration_ms >= 1_400,
            "the take is {} ms",
            info.duration_ms
        );
    }

    /// A take asked to start with a mic that isn't connected starts without it, and says so
    /// (`opened`): ScreenCaptureKit would record nothing from it without an error.
    #[test]
    #[ignore = "records the screen"]
    fn mac_a_take_started_with_a_mic_that_is_not_connected_starts_without_it() {
        let dir = tempfile::tempdir().unwrap().keep();
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.mic_device = Some("no-such-mic".into());
        r.start(&dir, opts, tx).expect("start");
        assert_eq!(
            r.opened(),
            Some(Opened {
                mic: false,
                computer: false
            })
        );
        std::thread::sleep(Duration::from_millis(1000));
        // Pause and resume start a segment as the take now is: still without it.
        r.pause().expect("pause");
        r.resume().expect("resume");
        std::thread::sleep(Duration::from_millis(1000));
        let info = stop_and_write(&r);
        let (frames, _, other) = drain(&rx);
        eprintln!(
            "take {} ({} ms, {} frames): audio {:?}, events {other:?}",
            info.path.display(),
            info.duration_ms,
            frames.len(),
            export::audio_track_spans(&info.path)
        );
        assert!(other.is_empty(), "unexpected events: {other:?}");
        assert_eq!(info.audio, Audio::None);
        assert!(
            info.duration_ms >= 1_800,
            "the take is {} ms",
            info.duration_ms
        );
        assert!(!frames.is_empty(), "the take recorded no frames");
    }

    /// Unplugs the take's mic as the next segment start sees it: its device is gone.
    fn unplug_mic(r: &MacRecorder) {
        let mut guard = r.lock();
        let a = guard.as_mut().expect("a take");
        a.opts.mic_device = a.opts.mic_device.as_ref().map(|_| "no-such-mic".into());
    }

    /// A mic turned on while paused and unplugged before the resume never recorded: the
    /// resume goes on without it, its turn-on undone, and the take doesn't name it. One the
    /// take had before the pause is lost instead, and still named.
    #[test]
    #[ignore = "uses the mic"]
    fn mac_a_mic_unplugged_before_the_resume() {
        let dir = tempfile::tempdir().unwrap().keep();
        let r = MacRecorder::new();
        let (tx, rx) = mpsc::channel();
        r.start(&dir, main_display(), tx).expect("start");
        std::thread::sleep(Duration::from_millis(800));
        r.pause().expect("pause");
        r.add_mic("default").expect("mic on while paused");
        unplug_mic(&r);
        r.resume().expect("resume");
        std::thread::sleep(Duration::from_millis(800));
        let info = stop_and_write(&r);
        let (_, _, other) = drain(&rx);
        assert_eq!(other, vec!["mic turn-on undone".to_string()]);
        assert_eq!(info.audio, Audio::None);

        let dir = tempfile::tempdir().unwrap().keep();
        let (tx, rx) = mpsc::channel();
        let mut opts = main_display();
        opts.mic_device = Some("default".into());
        r.start(&dir, opts, tx).expect("start with the mic");
        std::thread::sleep(Duration::from_millis(800));
        r.pause().expect("pause");
        unplug_mic(&r);
        r.resume().expect("resume");
        std::thread::sleep(Duration::from_millis(800));
        let info = stop_and_write(&r);
        let (_, _, other) = drain(&rx);
        assert_eq!(other, vec!["mic lost".to_string()]);
        assert_eq!(info.audio, Audio::Mic);
    }

    /// The default mic and the computer audio asked for at start are opened.
    #[test]
    #[ignore = "uses the mic and records the Mac's audio output"]
    fn mac_a_take_started_with_the_default_mic_has_it() {
        let dir = tempfile::tempdir().unwrap().keep();
        let r = MacRecorder::new();
        let (tx, _rx) = mpsc::channel();
        let mut opts = main_display();
        opts.mic_device = Some("default".into());
        opts.computer_audio = true;
        r.start(&dir, opts, tx).expect("start");
        assert_eq!(
            r.opened(),
            Some(Opened {
                mic: true,
                computer: true
            })
        );
        std::thread::sleep(Duration::from_millis(1000));
        let info = stop_and_write(&r);
        assert_eq!(info.audio, Audio::Both);
        assert_eq!(r.opened(), None);
    }

    /// Stops, then writes the per-source files stop left pending, as the session does.
    fn stop_and_write(r: &MacRecorder) -> TakeInfo {
        let info = r.stop().expect("stop");
        if info.sidecars_pending {
            let dir = info.path.parent().unwrap();
            r.write_sidecars(dir, &AtomicBool::new(false)).expect("sidecars");
        }
        info
    }

    const FORMAT: SoundFormat = SoundFormat {
        rate: 48_000.0,
        channels: 2,
    };

    fn done(video: &str, audio: Option<[Option<PathBuf>; 2]>) -> Done {
        Done {
            video: PathBuf::from(video),
            audio,
        }
    }

    #[test]
    fn sidecars_join_each_source_beside_the_take() {
        use super::export::fixtures::{audio_track, tone_m4a};
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let mic1 = tone_m4a(dir, "mic_1", 1000, 48_000, 2);
        let computer1 = tone_m4a(dir, "computer_1", 1000, 48_000, 2);
        let computer3 = tone_m4a(dir, "computer_3", 800, 48_000, 2);
        // Segment 2 was an empty pause; the mic was lost before segment 3.
        let segments = [
            done("segment_1.mov", Some([Some(mic1), Some(computer1)])),
            done("segment_2.mov", Some([None, None])),
            done("segment_3.mov", Some([None, Some(computer3)])),
        ];
        write_sidecars(dir, &segments, &[1000, 0, 800], FORMAT);
        for t in ["mic", "computer"] {
            let (secs, rate) = audio_track(&dir.join(format!("{t}.m4a"))).expect(t);
            assert!((secs - 1.8).abs() < 0.03, "{t} lasts {secs} s");
            assert_eq!(rate, 48_000);
            assert!(!dir.join(format!("{t}.m4a.part")).exists());
        }
    }

    #[test]
    fn a_failed_sidecar_leaves_both_out() {
        use super::export::fixtures::tone_m4a;
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let mic1 = tone_m4a(dir, "mic_1", 1000, 48_000, 2);
        let computer1 = tone_m4a(dir, "computer_1", 1000, 48_000, 2);
        // Segment 2's sound failed to write.
        let segments = [
            done("segment_1.mov", Some([Some(mic1), Some(computer1)])),
            done("segment_2.mov", None),
        ];
        write_sidecars(dir, &segments, &[1000, 500], FORMAT);
        for f in [
            "mic.m4a",
            "computer.m4a",
            "mic.m4a.part",
            "computer.m4a.part",
        ] {
            assert!(!dir.join(f).exists(), "{f} is left");
        }
    }

    /// Every segment's sound writer failed: no sidecars, so the take (recorded as ever) offers
    /// no mutes; an empty segment's failed sound alone costs nothing.
    #[test]
    fn every_failed_sound_writer_leaves_no_sidecars() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let segments = [done("segment_1.mov", None), done("segment_2.mov", None)];
        write_sidecars_with(dir, &segments, &[1000, 500], &|_, _: &Path| {
            panic!("nothing to join")
        });
        for f in [
            "mic.m4a",
            "computer.m4a",
            "mic.m4a.part",
            "computer.m4a.part",
        ] {
            assert!(!dir.join(f).exists(), "{f} is left");
        }
        assert!(!crate::recording::sidecar::both(dir), "no mutes offered");
        // Only an empty segment's sound failed: both sidecars still come.
        let segments = [
            done("segment_1.mov", Some([Some(dir.join("mic_1.m4a")), None])),
            done("segment_2.mov", None),
        ];
        write_sidecars_with(dir, &segments, &[1000, 0], &|_, part: &Path| {
            std::fs::write(part, b"m4a")?;
            Ok(())
        });
        assert!(crate::recording::sidecar::both(dir));
    }

    fn pending_two(dir: &Path) -> PendingSidecars {
        PendingSidecars {
            segments: vec![
                done(
                    "segment_1.mov",
                    Some([Some(dir.join("mic_1.m4a")), Some(dir.join("computer_1.m4a"))]),
                ),
                done(
                    "segment_2.mov",
                    Some([Some(dir.join("mic_2.m4a")), Some(dir.join("computer_2.m4a"))]),
                ),
            ],
            lengths: vec![1000, 500],
            format: FORMAT,
        }
    }

    fn write_pieces(dir: &Path) {
        for n in ["mic_1", "computer_1", "mic_2", "computer_2"] {
            std::fs::write(dir.join(format!("{n}.m4a")), b"piece").unwrap();
        }
    }

    fn none_left(dir: &Path, names: &[&str]) {
        for f in names {
            assert!(!dir.join(f).exists(), "{f} is left");
        }
    }

    #[test]
    fn pending_files_are_written_and_the_pieces_removed() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        write_pieces(dir);
        let cancel = AtomicBool::new(false);
        finish_pending(dir, pending_two(dir), &cancel, &|_, part: &Path| {
            std::fs::write(part, b"m4a")?;
            Ok(())
        })
        .expect("written");
        assert!(dir.join("mic.m4a").exists() && dir.join("computer.m4a").exists());
        none_left(
            dir,
            &["mic_1.m4a", "computer_1.m4a", "mic_2.m4a", "computer_2.m4a", "mic.m4a.part", "computer.m4a.part"],
        );
    }

    #[test]
    fn a_cancelled_job_leaves_no_files() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        write_pieces(dir);
        let cancel = AtomicBool::new(true);
        let r = finish_pending(dir, pending_two(dir), &cancel, &|_, part: &Path| {
            std::fs::write(part, b"m4a")?;
            Ok(())
        });
        assert!(r.is_err());
        none_left(
            dir,
            &[
                "mic.m4a", "computer.m4a", "mic.m4a.part", "computer.m4a.part",
                "mic_1.m4a", "computer_1.m4a", "mic_2.m4a", "computer_2.m4a",
            ],
        );
    }

    #[test]
    fn a_cancel_between_the_sources_removes_what_was_written() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        write_pieces(dir);
        let cancel = AtomicBool::new(false);
        let r = finish_pending(dir, pending_two(dir), &cancel, &|_, part: &Path| {
            std::fs::write(part, b"m4a")?;
            cancel.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert!(r.is_err());
        none_left(dir, &["mic.m4a", "computer.m4a", "mic.m4a.part", "computer.m4a.part"]);
    }

    /// Waits up to 5 s for `n` callers in all; false when they didn't all come.
    fn all_at_once(gate: &(Mutex<u32>, std::sync::Condvar), n: u32) -> bool {
        let (count, cv) = gate;
        let mut c = count.lock().unwrap();
        *c += 1;
        cv.notify_all();
        let (c, _) = cv
            .wait_timeout_while(c, Duration::from_secs(5), |c| *c < n)
            .unwrap();
        *c >= n
    }

    /// Stop waits on the sidecars: the mic's and the computer's are joined at once.
    #[test]
    fn the_two_sidecars_are_joined_at_once() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let segments = [done(
            "segment_1.mov",
            Some([
                Some(dir.join("mic_1.m4a")),
                Some(dir.join("computer_1.m4a")),
            ]),
        )];
        let gate = (Mutex::new(0u32), std::sync::Condvar::new());
        write_sidecars_with(dir, &segments, &[1000], &|_, part: &Path| {
            anyhow::ensure!(all_at_once(&gate, 2), "joined one after the other");
            std::fs::write(part, b"m4a")?;
            Ok(())
        });
        assert!(dir.join("mic.m4a").exists() && dir.join("computer.m4a").exists());
    }

    /// One source failing to join (after the other was written) leaves neither.
    #[test]
    fn one_failed_join_leaves_both_out() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let segments = [done(
            "segment_1.mov",
            Some([
                Some(dir.join("mic_1.m4a")),
                Some(dir.join("computer_1.m4a")),
            ]),
        )];
        let mic_written = (Mutex::new(false), std::sync::Condvar::new());
        write_sidecars_with(dir, &segments, &[1000], &|_, part: &Path| {
            let (written, cv) = &mic_written;
            if part.ends_with("mic.m4a.part") {
                std::fs::write(part, b"m4a")?;
                *written.lock().unwrap() = true;
                cv.notify_all();
                return Ok(());
            }
            let _ = cv.wait_timeout_while(written.lock().unwrap(), Duration::from_secs(5), |w| !*w);
            std::fs::write(part, b"half")?;
            anyhow::bail!("the computer's sound failed")
        });
        for f in [
            "mic.m4a",
            "computer.m4a",
            "mic.m4a.part",
            "computer.m4a.part",
        ] {
            assert!(!dir.join(f).exists(), "{f} is left");
        }
    }

    /// The take's own video came out without sound: nothing to mute, so no sidecars.
    #[test]
    fn sidecars_only_for_a_take_with_both_sources_and_sound() {
        assert!(wants_sidecars(Audio::Both, true, true));
        assert!(!wants_sidecars(Audio::Both, true, false));
        assert!(!wants_sidecars(Audio::Both, false, true));
        assert!(!wants_sidecars(Audio::Mic, true, true));
        assert!(!wants_sidecars(Audio::Computer, true, true));
    }

    #[test]
    fn a_source_never_heard_is_a_silent_sidecar() {
        use super::export::fixtures::{audio_track, tone_m4a};
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        // Nothing played on the computer (or it was muted) for the whole take.
        let mic1 = tone_m4a(dir, "mic_1", 1000, 48_000, 2);
        let mic2 = tone_m4a(dir, "mic_2", 600, 48_000, 2);
        let segments = [
            done("segment_1.mov", Some([Some(mic1), None])),
            done("segment_2.mov", Some([Some(mic2), None])),
        ];
        write_sidecars(dir, &segments, &[1000, 600], FORMAT);
        for t in ["mic", "computer"] {
            let (secs, rate) = audio_track(&dir.join(format!("{t}.m4a"))).expect(t);
            assert!((secs - 1.6).abs() < 0.03, "{t} lasts {secs} s");
            assert_eq!(rate, 48_000);
            assert!(!dir.join(format!("{t}.m4a.part")).exists());
        }
        assert!(!dir.join("computer.m4a.silence.wav").exists());
    }

    #[test]
    fn only_a_named_mic_must_be_connected() {
        let devices = [("BuiltInMic".to_string(), "MacBook Mic".to_string())];
        assert!(mic_connected_in("default", &devices));
        assert!(mic_connected_in("default", &[]));
        assert!(mic_connected_in("BuiltInMic", &devices));
        assert!(!mic_connected_in("AirPods-1234", &devices));
        // A name isn't an id.
        assert!(!mic_connected_in("MacBook Mic", &devices));
    }

    #[test]
    fn audio_follows_the_options() {
        let mut o = main_display();
        assert_eq!(audio_of(&o), Audio::None);
        o.mic_device = Some("default".into());
        assert_eq!(audio_of(&o), Audio::Mic);
        o.computer_audio = true;
        assert_eq!(audio_of(&o), Audio::Both);
        o.mic_device = None;
        assert_eq!(audio_of(&o), Audio::Computer);
    }
}
