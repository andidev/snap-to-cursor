//! The per-OS screen recorder, behind a trait so the session can be tested with fakes.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crate::recording::model::{Audio, Source, Trim};
use crate::recording::sidecar::ExportAudio;
use crate::recording::tap::TapFrame;
use crate::screenshot::{Point, Rect};

/// The title of our recording overlay windows (pill, outline); left out of every capture.
pub const RECORDING_CONTROLS_TITLE: &str = "SnapToCursor Recording Controls";

#[derive(Debug, Clone, PartialEq)]
pub struct StartOptions {
    pub source: Source,
    pub fps: u32,
    /// `None` means the mic is off.
    pub mic_device: Option<String>,
    pub computer_audio: bool,
    pub show_clicks: bool,
    /// Our own windows (pill, outline) to leave out of the capture.
    pub exclude_window_titles: Vec<String>,
}

pub enum RecorderEvent {
    /// A small frame for the tap; `t_ms` is take time.
    Frame(TapFrame),
    /// A mouse-down at a global point (points). `t_ms` is take time on the video's clock
    /// (its first frame is 0, paused stretches left out), stamped when the click happened.
    /// Recorders must not send clicks while paused: a paused take has no time to stamp them
    /// with, and the session counts every click it gets.
    Click {
        at: Point,
        t_ms: u64,
    },
    /// Where the source is on screen (points) and recording px per point. The recorder sends
    /// it once on start and again whenever a followed window moves; clicks are mapped with
    /// the latest one, and the first one sizes the tap.
    Bounds {
        rect: Rect,
        scale: f64,
    },
    SourceLost,
    /// The microphone went away (unplugged). The session goes on without it through
    /// [`Recorder::drop_mic`]; send no `Failed` for it.
    MicLost,
    /// The mic turned on while paused couldn't start with the resume: the take went on without
    /// it, which is off again (the recorder has dropped it already: no `drop_mic` follows).
    MicTurnOnUndone,
    /// Computer audio turned on while paused couldn't start with the resume: the take went on
    /// without it, which is off again.
    ComputerAudioLost,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    NotAsked,
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TakeInfo {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub audio: Audio,
    /// The per-source files (`mic.m4a`, `computer.m4a`) aren't written yet: the session runs
    /// [`Recorder::write_sidecars`] for the take's folder.
    pub sidecars_pending: bool,
}

/// Which sources asked for at start the recorder opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Opened {
    pub mic: bool,
    pub computer: bool,
}

pub trait Recorder: Send + Sync {
    /// Whether recording works here (macOS 15+, Windows 10 2004+, Linux with the ScreenCast
    /// portal and GStreamer's plugins).
    fn supported(&self) -> bool;
    fn mic_permission(&self) -> Permission;
    fn request_mic(&self);
    /// Why recording is off here, when there's more to say than the platform's
    /// `session::unsupported` (Linux: KDE Plasma on X11).
    fn unsupported_reason(&self) -> Option<&'static str> {
        None
    }
    fn start(
        &self,
        dir: &Path,
        opts: StartOptions,
        events: Sender<RecorderEvent>,
    ) -> anyhow::Result<()>;
    fn pause(&self) -> anyhow::Result<()>;
    fn resume(&self) -> anyhow::Result<()>;
    /// After `MicLost`: ends the segment being written and goes on in a new one without the
    /// mic, as pause and resume do; a paused take resumes without it. The take's audio still
    /// names the mic, which the earlier segments hold.
    fn drop_mic(&self) -> anyhow::Result<()>;
    /// Mutes the mic (`true`) or unmutes it while the take goes on: muted stretches are
    /// silent. A take without the mic, or one already so, is left as it is.
    fn set_mic_muted(&self, muted: bool) -> anyhow::Result<()> {
        let _ = muted;
        anyhow::bail!("muting the mic isn't supported here")
    }
    /// Mutes computer audio (`true`) or unmutes it while the take goes on, as
    /// [`Recorder::set_mic_muted`] does the mic: muted stretches are silent, the mic goes on.
    fn set_computer_audio_muted(&self, muted: bool) -> anyhow::Result<()> {
        let _ = muted;
        anyhow::bail!("muting computer audio isn't supported here")
    }
    /// Turns the mic on mid-take, from `device` (a mic id as in `StartOptions`). On failure
    /// the mic stays off and the take goes on.
    fn add_mic(&self, device: &str) -> anyhow::Result<()> {
        let _ = device;
        anyhow::bail!("turning the mic on during a recording isn't supported here")
    }
    /// Turns computer audio on mid-take, as [`Recorder::add_mic`] does the mic.
    fn add_computer_audio(&self) -> anyhow::Result<()> {
        anyhow::bail!("turning computer audio on during a recording isn't supported here")
    }
    /// Which of the sources asked for at start opened; read right after `start`. `None` =
    /// all of them.
    fn opened(&self) -> Option<Opened> {
        None
    }
    /// Ends the take; segments are joined into the take (`dir/take.mov` on the Mac, `dir/take.mp4` on Windows).
    fn stop(&self) -> anyhow::Result<TakeInfo>;
    /// Writes the per-source files a take's `stop` left pending (`sidecars_pending`) into `dir`.
    /// Gives up, leaving no file, with an error once `cancel` is set. A folder with nothing
    /// pending is `Ok`.
    fn write_sidecars(&self, dir: &Path, cancel: &AtomicBool) -> anyhow::Result<()> {
        let _ = (dir, cancel);
        Ok(())
    }
    fn discard(&self);
    /// The container of the export: `mp4` (H.264), or `webm` when the platform has no H.264 encoder.
    fn video_ext(&self) -> &'static str {
        "mp4"
    }
    /// Whether this recorder sees mouse clicks (false on Wayland).
    fn sees_clicks(&self) -> bool {
        true
    }
    fn export_mp4(
        &self,
        take: &Path,
        trim: Trim,
        audio: &ExportAudio,
        out: &Path,
        progress: &dyn Fn(u8),
    ) -> anyhow::Result<()>;
    /// The take's sound alone, as an M4A at `out`, for the editor to play beside the muted
    /// video (see `macos_export::audio_m4a`). Elsewhere the editor plays the video's own sound.
    fn audio_only(&self, _take: &Path, _out: &Path) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
}

