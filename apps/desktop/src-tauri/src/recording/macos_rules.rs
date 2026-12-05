//! The Mac recorder's pure parts, kept apart from ScreenCaptureKit so they can be tested
//! without hardware: take-time accounting across pauses, the tap's frame rate and size,
//! the cursor box, the recording size, the segment join plan and stream error mapping.

use std::path::PathBuf;

use crate::screenshot::{Point, Rect};

/// The tap gets at most this many frames a second.
pub const TAP_FPS: f64 = 15.0;
/// The tap's long edge, in px.
pub const TAP_MAX_EDGE: u32 = 960;
/// The cursor box's half-size when the cursor image's size isn't known, in points.
pub const CURSOR_FALLBACK_PT: f64 = 32.0;

/// Take time: ms of recorded content since start, without paused time. Fed with each
/// frame's presentation time (seconds on the stream's clock).
#[derive(Debug, Default)]
pub struct TakeClock {
    /// Content of the finished segments, in ms.
    done_ms: f64,
    /// Presentation time of the current segment's first frame.
    seg_first: Option<f64>,
    last_pts: Option<f64>,
    paused: bool,
    last_sent: Option<u64>,
    /// What the last paused segment added to `done_ms`.
    last_segment_ms: f64,
}

impl TakeClock {
    pub fn new() -> TakeClock {
        TakeClock::default()
    }

    /// The take time of a frame presented at `pts` (seconds); `None` while paused. A segment
    /// file starts at its first complete frame, so idle frames before one have no time yet.
    pub fn frame_time(&mut self, pts: f64, complete: bool) -> Option<u64> {
        if self.paused || !pts.is_finite() || (self.seg_first.is_none() && !complete) {
            return None;
        }
        let first = *self.seg_first.get_or_insert(pts);
        self.last_pts = Some(pts);
        Some((self.done_ms + ((pts - first) * 1000.0).max(0.0)).round() as u64)
    }

    /// The take time of an input event stamped `ts` seconds on the host clock (the clock
    /// frames are presented on, and `NSEvent.timestamp`'s), so clicks share the video's t=0;
    /// `None` while paused. An event before the segment's first frame counts as its start.
    pub fn event_time(&self, ts: f64) -> Option<u64> {
        if self.paused || !ts.is_finite() {
            return None;
        }
        let since = self
            .seg_first
            .map_or(0.0, |first| ((ts - first) * 1000.0).max(0.0));
        Some((self.done_ms + since).round() as u64)
    }

    /// Whether a frame at take time `t_ms` goes to the tap: at most [`TAP_FPS`] a second. A
    /// millisecond of slack keeps every other frame of a 30 fps stream (gaps of 66 or 67 ms).
    pub fn should_send(&mut self, t_ms: u64) -> bool {
        let gap = 1000.0 / TAP_FPS - 1.0;
        match self.last_sent {
            Some(last) if t_ms < last || ((t_ms - last) as f64) < gap => false,
            _ => {
                self.last_sent = Some(t_ms);
                true
            }
        }
    }

    /// Ends the current segment: frames are dropped until [`TakeClock::resume`]. The segment
    /// counts as the span of the frames seen in it until [`TakeClock::set_segment_length`]
    /// gives its recorded length.
    pub fn pause(&mut self) {
        if self.paused {
            return;
        }
        let seen = match (self.seg_first, self.last_pts) {
            (Some(a), Some(b)) => ((b - a) * 1000.0).max(0.0),
            _ => 0.0,
        };
        self.done_ms += seen;
        self.last_segment_ms = seen;
        self.seg_first = None;
        self.last_pts = None;
        self.paused = true;
    }

