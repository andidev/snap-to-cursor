//! The mic's live input level, for the Mic buttons: the picker's in Video mode, the ready
//! screen's before a take starts, and the recording pill's.
//!
//! A meter thread opens the selected mic while a picker shows in Video mode with Mic on and
//! allowed, and closes it as soon as any of that stops: the picker closing (a pick starts the
//! recording, which opens the mic itself), the mode leaving Video, Mic turning off. While a take
//! records the mic, unmuted and not paused, it meters the take's mic beside the recording (the
//! system shares the device). It never opens the mic otherwise (macOS would show the menu bar's
//! privacy dot). While it runs it sends [`LEVEL_EVENT`] to the picker windows and the pill about
//! 20 times a second: 0–1, smoothed.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter, EventTarget};

use crate::recording::recorder::Permission;

/// The level, 0–1, to the picker windows; `null` once the meter stops.
pub const LEVEL_EVENT: &str = "recording://mic-level";

/// How often the level goes out (and the rules are checked) while metering: 20 Hz.
const TICK: Duration = Duration::from_millis(50);

/// What reads as silence, and what fills the icon: speech sits around the middle, only very
/// loud speech fills it. Normal speech at a MacBook's built-in mic read about -31 to -22 dB
/// RMS, which filled the icon with a -20 dB top (and still felt full at -10 dB).
const FLOOR_DB: f32 = -55.0;
const FULL_DB: f32 = -5.0;
/// How much of the way to a louder reading one tick goes (fast), and to a quieter one (slow, so
/// the bar falls like a VU meter's instead of flickering between words).
const ATTACK: f32 = 0.6;
const RELEASE: f32 = 0.2;

/// The mic to meter: the device id (`"default"` the system's) when a picker shows in Video mode
/// and Mic is on and allowed; otherwise none.
pub fn wanted(
    picker_video: bool,
    mic_device: Option<&str>,
    permission: Permission,
) -> Option<String> {
    if !picker_video || permission != Permission::Allowed {
        return None;
    }
    mic_device.map(str::to_owned)
}

/// A level in dBFS as 0–1: [`FLOOR_DB`] and below 0, [`FULL_DB`] and above 1, linear between.
pub fn level_of_db(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    ((db - FLOOR_DB) / (FULL_DB - FLOOR_DB)).clamp(0.0, 1.0)
}

/// A level in dBFS for the editor's waveform, 0–1: a far wider range than the icon's, so speech
/// sits mid-height and only shouting reaches the top (the icon's range saturates on speech).
pub fn wave_level_of_db(db: f32) -> f32 {
    const WAVE_FLOOR_DB: f32 = -60.0;
    const WAVE_FULL_DB: f32 = -6.0;
    if !db.is_finite() {
        return 0.0;
    }
    ((db - WAVE_FLOOR_DB) / (WAVE_FULL_DB - WAVE_FLOOR_DB)).clamp(0.0, 1.0)
}

/// The RMS of 16-bit PCM in dBFS; None for no samples.
pub fn rms_db(samples: &[i16]) -> Option<f32> {
    if samples.is_empty() {
        return None;
    }
    let sum: f64 = samples
        .iter()
        .map(|&s| (f64::from(s) / 32768.0).powi(2))
        .sum();
    let rms = (sum / samples.len() as f64).sqrt();
    Some(if rms <= 0.0 {
        f32::NEG_INFINITY
    } else {
        (20.0 * rms.log10()) as f32
    })
}

/// Fast up, slow down.
#[derive(Debug, Default)]
pub struct Smoother {
    level: f32,
}

impl Smoother {
    /// One tick towards `target` (0–1); the level to show.
    pub fn step(&mut self, target: f32) -> f32 {
        let k = if target > self.level { ATTACK } else { RELEASE };
        self.level += (target - self.level) * k;
        if self.level < 0.005 {
            self.level = 0.0;
        }
        self.level
    }
}

/// An open mic: the loudest level since the last read, in dBFS (None: nothing new).
pub trait Source {
    fn read_db(&mut self) -> Option<f32>;
}

/// What [`Control::reconcile`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    Started,
    Stopped,
    /// Another device was picked: the old one closed, the new one opened.
    Switched,
    /// The device didn't open; it isn't tried again until the wanted device changes.
    Failed,
}

/// Keeps the open mic in step with the wanted one.
pub struct Control<S> {
    running: Option<(String, S)>,
    /// The device that last failed to open.
    failed: Option<String>,
}

impl<S> Default for Control<S> {
    fn default() -> Self {
        Control {
            running: None,
            failed: None,
        }
    }
}

impl<S: Source> Control<S> {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn source(&mut self) -> Option<&mut S> {
        self.running.as_mut().map(|(_, s)| s)
    }

