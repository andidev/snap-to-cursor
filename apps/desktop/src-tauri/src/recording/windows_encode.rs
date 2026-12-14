//! The Windows recorder's Media Foundation side: the take writer (H.264 + AAC in MP4) and the
//! frame-accurate trimmed export (decode and re-encode).
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Context};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Media::MediaFoundation::{
    eAVEncH264VProfile_High, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample,
    IMFSinkWriter, IMFSourceReader, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video,
    MFTranscodeContainerType_MPEG4, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO,
    MF_MT_SUBTYPE, MF_MT_VIDEO_ROTATION, MF_PD_DURATION, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SINK_WRITER_D3D_MANAGER, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ANY_STREAM,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_TRANSCODE_CONTAINERTYPE,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToUInt64, PROPVARIANT,
};
use windows::Win32::System::Variant::VT_I8;

use crate::media::windows::mf_started;
use crate::platform::Com;
use crate::recording::model::Trim;

const VIDEO_BITRATE: u32 = 6_000_000;
const AUDIO_RATE: u32 = 48_000;
const AUDIO_CHANNELS: u32 = 2;
/// 160 kbit/s.
const AUDIO_BYTES_PER_SEC: u32 = 20_000;
/// Media Foundation time units (100 ns) per ms.
const HNS_PER_MS: i64 = 10_000;
/// The length of the closing copy of the last frame that `finish` writes at the end time.
const CLOSING_FRAME_HNS: i64 = HNS_PER_MS;

/// Writes the take: H.264 video from BGRA frames, and optionally AAC audio from 16-bit PCM,
/// into an MP4.
pub struct TakeWriter {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    frame_len: usize,
    nominal_hns: i64,
    /// The last frame and its time in ms, written once the next frame (or the end) gives its
    /// duration.
    pending: Option<(u64, IMFMediaBuffer)>,
    // Last, so COM outlives the Media Foundation objects above.
    _com: Com,
}

fn pack(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | lo as u64
}

fn media_type(
    major: &windows::core::GUID,
    sub: &windows::core::GUID,
) -> anyhow::Result<IMFMediaType> {
    // SAFETY: a new media type, only used on this thread.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        Ok(t)
    }
}

fn audio_type(sub: &windows::core::GUID) -> anyhow::Result<IMFMediaType> {
    let t = media_type(&MFMediaType_Audio, sub)?;
    // SAFETY: as in `media_type`.
    unsafe {
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
    }
    Ok(t)
}

fn pcm_type() -> anyhow::Result<IMFMediaType> {
    let t = audio_type(&MFAudioFormat_PCM)?;
    // SAFETY: as in `media_type`.
    unsafe {
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, AUDIO_CHANNELS * 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_RATE * AUDIO_CHANNELS * 2)?;
    }
    Ok(t)
}

/// A D3D11 device manager for the take writer: a hardware device with video support,
/// multithread-protected as Media Foundation needs.
fn d3d_manager() -> anyhow::Result<IMFDXGIDeviceManager> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    };
    // SAFETY: plain object creation with out-parameters.
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(|| anyhow!("no D3D11 device"))?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let mut token = 0u32;
        let mut manager = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| anyhow!("no device manager"))?;
        manager.ResetDevice(&device, token)?;
        Ok(manager)
    }
}

/// A memory buffer holding `bytes`.
fn buffer_of(bytes: &[u8]) -> anyhow::Result<IMFMediaBuffer> {
    // SAFETY: the buffer is allocated with room for `bytes` and unlocked after the copy.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut ptr = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        Ok(buffer)
    }
}

impl TakeWriter {
    /// H.264 (6 Mbit/s, High profile) from RGB32 input at `fps` nominal; with `audio`, AAC
    /// 48 kHz stereo 160 kbit/s from 16-bit PCM. Hardware encoders are allowed.
    pub fn create(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio: bool,
    ) -> anyhow::Result<TakeWriter> {
        TakeWriter::create_turned(path, width, height, fps, audio, 0)
    }

