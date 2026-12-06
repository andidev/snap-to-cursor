//! The Windows recorder's pure parts, apart from the Win32 calls so they can be tested
//! without hardware: crop box, frame fitting, the click ring, frame pacing and the
//! physical-to-logical point mapping, the audio mix and the microphone consent mapping.

use std::collections::VecDeque;

use crate::recording::recorder::Permission;
use crate::screenshot::{Point, Rect};

/// A rectangle in physical px, right and bottom exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysBox {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The area's crop box inside its monitor's capture (monitor-relative physical px), made
/// even, clamped to the monitor.
pub fn area_box(area_phys: PhysBox, monitor_phys: PhysBox) -> Option<PhysBox> {
    let left = area_phys.left.max(monitor_phys.left) - monitor_phys.left;
    let top = area_phys.top.max(monitor_phys.top) - monitor_phys.top;
    let right = area_phys.right.min(monitor_phys.right) - monitor_phys.left;
    let bottom = area_phys.bottom.min(monitor_phys.bottom) - monitor_phys.top;
    let (left, top) = (left & !1, top & !1);
    let w = (right - left) & !1;
    let h = (bottom - top) & !1;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(PhysBox {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}

/// Copies a frame of any size top-left onto a `w`×`h` BGRA canvas (stride w*4): cropped when
/// larger, black where smaller.
pub fn fit_frame(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_stride: usize,
    w: u32,
    h: u32,
    out: &mut Vec<u8>,
) {
    let row = w as usize * 4;
    out.clear();
    out.resize(row * h as usize, 0);
    let copy_w = src_w.min(w) as usize * 4;
    for y in 0..src_h.min(h) as usize {
        let from = y * src_stride;
        if let Some(s) = src.get(from..from + copy_w) {
            out[y * row..y * row + copy_w].copy_from_slice(s);
        }
    }
    // Opaque black: the alpha byte of the padding is 255.
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
}

/// How long the click ring takes to fade out.
pub const RING_MS: u64 = 400;

/// Draws the click ring (Show clicks) into a BGRA frame: a ring of radius 18 px × scale,
/// 3 px × scale wide, around (x, y), fading out over 400 ms of `age_ms`. Colour: `#ff3b30` at
/// 85 % alpha, blended.
pub fn draw_ring(
    bgra: &mut [u8],
    w: u32,
    h: u32,
    stride: usize,
    x: i32,
    y: i32,
    scale: f64,
    age_ms: u64,
) {
    if age_ms >= RING_MS {
        return;
    }
    let alpha = 0.85 * (1.0 - age_ms as f64 / RING_MS as f64);
    let (radius, half) = (18.0 * scale, 1.5 * scale);
    let reach = (radius + half).ceil() as i32 + 1;
    let (x0, x1) = ((x - reach).max(0), (x + reach).min(w as i32 - 1));
    let (y0, y1) = ((y - reach).max(0), (y + reach).min(h as i32 - 1));
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = (((px - x) as f64).powi(2) + ((py - y) as f64).powi(2)).sqrt();
            if (d - radius).abs() > half {
                continue;
            }
            let i = py as usize * stride + px as usize * 4;
            let Some(p) = bgra.get_mut(i..i + 3) else {
                continue;
            };
            for (c, ring) in p.iter_mut().zip([0x30u8, 0x3b, 0xff]) {
                *c = (*c as f64 * (1.0 - alpha) + ring as f64 * alpha).round() as u8;
            }
        }
    }
}

/// Video pacing: which frames the sink writer gets, at most `fps` a second. Frames go to the
/// nearest slot of a fixed grid (one slot every 1/fps from take time 0), one frame per slot.
pub struct Pacer {
    interval_ms: f64,
    /// The first slot still free.
    next_slot: u64,
}

impl Pacer {
    pub fn new(fps: u32) -> Pacer {
        Pacer {
            interval_ms: 1000.0 / fps.max(1) as f64,
            next_slot: 0,
        }
    }