    /// Opens, closes or switches the mic for `want` (see [`wanted`]). The old device closes
    /// before a new one opens.
    pub fn reconcile(
        &mut self,
        want: Option<String>,
        open: impl FnOnce(&str) -> anyhow::Result<S>,
    ) -> Change {
        let Some(want) = want else {
            self.failed = None;
            return if self.running.take().is_some() {
                Change::Stopped
            } else {
                Change::None
            };
        };
        if self.running.as_ref().is_some_and(|(d, _)| *d == want) {
            return Change::None;
        }
        if self.failed.as_deref() == Some(want.as_str()) {
            return Change::None;
        }
        let was_running = self.running.take().is_some();
        match open(&want) {
            Ok(s) => {
                self.failed = None;
                self.running = Some((want, s));
                if was_running {
                    Change::Switched
                } else {
                    Change::Started
                }
            }
            Err(e) => {
                eprintln!("recording: mic level: {want} not opened: {e:#}");
                self.failed = Some(want);
                if was_running {
                    Change::Stopped
                } else {
                    Change::Failed
                }
            }
        }
    }
}

static KICK: OnceLock<Mutex<Sender<()>>> = OnceLock::new();

/// Something the meter follows changed (a picker showed, switched mode or closed): check now
/// rather than at the next tick. Before [`start`], nothing.
pub fn kick() {
    if let Some(tx) = KICK.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(());
    }
}

