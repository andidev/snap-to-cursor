//! The recorders' platform-neutral pure parts, kept apart from the capture APIs so they can be
//! tested without hardware: take-time accounting across pauses, the tap's frame rate and size,
//! the cursor box, the recording size and which of our windows a display recording leaves out.
//!
//! The frame fitting, click ring, pacing and audio mixing are for the Windows and Linux
//! recorders; on the Mac, ScreenCaptureKit and AVFoundation do those, so they are marked
//! `allow(dead_code)` there and still tested on every platform.

use std::collections::VecDeque;

use crate::recording::sidecar::Track;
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

    /// Whether take time runs: not paused, and the stretch has its first frame. Before that
    /// first frame, take time stands still.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn started(&self) -> bool {
        !self.paused && self.seg_first.is_some()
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

/// Which listed windows (`(owner pid, title)` each) to leave out of a display recording:
/// only `own_pid`'s windows whose title is exactly one of `titles`. (The ScreenCast portal
/// can't leave windows out, so Linux has no use for it.)
#[cfg_attr(target_os = "linux", allow(dead_code))]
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

/// Copies a frame of any size top-left onto a `w`×`h` BGRA canvas (stride w*4): cropped when
/// larger, black where smaller.
#[cfg_attr(target_os = "macos", allow(dead_code))]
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

/// [`fit_frame`] for a source whose pixels are opaque already (Windows.Graphics.Capture's
/// BGRA): rows are copied as they are and only the padding is written (opaque black), into
/// `out`'s existing allocation. No zero-fill and no per-pixel alpha pass: a full-display frame
/// took 5 ms with them (docs/perf/windows-recording-cpu-2026-12-07.md).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn fit_frame_opaque(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_stride: usize,
    w: u32,
    h: u32,
    out: &mut Vec<u8>,
) {
    const BLACK: [u8; 4] = [0, 0, 0, 255];
    out.clear();
    out.reserve(w as usize * h as usize * 4);
    let copy_w = src_w.min(w) as usize * 4;
    for y in 0..h as usize {
        let row = (y < src_h as usize)
            .then(|| src.get(y * src_stride..y * src_stride + copy_w))
            .flatten();
        match row {
            Some(s) => {
                out.extend_from_slice(s);
                for _ in src_w.min(w)..w {
                    out.extend_from_slice(&BLACK);
                }
            }
            None => (0..w).for_each(|_| out.extend_from_slice(&BLACK)),
        }
    }
}

/// How long the click ring takes to fade out.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub const RING_MS: u64 = 400;

/// Draws the click ring (Show clicks) into a BGRA frame: a ring of radius 18 px × scale,
/// 3 px × scale wide, around (x, y), fading out over 400 ms of `age_ms`. Colour: `#ff3b30` at
/// 85 % alpha, blended.
#[cfg_attr(target_os = "macos", allow(dead_code))]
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
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Pacer {
    interval_ms: f64,
    /// The first slot still free.
    next_slot: u64,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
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

/// The take's audio rate (Hz); both channels of the mix are at this rate.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub const MIX_RATE: u64 = 48_000;
/// The most a source keeps queued (frames), so an unpulled mix can't grow without bound.
#[cfg_attr(target_os = "macos", allow(dead_code))]
const MIX_QUEUE_FRAMES: usize = 2 * MIX_RATE as usize;
/// The most a source keeps queued after a `take` (frames): 150 ms ahead of the take clock.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub const MIX_KEEP_FRAMES: usize = MIX_RATE as usize * 150 / 1000;

/// What the mixer hands out for a stretch of the take: the mix, and each source alone
/// (interleaved stereo i16, equal lengths).
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Debug, Default, PartialEq)]
pub struct Split {
    pub mix: Vec<i16>,
    pub mic: Vec<i16>,
    pub computer: Vec<i16>,
}

/// Mixes queued float stereo 48 kHz from each source into `n` frames, zero-filling a source
/// that is short, and clamps to i16.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Mixer {
    /// Interleaved stereo samples per source.
    queues: Vec<VecDeque<f32>>,
    /// Muted sources: what they push is dropped, so the mix has silence in their place.
    muted: Vec<bool>,
    /// Every source but this one (the mic) is muted: computer audio, which may span several
    /// sources and gain more while muted.
    others_muted_but: Option<usize>,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