    /// Whether the frame at `t_ms` is written: when its nearest slot is still free. So a
    /// frame up to half a slot early counts (30 fps stamped to whole ms, 0, 33, 67, 100, …,
    /// keeps every frame), and a late one doesn't move the grid.
    pub fn admit(&mut self, t_ms: u64) -> bool {
        let slot = (t_ms as f64 / self.interval_ms).round() as u64;
        if slot < self.next_slot {
            return false;
        }
        self.next_slot = slot + 1;
        true
    }
}

/// Physical px → logical points, given the monitors as (physical box, logical rect, scale).
pub fn to_points(x: i32, y: i32, monitors: &[(PhysBox, Rect, f64)]) -> Option<Point> {
    let (b, r, scale) = monitors
        .iter()
        .find(|(b, _, _)| x >= b.left && x < b.right && y >= b.top && y < b.bottom)?;
    Some(Point {
        x: r.x + (x - b.left) as f64 / scale,
        y: r.y + (y - b.top) as f64 / scale,
    })
}

/// The take's audio rate (Hz); both channels of the mix are at this rate.
pub const MIX_RATE: u64 = 48_000;
/// The most a source keeps queued (frames), so an unpulled mix can't grow without bound.
const MIX_QUEUE_FRAMES: usize = 2 * MIX_RATE as usize;
/// The most a source keeps queued after a `take` (frames): 150 ms ahead of the take clock.
pub const MIX_KEEP_FRAMES: usize = MIX_RATE as usize * 150 / 1000;

/// Mixes queued float stereo 48 kHz from each source into `n` frames, zero-filling a source
/// that is short, and clamps to i16.
pub struct Mixer {
    /// Interleaved stereo samples per source.
    queues: Vec<VecDeque<f32>>,
}

impl Mixer {
    pub fn new(sources: usize) -> Mixer {
        Mixer {
            queues: (0..sources).map(|_| VecDeque::new()).collect(),
        }
    }

    /// Queues interleaved stereo samples of `source`, dropping the oldest past two seconds.
    pub fn push(&mut self, source: usize, samples: &[f32]) {
        let Some(q) = self.queues.get_mut(source) else {
            return;
        };
        q.extend(samples);
        let max = MIX_QUEUE_FRAMES * 2;
        if q.len() > max {
            let extra = q.len() - max;
            q.drain(..extra);
        }
    }

    /// The next `frames` stereo frames, interleaved.
    pub fn take(&mut self, frames: usize) -> Vec<i16> {
        let mut mix = vec![0f32; frames * 2];
        for q in &mut self.queues {
            let n = q.len().min(mix.len());
            for (m, s) in mix.iter_mut().zip(q.drain(..n)) {
                *m += s;
            }
        }
        // What's left is ahead of the take clock. A device clock that runs faster than the
        // take's would let it grow into a lag, so keep only the newest ~150 ms.
        let keep = MIX_KEEP_FRAMES * 2;
        for q in &mut self.queues {
            if q.len() > keep {
                let extra = q.len() - keep;
                q.drain(..extra);
            }
        }
        mix.into_iter()
            .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16)
            .collect()
    }

    /// Drops everything queued (a pause).
    pub fn clear(&mut self) {
        for q in &mut self.queues {
            q.clear();
        }
    }

    /// Drops what one source has queued (the mic, when it is dropped).
    pub fn clear_source(&mut self, source: usize) {
        if let Some(q) = self.queues.get_mut(source) {
            q.clear();
        }
    }
}

/// The frames due by take time `t_ms` at 48 kHz, minus those already emitted.
pub fn frames_due(t_ms: u64, emitted: u64) -> usize {
    (t_ms * MIX_RATE / 1000).saturating_sub(emitted) as usize
}

