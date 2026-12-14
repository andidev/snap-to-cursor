//! Opening an image file in the screenshot editor: reading a PNG or JPEG, its scale, and the
//! name an edited copy gets beside it.

use std::path::Path;

/// An image file, re-encoded as PNG for the editor.
#[derive(Debug)]
pub struct LoadedImage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Pixels per point from the PNG's resolution (a 144-dpi Mac screenshot is 2), if it says.
    pub scale: Option<f64>,
}

/// The image a launch was asked to open (Windows' Open With passes it as an argument): the
/// first argument after the program that is an editable image, made absolute against `cwd`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn image_in_args<S: AsRef<std::ffi::OsStr>>(
    args: impl IntoIterator<Item = S>,
    cwd: &Path,
) -> Option<std::path::PathBuf> {
    args.into_iter()
        .skip(1)
        .map(|a| Path::new(a.as_ref()).to_path_buf())
        .filter(|p| !p.to_string_lossy().starts_with('-'))
        .find(|p| is_editable_image(p))
        .map(|p| if p.is_absolute() { p } else { cwd.join(p) })
}

/// Photos the phone delivered that a card offers Edit on, newest last: the editor is titled
/// after where an opened file came from, and the file alone doesn't say.
static PHONE_PHOTOS: std::sync::Mutex<Vec<(std::path::PathBuf, Option<String>)>> =
    std::sync::Mutex::new(Vec::new());
const PHONE_PHOTOS_KEPT: usize = 32;

/// Notes that `path` is a photo from the phone named `device` (its card offers Edit).
pub fn note_phone_photo(path: &Path, device: Option<&str>) {
    let mut v = PHONE_PHOTOS.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|(p, _)| p != path);
    v.push((path.to_path_buf(), device.map(str::to_string)));
    if v.len() > PHONE_PHOTOS_KEPT {
        v.remove(0);
    }
}

/// If `path` was noted as a photo from the phone: the phone's name, when it was known.
pub fn phone_photo(path: &Path) -> Option<Option<String>> {
    PHONE_PHOTOS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, d)| d.clone())
}

/// Whether the file is a PNG or JPEG by its extension (any case).
pub fn is_editable_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
        .unwrap_or(false)
}

/// Reads and decodes a PNG or JPEG. The error is a reason to show the owner.
pub fn load_image(path: &Path) -> Result<LoadedImage, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let bytes = std::fs::read(path).map_err(|_| format!("{name} couldn't be read."))?;
    let not_image = || format!("{name} isn't a PNG or JPEG image.");
    let format = image::guess_format(&bytes).map_err(|_| not_image())?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Err(not_image());
    }
    // A JPEG cut short still decodes, its missing part grey: refuse it as the broken file it is.
    if format == image::ImageFormat::Jpeg && !ends_with_eoi(&bytes) {
        return Err(not_image());
    }
    let img = decode_upright(&bytes, format)
        .map_err(|_| not_image())?
        .to_rgba8();
    let png = super::encode::encode_png(&img).map_err(|e| format!("{name}: {e}"))?;
    Ok(LoadedImage {
        width: img.width(),
        height: img.height(),
        scale: png_scale(&bytes),
        png,
    })
}

/// Decodes, turned the way its EXIF orientation says (a portrait camera photo is stored
/// sideways), as Preview shows it.
fn decode_upright(
    bytes: &[u8],
    format: image::ImageFormat,
) -> image::ImageResult<image::DynamicImage> {
    use image::ImageDecoder;
    let mut decoder =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), format).into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// Whether a JPEG ends with its End Of Image marker (trailing padding allowed).
fn ends_with_eoi(jpeg: &[u8]) -> bool {
    let end = jpeg
        .iter()
        .rposition(|&b| b != 0 && b != b'\n' && b != b'\r')
        .map_or(0, |i| i + 1);
    jpeg[..end].ends_with(&[0xff, 0xd9])
}

