//! The contact sheet: up to 8 tiles of the kept range, with kept-time stamps.

use std::path::Path;

use anyhow::Context;

use super::events::fmt_time;
use super::model::{Motion, Trim};
use super::tap::TapIndex;

/// Most tiles on a sheet.
pub const MAX_TILES: usize = 8;
const COLS: usize = 4;
/// The sheet's long edge, so it needs no further downscaling for an agent.
const MAX_EDGE: u32 = 1568;
pub(crate) const GAP: u32 = 6;
const QUALITY: u8 = 85;

/// `t_ms` of the frame on screen at `t` among the kept ones (`kept` is sorted by time): the
/// last at or before it, else the first kept.
fn at_or_before(kept: &[u64], t: u64) -> Option<u64> {
    kept.iter()
        .rev()
        .copied()
        .find(|&k| k <= t)
        .or(kept.first().copied())
}

/// Of `ranges` motion ranges, how many [`pick`] shows the frame after (biggest first) and
/// how many also the frame before, at the least (a frame two picks share leaves room for more).
pub fn coverage(ranges: usize) -> (usize, usize) {
    let room = MAX_TILES - 2;
    let after = ranges.min(room);
    (after, ranges.min(room - after))
}

/// Up to 8 take times: the first and last kept frames, then the frame after each motion range
/// (biggest first, by area x duration), then the frame before each, then evenly spaced frames
/// if there is room. The before/after pairs let an agent read most changes off the sheet, and
/// the last frame shows how the recording ends. Sorted, no duplicates.
pub fn pick(index: &TapIndex, motion: &[Motion], trim: Trim) -> Vec<u64> {
    let mut kept: Vec<u64> = index
        .frames
        .iter()
        .map(|f| f.t_ms)
        .filter(|t| (trim.start_ms..=trim.end_ms).contains(t))
        .collect();
    kept.sort_unstable();
    let (Some(&first), Some(&last)) = (kept.first(), kept.last()) else {
        return Vec::new();
    };
    let mut picks = vec![first];
    let add = |picks: &mut Vec<u64>, t: Option<u64>| {
        if let Some(t) = t {
            if picks.len() < MAX_TILES && !picks.contains(&t) {
                picks.push(t);
            }
        }
    };
    add(&mut picks, Some(last));
    let mut ranges: Vec<(u128, u64, u64)> = motion
        .iter()
        .filter(|m| m.end_ms > trim.start_ms && m.start_ms < trim.end_ms)
        .map(|m| {
            let start = m.start_ms.max(trim.start_ms);
            let end = m.end_ms.min(trim.end_ms);
            let area = m.rect.2 as u128 * m.rect.3 as u128;
            (area * (end - start) as u128, start, end)
        })
        .collect();
    ranges.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    // After first: the end state is what changed; the start (the frame before) comes second.
    for &(_, _, end) in &ranges {
        add(&mut picks, at_or_before(&kept, end));
    }
    for &(_, start, _) in &ranges {
        add(&mut picks, at_or_before(&kept, start));
    }
    // Fill with evenly spaced frames, then any others if those collided.
    let spaced = (0..MAX_TILES).map(|i| kept[i * (kept.len() - 1) / (MAX_TILES - 1)]);
    for t in spaced.chain(kept.iter().copied()) {
        add(&mut picks, Some(t));
    }
    picks.sort_unstable();
    picks
}

/// Tile labels: kept-range time as m:ss.s, or m:ss.ss where two neighbours would read the same.
fn labels(picks: &[u64], trim: Trim) -> Vec<String> {
    let kept: Vec<u64> = picks
        .iter()
        .map(|t| t.saturating_sub(trim.start_ms))
        .collect();
    let tenths = |t: u64| fmt_time(t);
    kept.iter()
        .enumerate()
        .map(|(i, &t)| {
            let clash = (i > 0 && tenths(kept[i - 1]) == tenths(t))
                || (i + 1 < kept.len() && tenths(kept[i + 1]) == tenths(t));
            if clash {
                let h = t / 10;
                format!("{}:{:02}.{:02}", h / 6000, h / 100 % 60, h % 100)
            } else {
                tenths(t)
            }
        })
        .collect()
}

