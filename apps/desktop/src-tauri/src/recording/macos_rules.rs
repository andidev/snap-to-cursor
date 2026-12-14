//! The Mac recorder's pure parts, kept apart from ScreenCaptureKit so they can be tested
//! without hardware: Cocoa points, the segment join plan and stream error mapping. The rules
//! Windows shares are in `capture_rules`.

use std::path::PathBuf;

use crate::recording::sidecar::{stem, Track};
use crate::screenshot::Point;

pub use super::capture_rules::{
    cursor_box, downscale_bgra, recording_size, windows_to_exclude, TakeClock, TAP_MAX_EDGE,
};

/// Cocoa's global point (origin at the main display's bottom-left, y up) in our points
/// (origin at its top-left, y down). `main_height` is the main display's height in points.
pub fn flip_cocoa(p: (f64, f64), main_height: f64) -> Point {
    Point {
        x: p.0,
        y: main_height - p.1,
    }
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

/// The file of segment `n` (from 1).
pub fn segment_name(n: u32) -> String {
    format!("segment_{n}.mov")
}

/// One segment's part of a sidecar.
#[derive(Debug, Clone, PartialEq)]
pub enum JoinStep {
    /// The source's sound of the segment, `ms` long (cut or padded with silence to it).
    Insert(PathBuf, u64),
    /// Silence of `ms`: the source wasn't recorded in the segment (muted, or the mic lost).
    Empty(u64),
}

/// A source's sidecar from its parts, one per segment in recording order with the segment's
/// length in ms as the video join has it. Segments the video join leaves out (no length)
/// are left out here too, so the sidecar lines up with the take.
pub fn sidecar_join_plan(parts: &[(Option<PathBuf>, u64)]) -> Vec<JoinStep> {
    parts
        .iter()
        .filter(|(_, ms)| *ms > 0)
        .map(|(part, ms)| match part {
            Some(p) => JoinStep::Insert(p.clone(), *ms),
            None => JoinStep::Empty(*ms),
        })
        .collect()
}

/// The file a source's sound of segment `n` is written to.
pub fn audio_part_name(t: Track, n: u32) -> String {
    format!("{}_{n}.m4a", stem(t))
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
    fn cocoa_points_flip_to_top_left() {
        assert_eq!(flip_cocoa((10.0, 900.0), 900.0), Point { x: 10.0, y: 0.0 });
        assert_eq!(
            flip_cocoa((10.0, -100.0), 900.0),
            Point { x: 10.0, y: 1000.0 }
        );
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
    fn sidecar_join_plan_fills_missing_parts() {
        let (a, c) = (PathBuf::from("mic_1.m4a"), PathBuf::from("mic_3.m4a"));
        assert_eq!(
            sidecar_join_plan(&[(Some(a.clone()), 1000), (None, 500), (Some(c.clone()), 700)]),
            vec![
                JoinStep::Insert(a.clone(), 1000),
                JoinStep::Empty(500),
                JoinStep::Insert(c, 700)
            ]
        );
        // A segment the video join leaves out (no length) is left out here too.
        assert_eq!(
            sidecar_join_plan(&[(Some(a.clone()), 1000), (None, 0)]),
            vec![JoinStep::Insert(a, 1000)]
        );
        assert_eq!(
            audio_part_name(Track::Computer, 2),
            "computer_2.m4a"
        );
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
