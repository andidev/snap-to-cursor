//! Turns phone captures into what an agent can consume: downscaled JPEGs and
//! evenly spread video stills. Platform decoding sits behind [`MediaBackend`].

use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::DynamicImage;

use crate::config::IMAGE_LONG_EDGE;

pub mod cli_args;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

/// This OS's media backend.
#[cfg(target_os = "linux")]
pub use linux::LinuxMedia as PlatformMedia;
#[cfg(target_os = "macos")]
pub use macos::MacMedia as PlatformMedia;
#[cfg(target_os = "windows")]
pub use windows::WinMedia as PlatformMedia;

const JPEG_QUALITY: u8 = 85;

/// The OS lacks the codec for a capture (Windows without the HEIF or HEVC extensions). The
/// capture itself is fine: it is pasted or saved as a file, and the text says what to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingCodec(pub String);

impl std::fmt::Display for MissingCodec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MissingCodec {}

/// Platform media decoding (macOS and Windows).
pub trait MediaBackend: Send + Sync {
    /// Decodes a still image (JPEG, HEIC, PNG, ...), applying its EXIF orientation. A backend
    /// may return it already shrunk to `IMAGE_LONG_EDGE` (macOS does); never larger than the
    /// image itself.
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage>;
    /// `n` stills spread evenly over the whole video, at `(i + 0.5) * duration / n`.
    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>>;
    /// Full-resolution stills at exactly these times (seconds), in order. The outer error means the
    /// file could not be opened; otherwise one result per time, same order and length.
    fn frames_between(
        &self,
        path: &Path,
        times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>>;
    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64>;
    /// The clockwise turn (degrees) a video asks for on display, such as a portrait phone video's
    /// 90. `None`: unreadable, or this backend can't tell.
    fn video_rotation(&self, _path: &Path) -> Option<u32> {
        None
    }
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

/// Applies an EXIF orientation (1–8) so the image displays upright. Other values leave it as is.
pub fn orient(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, Rgb, RgbImage};

    /// 2×1: left red, right blue.
    fn strip() -> DynamicImage {
        let mut img = RgbImage::new(2, 1);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 0, 255]));
        DynamicImage::ImageRgb8(img)
    }

    #[test]
    fn orientation_6_turns_clockwise() {
        // Stored left (red) ends up on top, as the macOS backend's fixture expects.
        let img = orient(strip(), 6);
        assert_eq!(img.dimensions(), (1, 2));
        assert_eq!(img.get_pixel(0, 0).0[..3], [255, 0, 0]);
    }

    #[test]
    fn orientation_8_turns_counter_clockwise_and_1_keeps() {
        let img = orient(strip(), 8);
        assert_eq!(img.get_pixel(0, 0).0[..3], [0, 0, 255]);
        assert_eq!(orient(strip(), 1).dimensions(), (2, 1));
        assert_eq!(orient(strip(), 0).dimensions(), (2, 1));
    }

    #[test]
    fn mirrored_orientations_flip() {
        assert_eq!(orient(strip(), 2).get_pixel(0, 0).0[..3], [0, 0, 255]);
        assert_eq!(orient(strip(), 3).get_pixel(0, 0).0[..3], [0, 0, 255]);
    }
}
