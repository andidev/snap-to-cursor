//! The Windows recorder's capture side: what a source is to Windows.Graphics.Capture (item,
//! settings, geometry), the state the capture callbacks, the writer, the click hook and the
//! poll share, and the frame callback (take time, the click ring, tap frames).
//!
//! Everything here only sends on the session's channel; nothing calls back into the session.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use scap_direct3d::{Frame, PixelFormat, Settings};
use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, IsWindow};

use super::capture_rules::{
    cursor_box, downscale_bgra, recording_size, TakeClock, TAP_FPS, TAP_MAX_EDGE,
};
use super::windows::monitor_item;
use super::capture_rules::{draw_ring, fit_frame, fit_frame_opaque, RING_MS};
use super::windows_rules::{area_box, to_points, PhysBox};
use super::perf_rec::{self, Stage};
use super::windows_writer::WriterMsg;
use crate::recording::model::Source;
use crate::recording::recorder::{RecorderEvent, StartOptions};
use crate::recording::tap::TapFrame;
use crate::screenshot::{windows_grab, Rect};

/// Frame callback failures in a row (about a second at 30 fps) before the take fails.
const FRAME_ERRORS: u32 = 30;

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Now on the performance counter, in seconds: the clock of WGC's `SystemRelativeTime`.
pub(super) fn qpc_seconds() -> f64 {
    let (mut count, mut freq) = (0i64, 0i64);
    // SAFETY: plain queries with out-parameters.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    count as f64 / freq.max(1) as f64
}

/// The displays as (physical box, frame in points, scale).
pub(super) type Monitors = Vec<(PhysBox, Rect, f64)>;

pub(super) fn monitors() -> Monitors {
    windows_grab::monitors()
        .iter()
        .map(|m| {
            let b = PhysBox {
                left: m.phys.x,
                top: m.phys.y,
                right: m.phys.x + m.phys.w,
                bottom: m.phys.y + m.phys.h,
            };
            (b, m.frame(), m.scale)
        })
        .collect()
}

/// A physical rectangle (a window) in points, through the display holding its centre (the
/// first one when none does), with that display's scale.
pub(super) fn phys_to_points(b: PhysBox, monitors: &Monitors) -> Option<(Rect, f64)> {
    let (cx, cy) = ((b.left + b.right) / 2, (b.top + b.bottom) / 2);
    let (mb, mr, s) = monitors
        .iter()
        .find(|(m, _, _)| cx >= m.left && cx < m.right && cy >= m.top && cy < m.bottom)
        .or_else(|| monitors.first())?;
    Some((
        Rect {
            x: mr.x + (b.left - mb.left) as f64 / s,
            y: mr.y + (b.top - mb.top) as f64 / s,
            w: (b.right - b.left) as f64 / s,
            h: (b.bottom - b.top) as f64 / s,
        },
        *s,
    ))
}

