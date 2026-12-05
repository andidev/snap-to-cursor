//! GIF export from the tap frames: at most 15 fps, kept range at most 30 s, loops forever.

use std::path::Path;

use anyhow::{anyhow, bail, Context};
use color_quant::NeuQuant;

use super::model::Trim;
use super::tap::TapIndex;

/// The longest kept range a GIF can hold.
pub const MAX_GIF_MS: u64 = 30_000;
const FPS: u64 = 15;
/// Centiseconds to show frame `step`: 1/15 s is 6.67 cs, so delays alternate 7, 6, 7 and
/// the running total stays within half a centisecond of real time.
fn delay_cs(step: u64) -> u16 {
    let at = |n: u64| (n * 100 + FPS / 2) / FPS;
    (at(step + 1) - at(step)) as u16
}
/// NeuQuant sample factor: 1 is best and slowest, 30 is fastest.
const SAMPLE: i32 = 10;

/// The frame on screen at `t_ms` within the trim: the last one inside it at or before `t_ms`,
/// else the first inside it. Only when no frame is inside the trim, the last at or before
/// `t_ms` (or the first) of all.
fn frame_at(index: &TapIndex, trim: Trim, t_ms: u64) -> Option<usize> {
    let pick = |inside: bool| {
        let ok = |t: u64| !inside || (trim.start_ms..=trim.end_ms).contains(&t);
        let frames = || index.frames.iter().enumerate().filter(|(_, f)| ok(f.t_ms));
        frames()
            .filter(|(_, f)| f.t_ms <= t_ms)
            .max_by_key(|(_, f)| f.t_ms)
            .or_else(|| frames().min_by_key(|(_, f)| f.t_ms))
            .map(|(i, _)| i)
    };
    pick(true).or_else(|| pick(false))
}

pub fn encode(
    index: &TapIndex,
    trim: Trim,
    out: &Path,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    if trim.end_ms <= trim.start_ms {
        bail!("the kept range is empty");
    }
    let len = trim.end_ms - trim.start_ms;
    if len > MAX_GIF_MS {
        bail!("GIFs are kept under 30 s; trim to enable");
    }
    let steps = ((len * FPS).div_ceil(1000)).max(1);
    let file = std::fs::File::create(out).with_context(|| format!("creating {}", out.display()))?;
    let result = write(index, trim, steps, file, progress);
    if result.is_err() {
        let _ = std::fs::remove_file(out);
    }
    result
}

