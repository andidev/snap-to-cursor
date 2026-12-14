//! GStreamer on Linux: initialisation, element lookup, the AppImage's switch to the system's
//! GStreamer, the take writer (VP8 + Opus in WebM), each source's sound apart (Opus in an
//! audio-only WebM), the trimmed export (MP4 with H.264 when there is an encoder we may use,
//! else WebM; its sound the take's, one sidecar's or none), and frame stepping.
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use super::linux_rules::{
    drop_video_frame, encoder_choice, export_is_mp4, flip_direction, h264_bitrate,
    h264_extra_properties, mp4_audio_encoder, orientation_turn, reexec_program, system_gst_plan,
    turned_size, vp8_threads, VideoEncoder,
};
use super::capture_rules::sidecar_padding;
use crate::recording::model::Trim;
use crate::recording::sidecar::ExportAudio;
use anyhow::{anyhow, bail, ensure, Context};
use gst::prelude::*;
use gst_pbutils::prelude::DiscovererStreamInfoExt;
use gst_video::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_audio as gst_audio;
use gstreamer_pbutils as gst_pbutils;
use gstreamer_video as gst_video;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Whether a link currently pointing at `current_target` (None: no link) must be (re)made to
/// point at `want`. An existing right link is left alone: another instance may be using it.
fn link_needs_update(current_target: Option<&str>, want: &str) -> bool {
    current_target != Some(want)
}

/// Whether the private dir is ours alone: owned by `uid` with mode exactly 0700.
fn dir_is_private(uid: u32, owner: u32, mode: u32) -> bool {
    owner == uid && mode & 0o7777 == 0o700
}

/// Make (if needed) and check the private dir; None, after logging, if it isn't safe to use.
fn private_dir(path: &std::path::Path) -> Option<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let made = std::fs::DirBuilder::new().mode(0o700).create(path);
    if let Err(e) = made {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            eprintln!("system gstreamer: can't make {}: {e}", path.display());
            return None;
        }
    }
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && dir_is_private(uid, m.uid(), m.mode()) => Some(()),
        _ => {
            eprintln!("system gstreamer: {} isn't a private directory of ours; skipping", path.display());
            None
        }
    }
}

/// Inside an AppImage (which bundles `libgst*` but no plugins), re-exec once with the system's
/// GStreamer first on `LD_LIBRARY_PATH` and its plugin path set. Call first in `main`, before any
/// thread or WebKit starts. Any failure logs and carries on unchanged.
pub fn use_system_gstreamer() {
    let appimage = std::env::var("APPIMAGE").ok();
    let marker = std::env::var("SNAPTOCURSOR_SYSTEM_GST").ok();
    let Some(appdir) = std::env::var_os("APPDIR") else { return };
    let appdir_str = appdir.to_string_lossy().into_owned();
    let mut bundled: Vec<String> = std::fs::read_dir(PathBuf::from(&appdir).join("usr/lib"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("libgst") && n.ends_with(".so.0"))
                .collect()
        })
        .unwrap_or_default();
    bundled.sort();
    let base = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) => PathBuf::from(d),
        // SAFETY: getuid has no preconditions.
        None => PathBuf::from(format!("/tmp/snaptocursor-gst-{}", unsafe { libc::getuid() })),
    };
    let dir_path = if std::env::var_os("XDG_RUNTIME_DIR").is_some() {
        base.join("snaptocursor-gst")
    } else {
        base
    };
    let dir = dir_path.to_string_lossy().into_owned();
    let old_ld = std::env::var("LD_LIBRARY_PATH").ok();
    let Some(plan) = system_gst_plan(
        appimage.as_deref(),
        marker.as_deref(),
        &bundled,
        &dir,
        old_ld.as_deref(),
        &appdir_str,
        &|n| std::env::var_os(n).map(|v| v.to_string_lossy().into_owned()),
        &|p| std::path::Path::new(p).exists(),
    ) else {
        if appimage.is_some() && marker.as_deref() != Some(appdir_str.as_str()) && !bundled.is_empty() {
            eprintln!("system gstreamer: a bundled GStreamer library is missing on this system; using the bundled one");
        }
        return;
    };
    if private_dir(&dir_path).is_none() {
        return;
    }
    for (link, target) in &plan.links {
        let current = std::fs::read_link(link).ok();
        let current = current.as_deref().and_then(|p| p.to_str());
        if !link_needs_update(current, target) {
            continue;
        }
        let _ = std::fs::remove_file(link);
        if let Err(e) = std::os::unix::fs::symlink(target, link) {
            eprintln!("system gstreamer: can't link {link}: {e}");
            return;
        }
    }
    let saved: Vec<_> = plan.env.iter().map(|(k, _)| (*k, std::env::var_os(k))).collect();
    for (k, v) in &plan.env {
        std::env::set_var(k, v);
    }
    let args: Vec<CString> = std::env::args_os()
        .filter_map(|a| {
            use std::os::unix::ffi::OsStrExt;
            CString::new(a.as_bytes()).ok()
        })
        .collect();
    let mut argv: Vec<*const libc::c_char> = args.iter().map(|a| a.as_ptr()).collect();
    argv.push(std::ptr::null());
    let current = std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok());
    let exe = CString::new(reexec_program(current.as_deref()))
        .unwrap_or_else(|_| CString::new("/proc/self/exe").unwrap());
    // SAFETY: `exe` and every `argv` entry are NUL-terminated and outlive the call, and `argv`
    // ends with a null pointer. execv only returns on failure.
    unsafe { libc::execv(exe.as_ptr(), argv.as_ptr()) };
    eprintln!("system gstreamer: exec failed: {}", std::io::Error::last_os_error());
    // Carry on unchanged.
    for (k, old) in saved {
        match old {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
}

/// Initialise GStreamer once; later calls return the first result.
pub fn init() -> anyhow::Result<()> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| gst::init().map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| anyhow::anyhow!("GStreamer didn't start: {e}"))
}

/// Whether the GStreamer registry has this element (false if GStreamer won't start).
pub fn has(element: &str) -> bool {
    init().is_ok() && gst::ElementFactory::find(element).is_some()
}

const VIDEO_BITRATE: u32 = 6_000_000;
const OPUS_BITRATE: u32 = 128_000;
const AAC_BITRATE: u32 = 160_000;

/// vp8enc's thread count for this machine (see `linux_rules::vp8_threads`); probed once.
fn vp8_thread_count() -> u32 {
    static THREADS: OnceLock<u32> = OnceLock::new();
    *THREADS.get_or_init(|| {
        let env = std::env::var("SNAPTOCURSOR_VP8_THREADS").ok();
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        vp8_threads(env.as_deref(), &cpuinfo, cores)
    })
}
const AUDIO_RATE: u64 = 48_000;
const AUDIO_CHANNELS: u32 = 2;
/// The length of the closing copy of the last frame that `finish` writes at the end time.
const CLOSING_FRAME_MS: u64 = 1;
/// How long `finish` waits for the file to be finalised, and a decoder for a frame or a state.
const WAIT: gst::ClockTime = gst::ClockTime::from_seconds(10);
/// Raw frames the export lets wait in front of the encoder before it holds the decoder back.
const EXPORT_QUEUE_FRAMES: u64 = 8;
/// Decoded buffers (Opus: 20 ms each) a sound file's decoder holds before it holds back: no
/// video does it, so it would otherwise decode the whole file ahead.
const SOUND_QUEUE_BUFFERS: u32 = 100;