/// A window's visible frame (without the invisible resize borders), physical px.
pub(super) fn window_bounds(hwnd: isize) -> Option<PhysBox> {
    let mut r = RECT::default();
    // SAFETY: a plain query; a window closed meanwhile only fails it.
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as _),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(PhysBox {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}

/// Where the source is on screen and how it maps to recording px.
#[derive(Debug, Clone, Copy)]
pub(super) struct Geometry {
    /// Global points.
    pub rect: Rect,
    /// Recording px per point.
    pub scale: f64,
    /// The source's top-left in physical px.
    pub origin: (i32, i32),
    /// Recording px per physical px: 1, below only for a source past H.264's limits.
    pub px_per_phys: f64,
}

/// A source as Windows.Graphics.Capture records it.
pub(super) struct Plan {
    pub item: GraphicsCaptureItem,
    pub settings: Settings,
    pub geometry: Geometry,
    /// The take's size; `None` for a window, whose first frame sets it.
    pub size: Option<(u32, u32)>,
    /// The size for a take that got no frame at all.
    pub fallback: (u32, u32),
    /// Frames are shrunk to this long edge first (a source past H.264's limits). A window's
    /// first frame sets it.
    pub downscale: Option<u32>,
    /// The recorded window.
    pub window: Option<isize>,
}

/// The take's size for `w`×`h` physical px of a source of `points` at `scale`: the even
/// physical size, or less when that is past H.264's limits. Returns the size, recording px
/// per point and the long edge to shrink frames to first, if any.
fn take_size(w: i32, h: i32, points: (f64, f64), scale: f64) -> ((u32, u32), f64, Option<u32>) {
    let even = ((w.max(2) & !1) as u32, (h.max(2) & !1) as u32);
    let (capped, capped_scale) = recording_size(points, scale);
    if capped.0 < even.0 || capped.1 < even.1 {
        (capped, capped_scale, Some(capped.0.max(capped.1)))
    } else {
        (even, scale, None)
    }
}

/// The take's size for a window `w`×`h` physical px: as [`take_size`] gives it. Returns the
/// size, recording px per physical px and the long edge to shrink frames to first, if any.
fn window_size(w: u32, h: u32) -> ((u32, u32), f64, Option<u32>) {
    let (w, h) = (w.min(i32::MAX as u32) as i32, h.min(i32::MAX as u32) as i32);
    take_size(w, h, (w as f64, h as f64), 1.0)
}

fn settings(fps: u32) -> Settings {
    let can = |f: fn() -> windows::core::Result<bool>| f().unwrap_or(false);
    Settings {
        is_border_required: can(Settings::can_is_border_required).then_some(false),
        is_cursor_capture_enabled: can(Settings::can_is_cursor_capture_enabled).then_some(true),
        min_update_interval: can(Settings::can_min_update_interval)
            .then(|| Duration::from_secs_f64(1.0 / fps.max(1) as f64)),
        pixel_format: PixelFormat::B8G8R8A8Unorm,
        fps: Some(fps),
        ..Default::default()
    }
}

/// The capture item, settings and geometry for `opts.source`.
pub(super) fn plan(opts: &StartOptions, monitors: &Monitors) -> anyhow::Result<Plan> {
    let display = |id: u32| {
        windows_grab::monitors()
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow!("display {id} isn't available"))
    };
    let monitor_of = |b: PhysBox| -> anyhow::Result<GraphicsCaptureItem> {
        let centre = POINT {
            x: (b.left + b.right) / 2,
            y: (b.top + b.bottom) / 2,
        };
        // SAFETY: a plain query.
        let hmon = unsafe { MonitorFromPoint(centre, MONITOR_DEFAULTTONULL) };
        anyhow::ensure!(!hmon.is_invalid(), "the display isn't available");
        monitor_item(hmon).context("capturing the display")
    };
    let mut settings = settings(opts.fps);
    match &opts.source {
        Source::Display { id } => {
            let m = display(*id)?;
            let frame = m.frame();
            let (size, scale, downscale) =
                take_size(m.phys.w, m.phys.h, (frame.w, frame.h), m.scale);
            let b = PhysBox {
                left: m.phys.x,
                top: m.phys.y,
                right: m.phys.x + m.phys.w,
                bottom: m.phys.y + m.phys.h,
            };
            // An odd-sized display is trimmed to even on the GPU.
            settings.even_dimensions = true;
            Ok(Plan {
                item: monitor_of(b)?,
                settings,
                geometry: Geometry {
                    rect: frame,
                    scale,
                    origin: (m.phys.x, m.phys.y),
                    px_per_phys: size.0 as f64 / (m.phys.w & !1).max(2) as f64,
                },
                size: Some(size),
                fallback: size,
                downscale,
                window: None,
            })
        }
        Source::Area { display: id, rect } => {
            let m = display(*id)?;
            let mb = PhysBox {
                left: m.phys.x,
                top: m.phys.y,
                right: m.phys.x + m.phys.w,
                bottom: m.phys.y + m.phys.h,
            };
            let a = windows_grab::to_physical(*rect).ok_or_else(|| anyhow!("no display"))?;
            let area = PhysBox {
                left: a.x,
                top: a.y,
                right: a.x + a.w,
                bottom: a.y + a.h,
            };
            let crop = area_box(area, mb).ok_or_else(|| anyhow!("the area is off its display"))?;
            let (cw, ch) = (crop.right - crop.left, crop.bottom - crop.top);
            let s = m.scale;
            let frame = m.frame();
            let points = Rect {
                x: frame.x + crop.left as f64 / s,
                y: frame.y + crop.top as f64 / s,
                w: cw as f64 / s,
                h: ch as f64 / s,
            };
            let (size, scale, downscale) = take_size(cw, ch, (points.w, points.h), s);
            settings.crop = Some(D3D11_BOX {
                left: crop.left as u32,
                top: crop.top as u32,
                front: 0,
                right: crop.right as u32,
                bottom: crop.bottom as u32,
                back: 1,
            });
            Ok(Plan {
                item: monitor_of(mb)?,
                settings,
                geometry: Geometry {
                    rect: points,
                    scale,
                    origin: (mb.left + crop.left, mb.top + crop.top),
                    px_per_phys: size.0 as f64 / cw as f64,
                },
                size: Some(size),
                fallback: size,
                downscale,
                window: None,
            })
        }
        Source::Window { id, .. } => {
            let hwnd = *id as usize as isize;
            // SAFETY: a plain query on a handle that may be stale.
            let alive = unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool();
            let bounds = window_bounds(hwnd).filter(|_| alive);
            let bounds = bounds.ok_or_else(|| anyhow!("the window isn't available any more"))?;
            let (rect, scale) = phys_to_points(bounds, monitors)
                .ok_or_else(|| anyhow!("the window isn't on a display"))?;
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            // SAFETY: a live top-level window handle.
            let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(hwnd as _)) }
                .context("capturing the window")?;
            let s = item.Size()?;
            let fallback = window_size(s.Width.max(2) as u32, s.Height.max(2) as u32).0;
            settings.follow_item_size = true;
            Ok(Plan {
                item,
                settings,
                geometry: Geometry {
                    rect,
                    scale,
                    origin: (bounds.left, bounds.top),
                    px_per_phys: 1.0,
                },
                size: None,
                fallback,
                downscale: None,
                window: Some(hwnd),
            })
        }
    }
}

