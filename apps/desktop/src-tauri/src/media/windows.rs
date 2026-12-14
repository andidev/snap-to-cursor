//! Windows backend: WIC for stills (HEIC with Microsoft's HEIF extension), Media Foundation
//! for video. No bundled codecs: what Windows can't read gets an error that says which
//! extension is missing.
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::cell::Cell;
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{anyhow, bail, Context};
use image::{DynamicImage, RgbImage};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Video, MFStartup, MFVideoFormat_RGB32, MFSTARTUP_FULL, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_ROTATION, MF_PD_DURATION,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToUInt16, PropVariantToUInt64, PROPVARIANT,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VT_I8;

use super::{orient, MediaBackend, MissingCodec};
use crate::platform::Com;

/// `WINCODEC_ERR_COMPONENTNOTFOUND`: no WIC decoder for the file.
const WIC_NO_DECODER: i32 = 0x88982F50_u32 as i32;
/// `WINCODEC_ERR_COMPONENTINITIALIZEFAILURE`: a decoder is registered but can't start, as the
/// HEIF component does on Windows Server without the HEVC decoder.
const WIC_DECODER_FAILED: i32 = 0x88982F8B_u32 as i32;
/// `MF_E_UNSUPPORTED_BYTESTREAM_TYPE` / `MF_E_TOPO_CODEC_NOT_FOUND` /
/// `MF_E_INVALIDMEDIATYPE`: Media Foundation can't decode the video.
const MF_NO_DECODER: [i32; 3] = [
    0xC00D36C4_u32 as i32,
    0xC00D5212_u32 as i32,
    0xC00D36B4_u32 as i32,
];

/// HEIC needs both: the HEIF container (free) and the HEVC decoder (often preinstalled by the
/// PC maker, otherwise a paid Store app).
pub const NO_HEIC: &str = "Windows can't read HEIC photos without the HEIF Image Extensions and \
    HEVC Video Extensions from the Microsoft Store";
pub const NO_HEVC: &str = "Windows can't read this video without the HEVC Video Extensions \
    from the Microsoft Store";

pub struct WinMedia;

fn wic() -> anyhow::Result<IWICImagingFactory> {
    // SAFETY: COM is initialised on this thread by the caller.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .context("WIC is unavailable")
}

/// WIC has no decoder for the file, or (HEIC) the HEVC decoder it needs is missing.
fn missing_codec(e: &windows::core::Error) -> bool {
    let code = e.code().0;
    code == WIC_NO_DECODER || code == WIC_DECODER_FAILED || MF_NO_DECODER.contains(&code)
}

fn is_heif(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("heic") || e.eq_ignore_ascii_case("heif"))
}

