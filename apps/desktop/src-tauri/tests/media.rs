#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::path::PathBuf;

use image::{DynamicImage, GenericImageView, RgbImage};
use snaptocursor::media::to_agent_jpeg;

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn decode_jpeg(bytes: &[u8]) -> DynamicImage {
    assert_eq!(&bytes[..2], &[0xFF, 0xD8], "not a JPEG");
    image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).unwrap()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
/// Mean (r, g, b) over all pixels.
fn average_rgb(img: &DynamicImage) -> [f64; 3] {
    let rgb = img.to_rgb8();
    let mut sum = [0f64; 3];
    for p in rgb.pixels() {
        for c in 0..3 {
            sum[c] += p[c] as f64;
        }
    }
    let n = (rgb.width() * rgb.height()) as f64;
    sum.map(|s| s / n)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn assert_color(img: &DynamicImage, want: [f64; 3], what: &str) {
    let got = average_rgb(img);
    for c in 0..3 {
        assert!(
            (got[c] - want[c]).abs() < 40.0,
            "{what}: average {got:?}, want about {want:?}"
        );
    }
}

#[test]
fn small_image_not_upscaled() {
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(800, 600, image::Rgb([10, 200, 30])));
    let out = decode_jpeg(&to_agent_jpeg(&img));
    assert_eq!(out.dimensions(), (800, 600));
}

/// The same fixtures through this OS's backend: ImageIO and AVFoundation on macOS, WIC and
/// Media Foundation on Windows. (Linux has no decoder yet.)
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod platform {
    use super::*;
    use snaptocursor::media::MediaBackend;
    use snaptocursor::media::PlatformMedia as MacMedia;

    #[test]
    fn jpeg_downscaled_to_1568_long_edge() {
        let img = MacMedia.decode(&fixture("sample.jpg")).unwrap();
        assert_eq!(img.dimensions(), (4032, 3024));
        let out = decode_jpeg(&to_agent_jpeg(&img));
        assert_eq!(out.dimensions(), (1568, 1176));
    }

    #[test]
    fn heic_decodes() {
        let img = match MacMedia.decode(&fixture("sample.heic")) {
            Ok(img) => img,
            // Windows reads HEIC only with Microsoft's HEIF Image Extensions installed.
            Err(e) if cfg!(windows) && e.to_string().contains("HEIF Image Extensions") => {
                eprintln!("skipped: {e}");
                return;
            }
            Err(e) => panic!("{e:#}"),
        };
        assert_eq!(img.dimensions(), (4032, 3024));
        // Top-left quadrant of the fixture is blue-ish (0.2, 0.3, 0.9); the generator
        // draws with CoreGraphics' bottom-left origin, so its third quadrant lands on top.
        let corner = img.crop_imm(0, 0, 100, 100);
        assert_color(&corner, [51.0, 77.0, 230.0], "heic top-left");
    }

    #[test]
    fn exif_orientation_applied() {
        // Stored 400x200 with Orientation=6 (rotate 90 degrees clockwise for display).
        let img = MacMedia.decode(&fixture("rotated.jpg")).unwrap();
        assert_eq!(img.dimensions(), (200, 400));
        // The stored left half (red) ends up on top, the right half (blue) at the bottom.
        assert_color(
            &img.crop_imm(0, 0, 200, 150),
            [255.0, 0.0, 0.0],
            "rotated top",
        );
        assert_color(
            &img.crop_imm(0, 250, 200, 150),
            [0.0, 0.0, 255.0],
            "rotated bottom",
        );
    }

    #[test]
    fn video_track_transform_applied() {
        // Stored 640x360 with a 90-degree preferred track transform.
        let frames = MacMedia.video_frames(&fixture("rotated.mov"), 2).unwrap();
        assert_eq!(frames.len(), 2);
        for f in &frames {
            assert_eq!(f.dimensions(), (360, 640));
        }
    }

    #[test]
    fn six_frames_spread_over_video() {
        let frames = MacMedia.video_frames(&fixture("sample.mov"), 6).unwrap();
        assert_eq!(frames.len(), 6);
        for f in &frames {
            assert_eq!(f.dimensions(), (640, 360));
        }
        // Seconds 0 / 1 / 2 are solid red / green / blue.
        assert_color(&frames[0], [255.0, 0.0, 0.0], "frame 0");
        assert_color(&frames[5], [0.0, 0.0, 255.0], "frame 5");
    }

    #[test]
    fn duration_about_3s() {
        let d = MacMedia
            .video_duration_secs(&fixture("sample.mov"))
            .unwrap();
        assert!((2.9..3.1).contains(&d), "duration {d}");
    }
}