fn write(
    index: &TapIndex,
    trim: Trim,
    steps: u64,
    file: std::fs::File,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    let mut encoder: Option<::gif::Encoder<std::io::BufWriter<std::fs::File>>> = None;
    let mut size = (0u16, 0u16);
    let mut cache: Option<(usize, image::RgbaImage)> = None;
    let mut file = Some(std::io::BufWriter::new(file));
    progress(0);
    for step in 0..steps {
        let t = trim.start_ms + step * 1000 / FPS;
        let i = frame_at(index, trim, t).ok_or_else(|| anyhow!("the recording has no frames"))?;
        if cache.as_ref().map(|c| c.0) != Some(i) {
            let img = image::open(&index.frames[i].path)
                .with_context(|| format!("reading {}", index.frames[i].path.display()))?
                .to_rgba8();
            let img = if encoder.is_some()
                && (img.width(), img.height()) != (size.0 as u32, size.1 as u32)
            {
                image::imageops::resize(
                    &img,
                    size.0 as u32,
                    size.1 as u32,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                img
            };
            cache = Some((i, img));
        }
        let img = &cache.as_ref().unwrap().1;
        if encoder.is_none() {
            size = (
                u16::try_from(img.width()).context("frame too wide for a GIF")?,
                u16::try_from(img.height()).context("frame too tall for a GIF")?,
            );
            let mut e = ::gif::Encoder::new(file.take().unwrap(), size.0, size.1, &[])?;
            e.set_repeat(::gif::Repeat::Infinite)?;
            encoder = Some(e);
        }
        let nq = NeuQuant::new(SAMPLE, 256, img.as_raw());
        let palette = nq.color_map_rgb();
        let indices: Vec<u8> = img
            .as_raw()
            .chunks_exact(4)
            .map(|px| nq.index_of(px) as u8)
            .collect();
        let mut frame = ::gif::Frame::from_palette_pixels(size.0, size.1, indices, palette, None);
        frame.delay = delay_cs(step);
        encoder.as_mut().unwrap().write_frame(&frame)?;
        progress(((step + 1) * 100 / steps).min(99) as u8);
    }
    // Write the trailer and flush explicitly: Drop would swallow a disk-full error.
    let mut w = encoder
        .ok_or_else(|| anyhow!("the recording has no frames"))?
        .into_inner()
        .context("finishing the GIF")?;
    std::io::Write::flush(&mut w).context("writing the GIF")?;
    progress(100);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests_support {
    use crate::recording::tap::{TapEntry, TapIndex};
    use std::path::{Path, PathBuf};

    /// `n` small JPEG frames, 100 ms apart, each a different shade.
    pub fn synthetic_index(dir: &Path, n: u64) -> TapIndex {
        let mut frames = Vec::new();
        for i in 0..n {
            let path: PathBuf = dir.join(format!("{}.jpg", i * 100));
            let shade = (i * 20 % 256) as u8;
            image::RgbImage::from_fn(64, 40, |x, _| image::Rgb([shade, (x * 4) as u8, 90]))
                .save(&path)
                .unwrap();
            frames.push(TapEntry {
                t_ms: i * 100,
                path,
                cursor: None,
            });
        }
        TapIndex {
            scale: 1.0,
            source: (64, 40),
            frames,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::synthetic_index;
    use super::*;

    #[test]
    fn gif_shows_the_frame_at_or_before_and_stays_in_the_trim() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 10);
        let t = |i: Option<usize>| i.map(|i| index.frames[i].t_ms);
        let all = Trim {
            start_ms: 0,
            end_ms: 900,
        };
        // 190 ms: the 100 ms frame is still on screen (nearest would be 200).
        assert_eq!(t(frame_at(&index, all, 190)), Some(100));
        assert_eq!(t(frame_at(&index, all, 200)), Some(200));
        // A trim starting between frames: its first frame, not the one before it.
        let trim = Trim {
            start_ms: 150,
            end_ms: 650,
        };
        assert_eq!(t(frame_at(&index, trim, 150)), Some(200));
        assert_eq!(t(frame_at(&index, trim, 640)), Some(600));
        // No frame inside: the one on screen.
        let none = Trim {
            start_ms: 920,
            end_ms: 950,
        };
        assert_eq!(t(frame_at(&index, none, 930)), Some(900));
    }

    #[test]
    fn gif_refuses_over_thirty_seconds() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 5);
        let out = d.path().join("v.gif");
        let r = encode(
            &index,
            Trim {
                start_ms: 0,
                end_ms: 30_001,
            },
            &out,
            &|_| {},
        );
        assert!(r.is_err());
        assert!(!out.exists());
    }

    #[test]
    fn gif_is_15fps_and_loops() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 20);
        let out = d.path().join("v.gif");
        let last = std::sync::atomic::AtomicU8::new(0);
        encode(
            &index,
            Trim {
                start_ms: 0,
                end_ms: 1_000,
            },
            &out,
            &|p| last.store(p, std::sync::atomic::Ordering::SeqCst),
        )
        .unwrap();
        assert_eq!(last.load(std::sync::atomic::Ordering::SeqCst), 100);
        let bytes = std::fs::read(&out).unwrap();
        // The NETSCAPE2.0 application extension makes a GIF loop.
        assert!(bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
        let mut opts = ::gif::DecodeOptions::new();
        opts.set_color_output(::gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!((dec.width(), dec.height()), (64, 40));
        let mut n = 0;
        let mut total_cs = 0u32;
        while let Some(f) = dec.read_next_frame().unwrap() {
            total_cs += f.delay as u32;
            n += 1;
        }
        assert_eq!(n, 15);
        // Plays for the kept length (1 s), within one frame.
        assert!((95..=105).contains(&total_cs), "total {total_cs} cs");
    }

    #[test]
    fn gif_uses_only_the_trimmed_frames() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 20);
        let out = d.path().join("v.gif");
        let t = Trim {
            start_ms: 500,
            end_ms: 1_000,
        };
        assert_eq!(frame_at(&index, t, 0), Some(5));
        encode(&index, t, &out, &|_| {}).unwrap();
        // Frame k is shade k*20 in red; the trimmed range is frames 5..=10 (red 100..=200).
        let mut opts = ::gif::DecodeOptions::new();
        opts.set_color_output(::gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(std::fs::File::open(&out).unwrap()).unwrap();
        let mut n = 0;
        while let Some(f) = dec.read_next_frame().unwrap() {
            let red = f.buffer[0] as i32;
            assert!((90..=210).contains(&red), "red {red} is outside the trim");
            n += 1;
        }
        assert_eq!(n, 8);
    }

    #[test]
    fn delays_track_real_time() {
        let total: u32 = (0..450).map(|s| delay_cs(s) as u32).sum();
        assert_eq!(total, 3000);
    }
}
