//! PNG encoding for screenshots: the capture itself, and the frozen displays the overlays show.

/// A capture's PNG: fast compression, adaptive filtering for a smaller file.
pub fn encode_png(img: &image::RgbaImage) -> anyhow::Result<Vec<u8>> {
    encode_with(img, image::codecs::png::FilterType::Adaptive)
}

/// A frozen display's PNG for the overlay, where only speed counts: the Sub filter is about
/// twice as fast as adaptive (5K, release: ~7 ms for a typical screen, ~45 ms for noise).
pub fn encode_frozen_png(img: &image::RgbaImage) -> anyhow::Result<Vec<u8>> {
    encode_with(img, image::codecs::png::FilterType::Sub)
}

fn encode_with(
    img: &image::RgbaImage,
    filter: image::codecs::png::FilterType,
) -> anyhow::Result<Vec<u8>> {
    Ok(png_fast::encode_rgba(
        img.as_raw(),
        img.width(),
        img.height(),
        filter,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenshot::picker::{self, Selection};
    use crate::screenshot::{DisplayShot, Frozen, Rect};
    use std::time::Instant;

    #[test]
    fn capture_png_round_trips() {
        let mut img = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 1, image::Rgba([0, 0, 255, 255]));
        let back = image::load_from_memory(&encode_png(&img).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(back, img);
    }

    /// Encode time of a worst-case (noise) frozen image the size of a 5K display, run by hand:
    /// `cargo test encode_time_5k -- --ignored --nocapture` (add `--release` to compare).
    #[test]
    #[ignore]
    fn encode_time_5k() {
        let mut img = image::RgbaImage::new(5120, 2880);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8, 255]);
        }
        let started = Instant::now();
        let png = encode_frozen_png(&img).unwrap();
        let ms = started.elapsed().as_millis();
        eprintln!("5120x2880 noise: {} bytes in {ms} ms", png.len());
        // A whole-display pick: crop (a copy) and the capture's encode.
        let frozen = Frozen {
            displays: vec![DisplayShot {
                id: 1,
                frame: Rect {
                    x: 0.,
                    y: 0.,
                    w: 2560.,
                    h: 1440.,
                },
                scale: 2.,
                image: img,
            }],
            windows: vec![],
        };
        let started = Instant::now();
        let crop = picker::crop(&frozen, &Selection::Display { display: 1 }).unwrap();
        eprintln!("5120x2880 crop: {} ms", started.elapsed().as_millis());
        let started = Instant::now();
        let png = encode_png(&crop).unwrap();
        let ms = started.elapsed().as_millis();
        eprintln!("5120x2880 capture encode: {} bytes in {ms} ms", png.len());
    }
}
