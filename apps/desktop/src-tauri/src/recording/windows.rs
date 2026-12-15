//! The Windows recorder (Windows 10 2004 or later), on Windows.Graphics.Capture through the
//! vendored `scap-direct3d` crate. Frames are read back to BGRA on the capture thread and
//! queued (at most 4) for a writer thread, which owns the Media Foundation take writer
//! (`take.mp4`) and the WASAPI audio. One writer for the whole take: pausing leaves the
//! paused time out of the take clock, so there are no segments to join.
//!
//! Threads: the capture callback (WGC's), the writer, the click hook and the 250 ms poll
//! (`windows_capture`, `windows_writer`, `windows_hooks`). Never calls back into the session
//! (which holds its lock while calling in): results go back through the event channel only.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{anyhow, bail};
use scap_direct3d::{Capturer, NewCapturerError, Settings, WindowsVersion};
use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use super::windows_audio;
use super::windows_capture::{
    lock, monitors, on_frame, plan, qpc_seconds, Shared,
};
use super::windows_encode::{export_range, temp_path};
use super::windows_hooks::{ClickHook, Exclusion, Poll};
use super::windows_writer::{spawn_writer, WriterMsg};
use crate::recording::model::{Audio, Trim};
use crate::recording::sidecar::{stem, ExportAudio, Track};
use crate::recording::recorder::{
    Opened, Permission, Recorder, RecorderEvent, StartOptions, TakeInfo,
};

/// The take's file in the recording's folder.
const TAKE: &str = "take.mp4";
/// How long a source turned on mid-take may take to open: process-loopback activation's 5 s,
/// then the fallback to every output device.
const ADD_TIMEOUT: Duration = Duration::from_secs(7);

/// Removes the take's sidecars, finished or not (a take discarded or failed to start).
fn remove_sidecars(dir: &Path) {
    for t in [Track::Mic, Track::Computer] {
        let done = dir.join(format!("{}.m4a", stem(t)));
        let _ = std::fs::remove_file(temp_path(&done));
        let _ = std::fs::remove_file(done);
    }
}

/// The capture item for a whole monitor.
pub fn monitor_item(monitor: HMONITOR) -> windows::core::Result<GraphicsCaptureItem> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    unsafe { interop.CreateForMonitor(monitor) }
}

/// Windows 10 2004 (build 19041, for `WDA_EXCLUDEFROMCAPTURE`) with Windows.Graphics.Capture.
pub fn os_supported() -> bool {
    WindowsVersion::detect().is_some_and(|v| v.major > 10 || (v.major == 10 && v.build >= 19041))
        && scap_direct3d::is_supported().unwrap_or(false)
}

/// The microphones, as (endpoint id, name).
pub fn mic_devices() -> Vec<(String, String)> {
    windows_audio::mic_devices()
}

/// A take in progress.
struct Active {
    dir: PathBuf,
    fps: u32,
    shared: Arc<Shared>,
    /// Dropped on shutdown: its frame callback holds a sender of `video`.
    capturer: Option<Capturer>,
    video: SyncSender<WriterMsg>,
    writer: Option<JoinHandle<()>>,
    hook: Option<ClickHook>,
    poll: Poll,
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
                .event_time(qpc_seconds())
                .unwrap_or(self.stretch_start),
        }
    }

    /// No more events, frames, clicks or polls; our controls are given back to other
    /// captures. The writer is left to the caller.
    fn shut_down(&mut self) {
        self.shared.stop_sending();
        if let Some(mut c) = self.capturer.take() {
            // From this thread, never from the frame callback (that would wait on itself).
            if let Err(e) = c.stop() {
                eprintln!("recording: stopping the capture: {e}");
            }
        }
        if let Some(mut h) = self.hook.take() {
            h.stop();
        }
        self.poll.stop();
    }
}

pub struct WinRecorder {
    active: Mutex<Option<Active>>,
}