impl MediaBackend for WinMedia {
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage> {
        let _com = Com::init()?;
        let factory = wic()?;
        let name = HSTRING::from(path.as_os_str());
        // SAFETY: COM objects are used while `_com` holds COM on this thread; `buf` is sized
        // for `stride * height` bytes before CopyPixels fills it.
        unsafe {
            let decoder = match factory.CreateDecoderFromFilename(
                &name,
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            ) {
                Ok(d) => d,
                Err(e) if missing_codec(&e) && is_heif(path) => {
                    return Err(MissingCodec(NO_HEIC.into()).into())
                }
                Err(e) => {
                    return Err(anyhow!(e))
                        .with_context(|| format!("cannot open image {}", path.display()))
                }
            };
            let frame = decoder.GetFrame(0).context("image has no frame")?;
            let orientation = frame
                .GetMetadataQueryReader()
                .ok()
                .and_then(|q| {
                    let mut v = PROPVARIANT::default();
                    q.GetMetadataByName(&HSTRING::from("System.Photo.Orientation"), &mut v)
                        .ok()?;
                    let o = PropVariantToUInt16(&v).ok();
                    let _ = PropVariantClear(&mut v);
                    o
                })
                .unwrap_or(1);
            let converter = factory.CreateFormatConverter()?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat24bppRGB,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .with_context(|| format!("cannot decode image {}", path.display()))?;
            let (mut w, mut h) = (0u32, 0u32);
            converter.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 {
                bail!("empty image");
            }
            let stride = w * 3;
            let mut buf = vec![0u8; (stride * h) as usize];
            match converter.CopyPixels(std::ptr::null(), stride, &mut buf) {
                Ok(()) => {}
                Err(e) if missing_codec(&e) && is_heif(path) => {
                    return Err(MissingCodec(NO_HEIC.into()).into())
                }
                Err(e) => {
                    return Err(anyhow!(e))
                        .with_context(|| format!("cannot decode image {}", path.display()))
                }
            }
            let img = RgbImage::from_raw(w, h, buf).ok_or_else(|| anyhow!("bad pixel buffer"))?;
            Ok(orient(DynamicImage::ImageRgb8(img), orientation))
        }
    }

    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        let _com = Com::init()?;
        let video = Video::open(path)?;
        let duration = video.duration_secs()?;
        (0..n)
            .map(|i| {
                let t = (i as f64 + 0.5) * duration / n as f64;
                video
                    .frame_at(t)
                    .with_context(|| format!("frame at {t:.2}s"))
            })
            .collect()
    }

    fn frames_between(
        &self,
        path: &Path,
        times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        let _com = Com::init()?;
        let video = Video::open(path)?;
        Ok(times_s
            .iter()
            .map(|&t| {
                video
                    .frame_at(t)
                    .with_context(|| format!("frame at {t:.3}s"))
            })
            .collect())
    }

    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64> {
        let _com = Com::init()?;
        Video::open(path)?.duration_secs()
    }

    fn video_rotation(&self, path: &Path) -> Option<u32> {
        let _com = Com::init().ok()?;
        Video::open(path).ok().map(|v| v.rotation)
    }
}

pub(crate) fn mf_started() -> anyhow::Result<()> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        // SAFETY: MFStartup once per process; never shut down, as the app runs until it exits.
        .get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| anyhow!("Media Foundation is unavailable: {e}"))
}

struct Video {
    reader: IMFSourceReader,
    width: u32,
    height: u32,
    /// Bytes per row of the decoded RGB32 frames; negative when rows are stored bottom-up.
    stride: Cell<i32>,
    /// Clockwise rotation to apply for display (the phone's track transform).
    rotation: u32,
}

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

impl Video {
    fn open(path: &Path) -> anyhow::Result<Video> {
        mf_started()?;
        let url = HSTRING::from(path.as_os_str());
        // SAFETY: Media Foundation objects are used on this thread while COM is held.
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(|| anyhow!("no attributes"))?;
            // Lets the reader convert whatever the decoder gives (NV12, YUY2) to RGB32.
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), &attrs)
                .map_err(|e| no_decoder(e, path))?;
            let native = reader
                .GetNativeMediaType(STREAM, 0)
                .map_err(|e| no_decoder(e, path))?;
            let rotation = native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader
                .SetCurrentMediaType(STREAM, None, &wanted)
                .map_err(|e| no_decoder(e, path))?;
            let current = reader.GetCurrentMediaType(STREAM)?;
            let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            Ok(Video {
                reader,
                width,
                height,
                stride: Cell::new(rgb32_stride(&current)),
                rotation,
            })
        }
    }

    fn duration_secs(&self) -> anyhow::Result<f64> {
        // SAFETY: a presentation attribute of a live reader.
        let hns = unsafe {
            let mut v = self
                .reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .context("video has no duration")?;
            let hns = PropVariantToUInt64(&v).context("video has no duration");
            let _ = PropVariantClear(&mut v);
            hns?
        };
        let secs = hns as f64 / 10_000_000.0;
        if !secs.is_finite() || secs <= 0.0 {
            bail!("video has no duration (unreadable or not a video)");
        }
        Ok(secs)
    }

    /// The first frame at or after `secs`. Seeking lands on the keyframe before it, so
    /// frames are read forward until the time is reached.
    fn frame_at(&self, secs: f64) -> anyhow::Result<DynamicImage> {
        let target = (secs * 10_000_000.0) as i64;
        // SAFETY: as in `open`; the buffer is unlocked before it is dropped.
        unsafe {
            let mut at = PROPVARIANT::default();
            (*at.Anonymous.Anonymous).vt = VT_I8;
            (*at.Anonymous.Anonymous).Anonymous.hVal = target;
            self.reader
                .SetCurrentPosition(&windows::core::GUID::zeroed(), &at)?;
            let mut last = None;
            loop {
                let mut flags = 0u32;
                let mut stamp = 0i64;
                let mut sample = None;
                self.reader.ReadSample(
                    STREAM,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut stamp),
                    Some(&mut sample),
                )?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
                // The decoder pads some sizes (938 × 618 decodes into 944 × 624 rows) and
                // says so only with the first sample; the picture stays the top-left part.
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    let current = self.reader.GetCurrentMediaType(STREAM)?;
                    self.stride.set(rgb32_stride(&current));
                }
                let Some(sample) = sample else { continue };
                last = Some(sample);
                if stamp >= target {
                    break;
                }
            }
            let sample = last.ok_or_else(|| anyhow!("no frame"))?;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            buffer.Lock(&mut ptr, None, Some(&mut len))?;
            let bytes = std::slice::from_raw_parts(ptr, len as usize);
            let img = bgrx_to_rgb(bytes, self.width, self.height, self.stride.get());
            let _ = buffer.Unlock();
            let img = img?;
            Ok(rotate(DynamicImage::ImageRgb8(img), self.rotation))
        }
    }
}

