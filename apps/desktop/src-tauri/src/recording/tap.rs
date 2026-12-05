//! The tap: small JPEG frames saved while recording, used later for the GIF, the contact
//! sheet and the motion list.

use std::io;
use std::path::{Path, PathBuf};

pub struct TapFrame {
    pub t_ms: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct TapIndex {
    /// Tap px / recording px.
    pub scale: f64,
    pub frames: Vec<(u64, PathBuf)>,
}

const MAX_EDGE: u32 = 960;
const MIN_GAP_MS: f64 = 1000.0 / 15.0;
const QUALITY: u8 = 80;

pub struct TapWriter {
    dir: PathBuf,
    scale: f64,
    last_kept: Option<u64>,
    frames: Vec<(u64, PathBuf)>,
}

impl TapWriter {
    /// `dir` is the recording folder; frames go in `dir/tap/`.
    pub fn new(dir: &Path, source_size: (u32, u32)) -> io::Result<TapWriter> {
        let tap = dir.join("tap");
        std::fs::create_dir_all(&tap)?;
        let long = source_size.0.max(source_size.1).max(1);
        let scale = (MAX_EDGE as f64 / long as f64).min(1.0);
        Ok(TapWriter {
            dir: tap,
            scale,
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
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w == 0 || h == 0 || frame.bgra.len() < w * h * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad tap frame"));
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for px in frame.bgra[..w * h * 4].chunks_exact(4) {
            rgb.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        let img = image::RgbImage::from_raw(frame.width, frame.height, rgb)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad tap frame"))?;
        let img = if self.scale < 1.0 {
            let nw = ((frame.width as f64 * self.scale).round() as u32).max(1);
            let nh = ((frame.height as f64 * self.scale).round() as u32).max(1);
            image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let name = format!("{}.jpg", frame.t_ms);
        let path = self.dir.join(&name);
        let mut out = io::BufWriter::new(std::fs::File::create(&path)?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
            .encode_image(&img)
            .map_err(io::Error::other)?;
        io::Write::flush(&mut out)?;
        self.last_kept = Some(frame.t_ms);
        self.frames.push((frame.t_ms, PathBuf::from(name)));
        Ok(true)
    }

    pub fn finish(self) -> io::Result<TapIndex> {
        let json = serde_json::json!({
            "scale": self.scale,
            "frames": self.frames.iter().map(|(t, p)| (t, p.to_string_lossy())).collect::<Vec<_>>(),
        });
        std::fs::write(self.dir.join("index.json"), serde_json::to_vec(&json)?)?;
        let frames = self
            .frames
            .into_iter()
            .map(|(t, p)| (t, self.dir.join(p)))
            .collect();
        Ok(TapIndex {
            scale: self.scale,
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
    let mut frames = Vec::new();
    for f in v["frames"].as_array().ok_or_else(bad)? {
        let t = f[0].as_u64().ok_or_else(bad)?;
        let name = f[1].as_str().ok_or_else(bad)?;
        frames.push((t, tap.join(name)));
    }
    Ok(TapIndex { scale, frames })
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
            bgra,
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
        for (_, p) in &index.frames {
            let (iw, ih) = image::image_dimensions(p).unwrap();
            assert!(iw.max(ih) <= 960);
        }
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
        assert_eq!(read.frames[1].0, 100);
        assert!(read.frames[1].1.starts_with(&moved) && read.frames[1].1.exists());
    }
}