/// The text of a GStreamer error message.
fn error_text(e: &gst::message::Error) -> String {
    e.error().to_string()
}

/// The first error waiting on the pipeline's bus, if any (other messages are dropped).
pub(super) fn bus_error(pipeline: &gst::Pipeline) -> Option<String> {
    let bus = pipeline.bus()?;
    while let Some(msg) = bus.pop_filtered(&[gst::MessageType::Error]) {
        if let gst::MessageView::Error(e) = msg.view() {
            return Some(error_text(e));
        }
    }
    None
}

/// An error naming what failed, with GStreamer's message when the bus has one.
fn failed(pipeline: &gst::Pipeline, what: &str, fallback: &str) -> anyhow::Error {
    anyhow!("{what}: {}", bus_error(pipeline).unwrap_or_else(|| fallback.to_string()))
}

/// Sets `state` and waits (up to `WAIT`) until the pipeline is there.
pub(super) fn reach(pipeline: &gst::Pipeline, state: gst::State, what: &str) -> anyhow::Result<()> {
    if pipeline.set_state(state).is_err() {
        return Err(failed(pipeline, what, "the pipeline didn't start"));
    }
    let (result, now, _) = pipeline.state(WAIT);
    match result {
        Err(_) => Err(failed(pipeline, what, "the pipeline didn't start")),
        Ok(_) if now != state => Err(failed(pipeline, what, "GStreamer timed out")),
        Ok(_) => Ok(()),
    }
}

pub(super) fn make(factory: &str) -> anyhow::Result<gst::Element> {
    gst::ElementFactory::make(factory)
        .build()
        .with_context(|| format!("GStreamer has no {factory}"))
}

fn ms(t: u64) -> gst::ClockTime {
    gst::ClockTime::from_mseconds(t)
}

/// `buffer` (shared or not) with this time and duration.
fn timed(mut buffer: gst::Buffer, t_ms: u64, duration_ms: u64) -> gst::Buffer {
    let b = buffer.make_mut();
    b.set_pts(ms(t_ms));
    b.set_duration(ms(duration_ms));
    buffer
}

/// The file a writer makes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Container {
    /// VP8 + Opus in WebM.
    Webm,
    /// H.264 (this encoder) + this audio encoder, in MP4.
    Mp4(&'static str, &'static str),
}

/// The video encoder chain for `container`: encoder (and parser), in link order.
fn video_chain(container: Container) -> anyhow::Result<Vec<gst::Element>> {
    match container {
        Container::Webm => {
            let bitrate = VIDEO_BITRATE.to_string();
            let threads = vp8_thread_count().to_string();
            let enc = gst::ElementFactory::make("vp8enc")
                .property_from_str("deadline", "1")
                .property_from_str("cpu-used", "8")
                .property_from_str("threads", &threads)
                .property_from_str("end-usage", "cbr")
                .property_from_str("target-bitrate", &bitrate)
                .property_from_str("keyframe-max-dist", "60")
                .property_from_str("lag-in-frames", "0")
                .build()
                .context("GStreamer has no vp8enc")?;
            Ok(vec![enc])
        }
        Container::Mp4(h264, _) => {
            let (prop, value) = h264_bitrate(h264);
            let value = value.to_string();
            let mut enc = gst::ElementFactory::make(h264).property_from_str(prop, &value);
            for (k, v) in h264_extra_properties(h264) {
                enc = enc.property_from_str(k, v);
            }
            let enc = enc
                .build()
                .with_context(|| format!("GStreamer has no {h264}"))?;
            // To the MP4's stream format (avc). It ships with the H.264 encoders (plugins-bad),
            // so it missing means a broken install: say so rather than link straight to mp4mux.
            if !has("h264parse") {
                bail!("GStreamer has {h264} but no h264parse (gstreamer1.0-plugins-bad) for an MP4");
            }
            Ok(vec![enc, make("h264parse")?])
        }
    }
}

/// The audio encoder for `container` and its bitrate in bit/s.
fn audio_encoder_name(container: Container) -> (&'static str, u32) {
    match container {
        Container::Webm => ("opusenc", OPUS_BITRATE),
        Container::Mp4(_, "opusenc") => ("opusenc", OPUS_BITRATE),
        Container::Mp4(_, aac) => (aac, AAC_BITRATE),
    }
}

fn audio_encoder(container: Container) -> anyhow::Result<gst::Element> {
    let (name, bitrate) = audio_encoder_name(container);
    let bitrate = bitrate.to_string();
    gst::ElementFactory::make(name)
        .property_from_str("bitrate", &bitrate)
        .build()
        .with_context(|| format!("GStreamer has no {name}"))
}

/// The caps of the PCM we write and decode: 48 kHz stereo S16LE.
fn pcm_caps() -> anyhow::Result<gst::Caps> {
    gst_audio::AudioInfo::builder(
        gst_audio::AudioFormat::S16le,
        AUDIO_RATE as u32,
        AUDIO_CHANNELS,
    )
    .build()
    .context("bad audio format")?
    .to_caps()
    .context("bad audio format")
}

/// 16-bit interleaved stereo PCM at 48 kHz starting at `t_ms`, into `src` of `pipeline`.
fn push_pcm(
    pipeline: &gst::Pipeline,
    src: &gst_app::AppSrc,
    t_ms: u64,
    pcm: &[i16],
) -> anyhow::Result<()> {
    ensure!(pcm.len() % 2 == 0, "stereo audio needs an even sample count");
    if pcm.is_empty() {
        return Ok(());
    }
    let frames = (pcm.len() / 2) as u64;
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut buffer = gst::Buffer::from_slice(bytes);
    {
        let b = buffer.make_mut();
        b.set_pts(ms(t_ms));
        b.set_duration(gst::ClockTime::from_nseconds(frames * 1_000_000_000 / AUDIO_RATE));
    }
    if let Some(e) = bus_error(pipeline) {
        bail!("cannot write audio: {e}");
    }
    src.push_buffer(buffer)
        .map_err(|f| failed(pipeline, "cannot write audio", &format!("{f:?}")))?;
    Ok(())
}

/// What a writer does when raw frames pile up in front of the encoder.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Backlog {
    /// The recording: drop the newest frame (the previous one lasts longer), never wait.
    DropFrames,
    /// The export: hold the caller back while more than this many raw bytes wait.
    Wait(u64),
}

/// Writes the take: VP8 video from BGRA frames, and optionally Opus audio from 16-bit PCM,
/// into a WebM. Our own timestamps go on every buffer, so paused time is simply absent.
pub struct TakeWriter {
    pipeline: gst::Pipeline,
    video: gst_app::AppSrc,
    audio: Option<gst_app::AppSrc>,
    frame_len: usize,
    nominal_ms: u64,
    /// What to do when the encoder falls behind.
    backlog: Backlog,
    /// Frames dropped because the encoder was behind.
    dropped: u64,
    /// The last frame and its time in ms, written once the next frame (or the end) gives its
    /// duration.
    pending: Option<(u64, gst::Buffer)>,
}

impl TakeWriter {
    /// VP8 (6 Mbit/s CBR, realtime) from BGRA input at `fps` nominal; with `audio`, Opus
    /// 128 kbit/s from 48 kHz stereo 16-bit PCM.
    pub fn create(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio: bool,
    ) -> anyhow::Result<TakeWriter> {
        Self::open(path, width, height, fps, audio, Container::Webm, false)
    }