impl Mixer {
    pub fn new(sources: usize) -> Mixer {
        Mixer {
            queues: (0..sources).map(|_| VecDeque::new()).collect(),
            muted: vec![false; sources],
            others_muted_but: None,
        }
    }

    /// Queues interleaved stereo samples of `source`, dropping the oldest past two seconds.
    pub fn push(&mut self, source: usize, samples: &[f32]) {
        let Some(q) = self.queues.get_mut(source) else {
            return;
        };
        if self.muted[source] || self.others_muted_but.is_some_and(|keep| keep != source) {
            return;
        }
        q.extend(samples);
        let max = MIX_QUEUE_FRAMES * 2;
        if q.len() > max {
            let extra = q.len() - max;
            q.drain(..extra);
        }
    }

    /// The next `frames` stereo frames, interleaved. Recording uses `take_split`.
    #[cfg(test)]
    pub fn take(&mut self, frames: usize) -> Vec<i16> {
        self.take_split(frames, usize::MAX).mix
    }

    /// The next `frames` stereo frames as the mix, the `mic` source alone, and every other
    /// source summed (computer audio). Drains and keeps exactly as `take` does.
    pub fn take_split(&mut self, frames: usize, mic: usize) -> Split {
        let mut mix = vec![0f32; frames * 2];
        let mut mic_pcm = vec![0f32; frames * 2];
        let mut computer = vec![0f32; frames * 2];
        for (i, q) in self.queues.iter_mut().enumerate() {
            let n = q.len().min(mix.len());
            let apart = if i == mic { &mut mic_pcm } else { &mut computer };
            for ((m, a), s) in mix.iter_mut().zip(apart.iter_mut()).zip(q.drain(..n)) {
                *m += s;
                *a += s;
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
        let pcm = |v: Vec<f32>| -> Vec<i16> {
            v.into_iter().map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16).collect()
        };
        Split { mix: pcm(mix), mic: pcm(mic_pcm), computer: pcm(computer) }
    }

    /// Drops everything queued (a pause).
    pub fn clear(&mut self) {
        for q in &mut self.queues {
            q.clear();
        }
    }

    /// Mutes or unmutes `source` (the mic): muting drops what it has queued too.
    pub fn set_muted(&mut self, source: usize, muted: bool) {
        if let Some(m) = self.muted.get_mut(source) {
            *m = muted;
            if muted {
                self.queues[source].clear();
            }
        }
    }

    /// Mutes or unmutes every source but `keep` (the mic): computer audio, however many output
    /// devices it records, and any added while muted. Muting drops what they have queued too;
    /// `keep`'s own mute is left as it is.
    pub fn set_others_muted(&mut self, keep: usize, muted: bool) {
        self.others_muted_but = muted.then_some(keep);
        if muted {
            for (i, q) in self.queues.iter_mut().enumerate() {
                if i != keep {
                    q.clear();
                }
            }
        }
    }

    /// Drops what one source has queued (the mic, when it is dropped).
    pub fn clear_source(&mut self, source: usize) {
        if let Some(q) = self.queues.get_mut(source) {
            q.clear();
        }
    }

    /// A new source, mixed in like the others; its index. For sources that come and go during a
    /// take (one per output device), so each keeps its own queue.
    pub fn add_source(&mut self) -> usize {
        self.queues.push(VecDeque::new());
        self.muted.push(false);
        self.queues.len() - 1
    }
}

/// The frames due by take time `t_ms` at 48 kHz, minus those already emitted.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn frames_due(t_ms: u64, emitted: u64) -> usize {
    (t_ms * MIX_RATE / 1000).saturating_sub(emitted) as usize
}

/// One source's file beside the take (a sidecar) as a recorder writes it: beside, as
/// `<name>.part`, until `finish` renames it to [`SidecarSink::path`]. Dropped unfinished, or
/// failing to finish, it leaves nothing.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
pub trait SidecarSink {
    /// 16-bit interleaved stereo PCM at 48 kHz starting at take time `start_ms`.
    fn write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()>;
    /// Ends the file at take time `end_ms` and renames it into place.
    fn finish(self, end_ms: u64) -> anyhow::Result<()>
    where
        Self: Sized;
    /// Where the finished file is.
    fn path(&self) -> &std::path::Path;
}