/// A tap frame's pixels, kept to send again while the screen doesn't change.
struct TapPixels {
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    stride: usize,
}

/// State shared by the recorder, the capture callbacks, the writer, the click hook and the
/// poll.
pub(super) struct Shared {
    events: Sender<RecorderEvent>,
    stopping: AtomicBool,
    /// Frames are refused before they are copied.
    pub paused: AtomicBool,
    lost: AtomicBool,
    failed: AtomicBool,
    /// Frames in a row the callback failed on.
    frame_errors: AtomicU32,
    pub clock: Mutex<TakeClock>,
    pub geometry: Mutex<Geometry>,
    /// The take's size and the long edge frames are shrunk to first, if any.
    size: Mutex<Option<((u32, u32), Option<u32>)>>,
    /// Recent clicks as (x, y) recording px and take ms, for the ring.
    clicks: Mutex<VecDeque<(i32, i32, u64)>>,
    last_tap: Mutex<Option<(Arc<TapPixels>, Instant)>>,
    /// Frame buffers the writer is done with, for the next frames (experiment `copy`).
    spare: Mutex<Vec<Vec<u8>>>,
    pub monitors: Monitors,
    show_clicks: bool,
}

impl Shared {
    pub fn new(events: Sender<RecorderEvent>, plan: &Plan, monitors: Monitors, show_clicks: bool) -> Arc<Shared> {
        Shared::with(events, plan.geometry, plan.size, plan.downscale, monitors, show_clicks)
    }

