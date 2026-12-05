//! Motion ranges found by comparing consecutive tap frames.

use super::model::Motion;
use super::tap::TapIndex;
use std::io;

const CELL: u32 = 16;
/// Mean absolute luma difference (of 255) above which a cell counts as changed.
const CELL_THRESHOLD: f64 = 6.0;
const MERGE_GAP_MS: u64 = 200;
const MIN_BOX: u32 = 24;

struct Range {
    start_ms: u64,
    end_ms: u64,
    /// x0, y0, x1, y1 in tap px
    bounds: (u32, u32, u32, u32),
}

/// Ranges of on-screen change, in recording pixels and take time. Compares each tap frame
/// with the one before in 16 px cells; the cursor alone (a box under 24 px) is dropped.
pub fn motion(index: &TapIndex) -> io::Result<Vec<Motion>> {
    let mut ranges: Vec<Range> = Vec::new();
    let mut prev: Option<(u64, image::GrayImage)> = None;
    for (t, path) in &index.frames {
        let cur = image::open(path).map_err(io::Error::other)?.to_luma8();
        if let Some((pt, p)) = &prev {
            if p.dimensions() == cur.dimensions() {
                if let Some(b) = changed_bounds(p, &cur) {
                    match ranges.last_mut() {
                        Some(r) if t.saturating_sub(r.end_ms) <= MERGE_GAP_MS => {
                            r.end_ms = *t;
                            r.bounds = (
                                r.bounds.0.min(b.0),
                                r.bounds.1.min(b.1),
                                r.bounds.2.max(b.2),
                                r.bounds.3.max(b.3),
                            );
                        }
                        _ => ranges.push(Range {
                            start_ms: *pt,
                            end_ms: *t,
                            bounds: b,
                        }),
                    }
                }
            }
        }
        prev = Some((*t, cur));
    }
    let inv = if index.scale > 0.0 {
        1.0 / index.scale
    } else {
        1.0
    };
    Ok(ranges
        .into_iter()
        .filter_map(|r| {
            let x = (r.bounds.0 as f64 * inv).round() as u32;
            let y = (r.bounds.1 as f64 * inv).round() as u32;
            let w = ((r.bounds.2 - r.bounds.0) as f64 * inv).round() as u32;
            let h = ((r.bounds.3 - r.bounds.1) as f64 * inv).round() as u32;
            (w >= MIN_BOX && h >= MIN_BOX).then_some(Motion {
                start_ms: r.start_ms,
                end_ms: r.end_ms,
                rect: (x, y, w, h),
            })
        })
        .collect())
}

/// Union (x0, y0, x1, y1) of the cells whose mean luma difference is over the threshold.
fn changed_bounds(a: &image::GrayImage, b: &image::GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = a.dimensions();
    let mut out: Option<(u32, u32, u32, u32)> = None;
    for cy in (0..h).step_by(CELL as usize) {
        for cx in (0..w).step_by(CELL as usize) {
            let (x1, y1) = ((cx + CELL).min(w), (cy + CELL).min(h));
            let mut sum = 0u64;
            for y in cy..y1 {
                for x in cx..x1 {
                    sum += a.get_pixel(x, y)[0].abs_diff(b.get_pixel(x, y)[0]) as u64;
                }
            }
            if sum as f64 / ((x1 - cx) * (y1 - cy)) as f64 > CELL_THRESHOLD {
                out = Some(match out {
                    None => (cx, cy, x1, y1),
                    Some(o) => (o.0.min(cx), o.1.min(cy), o.2.max(x1), o.3.max(y1)),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tap::test_support::frame;
    use super::super::tap::TapWriter;
    use super::*;

    const W: u32 = 320;
    const H: u32 = 200;

    fn index_of(frames: Vec<super::super::tap::TapFrame>) -> (tempfile::TempDir, TapIndex) {
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (W, H)).unwrap();
        for f in &frames {
            assert!(w.push(f).unwrap());
        }
        let idx = w.finish().unwrap();
        (dir, idx)
    }

    #[test]
    fn motion_finds_a_moving_box() {
        let frames = (0..=20u64)
            .map(|i| {
                let t = i * 100;
                let step = t.clamp(1000, 1300).saturating_sub(1000) / 100; // 0..=3
                let x = 16 + step as u32 * 20;
                frame(t, W, H, &[(x, 48, 100, 100)])
            })
            .collect();
        let (_d, idx) = index_of(frames);
        let m = motion(&idx).unwrap();
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(
            m[0].start_ms.abs_diff(1000) <= 70 && m[0].end_ms.abs_diff(1300) <= 70,
            "{m:?}"
        );
        let (x, y, w, h) = m[0].rect;
        assert!(
            x <= 16 && y <= 48 && x + w >= 76 + 100 && y + h >= 148,
            "{:?}",
            m[0].rect
        );
    }

    #[test]
    fn still_screen_has_no_motion() {
        let frames = (0..10u64)
            .map(|i| frame(i * 100, W, H, &[(32, 32, 100, 80)]))
            .collect();
        let (_d, idx) = index_of(frames);
        assert!(motion(&idx).unwrap().is_empty());
    }

    #[test]
    fn cursor_sized_change_is_ignored() {
        let frames = (0..6u64)
            .map(|i| {
                let r: &[_] = if i == 2 { &[(32, 32, 12, 20)] } else { &[] };
                frame(i * 100, W, H, r)
            })
            .collect();
        let (_d, idx) = index_of(frames);
        assert!(motion(&idx).unwrap().is_empty());
    }
}