/// A take's two sidecars, `mic` and `computer`, each its source alone at the mix's take time.
/// Only a take with both sources has them. Either one failing (to open, write or finish)
/// leaves both out; the take goes on.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
pub struct Sidecars<S: SidecarSink> {
    /// (mic, computer), while both are written.
    pair: Option<(S, S)>,
}

impl<S: SidecarSink> Default for Sidecars<S> {
    fn default() -> Self {
        Sidecars { pair: None }
    }
}

#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
impl<S: SidecarSink> Sidecars<S> {
    /// Sidecars made by `make` when both sources opened; else none.
    pub fn open(
        mic: bool,
        computer: bool,
        mut make: impl FnMut(Track) -> anyhow::Result<S>,
    ) -> Sidecars<S> {
        if !(mic && computer) {
            return Sidecars::default();
        }
        let pair = make(Track::Mic).and_then(|m| Ok((m, make(Track::Computer)?)));
        match pair {
            Ok(pair) => Sidecars { pair: Some(pair) },
            Err(e) => {
                eprintln!("recording: the sources apart can't be written: {e:#}");
                Sidecars::default()
            }
        }
    }

    /// Whether the sidecars are being written.
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.pair.is_some()
    }

    /// Each source of `split` at `start_ms`, as the mix is written there. A failed write
    /// leaves both out.
    pub fn write(&mut self, start_ms: u64, split: &Split) {
        let Some((mic, computer)) = self.pair.as_mut() else {
            return;
        };
        let written = mic
            .write(start_ms, &split.mic)
            .and_then(|()| computer.write(start_ms, &split.computer));
        if let Err(e) = written {
            eprintln!("recording: the sources apart weren't kept: {e:#}");
            // Dropped unfinished: their `.part` files go.
            self.pair = None;
        }
    }

    /// Ends both at `end_ms`, one after the other. Whether both were kept: one that can't
    /// finish takes the other out too.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn finish(self, end_ms: u64) -> bool {
        self.settle(|mic, computer| {
            // Failing, the computer one is dropped unfinished.
            mic.finish(end_ms)?;
            computer.finish(end_ms)
        })
    }

    /// As [`Sidecars::finish`], the two at once, each on its own thread: a finish that waits
    /// on its encoder doesn't wait for the other's first.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    pub fn finish_at_once(self, end_ms: u64) -> bool
    where
        S: Send,
    {
        self.settle(|mic, computer| {
            std::thread::scope(|s| {
                let computer = s.spawn(move || computer.finish(end_ms));
                let mic = mic.finish(end_ms);
                // Both are waited for, whichever fails first.
                let computer = computer
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("a sidecar's finish panicked")));
                mic.and(computer)
            })
        })
    }

    /// Both finished by `finish`; on a failure, a file either left is removed.
    fn settle(self, finish: impl FnOnce(S, S) -> anyhow::Result<()>) -> bool {
        let Some((mic, computer)) = self.pair else {
            return false;
        };
        let paths = [mic.path().to_path_buf(), computer.path().to_path_buf()];
        match finish(mic, computer) {
            Ok(()) => true,
            Err(e) => {
                for p in &paths {
                    let _ = std::fs::remove_file(p);
                }
                eprintln!("recording: the sources apart weren't kept: {e:#}");
                false
            }
        }
    }
}

/// The silence that ends a sidecar at take time `end_ms` once `written` frames are in, so it
/// lasts as the take: chunks of at most a second, each right after the last, as (take ms,
/// frames).
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
pub fn sidecar_padding(end_ms: u64, written: u64) -> Vec<(u64, usize)> {
    let mut due = frames_due(end_ms, written);
    let mut at = written;
    let mut chunks = Vec::new();
    while due > 0 {
        let n = due.min(MIX_RATE as usize);
        chunks.push((at * 1000 / MIX_RATE, n));
        at += n as u64;
        due -= n;
    }
    chunks
}

/// What an export keeps of a decoded chunk of 48 kHz audio.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmCut {
    /// The chunk starts at or past the end: the audio is done.
    End,
    /// Nothing of the chunk is in the range.
    Skip,
    /// Its frames `skip..keep`, written at `at` (100 ns units).
    Keep { skip: usize, keep: usize, at: i64 },
}

