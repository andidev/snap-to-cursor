//! The Windows recorder's writer thread: it owns the Media Foundation take writer and the
//! WASAPI audio (both stay on it), writes the frames the capture queues (paced to the take's
//! fps), the mix every 20 ms by the take clock, the last frame again at a pause, and finishes
//! the take. Every take has its audio track (silent while no source is on), and the sources
//! apart beside it (`mic.m4a`, `computer.m4a`), at the mix's take time, kept only when both
//! were on at some point. A source turned on mid-take is passed to the audio capture, which
//! answers it. It also reports a lost mic and keeps the tap fed while the screen is still.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};

use super::windows_audio::AudioCapture;
use super::windows_capture::{lock, qpc_seconds, Shared};
use super::windows_encode::{AudioFileWriter, TakeWriter};
use super::capture_rules::{Pacer, SidecarSink, Sidecars, Split, MIX_RATE};
use crate::recording::recorder::{Opened, RecorderEvent};
use crate::recording::sidecar::{stem, Track};

/// The bounded queue between the frame callback and the writer: when the encoder lags, the
/// newest frames are dropped rather than the capture thread blocked.
const VIDEO_QUEUE: usize = 4;
/// How often the writer hands the mix to the encoder.
const AUDIO_EVERY: Duration = Duration::from_millis(20);

/// What the writer thread is told.
pub(super) enum WriterMsg {
    /// A take frame at take ms, BGRA at the take's size.
    Frame(u64, Vec<u8>),
    /// Paused at take ms: the last frame is written again there.
    Pause(u64),
    DropMic,
    /// Turns the mic on from this device (a mic id as in `StartOptions`); the audio capture
    /// answers on the sender once it has opened or failed to.
    AddMic(String, Sender<anyhow::Result<()>>),
    /// Turns computer audio on, answered as `AddMic` is.
    AddComputer(Sender<anyhow::Result<()>>),
    /// The mic muted (`true`) or unmuted: muted stretches are silent.
    MuteMic(bool),
    /// Computer audio muted (`true`) or unmuted: muted stretches are silent.
    MuteComputer(bool),
    /// Ends the take at take ms and answers with what was written.
    Stop(u64, Sender<anyhow::Result<Written>>),
}

/// What a finished take holds.
pub(super) struct Written {
    pub size: (u32, u32),
    /// Whether the take has an audio track (silent while no source was on).
    pub audio: bool,
    /// Each source that was on at any point of the take.
    pub opened: Opened,
}

/// The take file the writer writes: Media Foundation's [`TakeWriter`], or a test's.
pub(super) trait TakeSink {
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

/// The audio the writer mixes in: WASAPI's [`AudioCapture`], or a test's.
pub(super) trait MixSource {
    fn pull(&mut self, t_ms: u64, paused: bool) -> Split;
    fn mic_lost(&self) -> bool;
    fn drop_mic(&mut self);
    /// Turns the mic on from `id` (as the settings name it) from now on; answered on `reply`
    /// without the writer waiting.
    fn add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>);
    /// Turns computer audio on from now on, answered as `add_mic` is.
    fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>);
    /// Each source that was on at any point.
    fn opened(&self) -> Opened;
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

    fn add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>) {
        AudioCapture::add_mic(self, id, reply)
    }

    fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>) {
        AudioCapture::add_computer(self, reply)
    }

    fn opened(&self) -> Opened {
        AudioCapture::opened(self)
    }
}

/// Makes the take file at the take's size, with an audio track or not.
type MakeTake<T> = Box<dyn FnMut((u32, u32), bool) -> anyhow::Result<T>>;
/// Makes a source's sidecar.
type MakeSidecar<S> = Box<dyn FnMut(Track) -> anyhow::Result<S>>;

