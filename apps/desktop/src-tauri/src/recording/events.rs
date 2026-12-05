//! Click mapping, kept-range (trimmed) time, agent-facing text and `events.json`.

use std::io;
use std::path::Path;

use crate::recording::model::{Click, Motion, Trim};
use crate::screenshot::{Point, Rect};

/// Map a global point (in points) to recording pixels. `None` outside the rect
/// (right and bottom edges are exclusive).
pub fn to_recording_px(global: Point, source_rect_points: Rect, scale: f64) -> Option<(u32, u32)> {
    let dx = global.x - source_rect_points.x;
    let dy = global.y - source_rect_points.y;
    if dx < 0.0 || dy < 0.0 || dx >= source_rect_points.w || dy >= source_rect_points.h {
        return None;
    }
    Some(((dx * scale).floor() as u32, (dy * scale).floor() as u32))
}

/// Clicks and motion in kept-range time: outside the trim dropped, motion clipped, all shifted.
pub fn kept(clicks: &[Click], motion: &[Motion], trim: Trim) -> (Vec<Click>, Vec<Motion>) {
    let clicks = clicks
        .iter()
        .filter(|c| c.t_ms >= trim.start_ms && c.t_ms < trim.end_ms)
        .map(|c| Click {
            t_ms: c.t_ms - trim.start_ms,
            ..*c
        })
        .collect();
    let motion = motion
        .iter()
        .filter_map(|m| {
            let start = m.start_ms.max(trim.start_ms);
            let end = m.end_ms.min(trim.end_ms);
            (start < end).then(|| Motion {
                start_ms: start - trim.start_ms,
                end_ms: end - trim.start_ms,
                rect: m.rect,
            })
        })
        .collect();
    (clicks, motion)
}

/// `m:ss.s`, e.g. 2400 -> "0:02.4".
pub fn fmt_time(ms: u64) -> String {
    let tenths = ms / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

pub fn clicks_text(clicks: &[Click]) -> String {
    if clicks.is_empty() {
        return "no clicks".into();
    }
    clicks
        .iter()
        .map(|c| format!("{} click at ({}, {})", fmt_time(c.t_ms), c.x, c.y))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A change that happens within this long is no animation: it is marked `sudden`, so an agent
/// can tell a jump from a slide without looking at frames.
pub const SUDDEN_MS: u64 = 100;

pub fn motion_text(motion: &[Motion]) -> String {
    if motion.is_empty() {
        return "no motion".into();
    }
    motion
        .iter()
        .map(|m| {
            let (x, y, w, h) = m.rect;
            let sudden = if m.end_ms.saturating_sub(m.start_ms) <= SUDDEN_MS {
                ", sudden (under 0.1 s)"
            } else {
                ""
            };
            format!(
                "{}–{} motion in ({x}, {y}, {w}×{h}){sudden}",
                fmt_time(m.start_ms),
                fmt_time(m.end_ms)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn write_events(dir: &Path, clicks: &[Click]) -> io::Result<()> {
    let json = serde_json::to_vec(clicks).map_err(io::Error::other)?;
    std::fs::write(dir.join("events.json"), json)
}

pub fn read_events(dir: &Path) -> io::Result<Vec<Click>> {
    let bytes = std::fs::read(dir.join("events.json"))?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_map_to_recording_pixels_on_scaled_offset_display() {
        let rect = Rect {
            x: -1512.0,
            y: 120.0,
            w: 800.0,
            h: 600.0,
        };
        assert_eq!(
            to_recording_px(
                Point {
                    x: -1112.0,
                    y: 420.0
                },
                rect,
                2.0
            ),
            Some((800, 600))
        );
        assert_eq!(
            to_recording_px(
                Point {
                    x: -1512.0,
                    y: 120.0
                },
                rect,
                2.0
            ),
            Some((0, 0))
        );
        assert_eq!(
            to_recording_px(
                Point {
                    x: -1513.0,
                    y: 300.0
                },
                rect,
                2.0
            ),
            None
        );
        assert_eq!(
            to_recording_px(
                Point {
                    x: -712.0,
                    y: 300.0
                },
                rect,
                2.0
            ),
            None
        );
        assert_eq!(
            to_recording_px(
                Point {
                    x: -1000.0,
                    y: 720.0
                },
                rect,
                2.0
            ),
            None
        );
        assert_eq!(to_recording_px(Point { x: 0.0, y: 0.0 }, rect, 2.0), None);
    }

    #[test]
    fn kept_shifts_and_drops() {
        let c = |t_ms| Click { t_ms, x: 1, y: 2 };
        let trim = Trim {
            start_ms: 3100,
            end_ms: 18600,
        };
        let m = |s, e| Motion {
            start_ms: s,
            end_ms: e,
            rect: (1, 2, 3, 4),
        };
        let (clicks, motion) = kept(
            &[c(1200), c(5500), c(19000)],
            &[m(18000, 19500), m(0, 3000), m(20000, 21000)],
            trim,
        );
        assert_eq!(
            clicks.iter().map(|c| c.t_ms).collect::<Vec<_>>(),
            vec![2400]
        );
        assert_eq!(motion, vec![m(14900, 15500)]);
        // end is exclusive, start inclusive
        let (clicks, _) = kept(&[c(3100), c(18600)], &[], trim);
        assert_eq!(clicks.iter().map(|c| c.t_ms).collect::<Vec<_>>(), vec![0]);
    }

    #[test]
    fn text_formats_match_spec() {
        assert_eq!(fmt_time(2400), "0:02.4");
        assert_eq!(fmt_time(65000), "1:05.0");
        assert_eq!(
            clicks_text(&[Click {
                t_ms: 2400,
                x: 954,
                y: 342
            }]),
            "0:02.4 click at (954, 342)"
        );
        assert_eq!(clicks_text(&[]), "no clicks");
        assert_eq!(
            motion_text(&[Motion {
                start_ms: 6100,
                end_ms: 6500,
                rect: (880, 300, 160, 80)
            }]),
            "0:06.1–0:06.5 motion in (880, 300, 160×80)"
        );
        assert_eq!(
            motion_text(&[Motion {
                start_ms: 2330,
                end_ms: 2400,
                rect: (1440, 176, 336, 1088)
            }]),
            "0:02.3–0:02.4 motion in (1440, 176, 336×1088), sudden (under 0.1 s)"
        );
        assert_eq!(motion_text(&[]), "no motion");
    }

    #[test]
    fn events_round_trip() {
        let dir = std::env::temp_dir().join(format!("stc-events-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clicks = vec![Click {
            t_ms: 5,
            x: 6,
            y: 7,
        }];
        write_events(&dir, &clicks).unwrap();
        assert_eq!(read_events(&dir).unwrap(), clicks);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