pub trait FreeSpace: Send + Sync {
    fn free_bytes(&self, dir: &Path) -> u64;
}

/// Free space from the file system holding `dir`; `u64::MAX` when it can't be read, so a
/// failed check never stops a recording.
pub struct DiskSpace;

impl FreeSpace for DiskSpace {
    fn free_bytes(&self, dir: &Path) -> u64 {
        free_space(dir).unwrap_or(u64::MAX)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn free_space(dir: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid NUL-terminated path and `s` a writable statvfs.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(target_os = "windows")]
fn free_space(dir: &Path) -> Option<u64> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut free = 0u64;
    // SAFETY: a NUL-terminated path and a writable u64; the other outputs aren't asked for.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None) }
        .ok()?;
    Some(free)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn free_space(_dir: &Path) -> Option<u64> {
    None
}

const UNSUPPORTED: &str = "Screen recording isn't supported on this system yet";

/// Every call refuses; `supported()` is false.
pub struct Unsupported;

impl Recorder for Unsupported {
    fn supported(&self) -> bool {
        false
    }
    fn mic_permission(&self) -> Permission {
        Permission::NotAsked
    }
    fn request_mic(&self) {}
    fn start(&self, _: &Path, _: StartOptions, _: Sender<RecorderEvent>) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
    fn pause(&self) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
    fn resume(&self) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
    fn drop_mic(&self) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
    fn stop(&self) -> anyhow::Result<TakeInfo> {
        anyhow::bail!(UNSUPPORTED)
    }
    fn discard(&self) {}
    fn export_mp4(
        &self,
        _: &Path,
        _: Trim,
        _: &ExportAudio,
        _: &Path,
        _: &dyn Fn(u8),
    ) -> anyhow::Result<()> {
        anyhow::bail!(UNSUPPORTED)
    }
}

/// This OS's recorder: ScreenCaptureKit on the Mac, Windows.Graphics.Capture on Windows, the
/// ScreenCast portal and GStreamer on Linux (restoring its grant from `screencast_token_file`,
/// per launch context), unsupported elsewhere.
pub fn platform_recorder(screencast_token_file: &Path) -> Arc<dyn Recorder> {
    #[cfg(target_os = "macos")]
    {
        let _ = screencast_token_file;
        Arc::new(crate::recording::macos::MacRecorder::new())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = screencast_token_file;
        Arc::new(crate::recording::windows::WinRecorder::new())
    }
    #[cfg(target_os = "linux")]
    {
        use crate::recording::linux_capture::launch_token_file;
        Arc::new(crate::recording::linux::LinuxRecorder::new(launch_token_file(
            screencast_token_file,
        )))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = screencast_token_file;
        Arc::new(Unsupported)
    }
}

/// A microphone Settings can pick: `id` is what the recorder is given, `name` what people see.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MicDevice {
    pub id: String,
    pub name: String,
}

/// The microphones this system has now; empty where recording isn't supported.
pub fn mic_devices() -> Vec<MicDevice> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        #[cfg(target_os = "macos")]
        use crate::recording::macos::mic_devices as list;
        #[cfg(target_os = "windows")]
        use crate::recording::windows::mic_devices as list;
        #[cfg(target_os = "linux")]
        use crate::recording::linux::mic_devices as list;
        list()
            .into_iter()
            .map(|(id, name)| MicDevice { id, name })
            .collect()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Vec::new()
    }
}

/// Whether a take with `device` as its mic has one to record from: the system default always
/// counts, a named device only while it is among `devices` (by id; a name doesn't match).
pub fn mic_connected(device: &str, devices: &[MicDevice]) -> bool {
    device == "default" || devices.iter().any(|d| d.id == device)
}

#[cfg(test)]
mod mic_connected_tests {
    use super::*;

    fn dev(id: &str, name: &str) -> MicDevice {
        MicDevice {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn a_mic_is_connected_when_default_or_listed_by_id() {
        assert!(mic_connected("default", &[]));
        let list = [dev("usb-1", "USB Mic")];
        assert!(mic_connected("usb-1", &list));
        assert!(!mic_connected("AirPods-not-here-1234", &list));
        assert!(!mic_connected("AirPods-not-here-1234", &[]));
        // The name is what people see, not what the recorder is given.
        assert!(!mic_connected("USB Mic", &list));
    }
}
