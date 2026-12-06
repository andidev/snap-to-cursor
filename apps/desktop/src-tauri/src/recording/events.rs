//! Click mapping, kept-range (trimmed) time, agent-facing text and `events.json`.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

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

/// A motion range in kept-range time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptMotion {
    pub motion: Motion,
    /// The whole change, before clipping to the trim, took at most [`QUICK_MS`].
    pub quick: bool,
}

/// Clicks and motion in kept-range time: outside the trim dropped, motion clipped, all shifted.
pub fn kept(clicks: &[Click], motion: &[Motion], trim: Trim) -> (Vec<Click>, Vec<KeptMotion>) {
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
            (start < end).then(|| KeptMotion {
                motion: Motion {
                    start_ms: start - trim.start_ms,
                    end_ms: end - trim.start_ms,
                    rect: m.rect,
                },
                quick: m.end_ms.saturating_sub(m.start_ms) <= QUICK_MS,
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

/// `unseen`: the recorder couldn't see clicks (Wayland, or X11 without XInput 2.1), so none is
/// not "no clicks happened". `wayland`: this is a Wayland session ([`on_wayland`]).
pub fn clicks_text(clicks: &[Click], unseen: bool, wayland: bool) -> String {
    if clicks.is_empty() {
        return match (unseen, wayland) {
            (true, true) => "clicks aren't recorded on Wayland".into(),
            (true, false) => "clicks aren't recorded on this desktop".into(),
            (false, _) => "no clicks".into(),
        };
    }
    clicks
        .iter()
        .map(|c| format!("{} click at ({}, {})", fmt_time(c.t_ms), c.x, c.y))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether this is a Wayland session (Linux); false elsewhere.
pub fn on_wayland() -> bool {
    use crate::delivery::linux_rules::{session_kind, SessionKind};
    let env = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    cfg!(target_os = "linux")
        && session_kind(
            env("XDG_SESSION_TYPE").as_deref(),
            env("WAYLAND_DISPLAY").as_deref(),
            env("DISPLAY").as_deref(),
        ) == SessionKind::Wayland
}

/// A change over within this long (at most; about one tap frame step) is marked "sudden (0.1 s
/// or less)", so an agent can tell a jump from a slide without looking at frames.
pub const QUICK_MS: u64 = 100;

pub fn motion_text(motion: &[KeptMotion]) -> String {
    if motion.is_empty() {
        return "no motion".into();
    }
    motion
        .iter()
        .map(|k| {
            let m = &k.motion;
            let (x, y, w, h) = m.rect;
            let quick = if k.quick { ", sudden (0.1 s or less)" } else { "" };
            format!(
                "{}–{} motion in ({x}, {y}, {w}×{h}){quick}",
                fmt_time(m.start_ms),
                fmt_time(m.end_ms)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `events.json`: the clicks and the motion, in take time. Written at stop with the clicks
/// (motion is found at export), and again by each export with both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Events {
    pub clicks: Vec<Click>,
    pub motion: Vec<Motion>,
}

pub fn write_events(dir: &Path, clicks: &[Click], motion: &[Motion]) -> io::Result<()> {
    let events = Events {
        clicks: clicks.to_vec(),
        motion: motion.to_vec(),
    };
    let json = serde_json::to_vec(&events).map_err(io::Error::other)?;
    std::fs::write(dir.join("events.json"), json)
}

pub fn read_events(dir: &Path) -> io::Result<Events> {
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
        assert_eq!(
            motion,
            vec![KeptMotion {
                motion: m(14900, 15500),
                quick: false
            }]
        );
        // end is exclusive, start inclusive
        let (clicks, _) = kept(&[c(3100), c(18600)], &[], trim);
        assert_eq!(clicks.iter().map(|c| c.t_ms).collect::<Vec<_>>(), vec![0]);
    }

    /// Ranges that start before the trim or end after it are clipped to it, and judged quick
    /// or not on their whole length.
    #[test]
    fn kept_clips_ranges_that_straddle_the_trim() {
        let trim = Trim {
            start_ms: 1_000,
            end_ms: 5_000,
        };
        let m = |s, e| Motion {
            start_ms: s,
            end_ms: e,
            rect: (1, 2, 3, 4),
        };
        let (_, motion) = kept(
            &[],
            &[m(400, 1_300), m(4_950, 5_040), m(900, 5_500), m(4_000, 4_060)],
            trim,
        );
        let got: Vec<(u64, u64, bool)> = motion
            .iter()
            .map(|k| (k.motion.start_ms, k.motion.end_ms, k.quick))
            .collect();
        assert_eq!(
            got,
            vec![
                (0, 300, false),
                // 90 ms in all, though only 50 ms are kept.
                (3_950, 4_000, true),
                (0, 4_000, false),
                (3_000, 3_060, true),
            ]
        );
        // A long range of which only 60 ms are kept is not quick.
        let (_, motion) = kept(&[], &[m(4_000, 5_800)], trim);
        assert_eq!(motion[0].motion.end_ms - motion[0].motion.start_ms, 1_000);
        assert!(!motion[0].quick);
        let (_, motion) = kept(&[], &[m(4_940, 5_800)], trim);
        assert_eq!(motion[0].motion.end_ms - motion[0].motion.start_ms, 60);
        assert!(!motion[0].quick);
        // Entirely outside: dropped; touching the end only: dropped.
        let (_, motion) = kept(&[], &[m(5_000, 5_050), m(0, 1_000)], trim);
        assert!(motion.is_empty());
    }

    #[test]
    fn unseen_clicks_say_so() {
        assert_eq!(clicks_text(&[], true, true), "clicks aren't recorded on Wayland");
        // X11 without XInput 2.1 sees no clicks either: it isn't Wayland.
        assert_eq!(clicks_text(&[], true, false), "clicks aren't recorded on this desktop");
        assert_eq!(clicks_text(&[], false, false), "no clicks");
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
            }], false, false),
            "0:02.4 click at (954, 342)"
        );
        assert_eq!(clicks_text(&[], false, false), "no clicks");
        let k = |start_ms, end_ms, rect, quick| KeptMotion {
            motion: Motion {
                start_ms,
                end_ms,
                rect,
            },
            quick,
        };
        assert_eq!(
            motion_text(&[k(6100, 6500, (880, 300, 160, 80), false)]),
            "0:06.1–0:06.5 motion in (880, 300, 160×80)"
        );
        assert_eq!(
            motion_text(&[k(2330, 2400, (1440, 176, 336, 1088), true)]),
            "0:02.3–0:02.4 motion in (1440, 176, 336×1088), sudden (0.1 s or less)"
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
        let motion = vec![Motion {
            start_ms: 1,
            end_ms: 2,
            rect: (3, 4, 5, 6),
        }];
        write_events(&dir, &clicks, &motion).unwrap();
        assert_eq!(read_events(&dir).unwrap(), Events { clicks, motion });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