    /// As `create`, with the video marked to show turned by `rotation` degrees (0, 90, 180 or
    /// 270, as Media Foundation's `MF_MT_VIDEO_ROTATION` reads it): the frames stay as given and
    /// players turn them, as a phone's video is stored. 0 writes no mark.
    fn create_turned(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio: bool,
        rotation: u32,
    ) -> anyhow::Result<TakeWriter> {
        ensure!(
            width > 0 && height > 0 && width % 2 == 0 && height % 2 == 0,
            "the video size must be even, not {width}×{height}"
        );
        ensure!(fps > 0, "no frame rate");
        let com = Com::init()?;
        mf_started()?;
        // With a D3D11 device, Media Foundation converts RGB32 to the encoder's NV12 on the GPU;
        // without one it puts a software converter in front of even a hardware encoder, a third
        // of the recording's CPU (docs/perf/windows-recording-cpu-2026-12-07.md). Without a
        // device, or if the writer won't start with it, the take is written as before.
        let gpu = match d3d_manager() {
            Ok(m) => match TakeWriter::open(path, width, height, fps, audio, rotation, Some(&m)) {
                Ok(w) => Some(w),
                Err(e) => {
                    eprintln!("recording: writing without the GPU: {e:#}");
                    None
                }
            },
            Err(e) => {
                eprintln!("recording: no D3D11 device for the writer: {e:#}");
                None
            }
        };
        let (writer, video, audio) = match gpu {
            Some(w) => w,
            None => {
                // A failed `open` has dropped its writer already; a file it made is removed, so
                // the retry starts from nothing.
                let _ = std::fs::remove_file(path);
                TakeWriter::open(path, width, height, fps, audio, rotation, None)?
            }
        };
        Ok(TakeWriter {
            writer,
            video,
            audio,
            frame_len: (width * height * 4) as usize,
            nominal_hns: 10_000_000 / fps as i64,
            pending: None,
            _com: com,
        })
    }

    /// The sink writer, its video stream and its audio stream if any, started.
    fn open(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio: bool,
        rotation: u32,
        d3d: Option<&IMFDXGIDeviceManager>,
    ) -> anyhow::Result<(IMFSinkWriter, u32, Option<u32>)> {
        let url = HSTRING::from(path.as_os_str());
        // SAFETY: Media Foundation objects are used on this thread while COM is held (by the
        // caller).
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3)?;
            let attrs = attrs.ok_or_else(|| anyhow!("no attributes"))?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            if let Some(m) = d3d {
                attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, m)?;
            }
            let writer = MFCreateSinkWriterFromURL(PCWSTR(url.as_ptr()), None, &attrs)
                .with_context(|| format!("cannot write {}", path.display()))?;

            let out = media_type(&MFMediaType_Video, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, VIDEO_BITRATE)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            out.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            if rotation != 0 {
                // The MP4 sink writes it as the track's display matrix.
                out.SetUINT32(&MF_MT_VIDEO_ROTATION, rotation)?;
            }
            let video = writer.AddStream(&out).context("no H.264 encoder")?;
            let input = media_type(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            input.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
            input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            // Positive: rows top-down, as the frames come (RGB32 is bottom-up by default).
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
            writer
                .SetInputMediaType(video, &input, None)
                .context("the H.264 encoder can't take these frames")?;

            let audio = if audio {
                let out = audio_type(&MFAudioFormat_AAC)?;
                out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_BYTES_PER_SEC)?;
                let stream = writer.AddStream(&out).context("no AAC encoder")?;
                writer
                    .SetInputMediaType(stream, &pcm_type()?, None)
                    .context("the AAC encoder can't take this audio")?;
                Some(stream)
            } else {
                None
            };
            writer.BeginWriting().context("cannot start writing the take")?;
            Ok((writer, video, audio))
        }
    }

    /// A frame at `t_ms`, BGRA rows top-down, tightly packed (`width * 4`). It lasts until
    /// the next frame.
    pub fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()> {
        ensure!(
            bgra.len() == self.frame_len,
            "frame is {} bytes, not {}",
            bgra.len(),
            self.frame_len
        );
        let buffer = buffer_of(bgra)?;
        match self.pending.take() {
            // Not later than the waiting frame: it replaces that frame at that frame's time.
            Some((prev, _)) if t_ms <= prev => {
                self.pending = Some((prev, buffer));
                return Ok(());
            }
            Some((prev, last)) => {
                self.write_frame(prev, &last, (t_ms - prev) as i64 * HNS_PER_MS)?
            }
            None => {}
        }
        self.pending = Some((t_ms, buffer));
        Ok(())
    }

    /// 16-bit interleaved stereo PCM at 48 kHz starting at `t_ms`.
    pub fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
        let Some(stream) = self.audio else {
            bail!("this take has no audio track")
        };
        ensure!(pcm.len() % 2 == 0, "stereo audio needs an even sample count");
        if pcm.is_empty() {
            return Ok(());
        }
        // SAFETY: i16 slices are plain bytes; the sample is used on this thread.
        unsafe {
            let bytes = std::slice::from_raw_parts(pcm.as_ptr() as *const u8, pcm.len() * 2);
            let frames = (pcm.len() / 2) as i64;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer_of(bytes)?)?;
            sample.SetSampleTime(t_ms as i64 * HNS_PER_MS)?;
            sample.SetSampleDuration(frames * 10_000_000 / AUDIO_RATE as i64)?;
            self.writer
                .WriteSample(stream, &sample)
                .context("cannot write audio")?;
        }
        Ok(())
    }

    /// Ends the take at `end_ms`: the last frame lasts until then and is written once more
    /// at `end_ms`, so a still screen keeps its length. Then the file is finalised.
    pub fn finish(mut self, end_ms: u64) -> anyhow::Result<()> {
        let Some((t, last)) = self.pending.take() else {
            bail!("the take has no frames")
        };
        if end_ms > t {
            self.write_frame(t, &last, (end_ms - t) as i64 * HNS_PER_MS)?;
            self.write_frame(end_ms, &last, CLOSING_FRAME_HNS)?;
        } else {
            self.write_frame(t, &last, self.nominal_hns)?;
        }
        // SAFETY: a live sink writer.
        unsafe { self.writer.Finalize() }.context("cannot finish the take")
    }

    fn write_frame(
        &self,
        t_ms: u64,
        buffer: &IMFMediaBuffer,
        duration_hns: i64,
    ) -> anyhow::Result<()> {
        // SAFETY: the sample is used on this thread; the writer copies or keeps the buffer.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buffer)?;
            sample.SetSampleTime(t_ms as i64 * HNS_PER_MS)?;
            sample.SetSampleDuration(duration_hns)?;
            self.writer
                .WriteSample(self.video, &sample)
                .context("cannot write video")
        }
    }
}