    /// The shared state from its parts, without a capture item (the writer's tests use it).
    pub fn with(
        events: Sender<RecorderEvent>,
        geometry: Geometry,
        size: Option<(u32, u32)>,
        downscale: Option<u32>,
        monitors: Monitors,
        show_clicks: bool,
    ) -> Arc<Shared> {
        Arc::new(Shared {
            events,
            stopping: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            frame_errors: AtomicU32::new(0),
            clock: Mutex::new(TakeClock::new()),
            geometry: Mutex::new(geometry),
            size: Mutex::new(size.map(|s| (s, downscale))),
            clicks: Mutex::new(VecDeque::new()),
            last_tap: Mutex::new(None),
            spare: Mutex::new(Vec::new()),
            monitors,
            show_clicks,
        })
    }

    /// Sends unless the take is being stopped or discarded.
    pub fn send(&self, ev: RecorderEvent) {
        if !self.stopping() {
            let _ = self.events.send(ev);
        }
    }

    /// A frame buffer the writer is done with, to be reused (experiment `copy`).
    pub fn recycle(&self, v: Vec<u8>) {
        if perf_rec::experiment("copy") {
            let mut spare = lock(&self.spare);
            if spare.len() < 4 {
                spare.push(v);
            }
        }
    }

    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// From here on nothing more is sent.
    pub fn stop_sending(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// The capture item closed (a window closed, a display unplugged): one `SourceLost`.
    pub fn source_lost(&self) {
        if !self.lost.swap(true, Ordering::SeqCst) {
            self.send(RecorderEvent::SourceLost);
        }
    }

    /// Writing the take failed: one `Failed`.
    pub fn fail(&self, why: String) {
        eprintln!("recording: {why}");
        if !self.failed.swap(true, Ordering::SeqCst) {
            self.send(RecorderEvent::Failed(why));
        }
    }

    /// Counts the frame callback's failures in a row: a capture that keeps failing (the
    /// frame's time or pixels can't be read) would leave a silently frozen take, so after
    /// [`FRAME_ERRORS`] of them the take fails, once.
    pub fn frame_result(&self, result: &windows::core::Result<()>) {
        match result {
            Ok(()) => self.frame_errors.store(0, Ordering::SeqCst),
            Err(e) => {
                let n = self.frame_errors.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    eprintln!("recording: a frame couldn't be read: {e}");
                }
                if n == FRAME_ERRORS {
                    self.fail(format!("the screen capture keeps failing: {e}"));
                }
            }
        }
    }

    pub fn bounds_event(&self) -> RecorderEvent {
        let g = *lock(&self.geometry);
        RecorderEvent::Bounds {
            rect: g.rect,
            scale: g.scale,
        }
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        lock(&self.size).map(|(size, _)| size)
    }

    /// The long edge frames are shrunk to first, if any (a source past H.264's limits).
    fn downscale(&self) -> Option<u32> {
        lock(&self.size).and_then(|(_, edge)| edge)
    }

    /// The take's size. A window's first frame `w`×`h` sets it: made even, or less when that
    /// is past H.264's limits, as for a display. Then frames are shrunk first, and the rings
    /// and the bounds' scale follow. Only the frame callback calls this.
    fn size_for(&self, w: u32, h: u32) -> (u32, u32) {
        if let Some(size) = self.size() {
            return size;
        }
        let (size, px_per_phys, downscale) = window_size(w, h);
        *lock(&self.size) = Some((size, downscale));
        if downscale.is_some() {
            {
                let mut g = lock(&self.geometry);
                g.scale *= px_per_phys;
                g.px_per_phys = px_per_phys;
            }
            self.send(self.bounds_event());
        }
        size
    }

    /// A mouse-down at physical (x, y), stamped `ts` seconds on the performance counter: a
    /// `Click` in take time (none while paused), and a ring in the video.
    pub fn click(&self, x: i32, y: i32, ts: f64) {
        if self.stopping() {
            return;
        }
        let Some(t_ms) = lock(&self.clock).event_time(ts) else {
            return;
        };
        let Some(at) = to_points(x, y, &self.monitors) else {
            return;
        };
        self.send(RecorderEvent::Click { at, t_ms });
        if self.show_clicks {
            let g = *lock(&self.geometry);
            let px = |v: i32, o: i32| ((v - o) as f64 * g.px_per_phys).round() as i32;
            let mut clicks = lock(&self.clicks);
            clicks.push_back((px(x, g.origin.0), px(y, g.origin.1), t_ms));
            while clicks.len() > 16 {
                clicks.pop_front();
            }
        }
    }