impl WinRecorder {
    pub fn new() -> WinRecorder {
        WinRecorder {
            active: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sends the writer a message that asks for a source and waits for its answer (at most
    /// [`ADD_TIMEOUT`]); the audio capture answers once the source opened or failed. The
    /// recorder's lock is let go before the wait, so a stop isn't held up. A source that opens
    /// after the wait gave up is closed again by the capture thread.
    fn ask_writer(
        &self,
        msg: impl FnOnce(Sender<anyhow::Result<()>>) -> WriterMsg,
    ) -> anyhow::Result<()> {
        let video = {
            let guard = self.lock();
            let a = guard.as_ref().ok_or_else(|| anyhow!("Nothing is recording"))?;
            a.video.clone()
        };
        let (tx, rx) = mpsc::channel();
        video
            .send(msg(tx))
            .map_err(|_| anyhow!("the recording writer ended"))?;
        match rx.recv_timeout(ADD_TIMEOUT) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => bail!("the audio source took too long to open"),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("the recording writer ended"),
        }
    }
}

impl Default for WinRecorder {
    fn default() -> Self {
        WinRecorder::new()
    }
}

/// A capturer feeding `shared` and the writer; not started yet.
fn new_capturer(
    item: &GraphicsCaptureItem,
    settings: Settings,
    shared: &Arc<Shared>,
    video: &SyncSender<WriterMsg>,
) -> Result<Capturer, NewCapturerError> {
    let (admit, frames, closed) = (shared.clone(), shared.clone(), shared.clone());
    let video = video.clone();
    Capturer::new_with_admission(
        item.clone(),
        settings,
        // Paused: refused before the frame is copied.
        move |_| !admit.paused.load(Ordering::SeqCst) && !admit.stopping(),
        move |frame| {
            let result = on_frame(&frames, &video, &frame);
            frames.frame_result(&result);
            result
        },
        move || {
            closed.source_lost();
            Ok(())
        },
        None,
    )
}

fn start_take(dir: &Path, opts: StartOptions, events: Sender<RecorderEvent>) -> anyhow::Result<Active> {
    let monitors = monitors();
    let plan = plan(&opts, &monitors)?;
    let shared = Shared::new(events, &plan, monitors, opts.show_clicks);
    let mut exclusion = Exclusion::new(opts.exclude_window_titles.clone());
    exclusion.apply();
    let path = dir.join(TAKE);
    let started = spawn_writer(
        path.clone(),
        opts.fps,
        opts.mic_device.clone(),
        opts.computer_audio,
        plan.fallback,
        shared.clone(),
    );
    let (video, writer, opened) = match started {
        Ok(w) => w,
        Err(e) => {
            exclusion.reset();
            return Err(e);
        }
    };
    let capturer = new_capturer(&plan.item, plan.settings.clone(), &shared, &video).or_else(|e| {
        // Some systems refuse a borderless capture: retry with the border.
        if plan.settings.is_border_required.is_none() {
            return Err(e);
        }
        eprintln!("recording: a borderless capture was refused ({e}); retrying with the border");
        let mut settings = plan.settings.clone();
        settings.is_border_required = None;
        new_capturer(&plan.item, settings, &shared, &video)
    });
    let started = capturer
        .map_err(|e| anyhow!("Can't record the screen: {e}"))
        .and_then(|mut c| {
            // Bounds first: the first one sizes the tap.
            shared.send(shared.bounds_event());
            c.start().map_err(|e| anyhow!("Can't start recording the screen: {e}"))?;
            Ok(c)
        });
    let capturer = match started {
        Ok(c) => c,
        Err(e) => {
            shared.stop_sending();
            drop(video);
            let _ = writer.join();
            exclusion.reset();
            let _ = std::fs::remove_file(&path);
            remove_sidecars(dir);
            return Err(e);
        }
    };
    if opts.mic_device.is_some() && !opened.mic {
        // Blocked in privacy settings or gone: the take goes on without it (the session reads
        // `opened()`, and the mic can be turned on later).
        eprintln!("recording: the microphone didn't open; recording without it");
    }
    let hook = match ClickHook::start(shared.clone()) {
        Ok(h) => Some(h),
        Err(e) => {
            eprintln!("recording: no clicks for this take: {e:#}");
            None
        }
    };
    let poll = Poll::start(shared.clone(), exclusion, plan.window);
    Ok(Active {
        dir: dir.to_path_buf(),
        fps: opts.fps,
        shared,
        capturer: Some(capturer),
        video,
        writer: Some(writer),
        hook,
        poll,
        opened,
        stretch_start: 0,
        paused_at: None,
    })
}

impl Recorder for WinRecorder {
    fn supported(&self) -> bool {
        os_supported()
    }

    fn mic_permission(&self) -> Permission {
        windows_audio::mic_permission()
    }

    fn output_is_speakers(&self) -> bool {
        windows_audio::output_is_speakers()
    }

    /// Windows has no prompt: the privacy setting is changed in Settings.
    fn request_mic(&self) {}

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
        *active = Some(start_take(dir, opts, events)?);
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
            let t = clock.event_time(qpc_seconds()).unwrap_or(a.stretch_start);
            a.shared.paused.store(true, Ordering::SeqCst);
            clock.pause();
            // The stretch lasted until now, frames or not (a still screen sends none).
            clock.set_segment_length(Some(t.saturating_sub(a.stretch_start) as f64));
            t
        };
        a.paused_at = Some(t);
        a.stretch_start = t;
        // The last frame lasts until the pause.
        a.video
            .send(WriterMsg::Pause(t))
            .map_err(|_| anyhow!("the recording writer ended"))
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
        clock.frame_time(qpc_seconds(), true);
        a.shared.paused.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn drop_mic(&self) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        // The mix goes on without the mic; the take keeps one writer, so nothing restarts.
        a.video
            .send(WriterMsg::DropMic)
            .map_err(|_| anyhow!("the recording writer ended"))
    }

    fn set_mic_muted(&self, muted: bool) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        a.video
            .send(WriterMsg::MuteMic(muted))
            .map_err(|_| anyhow!("the recording writer ended"))
    }

    fn set_computer_audio_muted(&self, muted: bool) -> anyhow::Result<()> {
        let guard = self.lock();
        let a = guard
            .as_ref()
            .ok_or_else(|| anyhow!("Nothing is recording"))?;
        a.video
            .send(WriterMsg::MuteComputer(muted))
            .map_err(|_| anyhow!("the recording writer ended"))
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
        let sent = a.video.send(WriterMsg::Stop(end, tx));
        let written = match sent {
            Ok(()) => rx.recv().unwrap_or_else(|_| Err(anyhow!("the recording writer ended"))),
            Err(_) => Err(anyhow!("the recording writer ended")),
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
        })
    }

    fn discard(&self) {
        let Some(mut a) = self.lock().take() else {
            return;
        };
        a.shut_down();
        // The writer sees its queue close and drops the take unfinished.
        let Active { dir, video, writer, .. } = a;
        drop(video);
        if let Some(w) = writer {
            let _ = w.join();
        }
        let _ = std::fs::remove_file(dir.join(TAKE));
        remove_sidecars(&dir);
    }

    fn export_mp4(
        &self,
        take: &Path,
        trim: Trim,
        audio: &ExportAudio,
        out: &Path,
        progress: &dyn Fn(u8),
    ) -> anyhow::Result<()> {
        export_range(take, trim, audio, out, progress)
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
pub(crate) mod tests;
