//! The Windows recorder's writer thread: it owns the Media Foundation take writer and the
//! WASAPI audio (both stay on it), writes the frames the capture queues (paced to the take's
//! fps), the mix every 20 ms by the take clock, the last frame again at a pause, and finishes
//! the take. It also reports a lost mic and keeps the tap fed while the screen is still.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};

use super::windows_audio::AudioCapture;
use super::windows_capture::{lock, qpc_seconds, Shared};
use super::windows_encode::TakeWriter;
use super::windows_rules::{Pacer, MIX_RATE};
use crate::recording::recorder::RecorderEvent;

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
    /// Ends the take at take ms and answers with what was written.
    Stop(u64, Sender<anyhow::Result<Written>>),
}

/// What a finished take holds.
pub(super) struct Written {
    pub size: (u32, u32),
    pub audio: bool,
}

/// Which audio sources opened.
#[derive(Debug, Clone, Copy)]
pub(super) struct Opened {
    pub mic: bool,
    pub computer: bool,
}

/// The mic and computer audio, as far as they open. Computer audio that can't open is
/// retried without it; a mic that can't open (privacy settings) records without it.
fn open_audio(mic: Option<&str>, loopback: bool) -> (Option<AudioCapture>, Opened) {
    let none = Opened {
        mic: false,
        computer: false,
    };
    if mic.is_none() && !loopback {
        return (None, none);
    }
    let opened = |a: AudioCapture, computer: bool| {
        let o = Opened {
            mic: mic.is_some() && a.mic_ok(),
            computer,
        };
        // A mic that didn't open and no computer audio: no audio at all.
        ((o.mic || o.computer).then_some(a), o)
    };
    match AudioCapture::start(mic, loopback) {
        Ok(a) => opened(a, loopback),
        Err(e) if loopback && mic.is_some() => {
            eprintln!("recording: computer audio can't be recorded ({e:#}); going on without it");
            match AudioCapture::start(mic, false) {
                Ok(a) => opened(a, false),
                Err(e) => {
                    eprintln!("recording: the microphone can't be recorded either: {e:#}");
                    (None, none)
                }
            }
        }
        Err(e) => {
            eprintln!("recording: audio can't be recorded ({e:#}); going on without it");
            (None, none)
        }
    }
}

/// The writer thread: owns the take writer and the audio capture (both stay on it).
struct Writer {
    path: PathBuf,
    fps: u32,
    shared: Arc<Shared>,
    audio: Option<AudioCapture>,
    /// Audio frames handed to the writer so far.
    audio_frames: u64,
    last_pull: Instant,
    mic_reported: bool,
    take: Option<TakeWriter>,
    /// Why writing stopped, once it has.
    broken: Option<String>,
    pacer: Pacer,
    /// The last frame written, without rings.
    last: Option<Vec<u8>>,
    /// Whether the last frame written had a ring in it.
    ringed: bool,
    fallback: (u32, u32),
}

impl Writer {
    fn break_with(&mut self, e: anyhow::Error) {
        let why = format!("writing the recording failed: {e:#}");
        self.shared.fail(why.clone());
        self.broken = Some(why);
        self.take = None;
    }

    /// The take writer, made with the take's size on first use.
    fn ensure(&mut self) -> bool {
        if self.broken.is_some() {
            return false;
        }
        if self.take.is_none() {
            let (w, h) = self.shared.size().unwrap_or(self.fallback);
            match TakeWriter::create(&self.path, w, h, self.fps, self.audio.is_some()) {
                Ok(t) => self.take = Some(t),
                Err(e) => {
                    self.break_with(e);
                    return false;
                }
            }
        }
        true
    }

    fn frame(&mut self, t_ms: u64, bgra: Vec<u8>) {
        if !self.ensure() || !self.pacer.admit(t_ms) {
            return;
        }
        self.write(t_ms, bgra);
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
                self.last = Some(clean);
                self.ringed = ringed.is_some();
            }
        }
    }

    /// The last frame again at take time `t_ms` while a ring fades, and once after it has
    /// gone: Windows.Graphics.Capture sends no frame for a click on a still screen.
    fn repaint_rings(&mut self, t_ms: u64) {
        if !(self.ringed || self.shared.rings_at(t_ms)) || self.last.is_none() {
            return;
        }
        if !self.ensure() || !self.pacer.admit(t_ms) {
            return;
        }
        if let Some(clean) = self.last.take() {
            self.write(t_ms, clean);
        }
    }

    fn pause(&mut self, t_ms: u64) {
        if let (Some(w), Some(last)) = (self.take.as_mut(), self.last.as_ref()) {
            if let Err(e) = w.video(t_ms, last) {
                self.break_with(e);
            }
        }
    }

    /// Hands the mix up to take time `t_ms` to the writer (`None`: paused, drop it).
    fn pull(&mut self, t_ms: Option<u64>) {
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        let Some(t_ms) = t_ms else {
            audio.pull(0, true);
            return;
        };
        // Before the first frame there is no take yet; what is captured waits in the mix.
        let Some(take) = self.take.as_mut() else {
            return;
        };
        let start_ms = self.audio_frames * 1000 / MIX_RATE;
        let pcm = audio.pull(t_ms, false);
        if pcm.is_empty() {
            return;
        }
        self.audio_frames += pcm.len() as u64 / 2;
        if let Err(e) = take.audio(start_ms, &pcm) {
            self.break_with(e);
        }
    }

    /// Every 20 ms: audio, a lost mic, and the tap while the screen is still.
    fn tick(&mut self) {
        let now = lock(&self.shared.clock).event_time(qpc_seconds());
        if let Some(t) = now {
            self.repaint_rings(t);
        }
        if self.last_pull.elapsed() >= AUDIO_EVERY {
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
        if !lock(&self.shared.clock).is_paused() {
            self.pull(Some(end_ms));
            if let Some(why) = &self.broken {
                bail!("{why}");
            }
        }
        let take = self.take.take().expect("a take writer");
        take.finish(end_ms)?;
        Ok(Written {
            size,
            audio: self.audio.is_some(),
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
            let mut w = Writer {
                path,
                fps,
                shared,
                audio,
                audio_frames: 0,
                last_pull: Instant::now(),
                // A mic asked for that didn't open is reported once, by the recorder.
                mic_reported: !opened.mic,
                take: None,
                broken: None,
                pacer: Pacer::new(fps),
                last: None,
                ringed: false,
                fallback,
            };
            loop {
                match rx.recv_timeout(AUDIO_EVERY) {
                    Ok(WriterMsg::Frame(t, bgra)) => w.frame(t, bgra),
                    Ok(WriterMsg::Pause(t)) => w.pause(t),
                    Ok(WriterMsg::DropMic) => {
                        w.mic_reported = true;
                        if let Some(a) = w.audio.as_mut() {
                            a.drop_mic();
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