/// `CapabilityAccessManager\ConsentStore\microphone` (`Value`) and its `NonPackaged` subkey →
/// permission. Either "Deny" → Denied; otherwise Allowed.
pub fn consent(global: Option<&str>, non_packaged: Option<&str>) -> Permission {
    if global == Some("Deny") || non_packaged == Some("Deny") {
        Permission::Denied
    } else {
        Permission::Allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::capture_rules::TakeClock;

    fn pb(left: i32, top: i32, right: i32, bottom: i32) -> PhysBox {
        PhysBox { left, top, right, bottom }
    }

    #[test]
    fn area_box_on_scaled_offset_monitor() {
        let mon = pb(-2560, 0, 0, 1440);
        assert_eq!(
            area_box(pb(-1999, 301, -1000, 800), mon),
            Some(pb(560, 300, 1560, 800))
        );
        assert_eq!(area_box(pb(100, 100, 400, 400), mon), None);
    }

    #[test]
    fn fit_frame_crops_and_pads() {
        let mut out = Vec::new();
        let white = vec![255u8; 4 * 2 * 4];
        fit_frame(&white, 4, 2, 16, 2, 3, &mut out);
        assert_eq!(out.len(), 2 * 3 * 4);
        assert!(out[..16].iter().all(|b| *b == 255));
        assert_eq!(&out[16..], &[0, 0, 0, 255, 0, 0, 0, 255]);

        fit_frame(&[255u8; 4], 1, 1, 4, 2, 2, &mut out);
        let whites = out.chunks(4).filter(|p| p[..3] == [255, 255, 255]).count();
        assert_eq!(whites, 1);
        assert_eq!(out.chunks(4).filter(|p| p[..3] == [0, 0, 0]).count(), 3);

        // Padded stride: only the 4 pixels of each row are read.
        let mut padded = vec![7u8; 32 * 2];
        for row in 0..2 {
            padded[row * 32..row * 32 + 16].fill(255);
        }
        fit_frame(&padded, 4, 2, 32, 4, 2, &mut out);
        assert!(out.chunks(4).all(|p| p[..3] == [255, 255, 255]));
    }

    #[test]
    fn ring_is_drawn_then_fades() {
        let (w, h) = (64u32, 64u32);
        let mut f = vec![0u8; (w * h * 4) as usize];
        draw_ring(&mut f, w, h, w as usize * 4, 32, 32, 1.0, 0);
        let i = (32 * w as usize + 50) * 4;
        assert!(f[i + 2] > 100 && f[i] < f[i + 2]);

        let mut g = vec![0u8; (w * h * 4) as usize];
        draw_ring(&mut g, w, h, w as usize * 4, 32, 32, 1.0, 450);
        assert!(g.iter().all(|b| *b == 0));

        draw_ring(&mut f, w, h, w as usize * 4, -5, -5, 1.0, 0);
    }

    fn admitted(p: &mut Pacer, times: impl IntoIterator<Item = u64>) -> Vec<u64> {
        times.into_iter().filter(|t| p.admit(*t)).collect()
    }

    #[test]
    fn pacer_caps_rate() {
        let mut p = Pacer::new(30);
        assert_eq!(admitted(&mut p, [0, 10, 33, 34, 67]), [0, 33, 67]);
        // The same time twice: one slot.
        assert_eq!(admitted(&mut Pacer::new(30), [0, 0]), [0]);
    }

    /// 30 fps input stamped to whole ms (0, 33, 67, 100, …) keeps every frame.
    #[test]
    fn pacer_keeps_steady_30fps() {
        let times: Vec<u64> = (0..90).map(|i| (i as f64 * 1000.0 / 30.0).round() as u64).collect();
        assert_eq!(admitted(&mut Pacer::new(30), times.clone()), times);
        // A little jitter too.
        let jittered: Vec<u64> = times.iter().enumerate().map(|(i, t)| t + (i as u64 % 3) * 5).collect();
        assert_eq!(admitted(&mut Pacer::new(30), jittered.clone()), jittered);
    }

    /// Faster input gets one frame per slot of a fixed grid: 60 fps for 3 s gives 90.
    #[test]
    fn pacer_halves_60fps_on_a_fixed_grid() {
        let times = (0..180).map(|i| (i as f64 * 1000.0 / 60.0).round() as u64);
        let kept = admitted(&mut Pacer::new(30), times);
        assert!((89..=91).contains(&kept.len()), "{} frames", kept.len());
        let slots: Vec<u64> = kept.iter().map(|t| (*t as f64 / (1000.0 / 30.0)).round() as u64).collect();
        assert!(slots.windows(2).all(|s| s[1] > s[0]), "two frames in one slot: {kept:?}");
        // After a still stretch the grid stays where it was: 1000 is slot 30, 1017 slot 31.
        let mut p = Pacer::new(30);
        assert_eq!(admitted(&mut p, [0, 1000, 1010, 1017, 1040, 1051]), [0, 1000, 1017, 1051]);
    }

    #[test]
    fn clock_keeps_still_stretches() {
        let mut c = TakeClock::new();
        assert_eq!(c.frame_time(0.0, true), Some(0));
        assert_eq!(c.frame_time(0.1, true), Some(100));
        c.pause();
        c.set_segment_length(Some(5000.0));
        c.resume();
        assert_eq!(c.frame_time(20.0, true), Some(5000));
    }

    #[test]
    fn points_from_physical_on_two_scales() {
        let m = [
            (
                pb(0, 0, 2560, 1600),
                Rect { x: 0.0, y: 0.0, w: 1706.67, h: 1066.67 },
                1.5,
            ),
            (
                pb(2560, 0, 4480, 1080),
                Rect { x: 1706.67, y: 0.0, w: 1920.0, h: 1080.0 },
                1.0,
            ),
        ];
        let p = to_points(1500, 900, &m).unwrap();
        assert!((p.x - 1000.0).abs() < 1e-6 && (p.y - 600.0).abs() < 1e-6);
        let p = to_points(2660, 100, &m).unwrap();
        assert!((p.x - 1806.67).abs() < 1e-6 && (p.y - 100.0).abs() < 1e-6);
        assert!(to_points(5000, 0, &m).is_none());
    }

    #[test]
    fn mixer_fills_silence_by_clock() {
        let mut m = Mixer::new(2);
        m.push(0, &vec![0.5f32; 480 * 2]);
        let out = m.take(960);
        assert_eq!(out.len(), 1920);
        assert!(out[..960].iter().all(|s| *s == 16384));
        assert!(out[960..].iter().all(|s| *s == 0));
    }

    #[test]
    fn mixer_adds_and_clamps() {
        let mut m = Mixer::new(2);
        m.push(0, &[0.75, -0.75]);
        m.push(1, &[0.75, -0.75]);
        assert_eq!(m.take(1), [i16::MAX, -i16::MAX]);
    }

    #[test]
    fn mixer_keeps_at_most_two_seconds() {
        let mut m = Mixer::new(1);
        m.push(0, &vec![0.5f32; MIX_RATE as usize * 2 * 2]);
        m.push(0, &[1.0, 1.0]);
        let out = m.take(MIX_RATE as usize * 2);
        assert_eq!(out.len(), MIX_RATE as usize * 4);
        assert_eq!(out[out.len() - 1], i16::MAX);
        assert!(m.take(1).iter().all(|s| *s == 0));
        m.push(0, &[0.5, 0.5]);
        m.clear();
        assert_eq!(m.take(1), [0, 0]);
        m.push(0, &[0.5, 0.5]);
        m.clear_source(0);
        assert_eq!(m.take(1), [0, 0]);
    }

    #[test]
    fn mixer_keeps_little_ahead_of_the_clock() {
        // 2 s queued: older 0.25, the newest 150 ms 0.5.
        let all = MIX_RATE as usize * 2;
        let mut samples = vec![0.25f32; (all - MIX_KEEP_FRAMES) * 2];
        samples.extend(vec![0.5f32; MIX_KEEP_FRAMES * 2]);
        let mut m = Mixer::new(2);
        m.push(0, &samples);
        assert!(m.take(10).iter().all(|s| *s == 8192));
        let kept = m.take(MIX_KEEP_FRAMES);
        assert!(kept.iter().all(|s| *s == 16384));
        assert_eq!(m.take(1), [0, 0]);
    }

    #[test]
    fn frames_due_counts_48k() {
        assert_eq!(frames_due(1000, 0), 48000);
        assert_eq!(frames_due(1000, 47000), 1000);
        assert_eq!(frames_due(10, 48000), 0);
    }

    #[test]
    fn consent_value_maps_to_permission() {
        assert_eq!(consent(Some("Allow"), Some("Allow")), Permission::Allowed);
        assert_eq!(consent(Some("Deny"), None), Permission::Denied);
        assert_eq!(consent(Some("Deny"), Some("Allow")), Permission::Denied);
        assert_eq!(consent(Some("Allow"), Some("Deny")), Permission::Denied);
        assert_eq!(consent(None, None), Permission::Allowed);
    }
}