/// 5 x 7 glyphs, one byte per row, bit 4 is the leftmost column.
fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        _ => [0; 7],
    }
}

/// White text on a dark box, its bottom-left corner at (x, bottom).
fn stamp(img: &mut image::RgbImage, x: u32, bottom: u32, text: &str, scale: u32) {
    let pad = 2 * scale;
    let advance = 6 * scale;
    let w = text.chars().count() as u32 * advance - scale + 2 * pad;
    let h = 7 * scale + 2 * pad;
    let top = bottom.saturating_sub(h);
    for y in top..bottom.min(img.height()) {
        for xx in x..(x + w).min(img.width()) {
            img.put_pixel(xx, y, image::Rgb([20, 20, 24]));
        }
    }
    for (n, c) in text.chars().enumerate() {
        let gx = x + pad + n as u32 * advance;
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in 0..5u32 {
                if bits >> (4 - col) & 1 == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let (px, py) = (gx + col * scale + dx, top + pad + row as u32 * scale + dy);
                        if px < img.width() && py < img.height() {
                            img.put_pixel(px, py, image::Rgb([255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
}

/// A grid of the picked frames (4 across, 2 down for 8), long edge at most 1568, each tile
/// stamped bottom-left with its kept-range time. Written as a JPEG.
pub fn build(index: &TapIndex, picks: &[u64], trim: Trim, out: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(!picks.is_empty(), "no frames to put on the sheet");
    let picks = &picks[..picks.len().min(MAX_TILES)];
    let mut tiles = Vec::new();
    for &t in picks {
        let entry = index
            .frames
            .iter()
            .min_by_key(|f| f.t_ms.abs_diff(t))
            .ok_or_else(|| anyhow::anyhow!("the recording has no frames"))?;
        let img = image::open(&entry.path)
            .with_context(|| format!("reading {}", entry.path.display()))?
            .to_rgb8();
        tiles.push((t, img));
    }
    let (fw, fh) = (tiles[0].1.width().max(1), tiles[0].1.height().max(1));
    let cols = picks.len().min(COLS) as u32;
    let rows = picks.len().div_ceil(COLS) as u32;
    // Tile width that fits the long edge both ways.
    let by_width = (MAX_EDGE - GAP * (cols + 1)) / cols;
    let by_height = ((MAX_EDGE - GAP * (rows + 1)) / rows) * fw / fh;
    let tw = by_width.min(by_height).max(1);
    let th = (tw * fh / fw).max(1);
    let (sw, sh) = (cols * tw + (cols + 1) * GAP, rows * th + (rows + 1) * GAP);
    let mut sheet = image::RgbImage::from_pixel(sw, sh, image::Rgb([20, 20, 24]));
    let scale = if tw >= 300 { 2 } else { 1 };
    let labels = labels(picks, trim);
    for (n, ((_, img), label)) in tiles.iter().zip(&labels).enumerate() {
        let (c, r) = (n as u32 % cols, n as u32 / cols);
        let (x, y) = (GAP + c * (tw + GAP), GAP + r * (th + GAP));
        let tile = image::imageops::resize(img, tw, th, image::imageops::FilterType::Triangle);
        image::imageops::replace(&mut sheet, &tile, x as i64, y as i64);
        stamp(&mut sheet, x + 4, y + th - 4, label, scale);
    }
    let mut w = std::io::BufWriter::new(
        std::fs::File::create(out).with_context(|| format!("creating {}", out.display()))?,
    );
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, QUALITY).encode_image(&sheet)?;
    std::io::Write::flush(&mut w)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::gif::tests_support::synthetic_index;

    fn trim() -> Trim {
        Trim {
            start_ms: 0,
            end_ms: 10_000,
        }
    }

    #[test]
    fn contact_pick_includes_first_and_motion_frames() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 100);
        let motion = [Motion {
            start_ms: 6_100,
            end_ms: 7_000,
            rect: (0, 0, 32, 20),
        }];
        let picks = pick(&index, &motion, trim());
        assert_eq!(picks[0], 0);
        assert!(picks.iter().any(|t| t.abs_diff(6_100) <= 100), "{picks:?}");
        assert!(picks.len() <= 8 && picks.windows(2).all(|w| w[0] < w[1]));
        // Many motion ranges still give at most 8.
        let many: Vec<Motion> = (0..20)
            .map(|i| Motion {
                start_ms: 500 + i * 400,
                end_ms: 800 + i * 400,
                rect: (0, 0, 10 + i as u32, 10),
            })
            .collect();
        let picks = pick(&index, &many, trim());
        assert_eq!(picks.len(), 8, "{picks:?}");
        assert_eq!(picks[0], 0);
    }

    #[test]
    fn contact_pick_has_last_frame_and_before_after_of_each_change() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 100);
        let m = |s, e| Motion {
            start_ms: s,
            end_ms: e,
            rect: (0, 0, 32, 20),
        };
        let picks = pick(&index, &[m(2_300, 2_400), m(5_000, 5_100)], trim());
        for t in [0, 2_300, 2_400, 5_000, 5_100] {
            assert!(picks.contains(&t), "{t} missing from {picks:?}");
        }
        assert!(*picks.last().unwrap() >= 9_900, "{picks:?}");
        assert_eq!(picks.len(), 8, "{picks:?}");
    }

    /// A time between frames shows the frame on screen then: the one at or before it.
    #[test]
    fn contact_pick_takes_the_frame_at_or_before() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 100);
        let m = Motion {
            start_ms: 2_380,
            end_ms: 2_480,
            rect: (0, 0, 32, 20),
        };
        let picks = pick(&index, &[m], trim());
        assert!(picks.contains(&2_300) && picks.contains(&2_400), "{picks:?}");
        assert!(!picks.contains(&2_500), "{picks:?}");
    }

    #[test]
    fn coverage_counts_what_fits_on_the_sheet() {
        assert_eq!(coverage(0), (0, 0));
        assert_eq!(coverage(3), (3, 3));
        assert_eq!(coverage(4), (4, 2));
        assert_eq!(coverage(5), (5, 1));
        assert_eq!(coverage(6), (6, 0));
        assert_eq!(coverage(20), (6, 0));
    }

    #[test]
    fn labels_show_hundredths_only_to_tell_neighbours_apart() {
        let l = labels(&[1_000, 3_300, 6_030, 6_070, 9_000], trim());
        assert_eq!(l, ["0:01.0", "0:03.3", "0:06.03", "0:06.07", "0:09.0"]);
    }

    #[test]
    fn contact_pick_fills_with_even_spacing_and_respects_trim() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 100);
        let t = Trim {
            start_ms: 2_000,
            end_ms: 6_000,
        };
        let picks = pick(&index, &[], t);
        assert_eq!(picks.len(), 8);
        assert_eq!(picks[0], 2_000);
        // Spread over the range, not bunched at the start.
        assert!(picks.last().unwrap() >= &5_800, "{picks:?}");
        assert!(picks.iter().all(|p| (2_000..=6_000).contains(p)));
    }

    #[test]
    fn contact_sheet_size() {
        let d = tempfile::tempdir().unwrap();
        let index = synthetic_index(d.path(), 100);
        let picks: Vec<u64> = (0..8).map(|i| i * 1_000).collect();
        let out = d.path().join("contact.jpg");
        build(&index, &picks, trim(), &out).unwrap();
        let img = image::open(&out).unwrap().to_rgb8();
        let (w, h) = (img.width(), img.height());
        assert!(w.max(h) <= 1568 && w.max(h) > 1000, "{w}x{h}");
        // 4 x 2: wider than tall for 64x40 tiles, two rows of tiles.
        assert!(w > h && h > 40 * 2, "{w}x{h}");
        // Stamps: the bottom-left corner of the second tile has white pixels.
        let tile_w = (w - 5 * GAP) / 4;
        let x0 = GAP + tile_w + GAP;
        let white = (0..tile_w)
            .flat_map(|dx| (0..40).map(move |dy| (dx, dy)))
            .filter(|&(dx, dy)| {
                let tile_h = (h - 3 * GAP) / 2;
                img.get_pixel(x0 + dx, GAP + tile_h - 1 - dy)
                    .0
                    .iter()
                    .all(|&c| c > 230)
            })
            .count();
        assert!(white > 10, "no stamp found");
    }
}