/// Where `export_range` writes before renaming onto `out`: the same folder, so the rename
/// doesn't copy; `.mp4` last, as Media Foundation picks the container by the extension.
fn temp_path(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".into());
    out.with_file_name(format!(".{name}.part.mp4"))
}

/// Re-encodes `trim` of `take` into the MP4 `out`, frame-accurately: the frame shown at
/// `trim.start_ms` comes first, and the video ends at `trim.end_ms`. Reports progress 0..=100.
/// `out` only appears when the export succeeded.
pub fn export_range(
    take: &Path,
    trim: Trim,
    out: &Path,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    if out.is_dir() {
        bail!("{} is a folder", out.display());
    }
    let tmp = temp_path(out);
    let result = export_to(take, trim, &tmp, progress).and_then(|()| {
        std::fs::rename(&tmp, out).with_context(|| format!("cannot write {}", out.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result?;
    progress(100);
    Ok(())
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// The decoded RGB32 layout the reader delivers.
struct Layout {
    width: u32,
    height: u32,
    /// Bytes per row; negative when rows are stored bottom-up.
    stride: i32,
}

fn layout(reader: &IMFSourceReader) -> anyhow::Result<Layout> {
    // SAFETY: the current type of a live reader.
    unsafe {
        let current = reader.GetCurrentMediaType(VIDEO)?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (width, height) = ((size >> 32) as u32, size as u32);
        let stride = current
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or((width * 4) as i32);
        Ok(Layout {
            width,
            height,
            stride,
        })
    }
}

/// The top-left `w`×`h` of a decoded RGB32 frame as tightly packed top-down BGRA.
fn tight_bgra(bytes: &[u8], from: &Layout, w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
    let row = from.stride.unsigned_abs() as usize;
    ensure!(w <= from.width && h <= from.height, "frame smaller than the video");
    ensure!(row >= from.width as usize * 4, "bad frame stride");
    ensure!(bytes.len() >= row * from.height as usize, "short frame buffer");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let src_y = if from.stride < 0 {
            from.height as usize - 1 - y
        } else {
            y
        };
        out.extend_from_slice(&bytes[src_y * row..src_y * row + w as usize * 4]);
    }
    Ok(out)
}

/// The bytes of a sample, copied out.
fn sample_bytes(sample: &IMFSample) -> anyhow::Result<Vec<u8>> {
    // SAFETY: the buffer is locked while it is copied, then unlocked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        buffer.Lock(&mut ptr, None, Some(&mut len))?;
        let bytes = std::slice::from_raw_parts(ptr, len as usize).to_vec();
        let _ = buffer.Unlock();
        Ok(bytes)
    }
}

fn duration_hns(reader: &IMFSourceReader) -> anyhow::Result<i64> {
    // SAFETY: a presentation attribute of a live reader.
    unsafe {
        let mut v = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .context("the take has no duration")?;
        let hns = PropVariantToUInt64(&v).context("the take has no duration");
        let _ = PropVariantClear(&mut v);
        Ok(hns? as i64)
    }
}

/// The index of the reader's first stream of the `major` type.
fn stream_index(reader: &IMFSourceReader, major: &windows::core::GUID) -> Option<u32> {
    for i in 0.. {
        // SAFETY: native types of a live reader; the loop ends at the first missing stream.
        let t = unsafe { reader.GetNativeMediaType(i, 0) }.ok()?;
        if unsafe { t.GetGUID(&MF_MT_MAJOR_TYPE) }.ok().as_ref() == Some(major) {
            return Some(i);
        }
    }
    None
}

fn export_to(take: &Path, trim: Trim, tmp: &Path, progress: &dyn Fn(u8)) -> anyhow::Result<()> {
    let _com = Com::init()?;
    mf_started()?;
    let url = HSTRING::from(take.as_os_str());
    // SAFETY: Media Foundation objects are used on this thread while COM is held.
    let (reader, video_index, w, h, fps, rotation, has_audio) = unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| anyhow!("no attributes"))?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), &attrs)
            .with_context(|| format!("cannot open {}", take.display()))?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader
            .SetStreamSelection(VIDEO, true)
            .context("the take has no video")?;
        // `ReadSample` on any stream reports the actual index, not `VIDEO`.
        let video_index = stream_index(&reader, &MFMediaType_Video)
            .ok_or_else(|| anyhow!("the take has no video"))?;
        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
        // The H.264 encoder needs even sizes.
        let (w, h) = ((size >> 32) as u32 & !1, size as u32 & !1);
        let fps = native
            .GetUINT64(&MF_MT_FRAME_RATE)
            .ok()
            .map(|r| ((r >> 32) as f64 / (r as u32).max(1) as f64).round() as u32)
            .filter(|&f| f > 0)
            .unwrap_or(30);
        // A phone stores portrait video as landscape frames plus this; the export keeps both.
        let rotation = native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) % 360;
        let rgb32 = media_type(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(VIDEO, None, &rgb32)?;
        let has_audio = reader.SetStreamSelection(AUDIO, true).is_ok();
        if has_audio {
            reader
                .SetCurrentMediaType(AUDIO, None, &pcm_type()?)
                .context("cannot decode the take's audio")?;
        }
        (reader, video_index, w, h, fps, rotation, has_audio)
    };
    let start = trim.start_ms as i64 * HNS_PER_MS;
    let end = (trim.end_ms as i64 * HNS_PER_MS).min(duration_hns(&reader)?);
    ensure!(end > start, "nothing to export: the trim is empty");
    let span = end - start;
    let ms = |hns: i64| ((hns - start).max(0) + HNS_PER_MS / 2) as u64 / HNS_PER_MS as u64;

    let mut writer = TakeWriter::create_turned(tmp, w, h, fps, has_audio, rotation)?;
    let mut shape = layout(&reader)?;
    let frame =
        |sample: &IMFSample, shape: &Layout| tight_bgra(&sample_bytes(sample)?, shape, w, h);
    // SAFETY: as above.
    unsafe {
        let mut at = PROPVARIANT::default();
        (*at.Anonymous.Anonymous).vt = VT_I8;
        (*at.Anonymous.Anonymous).Anonymous.hVal = start;
        reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &at)?;
    }
    progress(0);
    let mut reported = 0u8;
    // The last frame before the start: it is on screen at the start.
    let mut carry: Option<Vec<u8>> = None;
    let mut wrote_video = false;
    let (mut video_done, mut audio_done) = (false, !has_audio);
    while !(video_done && audio_done) {
        let (mut stream, mut flags, mut stamp, mut sample) = (0u32, 0u32, 0i64, None);
        // SAFETY: as above.
        unsafe {
            reader.ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut stream),
                Some(&mut flags),
                Some(&mut stamp),
                Some(&mut sample),
            )
        }
        .context("cannot read the take")?;
        let is_video = stream == video_index;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if is_video {
                video_done = true;
            } else {
                audio_done = true;
            }
            continue;
        }
        if is_video && flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            shape = layout(&reader)?;
        }
        let Some(sample) = sample else { continue };
        if is_video {
            if video_done {
                continue;
            }
            if stamp >= end {
                video_done = true;
                continue;
            }
            if stamp < start {
                carry = Some(frame(&sample, &shape)?);
                continue;
            }
            if !wrote_video && stamp > start {
                if let Some(first) = carry.take() {
                    writer.video(0, &first)?;
                }
            }
            writer.video(ms(stamp), &frame(&sample, &shape)?)?;
            wrote_video = true;
            let pct = ((stamp - start) * 100 / span).clamp(0, 99) as u8;
            if pct != reported {
                reported = pct;
                progress(pct);
            }
        } else {
            if audio_done {
                continue;
            }
            let bytes = sample_bytes(&sample)?;
            let frames = (bytes.len() / 4) as i64;
            let to_hns = |n: i64| n * 10_000_000 / AUDIO_RATE as i64;
            let to_frames = |hns: i64| (hns * AUDIO_RATE as i64 + 5_000_000) / 10_000_000;
            if stamp >= end {
                audio_done = true;
                continue;
            }
            if stamp + to_hns(frames) <= start {
                continue;
            }
            let skip = if stamp < start {
                to_frames(start - stamp).min(frames)
            } else {
                0
            };
            let keep = to_frames(end - stamp).min(frames);
            if keep <= skip {
                continue;
            }
            let pcm: Vec<i16> = bytes[skip as usize * 4..keep as usize * 4]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            writer.audio(ms(stamp.max(start)), &pcm)?;
        }
    }
    if !wrote_video {
        let first = carry.ok_or_else(|| anyhow!("the take has no frames in this range"))?;
        writer.video(0, &first)?;
    }
    writer.finish(ms(end))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use image::DynamicImage;

    use super::*;
    use crate::media::windows::WinMedia;
    use crate::media::MediaBackend;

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

    /// The 2 s test take: 60 frames at 30 fps plus the tone.
    fn two_second_take(dir: &Path) -> PathBuf {
        let path = dir.join("take.mp4");
        let mut w = TakeWriter::create(&path, W, H, 30, true).unwrap();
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
        w.finish(2000).unwrap();
        path
    }

    fn centre_grey(img: &DynamicImage) -> u8 {
        let rgb = img.to_rgb8();
        rgb.get_pixel(img.width() / 2, img.height() / 2).0[1]
    }

    fn top_grey(img: &DynamicImage) -> u8 {
        let rgb = img.to_rgb8();
        rgb.get_pixel(img.width() / 2, 4).0[1]
    }

    fn near(actual: u8, expected: u32) -> bool {
        (actual as i32 - expected as i32).abs() <= 6
    }

    fn has_audio(path: &Path) -> bool {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::Media::MediaFoundation::{
            MFCreateSourceReaderFromURL, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
        };
        let _com = crate::platform::Com::init().unwrap();
        crate::media::windows::mf_started().unwrap();
        let url = HSTRING::from(path.as_os_str());
        unsafe {
            let reader = MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), None).unwrap();
            reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
                .is_ok()
        }
    }

    #[test]
    #[ignore = "needs the Media Foundation H.264 and AAC encoders"]
    fn win_writer_makes_a_playable_mp4() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_second_take(dir.path());
        let d = WinMedia.video_duration_secs(&path).unwrap();
        assert!((d - 2.0).abs() <= 0.1, "{d}");
        assert!(has_audio(&path));
    }

    #[test]
    #[ignore = "needs the Media Foundation H.264 and AAC encoders"]
    fn win_frames_between_finds_exact_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_second_take(dir.path());
        let frames = WinMedia.frames_between(&path, &[0.5, 1.0, 1.9]).unwrap();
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
    #[ignore = "needs the Media Foundation H.264 encoder"]
    fn win_still_stretch_keeps_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("still.mp4");
        let mut w = TakeWriter::create(&path, W, H, 30, false).unwrap();
        w.video(0, &frame(10)).unwrap();
        w.video(100, &frame(20)).unwrap();
        w.finish(3000).unwrap();
        let d = WinMedia.video_duration_secs(&path).unwrap();
        assert!((d - 3.0).abs() <= 0.1, "{d}");
        let frames = WinMedia.frames_between(&path, &[2.5]).unwrap();
        let f = frames.into_iter().next().unwrap().unwrap();
        assert!(near(centre_grey(&f), 80));
    }

    #[test]
    #[ignore = "needs the Media Foundation H.264 and AAC encoders"]
    fn win_export_range_cuts_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join("out.mp4");
        let seen = RefCell::new(Vec::new());
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        export_range(&take, trim, &out, &|p| seen.borrow_mut().push(p)).unwrap();
        let d = WinMedia.video_duration_secs(&out).unwrap();
        assert!((d - 1.0).abs() <= 0.07, "{d}");
        let first = WinMedia.frames_between(&out, &[0.0]).unwrap();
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

    /// A `w`×`h` take of one frame: dark, with a white band over columns 100..140 on every
    /// row, so a decoder that reads rows at the wrong stride shears the band sideways.
    fn band_take(dir: &Path, w: u32, h: u32) -> PathBuf {
        let path = dir.join("band.mp4");
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..h {
            for x in 0..w {
                let c = if (100..140).contains(&x) { 255 } else { 20 };
                v.extend_from_slice(&[c, c, c, 255]);
            }
        }
        let mut wr = TakeWriter::create(&path, w, h, 30, false).unwrap();
        wr.video(0, &v).unwrap();
        wr.finish(1000).unwrap();
        path
    }

    fn band_is_straight(img: &DynamicImage) {
        let rgb = img.to_rgb8();
        for y in [10, img.height() / 2, img.height() - 10] {
            let inside = rgb.get_pixel(120, y).0[1];
            let outside = rgb.get_pixel(300, y).0[1];
            assert!(inside > 200 && outside < 60, "row {y}: {inside} / {outside}");
        }
    }

    // A window source gives sizes like 938 × 618, whose decoded rows are padded.
    #[test]
    #[ignore = "needs the Media Foundation H.264 encoder"]
    fn win_odd_width_take_decodes_straight() {
        for (w, h) in [(938, 618), (840, 510), (2560, 1600)] {
            let dir = tempfile::tempdir().unwrap();
            let take = band_take(dir.path(), w, h);
            let f = WinMedia.frames_between(&take, &[0.5]).unwrap();
            let f = f.into_iter().next().unwrap().unwrap();
            assert_eq!((f.width(), f.height()), (w, h));
            band_is_straight(&f);
        }
        let dir = tempfile::tempdir().unwrap();
        let take = band_take(dir.path(), 938, 618);
        let out = dir.path().join("out.mp4");
        let trim = Trim {
            start_ms: 0,
            end_ms: 1000,
        };
        export_range(&take, trim, &out, &|_| {}).unwrap();
        let f = WinMedia.frames_between(&out, &[0.5]).unwrap();
        band_is_straight(&f.into_iter().next().unwrap().unwrap());
    }
    #[test]
    #[ignore = "needs the Media Foundation H.264 and AAC encoders"]
    fn win_export_to_a_blocked_path_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let take = two_second_take(dir.path());
        let out = dir.path().join("out.mp4");
        std::fs::create_dir(&out).unwrap();
        let trim = Trim {
            start_ms: 500,
            end_ms: 1500,
        };
        assert!(export_range(&take, trim, &out, &|_| {}).is_err());
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["out.mp4", "take.mp4"]);
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// The mean difference per channel of two same-sized pictures, 0..=255.
    fn mean_difference(a: &DynamicImage, b: &DynamicImage) -> f64 {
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
    #[ignore = "needs the Media Foundation H.264 encoder"]
    fn win_export_keeps_a_phone_video_upright() {
        for (name, shown) in [
            ("portrait-90.mov", (360, 640)),
            ("portrait-270.mov", (360, 640)),
            ("upside-down.mov", (640, 360)),
        ] {
            let take = fixture(name);
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("out.mp4");
            let trim = Trim {
                start_ms: 500,
                end_ms: 2500,
            };
            export_range(&take, trim, &out, &|_| {}).unwrap();
            let before = WinMedia.frames_between(&take, &[1.5]).unwrap();
            let before = before.into_iter().next().unwrap().unwrap();
            assert_eq!(
                (before.width(), before.height()),
                shown,
                "{name}: the fixture itself"
            );
            let after = WinMedia.frames_between(&out, &[1.0]).unwrap();
            let after = after.into_iter().next().unwrap().unwrap();
            assert_eq!((after.width(), after.height()), shown, "{name}: exported");
            let d = mean_difference(&before, &after);
            assert!(
                d < 12.0,
                "{name}: the export shows another picture ({d:.1})"
            );
        }
    }
}
