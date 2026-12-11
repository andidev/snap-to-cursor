//! macOS backend: ImageIO for stills (incl. HEIC), AVFoundation for video.
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::path::Path;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use block2::RcBlock;
use image::{DynamicImage, RgbImage};
use objc2_av_foundation::{AVAssetImageGenerator, AVURLAsset};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize, CFURL,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
};
use objc2_core_media::{kCMTimeZero, CMTime};
use objc2_foundation::{NSError, NSURL};
use objc2_image_io::{
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceThumbnailMaxPixelSize, CGImageSource,
};

use super::MediaBackend;
use crate::config::IMAGE_LONG_EDGE;

/// How long to wait for AVFoundation to deliver one frame.
const FRAME_TIMEOUT: Duration = Duration::from_secs(30);

pub struct MacMedia;

impl MediaBackend for MacMedia {
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage> {
        let url = CFURL::from_file_path(path).context("invalid image path")?;
        // A "thumbnail" with the transform applied is ImageIO's way of returning the image
        // already rotated per its EXIF orientation. Capped at the agent image's long edge: every
        // caller shrinks to that anyway, and ImageIO can then decode at a reduced size instead
        // of holding a full-size bitmap that a sender could declare at 40000×40000.
        let keys: [&CFString; 3] = unsafe {
            // SAFETY: ImageIO's exported constant CFStrings, valid for the process lifetime.
            [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ]
        };
        let yes = CFBoolean::new(true);
        let max_edge = CFNumber::new_i32(IMAGE_LONG_EDGE as i32);
        let values: [&CFType; 3] = [yes.as_ref(), yes.as_ref(), max_edge.as_ref()];
        let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        // SAFETY: the options dictionary has CFString keys and CFBoolean/CFNumber values, as
        // ImageIO expects.
        let image = unsafe {
            let source = CGImageSource::with_url(&url, None)
                .with_context(|| format!("cannot open image {}", path.display()))?;
            source.thumbnail_at_index(0, Some(options.as_opaque()))
        }
        .with_context(|| format!("cannot decode image {}", path.display()))?;
        cg_to_dynamic(&image)
    }

    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        let asset = open_asset(path)?;
        let duration = asset_duration_secs(&asset)?;
        let generator = exact_generator(&asset);
        (0..n)
            .map(|i| {
                let t = (i as f64 + 0.5) * duration / n as f64;
                frame_at(&generator, t).with_context(|| format!("frame at {t:.2}s"))
            })
            .collect()
    }

    fn frames_between(
        &self,
        path: &Path,
        times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        let asset = open_asset(path)?;
        // No maximumSize is set, so frames come back at the video's full pixel size.
        let generator = exact_generator(&asset);
        Ok(times_s
            .iter()
            .map(|&t| frame_at(&generator, t).with_context(|| format!("frame at {t:.3}s")))
            .collect())
    }

    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64> {
        let asset = open_asset(path)?;
        asset_duration_secs(&asset)
    }
}

/// A generator that returns the frame at exactly the asked time, upright, at full size.
fn exact_generator(asset: &AVURLAsset) -> objc2::rc::Retained<AVAssetImageGenerator> {
    // SAFETY: plain AVFoundation object construction and property setters on a
    // generator we own; kCMTimeZero is an immutable exported constant.
    unsafe {
        let g = AVAssetImageGenerator::assetImageGeneratorWithAsset(asset);
        g.setAppliesPreferredTrackTransform(true);
        // Exact times; otherwise AVFoundation may snap to the nearest keyframe.
        g.setRequestedTimeToleranceBefore(kCMTimeZero);
        g.setRequestedTimeToleranceAfter(kCMTimeZero);
        g
    }
}

fn open_asset(path: &Path) -> anyhow::Result<objc2::rc::Retained<AVURLAsset>> {
    let url = NSURL::from_file_path(path).context("invalid video path")?;
    // SAFETY: a file URL and no options; AVURLAsset opens lazily and never fails here.
    Ok(unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) })
}

fn asset_duration_secs(asset: &AVURLAsset) -> anyhow::Result<f64> {
    // SAFETY: reading a property of a live asset; CMTimeGetSeconds is a pure function.
    let secs = unsafe { asset.duration().seconds() };
    if !secs.is_finite() || secs <= 0.0 {
        bail!("video has no duration (unreadable or not a video)");
    }
    Ok(secs)
}

fn frame_at(generator: &AVAssetImageGenerator, secs: f64) -> anyhow::Result<DynamicImage> {
    let (tx, rx) = mpsc::channel::<anyhow::Result<DynamicImage>>();
    let handler = RcBlock::new(
        move |image: *mut CGImage, _actual: CMTime, error: *mut NSError| {
            let result = match NonNull::new(image) {
                // SAFETY: AVFoundation passes a valid CGImage that it keeps alive for
                // the duration of this callback; we retain it before using it.
                Some(ptr) => cg_to_dynamic(&*unsafe { CFRetained::retain(ptr) }),
                // SAFETY: on failure `error` is either null or a valid NSError.
                None => Err(match unsafe { error.as_ref() } {
                    Some(e) => anyhow!("{}", e.localizedDescription()),
                    None => anyhow!("no image generated"),
                }),
            };
            let _ = tx.send(result);
        },
    );
    // SAFETY: the handler only touches a Sender (Send + Sync), so it may run on any queue.
    unsafe {
        generator.generateCGImageAsynchronouslyForTime_completionHandler(
            CMTime::with_seconds(secs, 600),
            &handler,
        );
    }
    rx.recv_timeout(FRAME_TIMEOUT)
        .map_err(|_| anyhow!("timed out waiting for frame"))?
}

/// Draws a CGImage into an sRGB RGBX bitmap and copies it out as RGB.
fn cg_to_dynamic(image: &CGImage) -> anyhow::Result<DynamicImage> {
    let (w, h) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    if w == 0 || h == 0 {
        bail!("empty image");
    }
    let stride = w * 4;
    let mut rgbx = vec![0u8; stride * h];
    // SAFETY: kCGColorSpaceSRGB is an immutable exported constant.
    let space = CGColorSpace::with_name(Some(unsafe { objc2_core_graphics::kCGColorSpaceSRGB }))
        .context("no sRGB color space")?;
    // SAFETY: `rgbx` holds exactly `stride * h` bytes and outlives the context,
    // which is dropped at the end of this function before `rgbx` is read.
    let ctx = unsafe {
        CGBitmapContextCreate(
            rgbx.as_mut_ptr().cast(),
            w,
            h,
            8,
            stride,
            Some(&space),
            CGImageAlphaInfo::NoneSkipLast.0,
        )
    }
    .context("cannot create bitmap context")?;
    let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
    CGContext::draw_image(Some(&ctx), rect, Some(image));
    drop(ctx);
    let rgb: Vec<u8> = rgbx
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    let buf = RgbImage::from_raw(w as u32, h as u32, rgb).context("bitmap size mismatch")?;
    Ok(DynamicImage::ImageRgb8(buf))
}
