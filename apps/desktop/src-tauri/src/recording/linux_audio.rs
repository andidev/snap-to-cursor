//! The Linux recorder's audio: the microphone and computer audio, each a GStreamer `pulsesrc`
//! (PipeWire's Pulse server) converted to float 48 kHz stereo and pulled into the shared mixer,
//! which hands it out by the take clock as 16-bit PCM.
//!
//! Computer audio is every sink's monitor, followed as sinks come and go: on the default sink
//! only, a call playing to a headset that isn't the default was lost.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::Context;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_audio as gst_audio;

use super::linux_gst::{bus_error, init, make, reach};
use crate::recording::capture_rules::{frames_due, Mixer, Split, MIX_RATE};
use crate::recording::recorder::Opened;

const COMPUTER: usize = 0;
const MIC: usize = 1;
/// The default sink's monitor, in the Pulse server's own words: computer audio when no sink is
/// listed.
const DEFAULT_MONITOR: &str = "@DEFAULT_MONITOR@";
/// How often computer audio follows the sinks that come and go.
const SINK_CHECK: Duration = Duration::from_secs(1);

/// The monitor source of every sink the Pulse server lists (`<sink>.monitor`).
fn sink_monitors() -> Vec<String> {
    if init().is_err() {
        return Vec::new();
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Sink"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let devices = monitor.devices();
    monitor.stop();
    let mut out: Vec<String> = Vec::new();
    for device in devices {
        // The sink name is what `pulsesink` takes as its `device`, as for the mics.
        let Ok(element) = device.create_element(None) else { continue };
        if element.factory().is_none_or(|f| f.name() != "pulsesink") {
            continue;
        }
        let Some(sink) = element.property::<Option<String>>("device").filter(|n| !n.is_empty()) else {
            continue;
        };
        let name = format!("{sink}.monitor");
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// What computer audio records now: by monitor name, its source and its mixer index. Each
/// monitor keeps its index across a re-plug (`indices`), so the mixer only grows with new sinks.
#[derive(Default)]
struct Monitors {
    open: HashMap<String, (Source, usize)>,
    indices: HashMap<String, usize>,
}

impl Monitors {
    /// Opens the monitors in `wanted` that aren't open and drops the others.
    fn follow(&mut self, wanted: &[String], mixer: &Arc<Mutex<Mixer>>) {
        self.open.retain(|name, (_, index)| {
            let keep = wanted.contains(name);
            if !keep {
                eprintln!("snaptocursor: sink gone; computer audio no longer records {name}");
                mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(*index);
            }
            keep
        });
        for name in wanted {
            if self.open.contains_key(name) {
                continue;
            }
            let index = *self.indices.entry(name.clone()).or_insert_with(|| {
                if name == DEFAULT_MONITOR {
                    COMPUTER
                } else {
                    mixer.lock().unwrap_or_else(|e| e.into_inner()).add_source()
                }
            });
            match Source::open(Some(name), mixer.clone(), index) {
                Ok(source) => {
                    self.open.insert(name.clone(), (source, index));
                }
                Err(e) => eprintln!("snaptocursor: computer audio from {name} not opened: {e:#}"),
            }
        }
    }

    /// The monitors to record: every sink's, or with none listed the default sink's.
    fn wanted() -> Vec<String> {
        let monitors = sink_monitors();
        if monitors.is_empty() {
            vec![DEFAULT_MONITOR.to_string()]
        } else {
            monitors
        }
    }
}

/// Computer audio: every sink's monitor, and a thread that follows the sinks once a second.
struct Computer {
    /// Shared with the thread; read here only by the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    monitors: Arc<Mutex<Monitors>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Computer {
    fn start(mixer: &Arc<Mutex<Mixer>>) -> anyhow::Result<Computer> {
        let mut monitors = Monitors::default();
        monitors.follow(&Monitors::wanted(), mixer);
        if monitors.open.is_empty() {
            anyhow::bail!("no sink monitor could be opened");
        }
        let monitors = Arc::new(Mutex::new(monitors));
        let stop = Arc::new(AtomicBool::new(false));
        let (m, s, mix) = (monitors.clone(), stop.clone(), mixer.clone());
        let thread = std::thread::Builder::new()
            .name("audio-sinks".into())
            .spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    std::thread::sleep(SINK_CHECK);
                    if s.load(Ordering::Relaxed) {
                        break;
                    }
                    // Listed outside the lock: the device monitor takes a moment.
                    let wanted = Monitors::wanted();
                    m.lock().unwrap_or_else(|e| e.into_inner()).follow(&wanted, &mix);
                }
            })
            .context("audio sinks thread")?;
        Ok(Computer { monitors, stop, thread: Some(thread) })
    }

    /// Frames the monitors have delivered so far.
    #[cfg(test)]
    fn frames(&self) -> u64 {
        let m = self.monitors.lock().unwrap_or_else(|e| e.into_inner());
        m.open.values().map(|(s, _)| s.frames.load(Ordering::Relaxed)).sum()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// (pulse source name, description) of the capture devices, monitors left out.
pub fn mic_devices() -> Vec<(String, String)> {
    if init().is_err() {
        return Vec::new();
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let devices = monitor.devices();
    monitor.stop();
    let mut out: Vec<(String, String)> = Vec::new();
    for device in devices {
        if device
            .properties()
            .is_some_and(|p| p.get::<String>("device.class").ok().as_deref() == Some("monitor"))
        {
            continue;
        }
        // The source name is what `pulsesrc` takes as its `device`; read it off the element the
        // device would make (not the PipeWire provider's, whose elements are `pipewiresrc`).
        let Ok(element) = device.create_element(None) else { continue };
        if element.factory().is_none_or(|f| f.name() != "pulsesrc") {
            continue;
        }
        let Some(id) = element.property::<Option<String>>("device").filter(|n| !n.is_empty()) else {
            continue;
        };
        if id.ends_with(".monitor") || out.iter().any(|(i, _)| *i == id) {
            continue;
        }
        let name = device.display_name().to_string();
        out.push((id.clone(), if name.is_empty() { id } else { name }));
    }
    out
}

/// The `pulsesrc` device for the mic setting `id` ("default" or a source name): None the
/// default source. PipeWire's Pulse server takes an unknown source name and records the default
/// one, and with no capture device at all its default source is the default sink's monitor,
/// which would record the computer audio as the mic (twice, with computer audio on). So a named
/// mic must be one the server lists, and "default" needs at least one listed.
fn mic_source<'a>(id: &'a str, devices: &[(String, String)]) -> Result<Option<&'a str>, &'static str> {
    if id == "default" {
        return if devices.is_empty() { Err("not opened: no capture device") } else { Ok(None) };
    }
    if devices.iter().any(|(i, _)| i == id) {
        Ok(Some(id))
    } else {
        Err("not found")
    }
}

/// One `pulsesrc` pipeline feeding one mixer source.
struct Source {
    pipeline: gst::Pipeline,
    /// Frames the appsink has delivered so far.
    #[cfg(test)]
    frames: Arc<AtomicU64>,
}

impl Source {
    /// `device`: None the default source, else a Pulse source name. Playing when this returns.
    fn open(device: Option<&str>, mixer: Arc<Mutex<Mixer>>, index: usize) -> anyhow::Result<Source> {
        init()?;
        let pipeline = gst::Pipeline::new();
        #[cfg(test)]
        let frames = Arc::new(AtomicU64::new(0));
        #[cfg(test)]
        let counted = frames.clone();
        let mut src = gst::ElementFactory::make("pulsesrc");
        if let Some(d) = device {
            src = src.property("device", d);
        }
        let src = src.build().context("GStreamer has no pulsesrc")?;
        let convert = make("audioconvert")?;
        let resample = make("audioresample")?;
        let caps = gst_audio::AudioInfo::builder(gst_audio::AudioFormat::F32le, MIX_RATE as u32, 2)
            .build()
            .context("bad audio format")?
            .to_caps()
            .context("bad audio format")?;
        let sink = gst_app::AppSink::builder()
            .caps(&caps)
            .sync(false)
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if let Some(map) = sample.buffer().and_then(|b| b.map_readable().ok()) {
                            let samples: Vec<f32> = map
                                .as_slice()
                                .chunks_exact(4)
                                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                                .collect();
                            if !samples.is_empty() {
                                #[cfg(test)]
                                counted.fetch_add(samples.len() as u64 / 2, Ordering::Relaxed);
                                mixer.lock().unwrap_or_else(|e| e.into_inner()).push(index, &samples);
                            }
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            )
            .build();
        pipeline.add_many([&src, &convert, &resample, sink.upcast_ref()])?;
        gst::Element::link_many([&src, &convert, &resample, sink.upcast_ref()])
            .context("cannot link the audio capture")?;
        let source = Source {
            pipeline,
            #[cfg(test)]
            frames,
        };
        // Drop (Null) also runs when this fails.
        reach(&source.pipeline, gst::State::Playing, "cannot capture audio")?;
        Ok(source)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Captures the mic and/or computer audio and hands out the mix by the take clock.
pub struct AudioCapture {
    mixer: Arc<Mutex<Mixer>>,
    /// Held for its pipelines: dropping it stops the capture.
    _computer: Option<Computer>,
    mic: Option<Source>,
    mic_lost: AtomicBool,
    /// Each source opened at any point.
    opened: Opened,
    /// Frames handed out so far; follows take time, so it stands still while paused.
    emitted: u64,
}

impl AudioCapture {
    /// `mic`: None off, "default" the default source, else a source name. `computer`: every
    /// sink's monitor. Fails only when GStreamer can't start: a source that can't open is
    /// logged and left closed (`opened()` says which did), and the rest records. A source left
    /// off can be turned on later with `add_mic` / `add_computer`.
    pub fn start(mic: Option<&str>, computer: bool) -> anyhow::Result<AudioCapture> {
        init()?;
        let mut capture = AudioCapture {
            mixer: Arc::new(Mutex::new(Mixer::new(2))),
            _computer: None,
            mic: None,
            mic_lost: AtomicBool::new(false),
            opened: Opened::default(),
            emitted: 0,
        };
        if computer {
            if let Err(e) = capture.add_computer() {
                eprintln!("snaptocursor: computer audio not opened: {e:#}");
            }
        }
        if let Some(id) = mic {
            if let Err(e) = capture.add_mic(id) {
                eprintln!("snaptocursor: microphone {id} not opened: {e:#}");
            }
        }
        Ok(capture)
    }

    /// Turns the mic on from `id` ("default" or a source name, as at the start) from now on:
    /// the mic's sound joins the mix at the take time the mixer is at. Clears a lost mic and
    /// the mic's mute. On failure the mic stays as it was.
    pub fn add_mic(&mut self, id: &str) -> anyhow::Result<()> {
        let devices = mic_devices();
        let device = mic_source(id, &devices).map_err(|why| anyhow::anyhow!("microphone {id} {why}"))?;
        let source = Source::open(device, self.mixer.clone(), MIC)?;
        // The new source replaces one still open (a mic that went away has errored but stays).
        self.mic = Some(source);
        self.mic_lost.store(false, Ordering::Relaxed);
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_muted(MIC, false);
        self.opened.mic = true;
        Ok(())
    }

    /// Turns computer audio (every sink's monitor) on from now on.
    pub fn add_computer(&mut self) -> anyhow::Result<()> {
        if self._computer.is_some() {
            return Ok(());
        }
        self._computer = Some(Computer::start(&self.mixer).context("computer audio")?);
        self.opened.computer = true;
        Ok(())
    }

    /// Whether the mic is open now (the level meter's check that its mic opened).
    pub fn mic_ok(&self) -> bool {
        self.mic.is_some()
    }

    /// Closes a mic whose turn-on nobody is waiting for any more; `was_opened` is whether the
    /// mic had been on before this open, so `opened()` keeps saying so.
    pub fn cancel_mic(&mut self, was_opened: bool) {
        self.drop_mic();
        self.opened.mic = was_opened;
    }

    /// Stops computer audio turned on by an open nobody is waiting for any more.
    pub fn cancel_computer(&mut self) {
        self._computer = None;
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.opened.computer = false;
    }

    /// Each source opened at any point of the capture (a mic lost later still counts).
    pub fn opened(&self) -> Opened {
        self.opened
    }

    /// The mixed PCM due by take time `t_ms`, with the mic and computer audio apart
    /// (interleaved stereo i16, 48 kHz): exactly the frames since the last call, silence where
    /// a source had nothing. While paused, drains and drops what was captured and returns
    /// nothing.
    pub fn pull(&mut self, t_ms: u64, paused: bool) -> Split {
        let mut mixer = self.mixer.lock().unwrap_or_else(|e| e.into_inner());
        if paused {
            mixer.clear();
            return Split::default();
        }
        let n = frames_due(t_ms, self.emitted);
        self.emitted += n as u64;
        mixer.take_split(n, MIC)
    }

    /// The mic's pipeline reported an error after it ran (unplugged, the server went away);
    /// the take goes on with its silence.
    pub fn mic_lost(&self) -> bool {
        if self.mic_lost.load(Ordering::Relaxed) {
            return true;
        }
        let Some(mic) = &self.mic else { return false };
        match bus_error(&mic.pipeline) {
            Some(e) => {
                eprintln!("snaptocursor: microphone lost: {e}");
                self.mic_lost.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Frames the computer-audio and mic appsinks have delivered so far (test evidence of capture).
    #[cfg(test)]
    fn captured(&self) -> (u64, u64) {
        let mic = self.mic.as_ref().map_or(0, |s| s.frames.load(Ordering::Relaxed));
        (self._computer.as_ref().map_or(0, Computer::frames), mic)
    }

    /// Mutes or unmutes the mic: while muted its samples are dropped and the mix has silence
    /// in their place; computer audio goes on.
    pub fn set_mic_muted(&mut self, muted: bool) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_muted(MIC, muted);
    }

    /// Mutes or unmutes computer audio (every sink's monitor): while muted its samples are
    /// dropped and the mix has silence in their place; the mic goes on.
    pub fn set_computer_audio_muted(&mut self, muted: bool) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_others_muted(MIC, muted);
    }

    /// Stops capturing the mic and drops what it had queued; computer audio goes on.
    pub fn drop_mic(&mut self) {
        self.mic = None;
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(MIC);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_default_mic_needs_a_capture_device() {
        let none: Vec<(String, String)> = Vec::new();
        let one = vec![("vmic".to_string(), "VirtualMic".to_string())];
        // No capture device: the default source would be the sink's monitor.
        assert!(mic_source("default", &none).is_err());
        assert_eq!(mic_source("default", &one), Ok(None));
        assert_eq!(mic_source("vmic", &one), Ok(Some("vmic")));
        assert!(mic_source("gone", &one).is_err());
        assert!(mic_source("vmic", &none).is_err());
    }

    #[test]
    #[ignore = "needs GStreamer and a Pulse server"]
    fn lx_lists_mic_devices() {
        let devices = mic_devices();
        eprintln!("mic devices: {devices:?}");
        assert!(devices.iter().all(|(id, _)| !id.is_empty() && !id.ends_with(".monitor")));
    }

    #[test]
    #[ignore = "needs GStreamer and a Pulse server"]
    fn lx_computer_audio_runs() {
        let mut cap = AudioCapture::start(None, true).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let pcm = cap.pull(500, false).mix;
        assert!(pcm.len().abs_diff(48_000) <= 2_400, "{} samples", pcm.len());
        let (computer, _) = cap.captured();
        assert!(computer > 0, "pulsesrc delivered no frames");
    }

    #[test]
    #[ignore = "needs GStreamer and a Pulse server"]
    fn lx_missing_mic_is_not_fatal() {
        let cap = AudioCapture::start(Some("no-such-source"), true).unwrap();
        assert!(!cap.opened().mic);
        assert!(!cap.mic_lost());
    }

    #[test]
    #[ignore = "needs GStreamer, a Pulse server and a virtual source named VirtualMic"]
    fn lx_named_mic_records() {
        let devices = mic_devices();
        eprintln!("mic devices: {devices:?}");
        let Some((id, _)) = devices.iter().find(|(id, name)| id.contains("vmic") || name.contains("VirtualMic")) else {
            panic!("no virtual mic listed: {devices:?}");
        };
        let mut cap = AudioCapture::start(Some(id), false).unwrap();
        assert!(cap.opened().mic);
        std::thread::sleep(Duration::from_millis(500));
        let (_, mic) = cap.captured();
        assert!(mic > 0, "the mic delivered no frames");
        assert_eq!(cap.pull(500, false).mix.len(), 500 * 96);
        assert!(!cap.mic_lost());
    }

    #[test]
    #[ignore = "needs GStreamer, a Pulse server and a virtual source named VirtualMic"]
    fn lx_mic_opens_after_the_start() {
        let devices = mic_devices();
        let Some((id, _)) = devices.iter().find(|(id, name)| id.contains("vmic") || name.contains("VirtualMic")) else {
            panic!("no virtual mic listed: {devices:?}");
        };
        let mut cap = AudioCapture::start(None, false).unwrap();
        assert_eq!(cap.opened(), Opened::default());
        assert_eq!(cap.captured(), (0, 0));
        cap.add_mic(id).expect("the mic turns on");
        std::thread::sleep(Duration::from_millis(500));
        assert!(cap.captured().1 > 0, "the mic delivered no frames");
        assert!(cap.opened().mic);
        assert!(!cap.opened().computer);
        assert!(!cap.mic_lost());
    }

    #[test]
    #[ignore = "needs GStreamer and a Pulse server"]
    fn lx_missing_mic_turned_on_is_an_error() {
        let mut cap = AudioCapture::start(None, false).unwrap();
        assert!(cap.add_mic("no such source").is_err());
        assert!(!cap.opened().mic);
        assert_eq!(cap.captured().1, 0);
    }
}
