//! The tap: small JPEG frames saved while recording, used later for the GIF, the contact
//! sheet and the motion list.

use std::io;
use std::path::{Path, PathBuf};

/// (x, y, w, h)
pub type Rect = (u32, u32, u32, u32);

pub struct TapFrame {
    pub t_ms: u64,
    pub width: u32,
    pub height: u32,
    /// Bytes per row of `bgra` (rows may be padded).
    pub stride: usize,
    pub bgra: Vec<u8>,
    /// The cursor's box in recording pixels, if known.
    pub cursor: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TapEntry {
    pub t_ms: u64,
    pub path: PathBuf,
    /// The cursor's box in recording pixels, if known.
    pub cursor: Option<Rect>,
}

#[derive(Debug, Clone)]
pub struct TapIndex {
    /// Tap px / recording px.
    pub scale: f64,
    /// Recording size in px.
    pub source: (u32, u32),
    pub frames: Vec<TapEntry>,
}

const MAX_EDGE: u32 = 960;
/// At most 15 fps; a millisecond of slack keeps every other frame of a 30 fps stream, whose
/// gaps round to 66 or 67 ms.
const MIN_GAP_MS: f64 = 1000.0 / 15.0 - 1.0;
const QUALITY: u8 = 80;

pub struct TapWriter {
    dir: PathBuf,
    scale: f64,
    source: (u32, u32),
    size: (u32, u32),
    last_kept: Option<u64>,
    frames: Vec<TapEntry>,
}

impl TapWriter {
    /// `dir` is the recording folder; frames go in `dir/tap/`.
    pub fn new(dir: &Path, source_size: (u32, u32)) -> io::Result<TapWriter> {
        let tap = dir.join("tap");
        std::fs::create_dir_all(&tap)?;
        let long = source_size.0.max(source_size.1).max(1);
        let scale = (MAX_EDGE as f64 / long as f64).min(1.0);
        let size = (
            ((source_size.0 as f64 * scale).round() as u32).max(1),
            ((source_size.1 as f64 * scale).round() as u32).max(1),
        );
        Ok(TapWriter {
            dir: tap,
            scale,
            source: source_size,
            size,
            last_kept: None,
            frames: Vec::new(),
        })
    }

    pub fn push(&mut self, frame: &TapFrame) -> io::Result<bool> {
        if let Some(last) = self.last_kept {
            if (frame.t_ms.saturating_sub(last) as f64) < MIN_GAP_MS {
                return Ok(false);
            }
        }
        let bad = || io::Error::new(io::ErrorKind::InvalidInput, "bad tap frame");
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w == 0
            || h == 0
            || frame.stride < w * 4
            || frame.bgra.len() < frame.stride * (h - 1) + w * 4
        {
            return Err(bad());
        }
        let mut rgb = vec![0u8; w * h * 3];
        for (row, out) in frame
            .bgra
            .chunks(frame.stride)
            .zip(rgb.chunks_exact_mut(w * 3))
        {
            for (px, o) in row[..w * 4].chunks_exact(4).zip(out.chunks_exact_mut(3)) {
                o[0] = px[2];
                o[1] = px[1];
                o[2] = px[0];
            }
        }
        let img = image::RgbImage::from_raw(frame.width, frame.height, rgb).ok_or_else(bad)?;
        // Everything is written at the tap size (a frame of another size is resized to it).
        let img = if (frame.width, frame.height) != self.size {
            image::imageops::resize(
                &img,
                self.size.0,
                self.size.1,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let name = format!("{}.jpg", frame.t_ms);
        let mut out = io::BufWriter::new(std::fs::File::create(self.dir.join(&name))?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
            .encode_image(&img)
            .map_err(io::Error::other)?;
        io::Write::flush(&mut out)?;
        self.last_kept = Some(frame.t_ms);
        self.frames.push(TapEntry {
            t_ms: frame.t_ms,
            path: PathBuf::from(name),
            cursor: frame.cursor,
        });
        Ok(true)
    }

    pub fn finish(self) -> io::Result<TapIndex> {
        let json = serde_json::json!({
            "scale": self.scale,
            "source": [self.source.0, self.source.1],
            "frames": self.frames.iter().map(|e| serde_json::json!({
                "t": e.t_ms,
                "file": e.path.to_string_lossy(),
                "cursor": e.cursor,
            })).collect::<Vec<_>>(),
        });
        std::fs::write(self.dir.join("index.json"), serde_json::to_vec(&json)?)?;
        let frames = self
            .frames
            .into_iter()
            .map(|e| TapEntry {
                path: self.dir.join(e.path),
                ..e
            })
            .collect();
        Ok(TapIndex {
            scale: self.scale,
            source: self.source,
            frames,
        })
    }
}

/// Reads `dir/tap/index.json`; frame paths are resolved against the tap folder.
pub fn read_index(dir: &Path) -> io::Result<TapIndex> {
    let tap = dir.join("tap");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(tap.join("index.json"))?)?;
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "bad tap index");
    let scale = v["scale"].as_f64().ok_or_else(bad)?;
    let source = (
        v["source"][0].as_u64().ok_or_else(bad)? as u32,
        v["source"][1].as_u64().ok_or_else(bad)? as u32,
    );
    let mut frames = Vec::new();
    for f in v["frames"].as_array().ok_or_else(bad)? {
        let cursor = match f["cursor"].as_array() {
            Some(c) if c.len() == 4 => {
                let n = |i: usize| c[i].as_u64().map(|x| x as u32);
                Some((
                    n(0).ok_or_else(bad)?,
                    n(1).ok_or_else(bad)?,
                    n(2).ok_or_else(bad)?,
                    n(3).ok_or_else(bad)?,
                ))
            }
            _ => None,
        };
        frames.push(TapEntry {
            t_ms: f["t"].as_u64().ok_or_else(bad)?,
            path: tap.join(f["file"].as_str().ok_or_else(bad)?),
            cursor,
        });
    }
    Ok(TapIndex {
        scale,
        source,
        frames,
    })
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// A black BGRA frame with white rectangles (x, y, w, h).
    pub fn frame(t_ms: u64, w: u32, h: u32, rects: &[(u32, u32, u32, u32)]) -> TapFrame {
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        for &(rx, ry, rw, rh) in rects {
            for y in ry..(ry + rh).min(h) {
                for x in rx..(rx + rw).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    bgra[i..i + 3].copy_from_slice(&[255, 255, 255]);
                }
            }
        }
        TapFrame {
            t_ms,
            width: w,
            height: h,
            stride: (w * 4) as usize,
            bgra,
            cursor: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::frame;
    use super::*;

    #[test]
    fn tap_caps_rate_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (3024, 1964)).unwrap();
        let mut f = frame(0, 3024, 1964, &[(100, 100, 400, 300)]);
        let mut kept = 0;
        for i in 0..60u64 {
            f.t_ms = i * 1000 / 60;
            if w.push(&f).unwrap() {
                kept += 1;
            }
        }
        let index = w.finish().unwrap();
        assert!(kept <= 15 && kept >= 10, "kept {kept}");
        assert_eq!(index.frames.len(), kept);
        assert!((index.scale - 960.0 / 3024.0).abs() < 1e-6);
        for e in &index.frames {
            let (iw, ih) = image::image_dimensions(&e.path).unwrap();
            assert!(iw.max(ih) <= 960);
        }
    }