    fn open(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio: bool,
        container: Container,
        throttle: bool,
    ) -> anyhow::Result<TakeWriter> {
        ensure!(
            width > 0 && height > 0 && width % 2 == 0 && height % 2 == 0,
            "the video size must be even, not {width}×{height}"
        );
        ensure!(fps > 0, "no frame rate");
        init()?;
        let location = path
            .to_str()
            .ok_or_else(|| anyhow!("{} isn't a UTF-8 path", path.display()))?;
        let pipeline = gst::Pipeline::new();
        let caps = gst_video::VideoInfo::builder(gst_video::VideoFormat::Bgrx, width, height)
            .fps(gst::Fraction::new(fps as i32, 1))
            .build()
            .context("bad video size")?
            .to_caps()
            .context("bad video size")?;
        let video = gst_app::AppSrc::builder()
            .caps(&caps)
            .format(gst::Format::Time)
            .is_live(false)
            .do_timestamp(false)
            .build();
        let mux = match container {
            Container::Webm => make("webmmux")?,
            Container::Mp4(..) => make("mp4mux")?,
        };
        let sink = gst::ElementFactory::make("filesink")
            .property("location", location)
            .build()
            .context("GStreamer has no filesink")?;
        let convert = make("videoconvert")?;
        let chain = video_chain(container)?;
        pipeline.add_many([video.upcast_ref(), &convert, &mux, &sink])?;
        pipeline.add_many(&chain)?;
        let mut links: Vec<&gst::Element> = vec![video.upcast_ref(), &convert];
        links.extend(chain.iter());
        links.push(&mux);
        gst::Element::link_many(links).context("cannot link the video encoder")?;
        mux.link(&sink).context("cannot link the muxer")?;

        let audio = if audio {
            let caps = pcm_caps()?;
            let src = gst_app::AppSrc::builder()
                .caps(&caps)
                .format(gst::Format::Time)
                .is_live(false)
                .do_timestamp(false)
                .build();
            let convert = make("audioconvert")?;
            let enc = audio_encoder(container)?;
            pipeline.add_many([src.upcast_ref(), &convert, &enc])?;
            gst::Element::link_many([src.upcast_ref(), &convert, &enc, &mux])
                .context("cannot link the audio encoder")?;
            Some(src)
        } else {
            None
        };
        let frame_len = (width * height * 4) as usize;
        let writer = TakeWriter {
            pipeline,
            video,
            audio,
            frame_len,
            nominal_ms: (1000 / fps as u64).max(1),
            backlog: if throttle {
                Backlog::Wait(frame_len as u64 * EXPORT_QUEUE_FRAMES)
            } else {
                Backlog::DropFrames
            },
            dropped: 0,
            pending: None,
        };
        if writer.pipeline.set_state(gst::State::Playing).is_err() {
            return Err(failed(
                &writer.pipeline,
                &format!("cannot write {}", path.display()),
                "the pipeline didn't start",
            ));
        }
        Ok(writer)
    }

    /// A frame at `t_ms`, BGRA rows top-down, tightly packed (`width * 4`). It lasts until
    /// the next frame. While the encoder is three frames behind, a new frame is dropped and
    /// the waiting one lasts longer.
    pub fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()> {
        ensure!(
            bgra.len() == self.frame_len,
            "frame is {} bytes, not {}",
            bgra.len(),
            self.frame_len
        );
        let would_push = matches!(self.pending, Some((prev, _)) if t_ms > prev);
        if would_push
            && self.backlog == Backlog::DropFrames
            && drop_video_frame(self.video.current_level_bytes(), self.frame_len as u64)
        {
            self.dropped += 1;
            return Ok(());
        }
        let buffer = gst::Buffer::from_slice(bgra.to_vec());
        match self.pending.take() {
            // Not later than the waiting frame: it replaces that frame at that frame's time.
            Some((prev, _)) if t_ms <= prev => {
                self.pending = Some((prev, buffer));
                return Ok(());
            }
            Some((prev, last)) => self.push_video(timed(last, prev, t_ms - prev))?,
            None => {}
        }
        self.pending = Some((t_ms, buffer));
        Ok(())
    }

    /// Frames dropped so far because the encoder was behind.
    pub fn dropped_frames(&self) -> u64 {
        self.dropped
    }

    /// 16-bit interleaved stereo PCM at 48 kHz starting at `t_ms`. Never dropped.
    pub fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
        let Some(src) = &self.audio else {
            bail!("this take has no audio track")
        };
        push_pcm(&self.pipeline, src, t_ms, pcm)
    }

    /// Ends the take at `end_ms`: the last frame lasts until then and is written once more
    /// at `end_ms`, so a still screen keeps its length. Then the file is finalised (waiting up
    /// to 10 s).
    pub fn finish(mut self, end_ms: u64) -> anyhow::Result<()> {
        let Some((t, last)) = self.pending.take() else {
            bail!("the take has no frames")
        };
        if end_ms > t {
            self.push_video(timed(last.clone(), t, end_ms - t))?;
            self.push_video(timed(last, end_ms, CLOSING_FRAME_MS))?;
        } else {
            self.push_video(timed(last, t, self.nominal_ms))?;
        }
        let _ = self.video.end_of_stream();
        if let Some(a) = &self.audio {
            let _ = a.end_of_stream();
        }
        let bus = self.pipeline.bus().context("the pipeline has no bus")?;
        match bus.timed_pop_filtered(WAIT, &[gst::MessageType::Eos, gst::MessageType::Error]) {
            None => bail!("cannot finish the take: GStreamer timed out"),
            Some(msg) => match msg.view() {
                gst::MessageView::Error(e) => bail!("cannot finish the take: {}", error_text(e)),
                _ => Ok(()),
            },
        }
    }

    fn push_video(&self, buffer: gst::Buffer) -> anyhow::Result<()> {
        if let Some(e) = bus_error(&self.pipeline) {
            bail!("cannot write video: {e}");
        }
        if let Backlog::Wait(limit) = self.backlog {
            // Wait for the encoder, but never for long: should it be waiting on us (for audio
            // we hold), going on beats a deadlock.
            let started = Instant::now();
            while self.video.current_level_bytes() > limit
                && started.elapsed() < Duration::from_secs(1)
            {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        self.video
            .push_buffer(buffer)
            .map_err(|f| failed(&self.pipeline, "cannot write video", &format!("{f:?}")))?;
        Ok(())
    }
}

impl Drop for TakeWriter {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Writes one source of a take alone (a sidecar): Opus 128 kbit/s from 48 kHz stereo 16-bit
/// PCM, in an audio-only WebM. Written beside as [`temp_path`]'s `.<name>.part` and renamed
/// onto `path` by `finish`; dropped unfinished, or failing, it removes that part file.
pub struct AudioFileWriter {
    pipeline: gst::Pipeline,
    src: gst_app::AppSrc,
    path: PathBuf,
    part: PathBuf,
    /// The frames written so far, from take time 0.
    frames: u64,
}

impl AudioFileWriter {
    /// The sound file `path` (`mic.webm`, `computer.webm`), written beside until finished.
    pub fn create(path: &Path) -> anyhow::Result<AudioFileWriter> {
        init()?;
        let part = temp_path(path);
        let _ = std::fs::remove_file(&part);
        let location = part
            .to_str()
            .ok_or_else(|| anyhow!("{} isn't a UTF-8 path", part.display()))?;
        let pipeline = gst::Pipeline::new();
        let caps = pcm_caps()?;
        let src = gst_app::AppSrc::builder()
            .caps(&caps)
            .format(gst::Format::Time)
            .is_live(false)
            .do_timestamp(false)
            .build();
        let convert = make("audioconvert")?;
        let enc = audio_encoder(Container::Webm)?;
        let mux = make("webmmux")?;
        let sink = gst::ElementFactory::make("filesink")
            .property("location", location)
            .build()
            .context("GStreamer has no filesink")?;
        pipeline.add_many([src.upcast_ref(), &convert, &enc, &mux, &sink])?;
        gst::Element::link_many([src.upcast_ref(), &convert, &enc, &mux])
            .context("cannot link the audio encoder")?;
        mux.link(&sink).context("cannot link the muxer")?;
        let writer = AudioFileWriter {
            pipeline,
            src,
            path: path.to_path_buf(),
            part,
            frames: 0,
        };
        // Failing here, the writer is dropped: its part file goes.
        if writer.pipeline.set_state(gst::State::Playing).is_err() {
            return Err(failed(
                &writer.pipeline,
                &format!("cannot write {}", path.display()),
                "the pipeline didn't start",
            ));
        }
        Ok(writer)
    }

    /// 16-bit interleaved stereo PCM at 48 kHz starting at take time `start_ms`, right after
    /// what was written before.
    pub fn write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
        push_pcm(&self.pipeline, &self.src, start_ms, pcm)?;
        self.frames += pcm.len() as u64 / 2;
        Ok(())
    }

    /// Ends the file at take time `end_ms` (silence up to it, so it lasts as the take), waits
    /// (up to 10 s) for it to be finalised and renames it into place.
    pub fn finish(mut self, end_ms: u64) -> anyhow::Result<()> {
        for (at, n) in sidecar_padding(end_ms, self.frames) {
            self.write(at, &vec![0; n * 2])?;
        }
        let _ = self.src.end_of_stream();
        let bus = self.pipeline.bus().context("the pipeline has no bus")?;
        match bus.timed_pop_filtered(WAIT, &[gst::MessageType::Eos, gst::MessageType::Error]) {
            None => bail!("cannot finish the sound: GStreamer timed out"),
            Some(msg) => {
                if let gst::MessageView::Error(e) = msg.view() {
                    bail!("cannot finish the sound: {}", error_text(e));
                }
            }
        }
        // Closed before the rename.
        let _ = self.pipeline.set_state(gst::State::Null);
        std::fs::rename(&self.part, &self.path)
            .with_context(|| format!("cannot write {}", self.path.display()))
    }

    /// Where the finished file is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for AudioFileWriter {
    fn drop(&mut self) {
        // The pipeline first, so the file is closed; then the part file, unless it was renamed.
        let _ = self.pipeline.set_state(gst::State::Null);
        let _ = std::fs::remove_file(&self.part);
    }
}

/// "mp4" when GStreamer has an H.264 encoder we may use, else "webm"; probed once.
pub fn video_ext() -> &'static str {
    static EXT: OnceLock<&'static str> = OnceLock::new();
    EXT.get_or_init(|| match encoder_choice(&has) {
        VideoEncoder::H264(_) => "mp4",
        VideoEncoder::Vp8 => "webm",
    })
}

