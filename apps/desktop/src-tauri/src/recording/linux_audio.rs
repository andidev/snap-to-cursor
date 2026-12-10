//! The Linux recorder's audio: the microphone and computer audio (the default sink's monitor),
//! each a GStreamer `pulsesrc` (PipeWire's Pulse server) converted to float 48 kHz stereo and
//! pulled into the shared mixer, which hands it out by the take clock as 16-bit PCM.

use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_audio as gst_audio;

use super::linux_gst::{bus_error, init, make, reach};
use crate::recording::capture_rules::{frames_due, Mixer, MIX_RATE};

const COMPUTER: usize = 0;
const MIC: usize = 1;
/// The default sink's monitor, in the Pulse server's own words.
const DEFAULT_MONITOR: &str = "@DEFAULT_MONITOR@";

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
    /// Held for its pipeline: dropping it stops the capture.
    _computer: Option<Source>,
    mic: Option<Source>,
    mic_lost: AtomicBool,
    /// Frames handed out so far; follows take time, so it stands still while paused.
    emitted: u64,
}

impl AudioCapture {
    /// `mic`: None off, "default" the default source, else a source name. `computer`: the
    /// default sink's monitor. A mic that can't open is not an error: `mic_ok()` is false and
    /// the rest records.
    pub fn start(mic: Option<&str>, computer: bool) -> anyhow::Result<AudioCapture> {
        init()?;
        let mixer = Arc::new(Mutex::new(Mixer::new(2)));
        let computer = if computer {
            Some(
                Source::open(Some(DEFAULT_MONITOR), mixer.clone(), COMPUTER)
                    .context("computer audio")?,
            )
        } else {
            None
        };
        let mic = mic.and_then(|id| {
            let device = match mic_source(id, &mic_devices()) {
                Ok(d) => d,
                Err(why) => {
                    eprintln!("snaptocursor: microphone {id} {why}");
                    return None;
                }
            };
            match Source::open(device, mixer.clone(), MIC) {
                Ok(s) => Some(s),
                Err(e) => {
                    eprintln!("snaptocursor: microphone {id} not opened: {e:#}");
                    None
                }
            }
        });
        Ok(AudioCapture {
            mixer,
            _computer: computer,
            mic,
            mic_lost: AtomicBool::new(false),
            emitted: 0,
        })
    }

    pub fn mic_ok(&self) -> bool {
        self.mic.is_some()
    }

    /// The mixed PCM (interleaved stereo i16, 48 kHz) due by take time `t_ms`: exactly the
    /// frames since the last call, silence where a source had nothing. While paused, drains
    /// and drops what was captured and returns nothing.
    pub fn pull(&mut self, t_ms: u64, paused: bool) -> Vec<i16> {
        let mut mixer = self.mixer.lock().unwrap_or_else(|e| e.into_inner());
        if paused {
            mixer.clear();
            return Vec::new();
        }
        let n = frames_due(t_ms, self.emitted);
        self.emitted += n as u64;
        mixer.take(n)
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
        let n = |s: &Option<Source>| s.as_ref().map_or(0, |s| s.frames.load(Ordering::Relaxed));
        (n(&self._computer), n(&self.mic))
    }

    /// Mutes or unmutes the mic: while muted its samples are dropped and the mix has silence
    /// in their place; computer audio goes on.
    pub fn set_mic_muted(&mut self, muted: bool) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_muted(MIC, muted);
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
        let pcm = cap.pull(500, false);
        assert!(pcm.len().abs_diff(48_000) <= 2_400, "{} samples", pcm.len());
        let (computer, _) = cap.captured();
        assert!(computer > 0, "pulsesrc delivered no frames");
    }

    #[test]
    #[ignore = "needs GStreamer and a Pulse server"]
    fn lx_missing_mic_is_not_fatal() {
        let cap = AudioCapture::start(Some("no-such-source"), true).unwrap();
        assert!(!cap.mic_ok());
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
        assert!(cap.mic_ok());
        std::thread::sleep(Duration::from_millis(500));
        let (_, mic) = cap.captured();
        assert!(mic > 0, "the mic delivered no frames");
        assert_eq!(cap.pull(500, false).len(), 500 * 96);
        assert!(!cap.mic_lost());
    }
}
