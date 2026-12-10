//! RGBA → PNG with the `image` crate's fast compression.
//!
//! The deflate compressor is generic over its writer, so it is compiled in whichever crate
//! names the writer type. Naming it here, in a crate the app's dev profile optimises, keeps a
//! 5K display's encode in tens of milliseconds in a debug build instead of over a second.

use image::codecs::png::{CompressionType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageResult};

pub use image::codecs::png::FilterType;

/// Encodes 8-bit RGBA pixels (`width * height * 4` bytes) as a PNG.
pub fn encode_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    filter: FilterType,
) -> ImageResult<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, filter).write_image(
        pixels,
        width,
        height,
        ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let px: Vec<u8> = (0..4 * 3 * 2).map(|i| i as u8).collect();
        let png = encode_rgba(&px, 3, 2, FilterType::Sub).unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(back.as_raw(), &px);
    }
}