fn uri(path: &Path) -> anyhow::Result<String> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(gst::glib::filename_to_uri(&path, None)
        .with_context(|| format!("bad path {}", path.display()))?
        .to_string())
}

/// What the Discoverer says about a video file.
struct Probe {
    width: u32,
    height: u32,
    fps: u32,
    audio: bool,
    duration_ns: u64,
    /// The clockwise turn the video asks for on display (a phone's portrait video: landscape
    /// frames and 90 or 270); `width` and `height` are the frames' as stored.
    turn: u32,
}

fn probe(path: &Path) -> anyhow::Result<Probe> {
    init()?;
    let info = gst_pbutils::Discoverer::new(WAIT)
        .context("GStreamer has no discoverer")?
        .discover_uri(&uri(path)?)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let duration_ns = info
        .duration()
        .map(|d| d.nseconds())
        .ok_or_else(|| anyhow!("{} has no duration", path.display()))?;
    let video = info
        .video_streams()
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("{} has no video", path.display()))?;
    let rate = video.framerate();
    let fps = if rate.numer() > 0 && rate.denom() > 0 {
        (rate.numer() as f64 / rate.denom() as f64).round() as u32
    } else {
        0
    };
    let orientation = video
        .tags()
        .and_then(|t| t.get::<gst::tags::ImageOrientation>().map(|v| v.get().to_owned()));
    Ok(Probe {
        width: video.width(),
        height: video.height(),
        fps: if fps == 0 { 30 } else { fps },
        audio: !info.audio_streams().is_empty(),
        duration_ns,
        turn: orientation_turn(orientation.as_deref()),
    })
}

/// The length of a video file in seconds.
pub fn duration_secs(path: &Path) -> anyhow::Result<f64> {
    Ok(probe(path)?.duration_ns as f64 / 1e9)
}

/// A file decoded to raw video (in `format`) and optionally raw 48 kHz stereo S16LE audio,
/// each into an appsink; or a sound file (a sidecar) decoded to that audio alone.
struct Decoder {
    pipeline: gst::Pipeline,
    /// None for a sound file.
    video: Option<gst_app::AppSink>,
    audio: Option<gst_app::AppSink>,
}

impl Decoder {
    /// `video_queue`: decoded frames the video appsink holds before it holds the decoder back.
    /// `turn`: the frames come out turned clockwise by this (0, 90, 180 or 270); 0 adds nothing.
    fn open(
        path: &Path,
        format: gst_video::VideoFormat,
        audio: bool,
        video_queue: u32,
        turn: u32,
    ) -> anyhow::Result<Decoder> {
        Decoder::build(path, Some((format, video_queue, turn)), audio)
    }

    /// A sound file (a sidecar) decoded to 48 kHz stereo S16LE alone.
    fn sound(path: &Path) -> anyhow::Result<Decoder> {
        Decoder::build(path, None, true)
    }