fn no_decoder(e: windows::core::Error, path: &Path) -> anyhow::Error {
    if MF_NO_DECODER.contains(&e.code().0) {
        MissingCodec(NO_HEVC.into()).into()
    } else {
        anyhow!(e).context(format!("cannot open video {}", path.display()))
    }
}

/// Bytes per row of an RGB32 type: its default stride, else four per pixel of its width.
fn rgb32_stride(t: &IMFMediaType) -> i32 {
    // SAFETY: attributes of a live media type.
    unsafe {
        t.GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or_else(|_| (t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0) >> 32) as i32 * 4)
    }
}

/// RGB32 (B, G, R, X per pixel) rows to RGB; a negative stride means bottom-up rows.
fn bgrx_to_rgb(bytes: &[u8], w: u32, h: u32, stride: i32) -> anyhow::Result<RgbImage> {
    let row = stride.unsigned_abs() as usize;
    anyhow::ensure!(row >= w as usize * 4, "bad frame stride");
    anyhow::ensure!(bytes.len() >= row * h as usize, "short frame buffer");
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h as usize {
        let src_y = if stride < 0 { h as usize - 1 - y } else { y };
        let line = &bytes[src_y * row..src_y * row + w as usize * 4];
        for px in line.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
    }
    RgbImage::from_raw(w, h, out).ok_or_else(|| anyhow!("bad frame size"))
}

/// Rotate clockwise by `degrees` (0, 90, 180 or 270).
fn rotate(img: DynamicImage, degrees: u32) -> DynamicImage {
    match degrees % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_up_frames_are_flipped() {
        // 1×2: stored bottom row first (blue), then top (red), BGRX.
        let bytes = [255, 0, 0, 0, 0, 0, 255, 0];
        let img = bgrx_to_rgb(&bytes, 1, 2, -4).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(img.get_pixel(0, 1).0, [0, 0, 255]);
        let img = bgrx_to_rgb(&bytes, 1, 2, 4).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 255]);
    }

    #[test]
    fn a_decoder_that_cannot_start_counts_as_missing() {
        for code in [WIC_NO_DECODER, WIC_DECODER_FAILED, MF_NO_DECODER[1]] {
            let e = windows::core::Error::from(windows::core::HRESULT(code));
            assert!(missing_codec(&e), "{code:#x}");
        }
        let other = windows::core::Error::from(windows::core::HRESULT(0x80070005_u32 as i32));
        assert!(!missing_codec(&other));
    }

    #[test]
    fn heif_extensions_are_recognised() {
        assert!(is_heif(Path::new("a.HEIC")));
        assert!(!is_heif(Path::new("a.jpg")));
    }
}