    /// The paused segment's recorded length (from its file), when known.
    pub fn set_segment_length(&mut self, ms: Option<f64>) {
        if let Some(ms) = ms.filter(|ms| ms.is_finite() && *ms >= 0.0) {
            self.done_ms += ms - self.last_segment_ms;
            self.last_segment_ms = ms;
        }
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

/// A BGRA frame scaled down so its long edge is at most `max_edge`. Rows of `src` are
/// `stride` bytes apart (padded). Frames that already fit are copied as they are, stride
/// included; scaled frames come back tightly packed. Each output pixel averages four samples
/// from its source cell. Returns (bytes, width, height, stride).
pub fn downscale_bgra(
    src: &[u8],
    w: usize,
    h: usize,
    stride: usize,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, usize)> {
    if w == 0 || h == 0 || stride < w * 4 || src.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let long = w.max(h);
    if long <= max_edge as usize {
        let len = stride * (h - 1) + w * 4;
        return Some((src[..len].to_vec(), w as u32, h as u32, stride));
    }
    let f = max_edge as f64 / long as f64;
    let ow = ((w as f64 * f).round() as usize).max(1);
    let oh = ((h as f64 * f).round() as usize).max(1);
    let (fx, fy) = (w as f64 / ow as f64, h as f64 / oh as f64);
    let xs: Vec<[usize; 2]> = (0..ow)
        .map(|x| {
            let at = |q: f64| (((x as f64 + q) * fx) as usize).min(w - 1) * 4;
            [at(0.25), at(0.75)]
        })
        .collect();
    let mut out = vec![0u8; ow * oh * 4];
    for (y, row_out) in out.chunks_exact_mut(ow * 4).enumerate() {
        let at = |q: f64| (((y as f64 + q) * fy) as usize).min(h - 1) * stride;
        let (r0, r1) = (at(0.25), at(0.75));
        for (px, x) in row_out.chunks_exact_mut(4).zip(&xs) {
            for (c, o) in px.iter_mut().enumerate() {
                let sum = src[r0 + x[0] + c] as u32
                    + src[r0 + x[1] + c] as u32
                    + src[r1 + x[0] + c] as u32
                    + src[r1 + x[1] + c] as u32;
                *o = ((sum + 2) / 4) as u8;
            }
        }
    }
    Some((out, ow as u32, oh as u32, ow * 4))
}

/// The cursor's box in recording px: a box around the mouse point `at` (global points),
/// reaching the cursor image's size (points, or [`CURSOR_FALLBACK_PT`] when unknown or
/// smaller) to every side, so it covers the image wherever its hot spot is. `source` is where
/// the recording is on screen (points), `scale` recording px per point and `size` the
/// recording's size in px. `None` when the box misses the recording.
pub fn cursor_box(
    at: Point,
    cursor_pt: Option<(f64, f64)>,
    source: Rect,
    scale: f64,
    size: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let (cw, ch) = cursor_pt.unwrap_or((0.0, 0.0));
    let half_w = cw.max(CURSOR_FALLBACK_PT);
    let half_h = ch.max(CURSOR_FALLBACK_PT);
    let px = |v: f64, origin: f64, max: u32| ((v - origin) * scale).clamp(0.0, max as f64);
    let x0 = px(at.x - half_w, source.x, size.0).floor();
    let y0 = px(at.y - half_h, source.y, size.1).floor();
    let x1 = px(at.x + half_w, source.x, size.0).ceil();
    let y1 = px(at.y + half_h, source.y, size.1).ceil();
    (x1 > x0 && y1 > y0).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

/// Cocoa's global point (origin at the main display's bottom-left, y up) in our points
/// (origin at its top-left, y down). `main_height` is the main display's height in points.
pub fn flip_cocoa(p: (f64, f64), main_height: f64) -> Point {
    Point {
        x: p.0,
        y: main_height - p.1,
    }
}

/// The recording's size in px for a source of `points` at `scale` px per point, within
/// H.264's limits (long edge at most 4096 px, at most 4096 × 2304 px in all) and even, as the
/// encoder wants. Returns the size and the px per point actually used.
pub fn recording_size(points: (f64, f64), scale: f64) -> ((u32, u32), f64) {
    const MAX_EDGE: f64 = 4096.0;
    const MAX_AREA: f64 = 4096.0 * 2304.0;
    let (w, h) = (points.0.max(1.0) * scale, points.1.max(1.0) * scale);
    let f = (MAX_EDGE / w.max(h))
        .min((MAX_AREA / (w * h)).sqrt())
        .min(1.0);
    let even = |v: f64| (((v * f) / 2.0).round() as u32 * 2).max(2);
    let size = (even(w), even(h));
    (size, size.0 as f64 / points.0.max(1.0))
}

/// How the finished segments become `take.mov`.
#[derive(Debug, Clone, PartialEq)]
pub enum JoinPlan {
    /// Nothing was recorded.
    Empty,
    /// One segment: renamed to the take.
    Rename(PathBuf),
    /// Several: joined in order with a passthrough composition.
    Compose(Vec<PathBuf>),
}

/// `segments` in recording order with their recorded length in ms (`None` when the file is
/// missing or unreadable). Empty segments (a pause right after a resume) are left out.
pub fn join_plan(segments: &[(PathBuf, Option<u64>)]) -> JoinPlan {
    let kept: Vec<PathBuf> = segments
        .iter()
        .filter(|(_, ms)| matches!(ms, Some(ms) if *ms > 0))
        .map(|(p, _)| p.clone())
        .collect();
    match kept.len() {
        0 => JoinPlan::Empty,
        1 => JoinPlan::Rename(kept.into_iter().next().expect("one segment")),
        _ => JoinPlan::Compose(kept),
    }
}

/// Which listed windows (`(owner pid, title)` each) to leave out of a display recording:
/// only `own_pid`'s windows whose title is exactly one of `titles`.
pub fn windows_to_exclude(
    windows: &[(i32, String)],
    own_pid: i32,
    titles: &[String],
) -> Vec<usize> {
    windows
        .iter()
        .enumerate()
        .filter(|(_, (pid, title))| *pid == own_pid && titles.iter().any(|t| t == title))
        .map(|(i, _)| i)
        .collect()
}

/// The file of segment `n` (from 1).
pub fn segment_name(n: u32) -> String {
    format!("segment_{n}.mov")
}

/// What a stream error means for the take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamLoss {
    /// The window closed, the display went away or permission was taken back.
    Source,
    /// The microphone stopped (unplugged).
    Mic,
    Other,
}

/// ScreenCaptureKit's `SCStreamErrorDomain` codes (see `SCStreamErrorCode`).
pub fn stream_loss(code: isize) -> StreamLoss {
    match code {
        // UserDeclined, NoCaptureSource, SystemStoppedStream, UserStopped,
        // ApplicationConnectionInvalid / Interrupted, NoWindowList / NoDisplayList.
        -3801 | -3804 | -3805 | -3813 | -3814 | -3815 | -3817 | -3821 => StreamLoss::Source,
        // FailedToStartMicrophoneCapture.
        -3820 => StreamLoss::Mic,
        _ => StreamLoss::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_time_leaves_out_the_pause() {
        let mut c = TakeClock::new();
        // Idle frames before the first complete one have no time yet.
        assert_eq!(c.frame_time(99.9, false), None);
        assert_eq!(c.frame_time(100.0, true), Some(0));
        assert_eq!(c.frame_time(100.25, false), Some(250));
        assert_eq!(c.frame_time(100.5, true), Some(500));
        assert_eq!(c.frame_time(101.0, true), Some(1000));
        // The segment file says 1.02 s were recorded.
        c.pause();
        assert_eq!(c.done_ms, 1000.0);
        c.set_segment_length(Some(1020.0));
        assert!(c.is_paused());
        assert_eq!(c.frame_time(101.5, true), None);
        c.resume();
        // The next segment starts a second later on the stream's clock.
        assert_eq!(c.frame_time(102.0, true), Some(1020));
        assert_eq!(c.frame_time(102.25, true), Some(1270));
        // Without a file length, the frames seen count.
        c.pause();
        c.set_segment_length(None);
        c.resume();
        assert_eq!(c.frame_time(200.0, true), Some(1270));
        // A second pause in a row changes nothing.
        c.pause();
        c.set_segment_length(Some(10.0));
        c.pause();
        c.resume();
        assert_eq!(c.frame_time(300.0, true), Some(1280));
    }

    /// Recording was asked for at host time 100.0 s, but the first frame written is
    /// presented at 100.3 s: that frame is the video's t=0, and clicks (stamped on the same
    /// host clock) count from it, across a pause too, exactly as the frames do.
    #[test]
    fn clicks_and_frames_share_the_first_frame_as_zero() {
        let mut c = TakeClock::new();
        // A click before any frame counts as the start.
        assert_eq!(c.event_time(100.1), Some(0));
        assert_eq!(c.frame_time(100.3, true), Some(0));
        assert_eq!(c.event_time(100.25), Some(0));
        // A click and the frame showing it land on the same take time.
        assert_eq!(c.event_time(102.32), Some(2020));
        assert_eq!(c.frame_time(102.3333, true), Some(2033));
        assert_eq!(c.frame_time(103.3, true), Some(3000));
        // Paused: no click time. The segment file holds 3.02 s.
        c.pause();
        c.set_segment_length(Some(3020.0));
        assert_eq!(c.event_time(103.5), None);
        // Resumed at 110.0 s; its first frame comes at 110.4 s, which is take time 3020.
        c.resume();
        assert_eq!(c.event_time(110.2), Some(3020));
        assert_eq!(c.frame_time(110.4, true), Some(3020));
        assert_eq!(c.event_time(111.4), Some(4020));
        assert_eq!(c.frame_time(111.4, true), Some(4020));
        assert_eq!(c.event_time(f64::NAN), None);
    }

    #[test]
    fn the_tap_gets_every_other_frame_of_a_30_fps_stream() {
        let mut c = TakeClock::new();
        let sent: Vec<u64> = (0..31u64)
            .map(|i| (i as f64 * 1000.0 / 30.0).round() as u64)
            .filter(|&t| c.should_send(t))
            .collect();
        assert_eq!(sent.len(), 16);
        assert_eq!(&sent[..4], &[0, 67, 133, 200]);
        // A time going backwards is never sent.
        assert!(!c.should_send(10));
    }

    #[test]
    fn small_frames_keep_their_padded_stride() {
        // 2 x 2 with 4 bytes of padding per row.
        let src = [
            1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, //
            9, 10, 11, 12, 13, 14, 15, 16, 0, 0, 0, 0,
        ];
        let (out, w, h, stride) = downscale_bgra(&src, 2, 2, 12, 960).unwrap();
        assert_eq!((w, h, stride), (2, 2, 12));
        assert_eq!(out.len(), 12 + 8);
        assert_eq!(&out[12..20], &[9, 10, 11, 12, 13, 14, 15, 16]);
    }

    #[test]
    fn large_frames_shrink_to_the_long_edge_and_skip_the_padding() {
        // 4 x 2, padded to 20 bytes a row; left half 0, right half 200; padding 255.
        let (w, h, stride) = (4usize, 2usize, 20usize);
        let mut src = vec![255u8; stride * h];
        for y in 0..h {
            for x in 0..w {
                let v = if x < 2 { 0 } else { 200 };
                src[y * stride + x * 4..y * stride + x * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let (out, ow, oh, ostride) = downscale_bgra(&src, w, h, stride, 2).unwrap();
        assert_eq!((ow, oh, ostride), (2, 1, 8));
        assert_eq!(out, vec![0, 0, 0, 255, 200, 200, 200, 255]);
        // A 2560 x 1600 frame becomes 960 x 600.
        let big = vec![7u8; 2560 * 4 * 1600 + 64 * 1600];
        let (out, ow, oh, ostride) = downscale_bgra(&big, 2560, 1600, 2560 * 4 + 64, 960).unwrap();
        assert_eq!((ow, oh, ostride), (960, 600, 960 * 4));
        assert!(out.iter().all(|&b| b == 7));
        // Too short a buffer is refused.
        assert!(downscale_bgra(&[0; 8], 2, 2, 8, 960).is_none());
    }

    #[test]
    fn the_cursor_box_is_generous_and_in_recording_px() {
        let source = Rect {
            x: 100.0,
            y: 50.0,
            w: 400.0,
            h: 300.0,
        };
        // Unknown cursor: 32 pt to each side, at 2 px per point.
        let b = cursor_box(Point { x: 200.0, y: 150.0 }, None, source, 2.0, (800, 600));
        assert_eq!(b, Some((136, 136, 128, 128)));
        // A bigger cursor image widens it.
        let b = cursor_box(
            Point { x: 200.0, y: 150.0 },
            Some((40.0, 10.0)),
            source,
            2.0,
            (800, 600),
        );
        assert_eq!(b, Some((120, 136, 160, 128)));
        // Near the corner it is clipped to the recording.
        let b = cursor_box(Point { x: 100.0, y: 50.0 }, None, source, 2.0, (800, 600));
        assert_eq!(b, Some((0, 0, 64, 64)));
        // Far outside: none.
        assert_eq!(
            cursor_box(Point { x: 0.0, y: 0.0 }, None, source, 2.0, (800, 600)),
            None
        );
    }

    #[test]
    fn cocoa_points_flip_to_top_left() {
        assert_eq!(flip_cocoa((10.0, 900.0), 900.0), Point { x: 10.0, y: 0.0 });
        assert_eq!(
            flip_cocoa((10.0, -100.0), 900.0),
            Point { x: 10.0, y: 1000.0 }
        );
    }

    #[test]
    fn the_recording_size_stays_within_h264() {
        assert_eq!(recording_size((1440.0, 900.0), 2.0), ((2880, 1800), 2.0));
        // Odd sizes round to even.
        assert_eq!(recording_size((101.0, 51.0), 1.0).0, (102, 52));
        // A 5K display is scaled to fit.
        let ((w, h), s) = recording_size((2560.0, 1440.0), 2.0);
        assert!(w <= 4096 && (w as u64 * h as u64) <= 4096 * 2304, "{w}x{h}");
        assert!((s - w as f64 / 2560.0).abs() < 1e-9);
        assert!((w as f64 / h as f64 - 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn segments_become_a_rename_or_a_composition() {
        let p = |n: u32| PathBuf::from(segment_name(n));
        assert_eq!(join_plan(&[]), JoinPlan::Empty);
        assert_eq!(join_plan(&[(p(1), Some(0))]), JoinPlan::Empty);
        assert_eq!(join_plan(&[(p(1), Some(900))]), JoinPlan::Rename(p(1)));
        assert_eq!(
            join_plan(&[(p(1), Some(900)), (p(2), None), (p(3), Some(0))]),
            JoinPlan::Rename(p(1))
        );
        assert_eq!(
            join_plan(&[(p(1), Some(900)), (p(2), Some(5)), (p(3), Some(1000))]),
            JoinPlan::Compose(vec![p(1), p(2), p(3)])
        );
        assert_eq!(segment_name(2), "segment_2.mov");
    }

    #[test]
    fn only_our_windows_with_the_controls_title_are_left_out() {
        let own = 42;
        let controls = "SnapToCursor Recording Controls".to_string();
        let w = |pid: i32, t: &str| (pid, t.to_string());
        let listed = [
            w(own, &controls),
            w(own, "SnapToCursor Settings"),
            w(7, &controls),
            w(own, ""),
            w(own, "SnapToCursor Recording Controls 2"),
            w(own, &controls),
        ];
        assert_eq!(
            windows_to_exclude(&listed, own, &[controls.clone()]),
            vec![0, 5]
        );
        assert!(windows_to_exclude(&listed, own, &[]).is_empty());
        assert!(windows_to_exclude(&[], own, &[controls]).is_empty());
    }

    #[test]
    fn stream_errors_map_to_lost_sources_and_mic() {
        assert_eq!(stream_loss(-3815), StreamLoss::Source);
        assert_eq!(stream_loss(-3801), StreamLoss::Source);
        assert_eq!(stream_loss(-3821), StreamLoss::Source);
        assert_eq!(stream_loss(-3820), StreamLoss::Mic);
        assert_eq!(stream_loss(-3811), StreamLoss::Other);
    }
}