    /// Whether a ring shows at take time `t_ms` (Show clicks on, a click under 400 ms old).
    pub fn rings_at(&self, t_ms: u64) -> bool {
        self.show_clicks && lock(&self.clicks).iter().any(|&(_, _, at)| at + RING_MS > t_ms)
    }

    /// Draws the rings of the clicks younger than 400 ms at take time `t_ms`; false when
    /// there are none (the frame is untouched).
    pub fn draw_clicks(&self, bgra: &mut [u8], w: u32, h: u32, t_ms: u64) -> bool {
        let scale = lock(&self.geometry).scale;
        let mut clicks = lock(&self.clicks);
        clicks.retain(|&(_, _, at)| at + RING_MS > t_ms);
        for &(x, y, at) in clicks.iter() {
            draw_ring(bgra, w, h, w as usize * 4, x, y, scale, t_ms.saturating_sub(at));
        }
        !clicks.is_empty()
    }

    fn send_tap(&self, t_ms: u64, frame: &TapPixels, size: (u32, u32)) {
        let g = *lock(&self.geometry);
        let mut p = POINT::default();
        // SAFETY: a plain query with an out-parameter.
        let at = unsafe { GetCursorPos(&mut p) }
            .ok()
            .and_then(|()| to_points(p.x, p.y, &self.monitors));
        let cursor = at.and_then(|at| cursor_box(at, None, g.rect, g.scale, size));
        self.send(RecorderEvent::Frame(TapFrame {
            t_ms,
            width: frame.width,
            height: frame.height,
            stride: frame.stride,
            bgra: frame.bgra.clone(),
            cursor,
        }));
    }

    /// A tap frame from a take frame.
    /// A tap frame from the take frame at `t_ms`, at most [`TAP_FPS`] a second. The frame
    /// callback and the writer's repeats both send tap frames: each decides and sends while
    /// holding `last_tap`, so their times reach the session in order.
    fn tap(&self, t_ms: u64, bgra: &[u8], w: u32, h: u32) {
        let mut last = lock(&self.last_tap);
        if !lock(&self.clock).should_send(t_ms) {
            return;
        }
        let Some((bgra, width, height, stride)) =
            downscale_bgra(bgra, w as usize, h as usize, w as usize * 4, TAP_MAX_EDGE)
        else {
            return;
        };
        let frame = TapPixels {
            bgra,
            width,
            height,
            stride,
        };
        self.send_tap(t_ms, &frame, (w, h));
        *last = Some((Arc::new(frame), Instant::now()));
    }

    /// The last tap frame again, at the take time now, while the screen doesn't change
    /// (Windows.Graphics.Capture only sends a frame when something changes).
    pub fn repeat_tap(&self) {
        if self.stopping() {
            return;
        }
        let mut last = lock(&self.last_tap);
        let Some((frame, sent)) = last.as_mut() else {
            return;
        };
        // A little under the tap interval: the 20 ms tick lands late, and `should_send` keeps
        // the rate.
        if sent.elapsed() < Duration::from_secs_f64(0.75 / TAP_FPS) {
            return;
        }
        let t_ms = {
            let mut clock = lock(&self.clock);
            match clock.event_time(qpc_seconds()) {
                Some(t) if clock.should_send(t) => t,
                _ => return,
            }
        };
        *sent = Instant::now();
        if let Some(size) = self.size() {
            self.send_tap(t_ms, frame, size);
        }
    }
}

