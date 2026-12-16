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

/// A sound sample's format, from its format description's AudioStreamBasicDescription.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundSampleFormat {
    /// The format ID, a four-char code: `lpcm`, `aac `, …
    pub id: u32,
    pub rate: f64,
    pub channels: u32,
    /// The format's flags (float, packed, non-interleaved, …), told in logs.
    pub flags: u32,
}

/// kAudioFormatLinearPCM, `lpcm`.
const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");

impl SoundSampleFormat {
    /// Whether a source's AAC writer can take it: an `AVAssetWriterInput` with output settings
    /// only takes uncompressed (linear PCM) sound, and throws on anything else.
    pub fn is_pcm(&self) -> bool {
        self.id == LINEAR_PCM
    }
}

/// kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked: the mic's usual 32-bit float samples.
const FLOAT_PACKED: u32 = 0x1 | 0x8;

/// The format a sound sample that has no format description is taken to be, when its sizes
/// show it: ScreenCaptureKit now and then hands a take's whole mic stream without
/// descriptions, while its samples hold the mic's usual mono 32-bit float PCM (seen
/// 2026-12-16: 512 frames in 2048 bytes, lasting 512/48000 s). `frames` and `bytes` are the
/// sample's frame count and data size, `duration` its length as (value, timescale). Only mono
/// is taken: with more channels the layout (interleaved or not) can't be told.
pub fn formatless_pcm(
    frames: i64,
    bytes: usize,
    duration: (i64, i32),
) -> Option<SoundSampleFormat> {
    let (value, timescale) = duration;
    if frames <= 0 || value <= 0 || timescale <= 0 {
        return None;
    }
    if bytes as u64 != frames as u64 * 4 {
        return None;
    }
    let rate = frames as f64 * timescale as f64 / value as f64;
    (8_000.0..=192_000.0)
        .contains(&rate)
        .then_some(SoundSampleFormat {
            id: LINEAR_PCM,
            rate,
            channels: 1,
            flags: FLOAT_PACKED,
        })
}

impl std::fmt::Display for SoundSampleFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = self.id.to_be_bytes();
        if code.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            write!(f, "'{}'", String::from_utf8_lossy(&code))?;
        } else {
            write!(f, "{:#010x}", self.id)?;
        }
        write!(
            f,
            " {} Hz {} ch flags {:#x}",
            self.rate, self.channels, self.flags
        )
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
        assert_eq!(audio_part_name(Track::Computer, 2), "computer_2.m4a");
    }

    #[test]
    fn stream_errors_map_to_lost_sources_and_mic() {
        assert_eq!(stream_loss(-3815), StreamLoss::Source);
        assert_eq!(stream_loss(-3801), StreamLoss::Source);
        assert_eq!(stream_loss(-3821), StreamLoss::Source);
        assert_eq!(stream_loss(-3820), StreamLoss::Mic);
        assert_eq!(stream_loss(-3811), StreamLoss::Other);
    }

    /// Only linear PCM goes to a source's AAC writer; anything else is told by its code.
    #[test]
    fn only_linear_pcm_is_written() {
        let pcm = SoundSampleFormat {
            id: u32::from_be_bytes(*b"lpcm"),
            rate: 48_000.0,
            channels: 1,
            flags: 0x9,
        };
        assert!(pcm.is_pcm());
        assert_eq!(pcm.to_string(), "'lpcm' 48000 Hz 1 ch flags 0x9");
        let aac = SoundSampleFormat {
            id: u32::from_be_bytes(*b"aac "),
            rate: 44_100.0,
            channels: 2,
            flags: 0,
        };
        assert!(!aac.is_pcm());
        assert_eq!(aac.to_string(), "'aac ' 44100 Hz 2 ch flags 0x0");
        let odd = SoundSampleFormat {
            id: 0,
            rate: 0.0,
            channels: 0,
            flags: 0,
        };
        assert!(!odd.is_pcm());
        assert_eq!(odd.to_string(), "0x00000000 0 Hz 0 ch flags 0x0");
    }

    /// A sample without a format description is taken as mono float PCM only when its sizes
    /// say so.
    #[test]
    fn formatless_samples_are_mono_float_when_their_sizes_say_so() {
        let f = formatless_pcm(512, 2048, (512, 48_000)).expect("mono float");
        assert!(f.is_pcm());
        assert_eq!(f.to_string(), "'lpcm' 48000 Hz 1 ch flags 0x9");
        assert_eq!(
            formatless_pcm(441, 1764, (1, 100)).map(|f| f.rate),
            Some(44_100.0)
        );
        // Stereo, 16-bit or compressed sizes, and no length: not guessed.
        assert_eq!(formatless_pcm(512, 4096, (512, 48_000)), None);
        assert_eq!(formatless_pcm(512, 1024, (512, 48_000)), None);
        assert_eq!(formatless_pcm(1, 371, (1024, 48_000)), None);
        assert_eq!(formatless_pcm(0, 0, (512, 48_000)), None);
        assert_eq!(formatless_pcm(512, 2048, (0, 0)), None);
        // A rate no mic has.
        assert_eq!(formatless_pcm(512, 2048, (512, 1_000)), None);
    }
}