    /// A 30 fps stream's frames are 33 or 34 ms apart: every other one is kept (15 fps), the
    /// gaps of 66 ms included.
    #[test]
    fn tap_keeps_every_other_frame_of_30_fps() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (64, 40)).unwrap();
        let mut f = frame(0, 64, 40, &[]);
        let mut kept = 0;
        for i in 0..30u64 {
            f.t_ms = (i * 1000 + 15) / 30;
            if w.push(&f).unwrap() {
                kept += 1;
            }
        }
        assert_eq!(kept, 15);
    }

    #[test]
    fn index_round_trips_and_survives_a_move() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("rec_a");
        let mut w = TapWriter::new(&rec, (320, 200)).unwrap();
        assert!(w.push(&frame(0, 320, 200, &[])).unwrap());
        assert!(w.push(&frame(100, 320, 200, &[])).unwrap());
        let written = w.finish().unwrap();
        assert_eq!(written.scale, 1.0);
        let moved = dir.path().join("rec_b");
        std::fs::rename(&rec, &moved).unwrap();
        let read = read_index(&moved).unwrap();
        assert_eq!(read.frames.len(), 2);
        assert_eq!(read.frames[1].t_ms, 100);
        assert!(read.frames[1].path.starts_with(&moved) && read.frames[1].path.exists());
    }

    #[test]
    fn padded_stride_frames_encode_correctly() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (64, 32)).unwrap();
        let mut f = frame(0, 64, 32, &[(0, 0, 32, 32)]);
        // Re-pack with 40 junk bytes at the end of every row.
        let mut padded = Vec::new();
        for row in f.bgra.chunks(256) {
            padded.extend_from_slice(row);
            padded.extend_from_slice(&[7u8; 40]);
        }
        f.bgra = padded;
        f.stride = 296;
        f.cursor = Some((5, 6, 7, 8));
        assert!(w.push(&f).unwrap());
        let idx = w.finish().unwrap();
        assert_eq!(idx.frames[0].cursor, Some((5, 6, 7, 8)));
        let img = image::open(&idx.frames[0].path).unwrap().to_luma8();
        assert_eq!(img.dimensions(), (64, 32));
        assert!(img.get_pixel(10, 16)[0] > 240);
        assert!(img.get_pixel(50, 16)[0] < 15);
        assert!(img.get_pixel(63, 31)[0] < 15);
    }

    #[test]
    fn odd_sized_frames_are_resized_to_the_tap_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (3024, 1964)).unwrap();
        assert!(w.push(&frame(0, 3200, 2000, &[])).unwrap());
        let idx = w.finish().unwrap();
        let (iw, ih) = image::image_dimensions(&idx.frames[0].path).unwrap();
        assert!(iw.max(ih) <= 960);
    }
}