/// One frame from Windows.Graphics.Capture (on its thread): take time, copied to the CPU and
/// fitted to the take's size, queued for the writer (which draws the rings), and a tap frame
/// at ≤15 fps.
pub(super) fn on_frame(
    shared: &Shared,
    video: &SyncSender<WriterMsg>,
    frame: &Frame,
) -> windows::core::Result<()> {
    if shared.stopping() {
        return Ok(());
    }
    let started = Instant::now();
    let pts = frame.inner().SystemRelativeTime()?.duration as f64 / 1e7;
    let Some(t_ms) = lock(&shared.clock).frame_time(pts, true) else {
        return Ok(());
    };
    let buffer = perf_rec::time(Stage::Readback, || frame.as_buffer())?;
    let (bw, bh, stride) = (buffer.width(), buffer.height(), buffer.stride() as usize);
    let (w, h) = shared.size_for(bw, bh);
    let copy = perf_rec::experiment("copy");
    let mut px = if copy { lock(&shared.spare).pop().unwrap_or_default() } else { Vec::new() };
    let fit_at = Instant::now();
    match shared.downscale() {
        Some(edge) => {
            let Some((small, sw, sh, ss)) =
                downscale_bgra(buffer.data(), bw as usize, bh as usize, stride, edge)
            else {
                return Ok(());
            };
            fit_frame(&small, sw, sh, ss, w, h, &mut px);
        }
        None if copy => fit_frame_opaque(buffer.data(), bw, bh, stride, w, h, &mut px),
        None => fit_frame(buffer.data(), bw, bh, stride, w, h, &mut px),
    }
    drop(buffer);
    perf_rec::add(Stage::Fit, fit_at.elapsed());
    perf_rec::time(Stage::Tap, || shared.tap(t_ms, &px, w, h));
    let sent = video.try_send(WriterMsg::Frame(t_ms, px));
    if matches!(sent, Err(TrySendError::Full(_))) {
        perf_rec::add(Stage::Dropped, Duration::ZERO);
    }
    perf_rec::add(Stage::Callback, started.elapsed());
    match sent {
        // Full: the encoder lags, this frame is dropped. Disconnected: the take is ending.
        Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window_shared(scale: f64) -> (Arc<Shared>, std::sync::mpsc::Receiver<RecorderEvent>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let geometry = Geometry {
            rect: Rect { x: 0.0, y: 0.0, w: 5120.0 / scale, h: 1440.0 / scale },
            scale,
            origin: (0, 0),
            px_per_phys: 1.0,
        };
        (Shared::with(tx, geometry, None, None, Vec::new(), true), rx)
    }

    /// A window's first frame sets the take's size: within H.264's limits (4096 px edge,
    /// 4096 × 2304 in all), as a display's is, with the rings and bounds scaled to match.
    #[test]
    fn a_window_past_h264_limits_is_recorded_smaller() {
        let (s, rx) = window_shared(1.0);
        assert_eq!(s.size_for(5120, 1440), (4096, 1152));
        // Later frames, of any size, keep it.
        assert_eq!(s.size_for(5000, 1400), (4096, 1152));
        let g = *lock(&s.geometry);
        assert!((g.px_per_phys - 0.8).abs() < 1e-9 && (g.scale - 0.8).abs() < 1e-9, "{g:?}");
        let bounds: Vec<_> = rx.try_iter().collect();
        assert!(matches!(bounds[..], [RecorderEvent::Bounds { scale, .. }] if (scale - 0.8).abs() < 1e-9));

        let (s, _) = window_shared(2.0);
        let (w, h) = s.size_for(5120, 2880);
        assert!(w <= 4096 && h <= 4096 && w * h <= 4096 * 2304, "{w}x{h}");
        assert!((lock(&s.geometry).scale - 2.0 * w as f64 / 5120.0).abs() < 1e-9);

        // One that fits is its even size.
        let (s, rx) = window_shared(1.5);
        assert_eq!(s.size_for(801, 601), (800, 600));
        let g = *lock(&s.geometry);
        assert_eq!((g.px_per_phys, g.scale), (1.0, 1.5));
        assert!(rx.try_iter().next().is_none());
    }
}
