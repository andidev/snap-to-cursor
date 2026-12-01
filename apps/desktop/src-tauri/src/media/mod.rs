//! Turns phone captures into what an agent can consume: downscaled JPEGs and
//! evenly spread video stills. Platform decoding sits behind [`MediaBackend`].

use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::DynamicImage;

use crate::config::IMAGE_LONG_EDGE;

#[cfg(target_os = "macos")]
pub mod macos;

const JPEG_QUALITY: u8 = 85;

/// Platform media decoding (macOS now, Windows later).
pub trait MediaBackend: Send + Sync {
    /// Decodes a still image (JPEG, HEIC, PNG, ...), applying its EXIF orientation.
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage>;
    /// `n` stills spread evenly over the whole video, at `(i + 0.5) * duration / n`.
    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>>;
    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64>;
}

/// JPEG (quality 85) with the long edge at most `IMAGE_LONG_EDGE`; never upscales.
pub fn to_agent_jpeg(img: &DynamicImage) -> Vec<u8> {
    let scaled;
    let img = if img.width().max(img.height()) > IMAGE_LONG_EDGE {
        // `resize` keeps the aspect ratio and fits within the box.
        scaled = img.resize(IMAGE_LONG_EDGE, IMAGE_LONG_EDGE, FilterType::Triangle);
        &scaled
    } else {
        img
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&img.to_rgb8())
        .expect("JPEG encoding into a Vec cannot fail");
    out
}
