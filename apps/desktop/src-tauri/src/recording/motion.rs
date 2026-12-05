//! Motion ranges found by comparing consecutive tap frames.

use super::model::Motion;
use super::tap::{Rect, TapIndex};
use std::io;

const CELL: u32 = 16;
/// Mean absolute luma difference (of 255) above which a cell counts as changed; pixels
/// differing by more than this make up the tight box.
const CELL_THRESHOLD: f64 = 6.0;
const MERGE_GAP_MS: u64 = 200;
/// A change that starts on the take's first frame and is over within this long is the screen
/// settling as recording starts (window focus, chrome, the picker going away), not something
/// the person showed: it is dropped.
const SETTLE_MS: u64 = 200;

type Bounds = (u32, u32, u32, u32); // x0, y0, x1, y1 in tap px

struct Range {
    start_ms: u64,
    end_ms: u64,
    bounds: Bounds,
}

/// Ranges of on-screen change, in recording pixels and take time. Compares each tap frame
/// with the one before in 16 px cells. Cells near either frame's cursor box are ignored, so
/// the cursor alone is never motion. The box is tight around the changed pixels.
pub fn motion(index: &TapIndex) -> io::Result<Vec<Motion>> {
    let mut ranges: Vec<Range> = Vec::new();
    let mut prev: Option<(u64, Option<Rect>, image::GrayImage)> = None;
    for e in &index.frames {
        let cur = image::open(&e.path).map_err(io::Error::other)?.to_luma8();
        if let Some((pt, pcursor, p)) = &prev {
            if p.dimensions() == cur.dimensions() {
                let masks = [mask(*pcursor, index.scale), mask(e.cursor, index.scale)];
                if let Some(b) = changed_bounds(p, &cur, &masks) {
                    match ranges.last_mut() {
                        Some(r) if e.t_ms.saturating_sub(r.end_ms) <= MERGE_GAP_MS => {
                            r.end_ms = e.t_ms;
                            r.bounds = (
                                r.bounds.0.min(b.0),
                                r.bounds.1.min(b.1),
                                r.bounds.2.max(b.2),
                                r.bounds.3.max(b.3),
                            );
                        }
                        _ => ranges.push(Range {
                            start_ms: *pt,
                            end_ms: e.t_ms,
                            bounds: b,
                        }),
                    }
                }
            }
        }
        prev = Some((e.t_ms, e.cursor, cur));
    }
    let first = index.frames.first().map(|f| f.t_ms);
    ranges.retain(|r| !(Some(r.start_ms) == first && r.end_ms - r.start_ms <= SETTLE_MS));
    let inv = if index.scale > 0.0 {
        1.0 / index.scale
    } else {
        1.0
    };
    let (sw, sh) = index.source;
    Ok(ranges
        .into_iter()
        .filter_map(|r| {
            let x0 = ((r.bounds.0 as f64 * inv).floor() as u32).min(sw);
            let y0 = ((r.bounds.1 as f64 * inv).floor() as u32).min(sh);
            let x1 = ((r.bounds.2 as f64 * inv).ceil() as u32).min(sw);
            let y1 = ((r.bounds.3 as f64 * inv).ceil() as u32).min(sh);
            (x1 > x0 && y1 > y0).then_some(Motion {
                start_ms: r.start_ms,
                end_ms: r.end_ms,
                rect: (x0, y0, x1 - x0, y1 - y0),
            })
        })
        .collect())
}

/// A cursor box in tap px, padded by one cell: (x0, y0, x1, y1).
fn mask(cursor: Option<Rect>, scale: f64) -> Option<Bounds> {
    let (x, y, w, h) = cursor?;
    let f = |v: f64| v.max(0.0) as u32;
    Some((
        f((x as f64 * scale).floor() - CELL as f64),
        f((y as f64 * scale).floor() - CELL as f64),
        f(((x + w) as f64 * scale).ceil() + CELL as f64),
        f(((y + h) as f64 * scale).ceil() + CELL as f64),
    ))
}