/// What is kept of a chunk of `frames` frames stamped `stamp`, for the range `start..end` (all
/// times in 100 ns units): the frames before `start` and from `end` on are left out.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn pcm_cut(stamp: i64, frames: i64, start: i64, end: i64) -> PcmCut {
    let rate = MIX_RATE as i64;
    let to_hns = |n: i64| n * 10_000_000 / rate;
    let to_frames = |hns: i64| (hns * rate + 5_000_000) / 10_000_000;
    if stamp >= end {
        return PcmCut::End;
    }
    if stamp + to_hns(frames) <= start {
        return PcmCut::Skip;
    }
    let skip = if stamp < start {
        to_frames(start - stamp).min(frames)
    } else {
        0
    };
    let keep = to_frames(end - stamp).min(frames);
    if keep <= skip {
        return PcmCut::Skip;
    }
    PcmCut::Keep {
        skip: skip as usize,
        keep: keep as usize,
        at: stamp.max(start),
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

    #[test]
    fn take_time_runs_from_each_stretch_first_frame() {
        let mut c = TakeClock::new();
        assert!(!c.started());
        assert_eq!(c.frame_time(99.9, false), None);
        assert!(!c.started());
        c.frame_time(100.0, true);
        assert!(c.started());
        c.pause();
        assert!(!c.started());
        c.resume();
        assert!(!c.started());
        c.frame_time(101.0, true);
        assert!(c.started());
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
    fn fit_frame_opaque_matches_fit_frame_for_opaque_sources() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        // Cropped, padded on both sides, and a padded stride: the same bytes as fit_frame.
        let mut src = vec![255u8; 32 * 3];
        src[16..32].fill(7);
        for (sw, sh, w, h) in [(4, 3, 2, 2), (4, 3, 6, 5), (4, 3, 4, 3)] {
            fit_frame(&src, sw, sh, 32, w, h, &mut a);
            fit_frame_opaque(&src, sw, sh, 32, w, h, &mut b);
            assert_eq!(a, b, "{sw}x{sh} -> {w}x{h}");
        }
        // A reused buffer keeps its allocation.
        let cap = b.capacity();
        fit_frame_opaque(&src, 4, 3, 32, 4, 3, &mut b);
        assert_eq!(b.capacity(), cap);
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
    fn split_mix_equals_take() {
        let (mut a, mut b) = (Mixer::new(2), Mixer::new(2));
        for m in [&mut a, &mut b] {
            m.push(0, &vec![0.25; 200]);
            m.push(1, &vec![0.5; 200]);
        }
        assert_eq!(a.take_split(100, 1).mix, b.take(100));
    }

    #[test]
    fn split_keeps_sources_apart() {
        let mut m = Mixer::new(2);
        m.push(0, &vec![0.25; 200]);
        m.push(1, &vec![0.5; 200]);
        let s = m.take_split(100, 1);
        let q = |v: f32| (v * i16::MAX as f32).round() as i16;
        assert_eq!(s.mic.len(), 200);
        assert_eq!(s.computer.len(), 200);
        assert!(s.mic.iter().all(|&x| x == q(0.5)));
        assert!(s.computer.iter().all(|&x| x == q(0.25)));
    }

    #[test]
    fn split_silences_a_muted_source() {
        let mut m = Mixer::new(2);
        m.set_muted(1, true);
        m.push(0, &vec![0.25; 200]);
        m.push(1, &vec![0.5; 200]);
        let s = m.take_split(100, 1);
        assert!(s.mic.iter().all(|&x| x == 0));
        assert!(s.computer.iter().any(|&x| x != 0));
        m.set_muted(1, false);
        m.set_others_muted(1, true);
        m.push(0, &vec![0.25; 200]);
        m.push(1, &vec![0.5; 200]);
        let s = m.take_split(100, 1);
        assert!(s.computer.iter().all(|&x| x == 0));
        assert!(s.mic.iter().any(|&x| x != 0));
    }

    #[test]
    fn split_short_source_zero_fills() {
        let mut m = Mixer::new(2);
        m.push(0, &vec![0.25; 60]);
        m.push(1, &vec![0.5; 200]);
        let s = m.take_split(100, 1);
        assert_eq!((s.mix.len(), s.mic.len(), s.computer.len()), (200, 200, 200));
        assert!(s.computer[..60].iter().all(|&x| x != 0));
        assert!(s.computer[60..].iter().all(|&x| x == 0));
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
    fn mixer_added_source_mixes_in() {
        let mut m = Mixer::new(2);
        let extra = m.add_source();
        assert_eq!(extra, 2);
        m.push(0, &[0.25, 0.25]);
        m.push(extra, &[0.25, -0.5]);
        assert_eq!(m.take(1), vec![(0.5 * i16::MAX as f32).round() as i16, (-0.25 * i16::MAX as f32).round() as i16]);
        m.push(extra, &[0.5, 0.5]);
        m.clear_source(extra);
        assert_eq!(m.take(1), vec![0, 0]);
    }

    #[test]
    fn mixer_mutes_every_source_but_the_mic() {
        let mut m = Mixer::new(2);
        m.push(0, &[0.5, 0.5]);
        m.set_others_muted(1, true);
        // What computer audio had queued is gone, and what it pushes now too, on a device
        // added while muted as well; the mic goes on.
        let extra = m.add_source();
        m.push(0, &[0.5, 0.5]);
        m.push(extra, &[0.5, 0.5]);
        m.push(1, &[0.25, 0.25]);
        assert_eq!(m.take(1), [8192, 8192]);
        // The mic's own mute stays apart: unmuting computer audio leaves it muted.
        m.set_muted(1, true);
        m.set_others_muted(1, false);
        m.push(0, &[0.25, 0.25]);
        m.push(extra, &[0.25, 0.25]);
        m.push(1, &[0.25, 0.25]);
        assert_eq!(m.take(1), [16384, 16384]);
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
    fn a_muted_source_is_silence_and_the_other_goes_on() {
        let mut m = Mixer::new(2);
        m.push(0, &[0.25, 0.25]);
        m.push(1, &[0.5, 0.5]);
        // Muting drops what the mic had queued, and what it pushes meanwhile.
        m.set_muted(1, true);
        m.push(1, &[0.5, 0.5]);
        let q = (0.25 * i16::MAX as f32).round() as i16;
        assert_eq!(m.take(1), vec![q, q]);
        assert_eq!(m.take(1), vec![0, 0]);
        // Unmuted: it is in the mix again.
        m.set_muted(1, false);
        m.push(1, &[0.5, 0.5]);
        let h = (0.5 * i16::MAX as f32).round() as i16;
        assert_eq!(m.take(1), vec![h, h]);
        // Out of range: nothing happens.
        m.set_muted(5, true);
    }

    /// A source added mid-take (an output device plugged in) is computer audio from its first
    /// push, beside the sources there before; muted computer audio covers it too.
    #[test]
    fn a_source_added_mid_take_is_computer_audio() {
        // 0 computer audio, 1 the mic.
        let mut m = Mixer::new(2);
        m.push(0, &[0.25, 0.25]);
        m.push(1, &[0.5, 0.5]);
        let pcm = |v: f32| (v * i16::MAX as f32).round() as i16;
        let (q, h) = (pcm(0.25), pcm(0.5));
        assert_eq!(m.take_split(1, 1).computer, [q, q]);
        let added = m.add_source();
        assert_eq!(added, 2);
        m.push(0, &[0.125, 0.125]);
        m.push(1, &[0.5, 0.5]);
        m.push(added, &[0.125, 0.125]);
        let s = m.take_split(1, 1);
        assert_eq!(s.computer, [q, q], "both output devices, summed");
        assert_eq!(s.mic, [h, h], "the mic alone");
        assert_eq!(s.mix, [pcm(0.75), pcm(0.75)]);
        // Computer audio muted: the added one too, and one added while muted.
        m.set_others_muted(1, true);
        let later = m.add_source();
        for src in [0, added, later] {
            m.push(src, &[0.5, 0.5]);
        }
        m.push(1, &[0.25, 0.25]);
        let s = m.take_split(1, 1);
        assert_eq!(s.computer, [0, 0]);
        assert_eq!(s.mic, [q, q]);
    }

    /// A sidecar sink that logs what it is given, made to fail where asked.
    struct FakeSink {
        track: Track,
        path: std::path::PathBuf,
        log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        fail_write: bool,
        fail_finish: bool,
        done: bool,
    }

    impl SidecarSink for FakeSink {
        fn write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()> {
            anyhow::ensure!(!self.fail_write, "disk full");
            self.log.borrow_mut().push(format!("{:?} {start_ms} {:?}", self.track, pcm));
            Ok(())
        }

        fn finish(mut self, end_ms: u64) -> anyhow::Result<()> {
            self.done = true;
            anyhow::ensure!(!self.fail_finish, "can't finalize");
            std::fs::write(&self.path, b"m4a")?;
            self.log.borrow_mut().push(format!("{:?} finished at {end_ms}", self.track));
            Ok(())
        }

        fn path(&self) -> &std::path::Path {
            &self.path
        }
    }

    impl Drop for FakeSink {
        fn drop(&mut self) {
            if !self.done {
                self.log.borrow_mut().push(format!("{:?} dropped", self.track));
            }
        }
    }

    type Log = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

    /// Sidecars in `dir` whose sinks fail as `fail` says (track, on write, on finish).
    fn sidecars(
        dir: &std::path::Path,
        mic: bool,
        computer: bool,
        fail: Option<(Track, bool, bool)>,
        fail_make: Option<Track>,
    ) -> (Sidecars<FakeSink>, Log) {
        let log = Log::default();
        let to = log.clone();
        let dir = dir.to_path_buf();
        let s = Sidecars::open(mic, computer, |t| {
            to.borrow_mut().push(format!("{t:?} made"));
            anyhow::ensure!(fail_make != Some(t), "no encoder");
            let (fail_write, fail_finish) = match fail {
                Some((f, w, e)) if f == t => (w, e),
                _ => (false, false),
            };
            Ok(FakeSink {
                track: t,
                path: dir.join(format!("{}.m4a", crate::recording::sidecar::stem(t))),
                log: to.clone(),
                fail_write,
                fail_finish,
                done: false,
            })
        });
        (s, log)
    }

    fn split(mic: i16, computer: i16) -> Split {
        Split {
            mix: vec![mic + computer; 2],
            mic: vec![mic; 2],
            computer: vec![computer; 2],
        }
    }

    #[test]
    fn sidecars_only_for_a_take_with_both_sources() {
        let d = tempfile::tempdir().unwrap();
        for (mic, computer) in [(true, false), (false, true), (false, false)] {
            let (s, log) = sidecars(d.path(), mic, computer, None, None);
            assert!(!s.is_open());
            assert!(log.borrow().is_empty(), "{mic} {computer}: {:?}", log.borrow());
            assert!(!s.finish(1000));
        }
        let (s, log) = sidecars(d.path(), true, true, None, None);
        assert!(s.is_open());
        assert_eq!(*log.borrow(), ["Mic made", "Computer made"]);
    }

    #[test]
    fn sidecars_get_each_source_at_the_mix_time() {
        let d = tempfile::tempdir().unwrap();
        let (mut s, log) = sidecars(d.path(), true, true, None, None);
        s.write(40, &split(3, 5));
        s.write(60, &split(0, 7));
        assert!(s.finish(80));
        assert_eq!(
            log.borrow()[2..],
            [
                "Mic 40 [3, 3]",
                "Computer 40 [5, 5]",
                "Mic 60 [0, 0]",
                "Computer 60 [7, 7]",
                "Mic finished at 80",
                "Computer finished at 80",
            ]
        );
        assert!(d.path().join("mic.m4a").exists() && d.path().join("computer.m4a").exists());
    }

    /// A sidecar that can't be written leaves both out, and the take goes on.
    #[test]
    fn a_failed_sidecar_leaves_both_out() {
        let d = tempfile::tempdir().unwrap();
        let (mut s, log) = sidecars(d.path(), true, true, Some((Track::Computer, true, false)), None);
        s.write(0, &split(1, 1));
        assert!(!s.is_open());
        assert_eq!(log.borrow()[3..], ["Mic dropped", "Computer dropped"]);
        // Later writes and the finish do nothing.
        s.write(20, &split(1, 1));
        assert!(!s.finish(40));
        assert_eq!(log.borrow().len(), 5);

        // One that can't be made: the other is dropped too.
        let (s, log) = sidecars(d.path(), true, true, None, Some(Track::Computer));
        assert!(!s.is_open());
        assert_eq!(*log.borrow(), ["Mic made", "Computer made", "Mic dropped"]);

        // One that can't be finished: the other, finished already, is removed.
        let (mut s, _) = sidecars(d.path(), true, true, Some((Track::Computer, false, true)), None);
        s.write(0, &split(1, 1));
        assert!(!s.finish(20));
        assert!(!d.path().join("mic.m4a").exists());
        assert!(!d.path().join("computer.m4a").exists());
        // And the other way round: the second is dropped unfinished.
        let (s, log) = sidecars(d.path(), true, true, Some((Track::Mic, false, true)), None);
        assert!(!s.finish(20));
        assert_eq!(log.borrow()[2..], ["Computer dropped"]);
        assert!(!d.path().join("mic.m4a").exists());
    }

    /// A sink whose finish takes 200 ms, counting how many finish at once.
    struct SlowSink {
        path: std::path::PathBuf,
        busy: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        most: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        fail: bool,
    }

    impl SidecarSink for SlowSink {
        fn write(&mut self, _start_ms: u64, _pcm: &[i16]) -> anyhow::Result<()> {
            Ok(())
        }

        fn finish(self, _end_ms: u64) -> anyhow::Result<()> {
            use std::sync::atomic::Ordering::SeqCst;
            let now = self.busy.fetch_add(1, SeqCst) + 1;
            self.most.fetch_max(now, SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(200));
            self.busy.fetch_sub(1, SeqCst);
            anyhow::ensure!(!self.fail, "can't finalize");
            std::fs::write(&self.path, b"webm")?;
            Ok(())
        }

        fn path(&self) -> &std::path::Path {
            &self.path
        }
    }

    /// Finished at once, the two finishes overlap; either failing still leaves neither.
    #[test]
    fn sidecars_finish_at_once() {
        for fail in [None, Some(Track::Mic), Some(Track::Computer)] {
            let d = tempfile::tempdir().unwrap();
            let busy = std::sync::Arc::default();
            let most = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let s = Sidecars::open(true, true, |t| {
                Ok(SlowSink {
                    path: d.path().join(format!("{}.webm", crate::recording::sidecar::stem(t))),
                    busy: std::sync::Arc::clone(&busy),
                    most: most.clone(),
                    fail: fail == Some(t),
                })
            });
            let kept = s.finish_at_once(1000);
            assert_eq!(most.load(std::sync::atomic::Ordering::SeqCst), 2, "{fail:?}");
            let files = [d.path().join("mic.webm").exists(), d.path().join("computer.webm").exists()];
            if fail.is_none() {
                assert!(kept);
                assert_eq!(files, [true, true]);
            } else {
                assert!(!kept, "{fail:?}");
                assert_eq!(files, [false, false], "{fail:?}");
            }
        }
    }

    /// 100 ns units for `ms`.
    fn hns(ms: i64) -> i64 {
        ms * 10_000
    }

    #[test]
    fn pcm_cut_keeps_what_is_in_the_trim() {
        let (start, end) = (hns(500), hns(1500));
        // At or past the end: done.
        assert_eq!(pcm_cut(end, 960, start, end), PcmCut::End);
        // Wholly before the start.
        assert_eq!(pcm_cut(hns(400), 960, start, end), PcmCut::Skip);
        assert_eq!(pcm_cut(hns(480), 960, start, end), PcmCut::Skip);
        // Across the start: the frames before it are left out.
        assert_eq!(
            pcm_cut(hns(490), 9600, start, end),
            PcmCut::Keep { skip: 480, keep: 9600, at: start }
        );
        // Across the end: the frames after it are left out.
        assert_eq!(
            pcm_cut(hns(1490), 9600, start, end),
            PcmCut::Keep { skip: 0, keep: 480, at: hns(1490) }
        );
        // Within.
        assert_eq!(
            pcm_cut(hns(1000), 960, start, end),
            PcmCut::Keep { skip: 0, keep: 960, at: hns(1000) }
        );
        // A trim shorter than a frame keeps nothing.
        assert_eq!(pcm_cut(hns(400), 96_000, start, start + 100), PcmCut::Skip);
    }

    /// A sidecar is padded with silence up to the take's end, a second at most at a time,
    /// each chunk right after what was written.
    #[test]
    fn sidecar_padding_reaches_the_end() {
        // Nothing written (a source never heard): silence the take's length.
        assert_eq!(sidecar_padding(2500, 0), [(0, 48_000), (1000, 48_000), (2000, 24_000)]);
        // After 100 ms written.
        assert_eq!(sidecar_padding(120, 4800), [(100, 960)]);
        // At or past the end already: nothing.
        assert!(sidecar_padding(100, 4800).is_empty());
        assert!(sidecar_padding(100, 9600).is_empty());
        // The chunks add up to exactly what is due.
        let total: usize = sidecar_padding(61_234, 1234).iter().map(|c| c.1).sum();
        assert_eq!(total, frames_due(61_234, 1234));
    }
}