    /// `video`: the format, the queue and the turn, as for [`Decoder::open`]; None for a sound
    /// file.
    fn build(
        path: &Path,
        video: Option<(gst_video::VideoFormat, u32, u32)>,
        audio: bool,
    ) -> anyhow::Result<Decoder> {
        init()?;
        let pipeline = gst::Pipeline::new();
        let src = gst::ElementFactory::make("uridecodebin")
            .property("uri", uri(path)?)
            .build()
            .context("GStreamer has no uridecodebin")?;
        pipeline.add(&src)?;
        let (vsink, vpad) = match video {
            Some((format, video_queue, turn)) => {
                let vconvert = make("videoconvert")?;
                let vcaps = gst::Caps::builder("video/x-raw")
                    .field("format", format.to_str())
                    .build();
                let vsink = gst_app::AppSink::builder()
                    .caps(&vcaps)
                    .max_buffers(video_queue)
                    .sync(false)
                    .build();
                pipeline.add_many([&vconvert, vsink.upcast_ref()])?;
                match flip_direction(turn) {
                    None => vconvert.link(&vsink).context("cannot link the video decoder")?,
                    Some(direction) => {
                        let flip = gst::ElementFactory::make("videoflip")
                            .property_from_str("video-direction", direction)
                            .build()
                            .context("GStreamer has no videoflip")?;
                        pipeline.add(&flip)?;
                        gst::Element::link_many([&vconvert, &flip, vsink.upcast_ref()])
                            .context("cannot link the video decoder")?;
                    }
                }
                let vpad = vconvert.static_pad("sink").context("no video pad")?;
                (Some(vsink), Some(vpad))
            }
            None => (None, None),
        };
        let (asink, apad) = if audio {
            let convert = make("audioconvert")?;
            let resample = make("audioresample")?;
            let caps = pcm_caps()?;
            let mut sink = gst_app::AppSink::builder().caps(&caps).sync(false);
            if vsink.is_none() {
                sink = sink.max_buffers(SOUND_QUEUE_BUFFERS);
            }
            let sink = sink.build();
            pipeline.add_many([&convert, &resample, sink.upcast_ref()])?;
            gst::Element::link_many([&convert, &resample, sink.upcast_ref()])
                .context("cannot link the audio decoder")?;
            let pad = convert.static_pad("sink").context("no audio pad")?;
            (Some(sink), Some(pad))
        } else {
            (None, None)
        };
        let weak = pipeline.downgrade();
        src.connect_pad_added(move |_, pad| {
            let caps = pad.current_caps().unwrap_or_else(|| pad.query_caps(None));
            let kind = caps
                .structure(0)
                .map(|s| s.name().to_string())
                .unwrap_or_default();
            let target = if kind.starts_with("video/") {
                vpad.as_ref()
            } else if kind.starts_with("audio/") {
                apad.as_ref()
            } else {
                None
            };
            match target {
                Some(t) if !t.is_linked() => {
                    let _ = pad.link(t);
                }
                // A stream we don't want: into a fakesink, so it neither blocks nor errors.
                _ => {
                    let Some(pipeline) = weak.upgrade() else { return };
                    let Ok(sink) = gst::ElementFactory::make("fakesink")
                        .property("sync", false)
                        .property("async", false)
                        .build()
                    else {
                        return;
                    };
                    if pipeline.add(&sink).is_ok() {
                        let _ = sink.sync_state_with_parent();
                        if let Some(sp) = sink.static_pad("sink") {
                            let _ = pad.link(&sp);
                        }
                    }
                }
            }
        });
        let decoder = Decoder {
            pipeline,
            video: vsink,
            audio: asink,
        };
        reach(
            &decoder.pipeline,
            gst::State::Paused,
            &format!("cannot read {}", path.display()),
        )?;
        Ok(decoder)
    }

    /// Flushing, accurate seek to `start` (and `stop`, if any); waits until it's done.
    fn seek(&self, start: gst::ClockTime, stop: Option<gst::ClockTime>) -> anyhow::Result<()> {
        let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
        let stop_type = if stop.is_some() {
            gst::SeekType::Set
        } else {
            gst::SeekType::None
        };
        self.pipeline
            .seek(1.0, flags, gst::SeekType::Set, start, stop_type, stop)
            .map_err(|_| failed(&self.pipeline, "cannot seek", "the seek failed"))?;
        let (result, _, _) = self.pipeline.state(WAIT);
        result.map_err(|_| failed(&self.pipeline, "cannot seek", "the seek failed"))?;
        Ok(())
    }

    /// The next sample of `sink`; None at the end of the stream.
    fn next(&self, sink: &gst_app::AppSink) -> anyhow::Result<Option<gst::Sample>> {
        // In short waits, so an error on the bus fails at once instead of after `WAIT`.
        let started = Instant::now();
        loop {
            if let Some(s) = sink.try_pull_sample(gst::ClockTime::from_mseconds(100)) {
                return Ok(Some(s));
            }
            if sink.is_eos() {
                return Ok(None);
            }
            if let Some(e) = bus_error(&self.pipeline) {
                bail!("cannot decode: {e}");
            }
            if started.elapsed() >= Duration::from_secs(WAIT.seconds()) {
                return Err(failed(&self.pipeline, "cannot decode", "GStreamer timed out"));
            }
        }
    }

    /// Back to a fresh preroll after a failed seek, so later seeks work.
    fn recover(&self) {
        let _ = bus_error(&self.pipeline);
        if self.seek(gst::ClockTime::ZERO, None).is_ok() {
            return;
        }
        let _ = self.pipeline.set_state(gst::State::Ready);
        let _ = reach(&self.pipeline, gst::State::Paused, "cannot read the video");
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// The top-left `w`×`h` of a decoded 4-byte-per-pixel frame, rows tightly packed.
fn tight_frame(sample: &gst::Sample, w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
    let caps = sample.caps().context("a frame without caps")?;
    let info = gst_video::VideoInfo::from_caps(caps).context("a frame with bad caps")?;
    let buffer = sample.buffer().context("a frame without data")?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)
        .map_err(|_| anyhow!("cannot read a frame"))?;
    ensure!(w <= info.width() && h <= info.height(), "frame smaller than the video");
    let stride = frame.plane_stride()[0] as usize;
    let data = frame.plane_data(0).map_err(|_| anyhow!("cannot read a frame"))?;
    ensure!(
        stride >= w as usize * 4 && data.len() >= stride * (h as usize - 1) + w as usize * 4,
        "short frame buffer"
    );
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * stride..y * stride + w as usize * 4]);
    }
    Ok(out)
}

/// One decoded RGBA image per time (an accurate seek each), one Result per time; upright, so a
/// phone's portrait video comes out portrait.
pub fn frames_between(
    path: &Path,
    times_s: &[f64],
) -> anyhow::Result<Vec<anyhow::Result<image::DynamicImage>>> {
    let turn = probe(path)?.turn;
    let decoder = Decoder::open(path, gst_video::VideoFormat::Rgba, false, 1, turn)?;
    Ok(times_s
        .iter()
        .map(|&t| {
            let frame = frame_at(&decoder, t);
            if frame.is_err() {
                decoder.recover();
            }
            frame.with_context(|| format!("frame at {t:.3}s"))
        })
        .collect())
}

fn frame_at(decoder: &Decoder, t: f64) -> anyhow::Result<image::DynamicImage> {
    let at = gst::ClockTime::from_nseconds((t.max(0.0) * 1e9).round() as u64);
    decoder.seek(at, None)?;
    let sample = decoder
        .video
        .as_ref()
        .context("no video")?
        .try_pull_preroll(WAIT)
        .ok_or_else(|| anyhow!("no frame there"))?;
    let caps = sample.caps().context("a frame without caps")?;
    let info = gst_video::VideoInfo::from_caps(caps).context("a frame with bad caps")?;
    let (w, h) = (info.width(), info.height());
    let rgba = tight_frame(&sample, w, h)?;
    let img = image::RgbaImage::from_raw(w, h, rgba).context("bad frame size")?;
    Ok(image::DynamicImage::ImageRgba8(img))
}

/// Where `export_range` (and [`AudioFileWriter`]) writes before renaming onto `out`: the same
/// folder, so the rename doesn't copy.
pub(crate) fn temp_path(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".into());
    out.with_file_name(format!(".{name}.part"))
}