/// Tight bounds (x0, y0, x1, y1) of changed pixels, in the changed cells that aren't masked.
fn changed_bounds(
    a: &image::GrayImage,
    b: &image::GrayImage,
    masks: &[Option<Bounds>],
) -> Option<Bounds> {
    let (w, h) = a.dimensions();
    let (ra, rb) = (a.as_raw(), b.as_raw());
    let row = |buf: &'_ [u8], y: u32, x0: u32, x1: u32| -> std::ops::Range<usize> {
        let _ = buf;
        (y * w + x0) as usize..(y * w + x1) as usize
    };
    let mut out: Option<Bounds> = None;
    for cy in (0..h).step_by(CELL as usize) {
        for cx in (0..w).step_by(CELL as usize) {
            let (x1, y1) = ((cx + CELL).min(w), (cy + CELL).min(h));
            let masked = masks
                .iter()
                .flatten()
                .any(|m| cx < m.2 && x1 > m.0 && cy < m.3 && y1 > m.1);
            if masked {
                continue;
            }
            let mut sum = 0u64;
            for y in cy..y1 {
                let r = row(ra, y, cx, x1);
                sum += ra[r.clone()]
                    .iter()
                    .zip(&rb[r])
                    .map(|(p, q)| p.abs_diff(*q) as u64)
                    .sum::<u64>();
            }
            if sum as f64 / ((x1 - cx) * (y1 - cy)) as f64 <= CELL_THRESHOLD {
                continue;
            }
            for y in cy..y1 {
                let r = row(ra, y, cx, x1);
                for (i, (p, q)) in ra[r.clone()].iter().zip(&rb[r]).enumerate() {
                    if p.abs_diff(*q) as f64 > CELL_THRESHOLD {
                        let x = cx + i as u32;
                        out = Some(match out {
                            None => (x, y, x + 1, y + 1),
                            Some(o) => (o.0.min(x), o.1.min(y), o.2.max(x + 1), o.3.max(y + 1)),
                        });
                    }
                }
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
    fn settling_at_the_first_frame_is_not_motion() {
        // Frame 0 differs from the rest (chrome changes as recording starts); later a real
        // change at 1.0 s, and a long change from the first frame is kept too.
        let frames = (0..=20u64)
            .map(|i| {
                let t = i * 100;
                let mut boxes = vec![];
                if i == 0 {
                    boxes.push((0, 0, 40, 16));
                }
                if t >= 1000 {
                    boxes.push((200, 120, 40, 30));
                }
                frame(t, W, H, &boxes)
            })
            .collect();
        let (_d, idx) = index_of(frames);
        let m = motion(&idx).unwrap();
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!((m[0].start_ms, m[0].end_ms), (900, 1000));
        // A slide that starts with the recording and runs 0.5 s stays.
        let frames = (0..=10u64)
            .map(|i| frame(i * 100, W, H, &[(16 + (i.min(5) as u32) * 20, 48, 60, 60)]))
            .collect();
        let (_d, idx) = index_of(frames);
        let m = motion(&idx).unwrap();
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].start_ms, 0);
    }

    #[test]
    fn still_screen_has_no_motion() {
        let frames = (0..10u64)
            .map(|i| frame(i * 100, W, H, &[(32, 32, 100, 80)]))
            .collect();
        let (_d, idx) = index_of(frames);
        assert!(motion(&idx).unwrap().is_empty());
    }

    fn with_cursor(mut f: super::super::tap::TapFrame, c: Rect) -> super::super::tap::TapFrame {
        f.cursor = Some(c);
        f
    }

    #[test]
    fn misaligned_static_cursor_is_not_motion() {
        // 12x20 straddling cell boundaries (x 40..52, y 28..48), shown in frame 2 only.
        let frames = (0..6u64)
            .map(|i| {
                let r: &[_] = if i == 2 { &[(40, 28, 12, 20)] } else { &[] };
                with_cursor(frame(i * 100, W, H, r), (40, 28, 12, 20))
            })
            .collect();
        let (_d, idx) = index_of(frames);
        assert!(motion(&idx).unwrap().is_empty());
    }

    #[test]
    fn small_text_change_is_motion() {
        let frames = (0..6u64)
            .map(|i| {
                let r: &[_] = if i >= 3 { &[(200, 120, 10, 14)] } else { &[] };
                with_cursor(frame(i * 100, W, H, r), (10, 10, 12, 20))
            })
            .collect();
        let (_d, idx) = index_of(frames);
        let m = motion(&idx).unwrap();
        assert_eq!(m.len(), 1, "{m:?}");
        let (x, y, w, h) = m[0].rect;
        assert!(
            x <= 200 && y <= 120 && x + w >= 210 && y + h >= 134,
            "{:?}",
            m[0].rect
        );
        assert!(w <= 20 && h <= 24, "tight: {:?}", m[0].rect);
        assert_eq!((m[0].start_ms, m[0].end_ms), (200, 300));
    }

    #[test]
    fn moving_cursor_is_not_motion() {
        let (sw, sh) = (3024u32, 1964u32);
        let dir = tempfile::tempdir().unwrap();
        let mut w = TapWriter::new(dir.path(), (sw, sh)).unwrap();
        for i in 0..10u32 {
            let c = (200 + i * 30, 600, 12, 20);
            let f = with_cursor(frame(i as u64 * 100, sw, sh, &[c]), c);
            assert!(w.push(&f).unwrap());
        }
        let idx = w.finish().unwrap();
        assert!(idx.scale < 0.33);
        assert!(motion(&idx).unwrap().is_empty());
    }
}