/// The mic and computer audio, as far as they open: a source that can't open (privacy
/// settings, no device) is left off (it can be turned on later), so the take still has its
/// audio track. None only when the audio capture can't run.
fn open_audio(mic: Option<&str>, loopback: bool) -> (Option<AudioCapture>, Opened) {
    match AudioCapture::start(mic, loopback) {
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

/// The writer thread: owns the take writer, the sidecars and the audio capture (all stay on
/// it).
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

impl<T: TakeSink, A: MixSource, S: SidecarSink> Writer<T, A, S> {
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

    fn break_with(&mut self, e: anyhow::Error) {
        let why = format!("writing the recording failed: {e:#}");
        self.shared.fail(why.clone());
        self.broken = Some(why);
        self.take = None;
        // Dropped unfinished: their `.part` files go.
        self.sidecars = Sidecars::default();
    }

    /// The take writer, made with the take's size on first use.
    fn ensure(&mut self) -> bool {
        if self.broken.is_some() {
            return false;
        }
        if self.take.is_none() {
            let size = self.shared.size().unwrap_or(self.fallback);
            match (self.make)(size, self.audio.is_some()) {
                Ok(t) => {
                    self.take = Some(t);
                    // Both sidecars from the start: one source turned on late would have left
                    // the other's earlier sound out of its own file. Kept at the end only if
                    // both were on.
                    let has = self.audio.is_some();
                    self.sidecars = Sidecars::open(has, has, &mut self.make_sidecar);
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
            if let Some(old) = self.last.replace(bgra) {
                self.shared.recycle(old);
            }
            self.held = Some(t_ms);
        }
    }

    /// Writes `clean` at `t_ms` with the click rings of that time drawn on a copy.
    fn write(&mut self, t_ms: u64, clean: Vec<u8>) {
        let (w, h) = self.shared.size().unwrap_or(self.fallback);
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
                if let Some(old) = self.last.replace(clean) {
                    self.shared.recycle(old);
                }
                self.held = None;
                self.ringed = ringed.is_some();
            }
        }
    }

    /// On each tick, at take time `t_ms`, once the pacer has a slot: a frame it held back,
    /// and the last frame again while a ring fades and once after it has gone
    /// (Windows.Graphics.Capture sends no frame for a click on a still screen).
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
    /// stretch's first frame, take time stands still: what was captured is dropped. Kept,
    /// it would play that much late for the rest of the take.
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

    /// Every 20 ms: audio, a lost mic, and the tap while the screen is still. Nothing once the
    /// take is stopping: its end is set, and take time running on would add audio (and a
    /// frame) past it before the writer gets to the stop; `finish` writes up to the end.
    fn tick(&mut self) {
        if self.shared.stopping() {
            return;
        }
        let (now, started) = {
            let clock = lock(&self.shared.clock);
            (clock.event_time(qpc_seconds()), clock.started())
        };
        if let Some(t) = now {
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

    /// Stops the mic; a loss is no longer reported (the session already knows it is off).
    fn drop_mic(&mut self) {
        self.mic_reported = true;
        if let Some(a) = self.audio.as_mut() {
            a.drop_mic();
        }
    }

    /// Turns the mic on from `id` mid-take, answered on `reply` by the audio capture (never
    /// waited on here); a mic reported lost earlier is reported again if it is lost again.
    fn add_mic(&mut self, id: String, reply: Sender<anyhow::Result<()>>) {
        let Some(a) = self.audio.as_mut() else {
            let _ = reply.send(Err(anyhow!("this take has no audio track")));
            return;
        };
        a.add_mic(&id, reply);
        self.mic_reported = false;
    }

    /// Turns computer audio on mid-take, answered as `add_mic` is.
    fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>) {
        match self.audio.as_mut() {
            Some(a) => a.add_computer(reply),
            None => {
                let _ = reply.send(Err(anyhow!("this take has no audio track")));
            }
        }
    }

    fn finish(&mut self, end_ms: u64) -> anyhow::Result<Written> {
        if let Some(why) = &self.broken {
            bail!("{why}");
        }
        if !self.ensure() {
            bail!("{}", self.broken.clone().unwrap_or_default());
        }
        let size = self.shared.size().unwrap_or(self.fallback);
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
        let take = self.take.take().expect("a take writer");
        take.finish(end_ms)?;
        let opened = self.audio.as_ref().map(MixSource::opened).unwrap_or_default();
        let sidecars = std::mem::take(&mut self.sidecars);
        // After the take: a take that failed keeps no sidecars (dropped with the writer). The
        // sources apart mean something only when both were on at some point; else they are
        // dropped unfinished now, their part files with them.
        if opened.mic && opened.computer {
            sidecars.finish(end_ms);
        } else {
            drop(sidecars);
        }
        Ok(Written {
            size,
            audio: self.audio.is_some(),
            opened,
        })
    }
}

/// Starts the writer thread, which opens the audio first. Returns its queue, the thread and
/// the audio that opened.
pub(super) fn spawn_writer(
    path: PathBuf,
    fps: u32,
    mic: Option<String>,
    loopback: bool,
    fallback: (u32, u32),
    shared: Arc<Shared>,
) -> anyhow::Result<(SyncSender<WriterMsg>, JoinHandle<()>, Opened)> {
    let (tx, rx) = mpsc::sync_channel::<WriterMsg>(VIDEO_QUEUE);
    let (opened_tx, opened_rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("recording-writer".into())
        .spawn(move || {
            let (audio, opened) = open_audio(mic.as_deref(), loopback);
            let _ = opened_tx.send(opened);
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let make: MakeTake<TakeWriter> =
                Box::new(move |(w, h), audio| TakeWriter::create(&path, w, h, fps, audio));
            let make_sidecar: MakeSidecar<AudioFileWriter> = Box::new(move |t| {
                AudioFileWriter::create(&dir.join(format!("{}.m4a", stem(t))))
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
                match rx.recv_timeout(AUDIO_EVERY) {
                    Ok(WriterMsg::Frame(t, bgra)) => w.frame(t, bgra),
                    Ok(WriterMsg::Pause(t)) => w.pause(t),
                    Ok(WriterMsg::DropMic) => w.drop_mic(),
                    Ok(WriterMsg::AddMic(id, reply)) => w.add_mic(id, reply),
                    Ok(WriterMsg::AddComputer(reply)) => w.add_computer(reply),
                    Ok(WriterMsg::MuteMic(muted)) => {
                        if let Some(a) = w.audio.as_mut() {
                            a.set_mic_muted(muted);
                        }
                    }
                    Ok(WriterMsg::MuteComputer(muted)) => {
                        if let Some(a) = w.audio.as_mut() {
                            a.set_computer_audio_muted(muted);
                        }
                    }
                    Ok(WriterMsg::Stop(end, reply)) => {
                        let _ = reply.send(w.finish(end));
                        return;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    // Discarded: the take writer is dropped unfinished.
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                w.tick();
            }
        })
        .context("starting the recording writer")?;
    let opened = opened_rx
        .recv()
        .map_err(|_| anyhow!("the recording writer ended"))?;
    Ok((tx, thread, opened))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::recording::windows_capture::Geometry;
    use crate::recording::capture_rules::{frames_due, Mixer, Split};
    use crate::recording::windows_encode::file_names as files;
    use crate::screenshot::Rect;

    /// What a fake take file was given.
    #[derive(Default)]
    struct Log {
        /// (take ms, first byte) of each video frame.
        video: Vec<(u64, u8)>,
        /// (take ms, samples) of each audio write.
        audio: Vec<(u64, Vec<i16>)>,
        end: Option<u64>,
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
            self.0.lock().unwrap().audio.push((t_ms, pcm.to_vec()));
            Ok(())
        }

        fn finish(self, end_ms: u64) -> anyhow::Result<()> {
            self.0.lock().unwrap().end = Some(end_ms);
            Ok(())
        }
    }

    /// The mix handed out as `AudioCapture` does, fed by the test; a source turned on opens at
    /// once.
    struct FakeAudio {
        mixer: Arc<Mutex<Mixer>>,
        emitted: u64,
        /// What `mic_lost` says.
        lost: bool,
        /// Which sources were on: what the take began with and what was turned on.
        opened: Opened,
        /// The mic ids turned on.
        asked: Vec<String>,
    }

    impl FakeAudio {
        fn new(mixer: Arc<Mutex<Mixer>>, opened: Opened) -> FakeAudio {
            FakeAudio { mixer, emitted: 0, lost: false, opened, asked: Vec::new() }
        }
    }

    impl MixSource for FakeAudio {
        fn pull(&mut self, t_ms: u64, paused: bool) -> Split {
            let mut mixer = self.mixer.lock().unwrap();
            if paused {
                mixer.clear();
                return Split::default();
            }
            let n = frames_due(t_ms, self.emitted);
            self.emitted += n as u64;
            mixer.take_split(n, 1)
        }

        fn mic_lost(&self) -> bool {
            self.lost
        }

        fn drop_mic(&mut self) {}

        fn add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>) {
            self.asked.push(id.to_string());
            self.opened.mic = true;
            self.lost = false;
            let _ = reply.send(Ok(()));
        }

        fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>) {
            self.opened.computer = true;
            let _ = reply.send(Ok(()));
        }

        fn opened(&self) -> Opened {
            self.opened
        }
    }

    const SIZE: (u32, u32) = (4, 2);

    /// A take frame filled with `v`.
    fn frame(v: u8) -> Vec<u8> {
        vec![v; (SIZE.0 * SIZE.1 * 4) as usize]
    }

    fn shared() -> Arc<Shared> {
        shared_events().0
    }

    /// The writer's shared state and the events it sends.
    fn shared_events() -> (Arc<Shared>, mpsc::Receiver<RecorderEvent>) {
        let (tx, rx) = mpsc::channel();
        let geometry = Geometry {
            rect: Rect { x: 0.0, y: 0.0, w: 4.0, h: 2.0 },
            scale: 1.0,
            origin: (0, 0),
            px_per_phys: 1.0,
        };
        (Shared::with(tx, geometry, Some(SIZE), None, Vec::new(), false), rx)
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
            let path = dir.join(format!("{}.m4a", stem(t)));
            let part = crate::recording::windows_encode::temp_path(&path);
            std::fs::write(&part, b"")?;
            Ok(FakeSidecar { path, part, log: to.clone(), track: t, fail: fail == Some(t) })
        });
        (make, log)
    }

    /// A test writer, what its take file was given, and its shared state.
    type TestWriter<A> = (Writer<FakeTake, A, FakeSidecar>, Arc<Mutex<Log>>, Arc<Shared>);

    fn writer<A: MixSource>(audio: Option<A>) -> TestWriter<A> {
        let (make_sidecar, _) = fake_sidecars(&std::env::temp_dir(), None);
        writer_with(audio, make_sidecar)
    }

    fn writer_with<A: MixSource>(
        audio: Option<A>,
        make_sidecar: MakeSidecar<FakeSidecar>,
    ) -> TestWriter<A> {
        writer_on(audio, make_sidecar, shared())
    }

    /// A test writer on `shared`, and what its take file was given.
    fn writer_on<A: MixSource>(
        audio: Option<A>,
        make_sidecar: MakeSidecar<FakeSidecar>,
        shared: Arc<Shared>,
    ) -> TestWriter<A> {
        let log = Arc::new(Mutex::new(Log::default()));
        let to = log.clone();
        let make: MakeTake<FakeTake> = Box::new(move |_, audio| {
            to.lock().unwrap().made_with_audio = Some(audio);
            Ok(FakeTake(to.clone()))
        });
        let w = Writer::new(make, make_sidecar, 30, audio, true, SIZE, shared.clone());
        (w, log, shared)
    }

    /// Records 100 ms of the mic at 0.5 and computer audio at 0.25 into a writer with the
    /// sources `opened`, and finishes the take at 120 ms.
    fn record_both(
        opened: Opened,
        make_sidecar: MakeSidecar<FakeSidecar>,
    ) -> (anyhow::Result<Written>, Arc<Mutex<Log>>) {
        // Source 0 is computer audio, 1 the mic (as `FakeAudio` splits).
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let audio = FakeAudio::new(mixer.clone(), opened);
        let (mut w, log, shared) = writer_with(Some(audio), make_sidecar);
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        mixer.lock().unwrap().push(1, &tone(0.5));
        mixer.lock().unwrap().push(0, &tone(0.25));
        w.pull(Some(100));
        (w.finish(120), log)
    }

    /// A take with both sources writes each alone beside it, at the mix's take time; one with
    /// one source keeps neither (both were written from the start, and dropped unfinished).
    #[test]
    fn writer_writes_sidecars_for_both() {
        let dir = tempfile::tempdir().unwrap();
        let (make, sidecars) = fake_sidecars(dir.path(), None);
        let both = Opened { mic: true, computer: true };
        let (written, log) = record_both(both, make);
        assert!(written.unwrap().audio);
        assert_eq!(files(dir.path()), ["computer.m4a", "mic.m4a"]);
        let log = log.lock().unwrap();
        let sidecars = sidecars.lock().unwrap();
        let (h, q) = (16384, 8192);
        // The 100 ms pulled, then silence to the end, each where the mix went.
        assert_eq!(sidecars.len(), 4);
        for ((track, at, pcm), level) in sidecars.iter().zip([h, q]) {
            assert_eq!((*at, pcm.len()), (log.audio[0].0, 4800 * 2), "{track:?}");
            assert!(pcm.iter().all(|s| *s == level), "{track:?} is only itself");
        }
        for (_, at, pcm) in &sidecars[2..] {
            assert_eq!((*at, pcm.len()), (log.audio[1].0, log.audio[1].1.len()));
            assert!(pcm.iter().all(|s| *s == 0));
        }
        let tracks: Vec<_> = sidecars.iter().map(|s| s.0).collect();
        assert_eq!(tracks, [Track::Mic, Track::Computer, Track::Mic, Track::Computer]);
        // The mix has both (rounded apart, so within 1 LSB).
        assert!(log.audio[0].1.iter().all(|s| (*s - (h + q)).abs() <= 1));

        for opened in [
            Opened { mic: true, computer: false },
            Opened { mic: false, computer: true },
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (make, _) = fake_sidecars(dir.path(), None);
            let (written, _) = record_both(opened, make);
            let written = written.unwrap();
            assert!(written.audio);
            assert_eq!(written.opened, opened);
            // No sidecar, and no part file of one, is left.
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

    /// The take has its audio track whatever opened, silent when nothing did; no sidecar is
    /// left.
    #[test]
    fn a_take_with_no_source_still_has_its_audio_track() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let audio = FakeAudio::new(mixer, Opened::default());
        let (mut w, log, shared) = writer_with(Some(audio), make);
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        w.pull(Some(100));
        let written = w.finish(120).unwrap();
        assert!(written.audio);
        assert_eq!(written.opened, Opened::default());
        let log = log.lock().unwrap();
        assert_eq!(log.made_with_audio, Some(true));
        let frames: usize = log.audio.iter().map(|(_, pcm)| pcm.len() / 2).sum();
        assert_eq!(frames, 120 * 48, "silence as long as the take");
        assert!(log.audio.iter().all(|(_, pcm)| pcm.iter().all(|s| *s == 0)));
        assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));
    }

    /// A turn-on goes to the audio with its reply (answered there, not by the writer); a mic
    /// turned on and lost is reported, and once more after it is dropped, turned on again and
    /// lost again. A take without its audio track says so.
    #[test]
    fn writer_forwards_a_turn_on_and_reports_a_later_loss() {
        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let (shared, events) = shared_events();
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let audio = FakeAudio::new(mixer, Opened::default());
        let (mut w, _, _) = writer_on(Some(audio), make, shared);
        let lost = |rx: &mpsc::Receiver<RecorderEvent>| {
            rx.try_iter().filter(|e| matches!(e, RecorderEvent::MicLost)).count()
        };
        let (tx, answer) = mpsc::channel();
        w.add_mic("default".into(), tx);
        assert_eq!(w.audio.as_ref().unwrap().asked, ["default"]);
        assert!(answer.recv().unwrap().is_ok());
        w.tick();
        assert_eq!(lost(&events), 0);
        w.audio.as_mut().unwrap().lost = true;
        w.tick();
        assert_eq!(lost(&events), 1);
        // Reported once, not on every tick.
        w.tick();
        assert_eq!(lost(&events), 0);

        w.drop_mic();
        let (tx, answer) = mpsc::channel();
        w.add_mic("default".into(), tx);
        assert!(answer.recv().unwrap().is_ok());
        w.audio.as_mut().unwrap().lost = true;
        w.tick();
        assert_eq!(lost(&events), 1, "the second loss");

        let (mut w, _, _) = writer(None::<FakeAudio>);
        let (tx, answer) = mpsc::channel();
        w.add_mic("default".into(), tx);
        let e = answer.recv().unwrap().unwrap_err();
        assert_eq!(e.to_string(), "this take has no audio track");
        let (tx, answer) = mpsc::channel();
        w.add_computer(tx);
        assert!(answer.recv().unwrap().is_err());
    }

    /// The sources apart are kept only when both were on at some point: computer audio turned
    /// on beside the mic gives both, each as long as the take; the mic alone gives none.
    #[test]
    fn sidecars_are_kept_only_when_both_sources_were_on() {
        let dir = tempfile::tempdir().unwrap();
        let (make, sidecars) = fake_sidecars(dir.path(), None);
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let audio = FakeAudio::new(mixer.clone(), Opened { mic: true, computer: false });
        let (mut w, log, shared) = writer_with(Some(audio), make);
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        mixer.lock().unwrap().push(1, &tone(0.5));
        w.pull(Some(100));
        let (tx, answer) = mpsc::channel();
        w.add_computer(tx);
        assert!(answer.recv().unwrap().is_ok());
        mixer.lock().unwrap().push(0, &tone(0.25));
        w.pull(Some(200));
        let written = w.finish(220).unwrap();
        assert_eq!(written.opened, Opened { mic: true, computer: true });
        assert_eq!(files(dir.path()), ["computer.m4a", "mic.m4a"]);
        let log = log.lock().unwrap();
        let sidecars = sidecars.lock().unwrap();
        let mix: usize = log.audio.iter().map(|(_, pcm)| pcm.len()).sum();
        for track in [Track::Mic, Track::Computer] {
            let written: usize =
                sidecars.iter().filter(|(t, ..)| *t == track).map(|(_, _, pcm)| pcm.len()).sum();
            assert_eq!(written, mix, "{track:?} lasts as the take");
        }
        // Computer audio is silent before it was turned on, and itself after.
        let computer: Vec<_> = sidecars.iter().filter(|(t, ..)| *t == Track::Computer).collect();
        assert!(computer[0].2.iter().all(|s| *s == 0));
        assert!(computer[1].2.iter().all(|s| *s == 8192));

        let dir = tempfile::tempdir().unwrap();
        let (make, _) = fake_sidecars(dir.path(), None);
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let (mut w, _, shared) = writer_with(Some(FakeAudio::new(mixer, Opened::default())), make);
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        let (tx, answer) = mpsc::channel();
        w.add_mic("default".into(), tx);
        assert!(answer.recv().unwrap().is_ok());
        w.pull(Some(100));
        let written = w.finish(120).unwrap();
        assert_eq!(written.opened, Opened { mic: true, computer: false });
        assert!(files(dir.path()).is_empty(), "no sidecar or part left: {:?}", files(dir.path()));
    }

    /// Once the take is stopping (its end is set), a tick adds nothing: take time runs on until
    /// the writer gets the stop, which may be late (a first frame that took long to make the
    /// take writer), and audio pulled up to then would outlast the take.
    #[test]
    fn nothing_is_added_after_the_stop() {
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let audio = FakeAudio::new(mixer, Opened::default());
        let (mut w, log, shared) = writer(Some(audio));
        // The first frame at 10 s on the host clock: take time is now much later.
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        shared.stop_sending();
        std::thread::sleep(AUDIO_EVERY);
        w.tick();
        assert!(log.lock().unwrap().audio.is_empty(), "audio pulled past the stop");
        w.finish(120).unwrap();
        let log = log.lock().unwrap();
        let frames: usize = log.audio.iter().map(|(_, pcm)| pcm.len() / 2).sum();
        assert_eq!(frames, 120 * 48, "the sound lasts as the take");
        assert!(log.video.iter().all(|(t, _)| *t <= 120), "{:?}", log.video);
    }

    /// 100 ms of `v` on both channels.
    fn tone(v: f32) -> Vec<f32> {
        vec![v; 4800 * 2]
    }

    /// Audio captured before take time 0 (the capture starting, or before the first frame
    /// after a resume) isn't in the take: what is written at take time t was heard at t.
    #[test]
    fn audio_before_the_first_frame_is_dropped() {
        let mixer = Arc::new(Mutex::new(Mixer::new(1)));
        let audio = FakeAudio::new(mixer.clone(), Opened::default());
        let (mut w, log, shared) = writer(Some(audio));
        // 100 ms heard while the capture starts; a tick before the first frame.
        mixer.lock().unwrap().push(0, &tone(0.25));
        let now = lock(&shared.clock).event_time(9.9);
        w.pull(now);
        // The first frame is take time 0; the next 100 ms are heard after it.
        assert_eq!(lock(&shared.clock).frame_time(10.0, true), Some(0));
        w.frame(0, frame(1));
        mixer.lock().unwrap().push(0, &tone(0.5));
        w.pull(Some(100));
        {
            let log = log.lock().unwrap();
            let (at, pcm) = &log.audio[0];
            assert_eq!((*at, pcm.len()), (0, 4800 * 2));
            assert!(pcm.iter().all(|s| *s == 16384), "audio from before take time 0 at 0");
        }

        // Paused, resumed: what is heard before the next frame is left out as well.
        assert_eq!(lock(&shared.clock).frame_time(10.1, true), Some(100));
        lock(&shared.clock).pause();
        w.pull(None);
        lock(&shared.clock).resume();
        mixer.lock().unwrap().push(0, &tone(0.25));
        let now = lock(&shared.clock).event_time(20.0);
        w.pull(now);
        assert_eq!(lock(&shared.clock).frame_time(20.1, true), Some(100));
        mixer.lock().unwrap().push(0, &tone(0.5));
        w.pull(Some(200));
        let log = log.lock().unwrap();
        let (at, pcm) = log.audio.last().unwrap();
        assert_eq!((*at, pcm.len()), (100, 4800 * 2));
        assert!(pcm.iter().all(|s| *s == 16384), "audio from before the resume's first frame");
    }

    /// A frame the pacer holds back (too soon after the last) is the screen's newest content:
    /// it goes in at the next slot, even when nothing changes after it.
    #[test]
    fn a_held_back_frame_is_written_at_the_next_slot() {
        let (mut w, log, _) = writer(None::<FakeAudio>);
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        // A tick before the next slot, then one in it.
        w.catch_up(12);
        w.catch_up(30);
        // Still: nothing more.
        w.catch_up(70);
        w.catch_up(400);
        w.finish(1000).unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.video, [(0, 1), (30, 2)]);
        assert_eq!(log.end, Some(1000));
    }

    /// Pause and finish write the newest content, held back or not.
    #[test]
    fn pause_and_finish_write_the_newest_frame() {
        let (mut w, log, _) = writer(None::<FakeAudio>);
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        w.pause(300);
        assert_eq!(log.lock().unwrap().video, [(0, 1), (300, 2)]);

        let (mut w, log, _) = writer(None::<FakeAudio>);
        w.frame(0, frame(1));
        w.frame(10, frame(2));
        w.finish(500).unwrap();
        assert_eq!(log.lock().unwrap().video, [(0, 1), (10, 2)]);
    }

    /// Plays on the default speakers until `until`: a faint hum, so computer audio keeps
    /// coming as it does while anything plays (loopback sends nothing for silence), and
    /// 20 ms of a loud 1 kHz square wave at `burst_at`.
    fn speaker(burst_at: Instant, until: Instant) -> JoinHandle<()> {
        use windows::Win32::Media::Audio::*;
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
        std::thread::spawn(move || unsafe {
            let _com = crate::platform::Com::init().unwrap();
            let e: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = e.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
            let format = WAVEFORMATEXTENSIBLE {
                Format: WAVEFORMATEX {
                    wFormatTag: 0xFFFE,
                    nChannels: 2,
                    nSamplesPerSec: 48_000,
                    nAvgBytesPerSec: 48_000 * 8,
                    nBlockAlign: 8,
                    wBitsPerSample: 32,
                    cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
                },
                Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
                dwChannelMask: 0x3,
                SubFormat: windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71),
            };
            // A 50 ms buffer, kept full.
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    500_000,
                    0,
                    &format as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX,
                    None,
                )
                .unwrap();
            let render: IAudioRenderClient = client.GetService().unwrap();
            let size = client.GetBufferSize().unwrap();
            let (mut burst, mut started) = (false, false);
            let square = |i: usize, level: f32| if (i / 2 / 24) % 2 == 0 { level } else { -level };
            while Instant::now() < until {
                let n = size - client.GetCurrentPadding().unwrap();
                if n > 0 {
                    let data = render.GetBuffer(n).unwrap() as *mut f32;
                    let out = std::slice::from_raw_parts_mut(data, n as usize * 2);
                    for (i, s) in out.iter_mut().enumerate() {
                        *s = square(i, 0.02);
                    }
                    if !burst && Instant::now() >= burst_at {
                        burst = true;
                        for (i, s) in out.iter_mut().take(960 * 2).enumerate() {
                            *s = square(i, 0.5);
                        }
                    }
                    render.ReleaseBuffer(n, 0).unwrap();
                }
                if !started {
                    client.Start().unwrap();
                    started = true;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = client.Stop();
        })
    }

    /// Computer audio is in the take at the time it played (by the loopback stream's own
    /// clock), give or take a tick, even when the capture ran well before the first frame.
    #[test]
    #[ignore = "needs a Windows render endpoint"]
    fn win_audio_lines_up_with_the_first_frame() {
        let _hw = crate::recording::windows::tests::hardware();
        let now = Instant::now();
        let until = now + Duration::from_millis(1600);
        let speaker = speaker(now + Duration::from_millis(900), until);
        let reference = std::thread::spawn(move || {
            crate::recording::windows_audio::first_loud(0.1, until)
        });
        std::thread::sleep(Duration::from_millis(200));
        // App loopback leaves out this process tree, which plays the burst: every device instead.
        let audio = AudioCapture::start_device_loopback(None).expect("computer audio");
        let (mut w, log, shared) = writer(Some(audio));
        let ticks = |w: &mut Writer<FakeTake, AudioCapture, FakeSidecar>, ms: u64| {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                w.tick();
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // The capture runs 300 ms before the first frame.
        ticks(&mut w, 300);
        let first = qpc_seconds();
        assert_eq!(lock(&shared.clock).frame_time(first, true), Some(0));
        w.frame(0, frame(1));
        ticks(&mut w, 1000);
        speaker.join().unwrap();
        let played = reference.join().unwrap().expect("the burst on the speakers");
        let played_ms = (played - first) * 1000.0;
        let log = log.lock().unwrap();
        let heard = log.audio.iter().find_map(|(at, pcm)| {
            let i = pcm.iter().position(|s| s.unsigned_abs() > 3000)?;
            Some(*at as f64 + (i / 2) as f64 / 48.0)
        });
        let heard = heard.expect("the burst in the take's audio");
        let lag = heard - played_ms;
        eprintln!("played at {played_ms:.1} ms, in the take at {heard:.1} ms: {lag:.1} ms late");
        // About 50 ms: loopback hands packets over 20 to 25 ms late, and up to a tick of what
        // came before the first frame stays. Without dropping it, about 170 ms.
        assert!((-20.0..80.0).contains(&lag), "the audio is {lag:.1} ms late");
    }
}