/// Starts the meter thread. `want` says which mic to meter now (see [`wanted`]); it is asked on
/// every kick and, while metering, every tick (Mic and its permission can change meanwhile).
/// `heard` gets each raw reading in dBFS (before smoothing), for the take's waveform.
pub fn start(
    app: AppHandle,
    want: impl Fn(&AppHandle) -> Option<String> + Send + 'static,
    heard: impl Fn(f32) + Send + 'static,
) {
    let (tx, rx) = mpsc::channel::<()>();
    if KICK.set(Mutex::new(tx)).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("mic-level".into())
        .spawn(move || {
            let mut control: Control<platform::Meter> = Control::default();
            let mut smooth = Smoother::default();
            let mut last_sent: Option<f32> = None;
            loop {
                let woke = if control.is_running() {
                    rx.recv_timeout(TICK)
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                if woke == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
                // Coalesce a burst of kicks.
                while rx.try_recv().is_ok() {}
                let wants = want(&app);
                let change = control.reconcile(wants.clone(), platform::Meter::open);
                if matches!(change, Change::Started | Change::Switched | Change::Stopped) {
                    eprintln!(
                        "recording: mic level {}",
                        wants
                            .as_deref()
                            .map_or("off".into(), |d| format!("on ({d})"))
                    );
                }
                match change {
                    Change::Stopped => {
                        smooth = Smoother::default();
                        last_sent = None;
                        emit(&app, None);
                        continue;
                    }
                    Change::Started | Change::Switched => smooth = Smoother::default(),
                    Change::None | Change::Failed => {}
                }
                let Some(source) = control.source() else {
                    continue;
                };
                let db = source.read_db();
                if let Some(db) = db {
                    heard(db);
                }
                let target = db.map_or(0.0, level_of_db);
                let level = smooth.step(target);
                // Two decimals are plenty for the icon; an unchanged level isn't sent again.
                let level = (level * 100.0).round() / 100.0;
                if last_sent != Some(level) {
                    last_sent = Some(level);
                    emit(&app, Some(level));
                }
            }
        });
}

fn emit(app: &AppHandle, level: Option<f32>) {
    let _ = app.emit_filter(LEVEL_EVENT, level, |t| match t {
        EventTarget::WebviewWindow { label } => {
            crate::screenshot::ui::display_of_label(label).is_some()
                || label == crate::recording::ui::PILL_LABEL
                || label == crate::recording::ui::READY_LABEL
        }
        _ => false,
    });
}

#[cfg(target_os = "macos")]
mod platform {
    //! An audio-only AVCaptureSession on the mic; its connection's channels give the power
    //! level in dB on every buffer. The recording itself captures the mic through
    //! ScreenCaptureKit, which shares the device: the meter closes when the picker does anyway.

    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::Arc;

    use anyhow::{anyhow, Context};
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
    use objc2_av_foundation::{
        AVCaptureAudioDataOutput, AVCaptureAudioDataOutputSampleBufferDelegate,
        AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput,
        AVCaptureSession, AVMediaTypeAudio,
    };
    use objc2_core_media::CMSampleBuffer;
    use objc2_foundation::NSString;

    /// No reading since the last read.
    const NONE: i32 = i32::MIN;

    define_class!(
        // SAFETY: NSObject has no subclassing requirements; the ivars are dropped with the object.
        #[unsafe(super(NSObject))]
        #[name = "SnapToCursorMicLevel"]
        #[ivars = Arc<AtomicI32>]
        struct Tap;

        unsafe impl NSObjectProtocol for Tap {}

        unsafe impl AVCaptureAudioDataOutputSampleBufferDelegate for Tap {
            #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
            fn did_output(
                &self,
                _output: &AVCaptureOutput,
                _sample: &CMSampleBuffer,
                connection: &AVCaptureConnection,
            ) {
                // The loudest channel, in hundredths of a dB.
                let channels = unsafe { connection.audioChannels() };
                let db = channels
                    .iter()
                    .map(|c| unsafe { c.averagePowerLevel() })
                    .fold(f32::NEG_INFINITY, f32::max);
                if db.is_finite() {
                    self.ivars().fetch_max((db * 100.0) as i32, Ordering::Relaxed);
                }
            }
        }
    );

    impl Tap {
        fn new(level: Arc<AtomicI32>) -> Retained<Tap> {
            let this = Tap::alloc().set_ivars(level);
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Meter {
        session: Retained<AVCaptureSession>,
        level: Arc<AtomicI32>,
        // Held for the session's lifetime: the output keeps only a weak reference.
        _tap: Retained<Tap>,
        _queue: dispatch2::DispatchRetained<DispatchQueue>,
    }

    // SAFETY: the session is only started (in `open`) and stopped (in `drop`), both thread-safe
    // AVCaptureSession calls; the delegate runs on its own queue and shares only the atomic.
    unsafe impl Send for Meter {}

    impl Meter {
        /// `device`: "default" the system's default input, else an AVCaptureDevice unique id.
        pub fn open(device: &str) -> anyhow::Result<Meter> {
            unsafe {
                let audio = AVMediaTypeAudio.ok_or_else(|| anyhow!("no audio media type"))?;
                let dev = if device == "default" {
                    AVCaptureDevice::defaultDeviceWithMediaType(audio)
                } else {
                    AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(device))
                }
                .ok_or_else(|| anyhow!("no such microphone"))?;
                let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&dev)
                    .map_err(|e| anyhow!("{}", e.localizedDescription()))
                    .context("cannot open the microphone")?;
                let session = AVCaptureSession::new();
                let output = AVCaptureAudioDataOutput::new();
                if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                    return Err(anyhow!("the capture session refused the microphone"));
                }
                session.addInput(&input);
                session.addOutput(&output);
                let level = Arc::new(AtomicI32::new(NONE));
                let tap = Tap::new(level.clone());
                let queue = DispatchQueue::new("dev.andidev.snaptocursor.mic-level", None);
                output.setSampleBufferDelegate_queue(
                    Some(ProtocolObject::from_ref(&*tap)),
                    Some(&queue),
                );
                session.startRunning();
                Ok(Meter {
                    session,
                    level,
                    _tap: tap,
                    _queue: queue,
                })
            }
        }
    }

    impl super::Source for Meter {
        fn read_db(&mut self) -> Option<f32> {
            let v = self.level.swap(NONE, Ordering::Relaxed);
            (v != NONE).then(|| v as f32 / 100.0)
        }
    }

    impl Drop for Meter {
        fn drop(&mut self) {
            // Synchronous: the mic is free when this returns.
            unsafe { self.session.stopRunning() };
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod platform {
    //! The recorder's own audio capture with only the mic: what it mixed since the last read.

    use std::time::Instant;

    #[cfg(target_os = "linux")]
    use crate::recording::linux_audio::AudioCapture;
    #[cfg(target_os = "windows")]
    use crate::recording::windows_audio::AudioCapture;

    pub struct Meter {
        capture: AudioCapture,
        since: Instant,
    }

    impl Meter {
        /// `device`: "default" the default input, else the platform's device id.
        pub fn open(device: &str) -> anyhow::Result<Meter> {
            let capture = AudioCapture::start(Some(device), false)?;
            if !capture.opened().mic {
                anyhow::bail!("the microphone didn't open");
            }
            Ok(Meter {
                capture,
                since: Instant::now(),
            })
        }
    }

    impl super::Source for Meter {
        fn read_db(&mut self) -> Option<f32> {
            let t_ms = self.since.elapsed().as_millis() as u64;
            super::rms_db(&self.capture.pull(t_ms, false).mic)
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    pub struct Meter;
    impl Meter {
        pub fn open(_device: &str) -> anyhow::Result<Meter> {
            anyhow::bail!("no mic level here")
        }
    }
    impl super::Source for Meter {
        fn read_db(&mut self) -> Option<f32> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meters_only_a_video_picker_with_mic_on_and_allowed() {
        use Permission::{Allowed, Denied, NotAsked};
        assert_eq!(
            wanted(true, Some("default"), Allowed).as_deref(),
            Some("default")
        );
        assert_eq!(
            wanted(true, Some("usb-1"), Allowed).as_deref(),
            Some("usb-1")
        );
        // Photo mode, or no picker.
        assert_eq!(wanted(false, Some("default"), Allowed), None);
        // Mic off.
        assert_eq!(wanted(true, None, Allowed), None);
        // Not allowed, or not asked yet: opening it would ask, or fail.
        assert_eq!(wanted(true, Some("default"), Denied), None);
        assert_eq!(wanted(true, Some("default"), NotAsked), None);
    }

    #[test]
    fn speech_sits_mid_and_only_very_loud_speech_fills() {
        assert_eq!(level_of_db(f32::NEG_INFINITY), 0.0);
        assert_eq!(level_of_db(-90.0), 0.0);
        assert_eq!(level_of_db(FLOOR_DB), 0.0);
        // Room noise and quiet speech.
        assert!(level_of_db(-50.0) < 0.15);
        assert!((0.2..0.5).contains(&level_of_db(-40.0)));
        // Normal speech around the middle, never full; very loud speech full.
        assert!((0.45..0.65).contains(&level_of_db(-30.0)));
        assert!((0.6..0.8).contains(&level_of_db(-22.0)));
        assert!(level_of_db(-15.0) < 1.0);
        assert!(level_of_db(-10.0) < 1.0);
        assert_eq!(level_of_db(-5.0), 1.0);
        assert_eq!(level_of_db(0.0), 1.0);
        assert_eq!(level_of_db(f32::NAN), 0.0);
    }

    #[test]
    fn rms_of_pcm() {
        assert_eq!(rms_db(&[]), None);
        assert_eq!(rms_db(&[0, 0, 0]), Some(f32::NEG_INFINITY));
        // A full-scale square wave is 0 dBFS; half scale about -6.
        let full = rms_db(&[i16::MAX, i16::MIN, i16::MAX, i16::MIN]).unwrap();
        assert!(full.abs() < 0.01, "{full}");
        let half = rms_db(&[16384, -16384]).unwrap();
        assert!((half + 6.02).abs() < 0.05, "{half}");
    }

    #[test]
    fn the_level_rises_fast_and_falls_slowly() {
        let mut s = Smoother::default();
        let up = s.step(1.0);
        assert!(up >= 0.6, "{up}");
        // Three ticks (150 ms) to nearly full.
        s.step(1.0);
        assert!(s.step(1.0) > 0.9);
        // Silence: still well up after one tick, gone within about a second.
        let down = s.step(0.0);
        assert!(down > 0.7, "{down}");
        for _ in 0..25 {
            s.step(0.0);
        }
        assert_eq!(s.step(0.0), 0.0);
    }

    struct Fake;
    impl Source for Fake {
        fn read_db(&mut self) -> Option<f32> {
            None
        }
    }

    fn ok(_: &str) -> anyhow::Result<Fake> {
        Ok(Fake)
    }

    fn never(d: &str) -> anyhow::Result<Fake> {
        panic!("opened {d}")
    }

    #[test]
    fn opens_when_wanted_and_closes_when_not() {
        let mut c: Control<Fake> = Control::default();
        assert_eq!(c.reconcile(None, never), Change::None);
        assert_eq!(c.reconcile(Some("default".into()), ok), Change::Started);
        assert!(c.is_running());
        // Still wanted: not opened again.
        assert_eq!(c.reconcile(Some("default".into()), never), Change::None);
        // The picker closed, the mode left Video, or Mic went off.
        assert_eq!(c.reconcile(None, never), Change::Stopped);
        assert!(!c.is_running());
    }

    #[test]
    fn another_device_closes_the_old_one_first() {
        let mut c: Control<Fake> = Control::default();
        c.reconcile(Some("a".into()), ok);
        let mut opened = None;
        let change = c.reconcile(Some("b".into()), |d| {
            opened = Some(d.to_owned());
            Ok(Fake)
        });
        assert_eq!(change, Change::Switched);
        assert_eq!(opened.as_deref(), Some("b"));
    }

    #[test]
    fn a_mic_that_fails_isnt_retried_every_tick() {
        let mut c: Control<Fake> = Control::default();
        let fail = |_: &str| -> anyhow::Result<Fake> { anyhow::bail!("busy") };
        assert_eq!(c.reconcile(Some("a".into()), fail), Change::Failed);
        assert_eq!(c.reconcile(Some("a".into()), never), Change::None);
        // Another device is tried; so is the same one after it stopped being wanted.
        assert_eq!(c.reconcile(Some("b".into()), ok), Change::Started);
        c.reconcile(None, never);
        assert_eq!(c.reconcile(Some("a".into()), ok), Change::Started);
        // A switch to a device that fails leaves nothing open.
        assert_eq!(c.reconcile(Some("c".into()), fail), Change::Stopped);
        assert!(!c.is_running());
    }
}