/// Re-encodes `trim` of `take` into `out`, frame-accurately: the frame shown at
/// `trim.start_ms` comes first, and the video ends at `trim.end_ms`. `out` ending in `.mp4`
/// is H.264 in MP4 (an error when GStreamer has no H.264 encoder we may use: see
/// `video_ext`); anything else is a WebM like the take. Its sound is `audio`'s: the take's
/// own, one sidecar's (trimmed the same), or none. Reports progress 0..=100. `out` only
/// appears when the export succeeded.
pub fn export_range(
    take: &Path,
    trim: Trim,
    audio: &ExportAudio,
    out: &Path,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    if out.is_dir() {
        bail!("{} is a folder", out.display());
    }
    let tmp = temp_path(out);
    let result = export_to(take, trim, audio, &tmp, export_is_mp4(out), progress).and_then(|()| {
        std::fs::rename(&tmp, out).with_context(|| format!("cannot write {}", out.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result?;
    progress(100);
    Ok(())
}

/// The interleaved stereo PCM of an audio sample.
fn sample_pcm(sample: &gst::Sample) -> anyhow::Result<Vec<i16>> {
    let buffer = sample.buffer().context("audio without data")?;
    let map = buffer.map_readable().map_err(|_| anyhow!("cannot read audio"))?;
    Ok(map
        .as_slice()
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect())
}

fn pts_ns(sample: &gst::Sample) -> Option<u64> {
    sample.buffer().and_then(|b| b.pts()).map(|t| t.nseconds())
}

fn export_to(
    take: &Path,
    trim: Trim,
    audio: &ExportAudio,
    tmp: &Path,
    mp4: bool,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    let info = probe(take)?;
    let start = trim.start_ms * 1_000_000;
    let end = (trim.end_ms * 1_000_000).min(info.duration_ns);
    ensure!(end > start, "nothing to export: the trim is empty");
    let span = end - start;
    let to_ms = |ns: u64| (ns.saturating_sub(start) + 500_000) / 1_000_000;
    let container = if mp4 {
        match encoder_choice(&has) {
            VideoEncoder::H264(enc) => Container::Mp4(enc, mp4_audio_encoder(&has)),
            VideoEncoder::Vp8 => bail!("GStreamer has no H.264 encoder for an MP4"),
        }
    } else {
        Container::Webm
    };
    // A phone's rotation is a tag mp4mux doesn't write (GStreamer 1.24), and WebM has none: the
    // frames are turned upright instead. A screen recording has no turn and passes as is.
    let (w, h) = turned_size(info.width, info.height, info.turn);
    // The H.264 encoders need even sizes.
    let (w, h) = (w & !1, h & !1);
    // One source muted: the other's sidecar is the sound, trimmed the same. The take's own
    // sound only when nothing is muted.
    let sidecar = match audio {
        ExportAudio::Only(p) => Some(Decoder::sound(p)?),
        ExportAudio::Take | ExportAudio::Silent => None,
    };
    let take_audio = matches!(audio, ExportAudio::Take) && info.audio;
    let has_audio = take_audio || sidecar.is_some();
    let mut writer = TakeWriter::open(tmp, w, h, info.fps, has_audio, container, true)?;
    let decoder = Decoder::open(take, gst_video::VideoFormat::Bgrx, take_audio, 4, info.turn)?;
    let video = decoder.video.as_ref().context("no video")?;
    for (d, what) in [(Some(&decoder), "the take"), (sidecar.as_ref(), "the sound")] {
        let Some(d) = d else { continue };
        d.seek(
            gst::ClockTime::from_nseconds(start),
            Some(gst::ClockTime::from_nseconds(end)),
        )?;
        if d.pipeline.set_state(gst::State::Playing).is_err() {
            return Err(failed(&d.pipeline, &format!("cannot read {what}"), "it didn't play"));
        }
    }
    // Where the sound comes from: the sidecar's decoder, or the take's.
    let sound = match &sidecar {
        Some(s) => s.audio.as_ref().map(|sink| (s, sink)),
        None => decoder.audio.as_ref().map(|sink| (&decoder, sink)),
    };
    progress(0);
    let mut reported = 0u8;
    // Audio goes in up to this far ahead of the video, so the muxer never waits on us.
    const AUDIO_AHEAD_NS: u64 = 1_000_000_000;
    let mut next_audio: Option<gst::Sample> = None;
    let mut audio_done = sound.is_none();
    let write_audio = |writer: &mut TakeWriter,
                           upto: Option<u64>,
                           next_audio: &mut Option<gst::Sample>,
                           audio_done: &mut bool|
     -> anyhow::Result<()> {
        let Some((source, sink)) = sound else {
            return Ok(());
        };
        while !*audio_done {
            if next_audio.is_none() {
                *next_audio = source.next(sink)?;
                if next_audio.is_none() {
                    *audio_done = true;
                    break;
                }
            }
            let Some(at) = next_audio.as_ref().and_then(pts_ns) else {
                *next_audio = None;
                continue;
            };
            if upto.is_some_and(|u| at > u) {
                break;
            }
            let sample = next_audio.take().unwrap();
            if at >= end {
                *audio_done = true;
                break;
            }
            let pcm = sample_pcm(&sample)?;
            let frames = (pcm.len() / 2) as u64;
            let to_frames = |ns: u64| (ns * AUDIO_RATE + 500_000_000) / 1_000_000_000;
            if at + frames * 1_000_000_000 / AUDIO_RATE <= start {
                continue;
            }
            let skip = if at < start { to_frames(start - at).min(frames) } else { 0 };
            let keep = to_frames(end - at).min(frames);
            if keep <= skip {
                continue;
            }
            writer.audio(
                to_ms(at.max(start)),
                &pcm[skip as usize * 2..keep as usize * 2],
            )?;
        }
        Ok(())
    };
    // The last frame before the start: it is on screen at the start.
    let mut carry: Option<Vec<u8>> = None;
    let mut wrote_video = false;
    while let Some(sample) = decoder.next(video)? {
        let Some(at) = pts_ns(&sample) else { continue };
        if at >= end {
            break;
        }
        write_audio(&mut writer, Some(at + AUDIO_AHEAD_NS), &mut next_audio, &mut audio_done)?;
        let frame = tight_frame(&sample, w, h)?;
        if at < start {
            carry = Some(frame);
            continue;
        }
        if !wrote_video && at > start {
            if let Some(first) = carry.take() {
                writer.video(0, &first)?;
            }
        }
        writer.video(to_ms(at), &frame)?;
        wrote_video = true;
        let pct = ((at - start) * 100 / span).min(99) as u8;
        if pct != reported {
            reported = pct;
            progress(pct);
        }
    }
    write_audio(&mut writer, None, &mut next_audio, &mut audio_done)?;
    if !wrote_video {
        let first = carry.ok_or_else(|| anyhow!("the take has no frames in this range"))?;
        writer.video(0, &first)?;
    }
    drop(decoder);
    drop(sidecar);
    writer.finish(to_ms(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;

    #[test]
    fn link_is_left_alone_when_right() {
        assert!(!link_needs_update(Some("/usr/lib/a"), "/usr/lib/a"));
        assert!(link_needs_update(Some("/old"), "/usr/lib/a"));
        assert!(link_needs_update(None, "/usr/lib/a"));
    }

    #[test]
    fn private_dir_must_be_ours_and_0700() {
        assert!(dir_is_private(1000, 1000, 0o40700));
        assert!(!dir_is_private(1000, 0, 0o40700));
        assert!(!dir_is_private(1000, 1000, 0o40755));
        assert!(!dir_is_private(1000, 1000, 0o41700));
    }

    #[test]
    fn export_temp_file_sits_beside_out() {
        assert_eq!(temp_path(Path::new("/a/video.webm")), Path::new("/a/.video.webm.part"));
    }

    #[test]
    fn webm_writer_has_no_h264() {
        // The take is always VP8 + Opus; the export container picks the encoders.
        assert_eq!(audio_encoder_name(Container::Webm), ("opusenc", OPUS_BITRATE));
        assert_eq!(audio_encoder_name(Container::Mp4("openh264enc", "voaacenc")), ("voaacenc", AAC_BITRATE));
        assert_eq!(audio_encoder_name(Container::Mp4("vah264enc", "opusenc")), ("opusenc", OPUS_BITRATE));
    }

    const W: u32 = 320;
    const H: u32 = 240;

    /// Frame `i` filled with grey `i * 4`, except a white band over the top 16 rows, so a
    /// flipped picture shows.
    fn frame(i: u32) -> Vec<u8> {
        let g = (i * 4) as u8;
        let mut v = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            let c = if y < 16 { 255 } else { g };
            for _ in 0..W {
                v.extend_from_slice(&[c, c, c, 255]);
            }
        }
        v
    }

    /// 2 s of a 440 Hz tone, 48 kHz stereo, in 20 ms chunks: (time in ms, samples).
    fn tone() -> Vec<(u64, Vec<i16>)> {
        (0..100u64)
            .map(|c| {
                let pcm = (0..960u64)
                    .flat_map(|n| {
                        let t = (c * 960 + n) as f64 / 48_000.0;
                        let s = ((t * 440.0 * std::f64::consts::TAU).sin() * 8000.0) as i16;
                        [s, s]
                    })
                    .collect();
                (c * 20, pcm)
            })
            .collect()
    }

    /// The 2 s test take: 60 frames at 30 fps plus the tone. Written faster than real time, so
    /// in the export's waiting mode: a recording would drop frames here.
    fn two_second_take(dir: &Path) -> PathBuf {
        let path = dir.join("take.webm");
        let mut w = TakeWriter::open(&path, W, H, 30, true, Container::Webm, true).unwrap();
        let mut audio = tone().into_iter().peekable();
        for i in 0..60u32 {
            let t = i as u64 * 1000 / 30;
            while let Some((at, _)) = audio.peek() {
                if *at > t {
                    break;
                }
                let (at, pcm) = audio.next().unwrap();
                w.audio(at, &pcm).unwrap();
            }
            w.video(t, &frame(i)).unwrap();
        }
        for (at, pcm) in audio {
            w.audio(at, &pcm).unwrap();
        }
        assert_eq!(w.dropped_frames(), 0);
        w.finish(2000).unwrap();
        path
    }

    fn centre_grey(img: &image::DynamicImage) -> u8 {
        let rgb = img.to_rgb8();
        rgb.get_pixel(img.width() / 2, img.height() / 2).0[1]
    }

    fn top_grey(img: &image::DynamicImage) -> u8 {
        let rgb = img.to_rgb8();
        rgb.get_pixel(img.width() / 2, 4).0[1]
    }

    fn near(actual: u8, expected: u32) -> bool {
        (actual as i32 - expected as i32).abs() <= 8
    }

    fn has_audio(path: &Path) -> bool {
        probe(path).unwrap().audio
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_writer_makes_a_playable_webm() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_second_take(dir.path());
        let d = duration_secs(&path).unwrap();
        assert!((d - 2.0).abs() <= 0.1, "{d}");
        assert!(has_audio(&path));
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_frames_between_finds_exact_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_second_take(dir.path());
        let frames = frames_between(&path, &[0.5, 1.0, 1.9]).unwrap();
        assert_eq!(frames.len(), 3);
        for (f, i) in frames.into_iter().zip([15u32, 30, 57]) {
            let f = f.unwrap();
            assert_eq!((f.width(), f.height()), (W, H));
            let g = centre_grey(&f);
            assert!(near(g, i * 4), "frame {i}: grey {g}");
            assert!(top_grey(&f) > 230, "frame {i} is upside down");
        }
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc and webmmux"]
    fn lx_still_stretch_keeps_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("still.webm");
        let mut w = TakeWriter::create(&path, W, H, 30, false).unwrap();
        w.video(0, &frame(10)).unwrap();
        w.video(100, &frame(20)).unwrap();
        w.finish(3000).unwrap();
        let d = duration_secs(&path).unwrap();
        assert!((d - 3.0).abs() <= 0.1, "{d}");
        let frames = frames_between(&path, &[2.5]).unwrap();
        let f = frames.into_iter().next().unwrap().unwrap();
        assert!(near(centre_grey(&f), 80), "grey {}", centre_grey(&f));
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_export_range_cuts_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join(format!("out.{}", video_ext()));
        let seen = RefCell::new(Vec::new());
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        export_range(&take, trim, &ExportAudio::Take, &out, &|p| seen.borrow_mut().push(p)).unwrap();
        let d = duration_secs(&out).unwrap();
        assert!((d - 1.0).abs() <= 0.07, "{d}");
        let first = frames_between(&out, &[0.0]).unwrap();
        let first = first.into_iter().next().unwrap().unwrap();
        let g = centre_grey(&first);
        assert!(near(g, 15 * 4), "first frame grey {g}");
        assert!(top_grey(&first) > 230, "export is upside down");
        let seen = seen.into_inner();
        assert!(!seen.is_empty());
        assert_eq!(seen.last(), Some(&100));
        assert!(has_audio(&out));
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[test]
    #[ignore = "needs a stock Ubuntu (no H.264 encoder) with GStreamer's VP8 and Opus"]
    fn lx_export_without_h264_is_webm() {
        if video_ext() != "webm" {
            eprintln!("skipped: GStreamer has an H.264 encoder here, so exports are MP4");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join("video.webm");
        let trim = Trim {
            start_ms: 0,
            end_ms: 2000,
        };
        export_range(&take, trim, &ExportAudio::Take, &out, &|_| {}).unwrap();
        let d = duration_secs(&out).unwrap();
        assert!((d - 2.0).abs() <= 0.1, "{d}");
        let f = frames_between(&out, &[1.0]).unwrap();
        let f = f.into_iter().next().unwrap().unwrap();
        assert!(near(centre_grey(&f), 30 * 4), "grey {}", centre_grey(&f));
        // An MP4 can't be made here, and says so.
        let mp4 = dir.path().join("video.mp4");
        let err = export_range(&take, trim, &ExportAudio::Take, &mp4, &|_| {}).unwrap_err();
        assert!(err.to_string().contains("H.264"), "{err:#}");
        assert!(!mp4.exists());
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_frames_between_survives_a_bad_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_second_take(dir.path());
        let frames = frames_between(&path, &[5.0, 1.0]).unwrap();
        assert!(frames[0].is_err());
        let f = frames[1].as_ref().unwrap();
        assert!(near(centre_grey(f), 30 * 4), "grey {}", centre_grey(f));
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc and webmmux"]
    fn lx_take_writer_drops_frames_it_cant_encode() {
        // The largest take (4096×2304, ~37.7 MB a frame), fed faster than VP8 encodes it.
        let (w, h) = (4096u32, 2304u32);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.webm");
        let mut wr = TakeWriter::create(&path, w, h, 30, false).unwrap();
        for i in 0..45u64 {
            let g = (i * 5) as u8;
            wr.video(i * 1000 / 30, &vec![g; (w * h * 4) as usize]).unwrap();
            assert!(
                wr.video.current_level_bytes() <= 4 * (w * h * 4) as u64,
                "the queue grew to {} bytes",
                wr.video.current_level_bytes()
            );
        }
        let dropped = wr.dropped_frames();
        wr.finish(1500).unwrap();
        eprintln!("dropped {dropped} of 45 frames");
        assert!(dropped > 0);
        let d = duration_secs(&path).unwrap();
        assert!((d - 1.5).abs() <= 0.1, "{d}");
    }

    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_export_to_a_blocked_path_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join("out.webm");
        std::fs::create_dir(&out).unwrap();
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        assert!(export_range(&take, trim, &ExportAudio::Take, &out, &|_| {}).is_err());
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["out.webm", "take.webm"]);
    }

    /// The file names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A sidecar `<name>.webm` in `dir`: the 2 s tone, or 2 s of silence.
    fn sidecar(dir: &Path, name: &str, tone_on: bool) -> PathBuf {
        let path = dir.join(format!("{name}.webm"));
        let mut w = AudioFileWriter::create(&path).unwrap();
        if tone_on {
            for (at, pcm) in tone() {
                w.write(at, &pcm).unwrap();
            }
        }
        // Silence up to the end when nothing was written.
        w.finish(2000).unwrap();
        path
    }

    /// How many audio streams `path` has.
    fn audio_streams(path: &Path) -> usize {
        init().unwrap();
        gst_pbutils::Discoverer::new(WAIT)
            .unwrap()
            .discover_uri(&uri(path).unwrap())
            .unwrap()
            .audio_streams()
            .len()
    }

    /// The sound of `path`, decoded to 48 kHz stereo 16-bit PCM.
    fn decoded_audio(path: &Path) -> Vec<i16> {
        let d = Decoder::sound(path).unwrap();
        assert!(d.pipeline.set_state(gst::State::Playing).is_ok());
        let sink = d.audio.as_ref().unwrap();
        let mut pcm = Vec::new();
        while let Some(s) = d.next(sink).unwrap() {
            pcm.extend(sample_pcm(&s).unwrap());
        }
        pcm
    }

    /// The RMS level of `pcm` in dBFS.
    fn rms_dbfs(pcm: &[i16]) -> f64 {
        let sum: f64 = pcm.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
        20.0 * (sum / pcm.len().max(1) as f64).sqrt().max(1e-9).log10()
    }

    #[test]
    #[ignore = "needs GStreamer's opusenc and webmmux"]
    fn lx_audio_file_writer_lasts_the_take_and_leaves_no_part() {
        let dir = tempfile::tempdir().unwrap();
        // A source never heard: silence as long as the take.
        let silent = sidecar(dir.path(), "computer", false);
        let secs = decoded_audio(&silent).len() as f64 / 2.0 / 48_000.0;
        assert!((secs - 2.0).abs() <= 0.06, "{secs} s");
        let mic = sidecar(dir.path(), "mic", true);
        assert!(rms_dbfs(&decoded_audio(&mic)) > -30.0);
        assert_eq!(names(dir.path()), ["computer.webm", "mic.webm"]);
        // Dropped unfinished (a discarded take): nothing is left of it.
        let dir = tempfile::tempdir().unwrap();
        let mut w = AudioFileWriter::create(&dir.path().join("mic.webm")).unwrap();
        w.write(0, &tone()[0].1).unwrap();
        assert_eq!(names(dir.path()), [".mic.webm.part"]);
        drop(w);
        assert!(names(dir.path()).is_empty(), "{:?}", names(dir.path()));
    }

    /// One source muted: the export's only sound is the other's sidecar, trimmed as the video.
    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_export_only_uses_the_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        let computer = sidecar(dir.path(), "computer", false);
        let out = dir.path().join(format!("out.{}", video_ext()));
        export_range(&take, trim, &ExportAudio::Only(computer), &out, &|_| {}).unwrap();
        let d = duration_secs(&out).unwrap();
        assert!((d - 1.0).abs() <= 0.07, "{d}");
        assert_eq!(audio_streams(&out), 1);
        let pcm = decoded_audio(&out);
        let secs = pcm.len() as f64 / 2.0 / 48_000.0;
        assert!((secs - 1.0).abs() <= 0.07, "{secs} s of sound");
        let db = rms_dbfs(&pcm);
        assert!(db < -50.0, "the take's tone is in the export: {db:.1} dBFS");

        // The tone's sidecar: it is what plays.
        let mic = sidecar(dir.path(), "mic", true);
        let out_mic = dir.path().join(format!("out-mic.{}", video_ext()));
        export_range(&take, trim, &ExportAudio::Only(mic), &out_mic, &|_| {}).unwrap();
        assert_eq!(audio_streams(&out_mic), 1);
        let db = rms_dbfs(&decoded_audio(&out_mic));
        assert!(db > -30.0, "the sidecar's tone is missing: {db:.1} dBFS");
        let ext = video_ext();
        assert_eq!(
            names(dir.path()),
            [
                "computer.webm".to_string(),
                "mic.webm".into(),
                format!("out-mic.{ext}"),
                format!("out.{ext}"),
                "take.webm".into(),
            ]
        );
    }

    /// Both sources muted: the export has no sound track.
    #[test]
    #[ignore = "needs GStreamer's vp8enc, opusenc and webmmux"]
    fn lx_export_silent_has_no_audio_track() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join(format!("out.{}", video_ext()));
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        export_range(&take, trim, &ExportAudio::Silent, &out, &|_| {}).unwrap();
        let d = duration_secs(&out).unwrap();
        assert!((d - 1.0).abs() <= 0.07, "{d}");
        assert!(!has_audio(&out));
        assert_eq!(audio_streams(&out), 0);
        let first = frames_between(&out, &[0.0]).unwrap();
        let g = centre_grey(&first.into_iter().next().unwrap().unwrap());
        assert!(near(g, 15 * 4), "first frame grey {g}");
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// The mean difference per channel of two same-sized pictures, 0..=255.
    fn mean_difference(a: &image::DynamicImage, b: &image::DynamicImage) -> f64 {
        let (a, b) = (a.to_rgb8(), b.to_rgb8());
        let sum: u64 = a
            .as_raw()
            .iter()
            .zip(b.as_raw())
            .map(|(&x, &y)| (x as i32 - y as i32).unsigned_abs() as u64)
            .sum();
        sum as f64 / a.as_raw().len() as f64
    }

    // A phone's video is stored as landscape frames plus a rotation; the export must show the
    // same picture the editor showed, the right way up.
    #[test]
    #[ignore = "needs GStreamer's H.264 decoder, and an H.264 encoder or VP8"]
    fn lx_export_keeps_a_phone_video_upright() {
        for (name, shown) in [
            ("portrait-90.mov", (360, 640)),
            ("portrait-270.mov", (360, 640)),
            ("upside-down.mov", (640, 360)),
        ] {
            let take = fixture(name);
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join(format!("out.{}", video_ext()));
            let trim = Trim {
                start_ms: 500,
                end_ms: 2500,
            };
            export_range(&take, trim, &ExportAudio::Take, &out, &|_| {}).unwrap();
            let before = frames_between(&take, &[1.5]).unwrap();
            let before = before.into_iter().next().unwrap().unwrap();
            assert_eq!(
                (before.width(), before.height()),
                shown,
                "{name}: the fixture itself"
            );
            let after = frames_between(&out, &[1.0]).unwrap();
            let after = after.into_iter().next().unwrap().unwrap();
            assert_eq!((after.width(), after.height()), shown, "{name}: exported");
            let d = mean_difference(&before, &after);
            assert!(
                d < 12.0,
                "{name}: the export shows another picture ({d:.1})"
            );
        }
    }

    #[test]
    #[ignore]
    fn lx_gst_finds_the_recording_elements() {
        init().unwrap();
        for e in [
            "pipewiresrc", "vp8enc", "opusenc", "webmmux", "vp8dec", "matroskademux", "pulsesrc",
            "appsrc", "appsink", "videocrop",
        ] {
            assert!(has(e), "missing element {e}");
        }
    }
}