/// Pixels per point from a PNG's `pHYs` chunk (metre unit): dpi / 72, to the nearest 0.5,
/// within 1..=3. `None` without one, with an unknown unit, or below 72 dpi.
pub fn png_scale(png: &[u8]) -> Option<f64> {
    let mut rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n".as_slice())?;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let kind = &rest[4..8];
        let data = rest.get(8..8 + len)?;
        match kind {
            b"pHYs" if len == 9 => {
                let ppm = u32::from_be_bytes(data[..4].try_into().ok()?) as f64;
                if data[8] != 1 {
                    return None;
                }
                let dpi = ppm * 0.0254;
                if dpi < 71.5 {
                    return None;
                }
                return Some(((dpi / 72.0) * 2.0).round().clamp(2.0, 6.0) / 2.0);
            }
            // pHYs must come before the image data.
            b"IDAT" | b"IEND" => return None,
            _ => {}
        }
        rest = rest.get(8 + len + 4..)?;
    }
    None
}

/// `<stem> edited.jpg` for a JPEG original, `<stem> edited.png` for anything else: the name an
/// edited copy gets beside its original.
pub fn edited_name(original: &Path) -> String {
    let stem = original
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Image".into());
    let jpeg = original
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg"));
    format!("{stem} edited.{}", if jpeg { "jpg" } else { "png" })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_noted_phone_photo_is_known_and_the_list_is_bounded() {
        let p = Path::new("/x/phone-photo-test-1.jpg");
        assert_eq!(phone_photo(p), None);
        note_phone_photo(p, Some("iPhone"));
        assert_eq!(phone_photo(p), Some(Some("iPhone".to_string())));
        let unnamed = Path::new("/x/phone-photo-test-unnamed.jpg");
        note_phone_photo(unnamed, None);
        assert_eq!(phone_photo(unnamed), Some(None));
        for i in 0..PHONE_PHOTOS_KEPT {
            note_phone_photo(Path::new(&format!("/x/phone-photo-test-more-{i}.jpg")), None);
        }
        assert_eq!(phone_photo(p), None);
    }

    use super::*;

    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";

    #[test]
    fn open_with_passes_the_image_as_an_argument() {
        let cwd = std::env::temp_dir();
        let abs = cwd.join("shot.PNG");
        let args = |a: &[&str]| image_in_args(a.iter(), &cwd);
        assert_eq!(args(&["app.exe", abs.to_str().unwrap()]), Some(abs.clone()));
        // Relative to the folder it was opened from.
        assert_eq!(args(&["app.exe", "a.jpg"]), Some(cwd.join("a.jpg")));
        // The program itself, flags and other files are no image to open.
        assert_eq!(args(&["shot.png"]), None);
        assert_eq!(args(&["app.exe", "--autostart", "notes.txt"]), None);
        assert_eq!(args(&["app.exe", "--x.png"]), None);
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        crate::screenshot::encode::encode_png(&img).unwrap()
    }

    /// `png` with a `pHYs` chunk of `ppm` pixels per metre in both axes, right after IHDR.
    fn with_phys(png: Vec<u8>, ppm: u32, unit: u8) -> Vec<u8> {
        let ihdr_end = 8 + 4 + 4 + 13 + 4;
        let mut data = b"pHYs".to_vec();
        data.extend_from_slice(&ppm.to_be_bytes());
        data.extend_from_slice(&ppm.to_be_bytes());
        data.push(unit);
        let mut chunk = 9u32.to_be_bytes().to_vec();
        chunk.extend_from_slice(&data);
        chunk.extend_from_slice(&crc32(&data).to_be_bytes());
        let mut out = png[..ihdr_end].to_vec();
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&png[ihdr_end..]);
        out
    }

    #[test]
    fn png_scale_reads_144_dpi_as_2() {
        assert_eq!(png_scale(&with_phys(png(2, 2), 5669, 1)), Some(2.0));
        assert_eq!(png_scale(&with_phys(png(2, 2), 2835, 1)), Some(1.0));
        assert_eq!(png_scale(&png(2, 2)), None);
        // Unknown unit, or below 72 dpi.
        assert_eq!(png_scale(&with_phys(png(2, 2), 5669, 0)), None);
        assert_eq!(png_scale(&with_phys(png(2, 2), 1000, 1)), None);
        assert_eq!(png_scale(b"not a png"), None);
    }

    #[test]
    fn load_image_reencodes_jpeg_as_png() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("photo.JPG");
        image::RgbImage::from_pixel(3, 2, image::Rgb([200, 100, 50]))
            .save_with_format(&path, image::ImageFormat::Jpeg)
            .unwrap();
        let img = load_image(&path).unwrap();
        assert!(img.png.starts_with(SIG));
        assert_eq!((img.width, img.height), (3, 2));
        assert_eq!(img.scale, None);
    }

    #[test]
    fn load_image_keeps_png_scale() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("shot.png");
        std::fs::write(&path, with_phys(png(4, 3), 5669, 1)).unwrap();
        let img = load_image(&path).unwrap();
        assert_eq!((img.width, img.height), (4, 3));
        assert_eq!(img.scale, Some(2.0));
    }

    #[test]
    fn load_image_rejects_non_images() {
        let d = tempfile::tempdir().unwrap();
        let empty = d.path().join("x.png");
        std::fs::write(&empty, b"").unwrap();
        let text = d.path().join("t").join("x.png");
        std::fs::create_dir(d.path().join("t")).unwrap();
        std::fs::write(&text, b"hello, not an image").unwrap();
        let missing = d.path().join("m").join("x.png");
        // A JPEG cut short: its decoder would fill the rest with grey.
        let cut = d.path().join("c").join("x.png");
        std::fs::create_dir(d.path().join("c")).unwrap();
        let full = jpeg_bytes(64, 48);
        std::fs::write(&cut, &full[..full.len() / 2]).unwrap();
        for p in [empty, text, missing, cut] {
            let e = load_image(&p).unwrap_err();
            assert!(e.contains("x.png"), "{e}");
        }
    }

    /// A `w`×`h` JPEG of noise (so it has real scan data to cut).
    fn jpeg_bytes(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([
                (x * 37 % 256) as u8,
                (y * 91 % 256) as u8,
                ((x ^ y) * 13 % 256) as u8,
            ])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    /// `jpeg` with an EXIF APP1 segment right after SOI saying Orientation = `o`.
    fn with_orientation(jpeg: Vec<u8>, o: u16) -> Vec<u8> {
        let mut tiff = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
        tiff.extend_from_slice(&1u16.to_be_bytes()); // one IFD entry
        tiff.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&o.to_be_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
        let mut app1 = b"Exif\x00\x00".to_vec();
        app1.extend_from_slice(&tiff);
        let mut seg = vec![0xff, 0xe1];
        seg.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        seg.extend_from_slice(&app1);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&seg);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn load_image_applies_jpeg_orientation() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("portrait.jpg");
        // Stored 64×48 and tagged "rotate 90° clockwise": shown 48×64, as Preview shows it.
        std::fs::write(&path, with_orientation(jpeg_bytes(64, 48), 6)).unwrap();
        let img = load_image(&path).unwrap();
        assert_eq!((img.width, img.height), (48, 64));
    }

    #[test]
    fn edited_name_keeps_jpeg() {
        assert_eq!(edited_name(Path::new("/d/IMG_1.JPG")), "IMG_1 edited.jpg");
        assert_eq!(edited_name(Path::new("/d/b.jpeg")), "b edited.jpg");
        assert_eq!(edited_name(Path::new("/d/a.png")), "a edited.png");
    }

    #[test]
    fn edited_name_cases() {
        assert_eq!(edited_name(Path::new("/a/Photo.JPG")), "Photo edited.jpg");
        assert_eq!(
            edited_name(Path::new("my shot.v2.png")),
            "my shot.v2 edited.png"
        );
        assert_eq!(edited_name(Path::new("noext")), "noext edited.png");
        assert_eq!(
            edited_name(Path::new(
                "Captura de pantalla 2026-12-04 a las 9.41.00.png"
            )),
            "Captura de pantalla 2026-12-04 a las 9.41.00 edited.png"
        );
    }

    #[test]
    fn is_editable_image_cases() {
        for p in ["a.png", "a.JPEG", "a.jpg"] {
            assert!(is_editable_image(Path::new(p)), "{p}");
        }
        for p in ["a.gif", "a"] {
            assert!(!is_editable_image(Path::new(p)), "{p}");
        }
    }
}
