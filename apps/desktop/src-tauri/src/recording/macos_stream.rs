//! The Mac recorder's ScreenCaptureKit side: the content filter and stream settings for a
//! source, the stream's sample and error callbacks (tap frames, cursor box, followed-window
//! bounds, lost sources), the `SCRecordingOutput` segments, each source's sound of a segment
//! written apart (`SegmentAudio`) and the global click monitor.
//!
//! Everything here only sends on the session's channel; nothing calls back into the session.

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{anyhow, Context};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_app_kit::{NSCursor, NSEvent, NSEventMask};
use objc2_av_foundation::{
    AVAssetWriter, AVAssetWriterInput, AVAssetWriterStatus, AVFileTypeAppleM4A, AVMediaTypeAudio,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::CFRetained;
use objc2_core_foundation::{CFDictionary, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGDisplayBounds, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation,
};
use objc2_core_media::{
    CMAudioFormatDescription, CMAudioFormatDescriptionCreate,
    CMAudioFormatDescriptionGetStreamBasicDescription,
    CMAudioSampleBufferCreateReadyWithPacketDescriptions, CMSampleBuffer, CMTime,
};
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, CVPixelBuffer, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCRecordingOutput, SCRecordingOutputConfiguration,
    SCRecordingOutputDelegate, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamDelegate, SCStreamFrameInfoContentScale, SCStreamFrameInfoScaleFactor,
    SCStreamFrameInfoScreenRect, SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
    SCWindow,
};

use super::macos_export::{file_url, finish_writer};
use super::macos_rules::{
    audio_part_name, cursor_box, downscale_bgra, flip_cocoa, formatless_pcm, recording_size,
    stream_loss, windows_to_exclude, SoundSampleFormat, StreamLoss, TakeClock, TAP_MAX_EDGE,
};
use crate::recording::model::Source;
use crate::recording::recorder::{RecorderEvent, StartOptions};
use crate::recording::sidecar::Track;
use crate::recording::tap::TapFrame;
use crate::screenshot::{Point, Rect};

/// How long one ScreenCaptureKit call may take.
pub(super) const TIMEOUT: Duration = Duration::from_secs(5);

/// Moves an Objective-C result from its completion queue to the waiting thread.
pub(super) struct Sendable<T>(pub T);
// SAFETY: the wrapped objects are results handed over once; ScreenCaptureKit and AppKit
// objects used here may be messaged from any thread.
unsafe impl<T> Send for Sendable<T> {}

pub(super) fn ns_error(what: &str, error: *mut NSError) -> anyhow::Error {
    match unsafe { error.as_ref() } {
        Some(e) => anyhow!("{what}: {}", e.localizedDescription()),
        None => anyhow!("{what}: no result"),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the source is on screen and how it maps to recording px.
#[derive(Debug, Clone, Copy)]
pub(super) struct Geometry {
    /// Global points, top-left origin.
    pub rect: Rect,
    /// Recording px per point.
    pub scale: f64,
    /// The recording's size in px.
    pub size: (u32, u32),
    /// A window source: the rect follows the window.
    pub follows_window: bool,
    /// Px per point the display has (window sources: scaled further to fit the frame).
    pub base_scale: f64,
}

/// A tap frame's pixels, kept to send again while the screen doesn't change.
struct SmallFrame {
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    stride: usize,
}

/// State shared by the recorder, the stream callbacks and the click monitor.
pub(super) struct Shared {
    events: Sender<RecorderEvent>,
    stopping: AtomicBool,
    lost: AtomicBool,
    pub clock: Mutex<TakeClock>,
    pub geometry: Mutex<Geometry>,
    last: Mutex<Option<Arc<SmallFrame>>>,
    /// Each source's sound of the segment being written, apart (segments with any sound).
    pub audio: Mutex<Option<SegmentAudio>>,
}

impl Shared {
    pub fn new(events: Sender<RecorderEvent>, geometry: Geometry) -> Arc<Shared> {
        Arc::new(Shared {
            events,
            stopping: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            clock: Mutex::new(TakeClock::new()),
            geometry: Mutex::new(geometry),
            last: Mutex::new(None),
            audio: Mutex::new(None),
        })
    }

    /// Sends unless the take is being stopped or discarded.
    pub fn send(&self, ev: RecorderEvent) {
        if !self.stopping.load(Ordering::SeqCst) {
            let _ = self.events.send(ev);
        }
    }

    /// Whether the stream ended on its own (a lost source or a failure).
    pub fn was_lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// A new stream is starting after a lost mic: its own loss is reported again.
    pub fn clear_lost(&self) {
        self.lost.store(false, Ordering::SeqCst);
    }

    /// From here on nothing more is sent.
    pub fn stop_sending(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    pub fn bounds_event(&self) -> RecorderEvent {
        let g = *lock(&self.geometry);
        RecorderEvent::Bounds {
            rect: g.rect,
            scale: g.scale,
        }
    }

    /// The stream ended on its own: one `SourceLost`, `MicLost` (the session goes on without
    /// the mic) or `Failed`.
    fn lost(&self, loss: StreamLoss, why: String) {
        if self.lost.swap(true, Ordering::SeqCst) {
            return;
        }
        match loss {
            StreamLoss::Source => self.send(RecorderEvent::SourceLost),
            StreamLoss::Mic => {
                eprintln!("recording: {why}");
                self.send(RecorderEvent::MicLost);
            }
            StreamLoss::Other => self.send(RecorderEvent::Failed(why)),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Filter and settings

/// The filter, settings and geometry for a source.
pub(super) struct Capture {
    pub filter: Retained<SCContentFilter>,
    pub config: Retained<SCStreamConfiguration>,
    pub geometry: Geometry,
    /// A window's computer audio, from a stream of its own: `None` for a display or an area,
    /// whose stream has it.
    pub sound: Option<SoundCapture>,
}

/// The filter and settings of a stream that only listens to the computer audio.
///
/// ScreenCaptureKit plays into a stream only the sound of the apps its filter takes in: a
/// window's filter takes in the app that owns the window alone, so a window's own stream would
/// miss every other app (a video playing in the browser beside an editor). A display's filter
/// takes in every app, so a window's computer audio comes from one, apart from its picture.
pub(super) struct SoundCapture {
    pub filter: Retained<SCContentFilter>,
    pub config: Retained<SCStreamConfiguration>,
}

/// All displays and windows, off-screen ones too (our hidden windows list our app).
pub(super) fn shareable_content() -> anyhow::Result<Retained<SCShareableContent>> {
    let (tx, rx) = mpsc::channel();
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            let result = unsafe { Retained::retain(content) }
                .map(Sendable)
                .ok_or_else(|| ns_error("listing displays and windows", error));
            let _ = tx.send(result);
        },
    );
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &handler,
        );
    }
    let result = rx
        .recv_timeout(TIMEOUT)
        .map_err(|_| anyhow!("listing displays and windows timed out"))?;
    Ok(result?.0)
}

fn to_rect(r: CGRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        w: r.size.width,
        h: r.size.height,
    }
}

/// A display filter leaving out only our own windows titled in `exclude` (the recording
/// controls). Hidden windows are listed too, so controls created before the start are
/// matched; every other window of ours stays in the video.
fn display_filter(
    content: &SCShareableContent,
    display_id: u32,
    exclude: &[String],
) -> anyhow::Result<Retained<SCContentFilter>> {
    let display = unsafe { content.displays() }
        .iter()
        .find(|d| unsafe { d.displayID() } == display_id)
        .ok_or_else(|| anyhow!("display {display_id} isn't available"))?;
    let windows = unsafe { content.windows() };
    let listed: Vec<(i32, String)> = windows
        .iter()
        .map(|w| unsafe {
            (
                w.owningApplication().map_or(0, |a| a.processID()),
                w.title().map_or_else(String::new, |t| t.to_string()),
            )
        })
        .collect();
    let out: Vec<Retained<SCWindow>> =
        windows_to_exclude(&listed, std::process::id() as i32, exclude)
            .into_iter()
            .map(|i| windows.objectAtIndex(i))
            .collect();
    Ok(unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::from_retained_slice(&out),
        )
    })
}

/// The display `near` (a window's frame, global points) is on the most of, else the first.
fn display_near(content: &SCShareableContent, near: Rect) -> Option<u32> {
    let overlap = |d: CGRect| {
        let w = (near.x + near.w).min(d.origin.x + d.size.width) - near.x.max(d.origin.x);
        let h = (near.y + near.h).min(d.origin.y + d.size.height) - near.y.max(d.origin.y);
        w.max(0.0) * h.max(0.0)
    };
    let ids: Vec<u32> = unsafe { content.displays() }
        .iter()
        .map(|d| unsafe { d.displayID() })
        .collect();
    let best = ids
        .iter()
        .copied()
        .max_by(|a, b| overlap(CGDisplayBounds(*a)).total_cmp(&overlap(CGDisplayBounds(*b))));
    best
}

/// The sound stream of a window at `near`: its display's filter, every app's sound but ours,
/// and as little picture as ScreenCaptureKit takes (none of it is used).
pub(super) fn sound_capture(
    content: &SCShareableContent,
    near: Rect,
    exclude: &[String],
) -> anyhow::Result<SoundCapture> {
    let id = display_near(content, near).ok_or_else(|| anyhow!("no display is available"))?;
    let filter = display_filter(content, id, exclude)?;
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(2);
        config.setHeight(2);
        config.setMinimumFrameInterval(CMTime::with_seconds(1.0, 600));
        config.setQueueDepth(3);
        config.setShowsCursor(false);
        config.setCapturesAudio(true);
        config.setExcludesCurrentProcessAudio(true);
    }
    Ok(SoundCapture { filter, config })
}

/// The filter, settings and geometry for `opts.source`.
pub(super) fn capture_for(
    content: &SCShareableContent,
    opts: &StartOptions,
) -> anyhow::Result<Capture> {
    let (filter, rect, source_rect, follows_window) = match &opts.source {
        Source::Display { id } => {
            let filter = display_filter(content, *id, &opts.exclude_window_titles)?;
            (filter, to_rect(CGDisplayBounds(*id)), None, false)
        }
        Source::Area { display, rect } => {
            let filter = display_filter(content, *display, &opts.exclude_window_titles)?;
            let frame = to_rect(CGDisplayBounds(*display));
            let local = CGRect::new(
                CGPoint::new(rect.x - frame.x, rect.y - frame.y),
                CGSize::new(rect.w, rect.h),
            );
            (filter, *rect, Some(local), false)
        }
        Source::Window { id, .. } => {
            let window = unsafe { content.windows() }
                .iter()
                .find(|w| unsafe { w.windowID() } == *id)
                .ok_or_else(|| anyhow!("the window isn't available any more"))?;
            let filter = unsafe {
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window)
            };
            (filter, to_rect(unsafe { window.frame() }), None, true)
        }
    };
    anyhow::ensure!(rect.w >= 1.0 && rect.h >= 1.0, "the source is empty");
    // Made when computer audio is on at the start, else when it's turned on mid-take.
    let sound = if follows_window && opts.computer_audio {
        Some(sound_capture(content, rect, &opts.exclude_window_titles)?)
    } else {
        None
    };
    let base_scale =
        (unsafe { SCShareableContent::infoForFilter(&filter).pointPixelScale() } as f64).max(1.0);
    let (size, scale) = recording_size((rect.w, rect.h), base_scale);
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(size.0 as usize);
        config.setHeight(size.1 as usize);
        if let Some(r) = source_rect {
            config.setSourceRect(r);
        }
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        config.setColorSpaceName(kCGColorSpaceSRGB);
        config.setMinimumFrameInterval(CMTime::with_seconds(
            1.0 / opts.fps.max(1) as f64,
            600 * opts.fps.max(1) as i32,
        ));
        config.setQueueDepth(6);
        config.setShowsCursor(true);
        config.setShowMouseClicks(opts.show_clicks);
        // A window's computer audio comes from its sound stream instead.
        config.setCapturesAudio(opts.computer_audio && sound.is_none());
        config.setExcludesCurrentProcessAudio(true);
        config.setCaptureMicrophone(opts.mic_device.is_some());
        if let Some(dev) = opts.mic_device.as_deref().filter(|d| *d != "default") {
            config.setMicrophoneCaptureDeviceID(Some(&NSString::from_str(dev)));
        }
    }
    Ok(Capture {
        filter,
        config,
        sound,
        geometry: Geometry {
            rect,
            scale,
            size,
            follows_window,
            base_scale: scale,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// The stream's callbacks

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the ivars are dropped with the object.
    #[unsafe(super(NSObject))]
    #[name = "SnapToCursorRecordingStream"]
    #[ivars = Arc<Shared>]
    pub(super) struct StreamHandler;

    unsafe impl NSObjectProtocol for StreamHandler {}

    unsafe impl SCStreamOutput for StreamHandler {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output(
            &self,
            _stream: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            let shared = self.ivars();
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| match kind {
                SCStreamOutputType::Screen => {
                    start_segment_audio(shared, sample);
                    on_screen_sample(shared, sample);
                }
                SCStreamOutputType::Audio => on_audio_sample(shared, Track::Computer, sample),
                SCStreamOutputType::Microphone => on_audio_sample(shared, Track::Mic, sample),
                _ => {}
            }));
        }
    }

    unsafe impl SCStreamDelegate for StreamHandler {
        #[unsafe(method(stream:didStopWithError:))]
        fn stream_did_stop(&self, _stream: &SCStream, error: &NSError) {
            let code = error.code();
            let why = format!("the screen recording stopped: {}", error.localizedDescription());
            eprintln!("recording: stream stopped ({} {code}): {why}", error.domain());
            self.ivars().lost(stream_loss(code), why);
        }
    }
);

impl StreamHandler {
    pub fn new(shared: Arc<Shared>) -> Retained<StreamHandler> {
        let this = StreamHandler::alloc().set_ivars(shared);
        unsafe { msg_send![super(this), init] }
    }
}

/// What ScreenCaptureKit attaches to a frame.
#[derive(Default)]
struct FrameInfo {
    status: Option<isize>,
    screen_rect: Option<Rect>,
    scale_factor: Option<f64>,
    content_scale: Option<f64>,
}

fn frame_info(sample: &CMSampleBuffer) -> FrameInfo {
    let mut info = FrameInfo::default();
    let Some(array) = (unsafe { sample.sample_attachments_array(false) }) else {
        return info;
    };
    if array.count() < 1 {
        return info;
    }
    // SAFETY: the attachments array holds CFDictionaries, toll-free bridged to NSDictionary.
    let dict = unsafe { &*(array.value_at_index(0) as *const NSDictionary<NSString, AnyObject>) };
    let number = |key: &NSString| -> Option<Retained<NSNumber>> {
        dict.objectForKey(key)
            .and_then(|v| v.downcast::<NSNumber>().ok())
    };
    unsafe {
        info.status = number(SCStreamFrameInfoStatus).map(|n| n.integerValue());
        info.scale_factor = number(SCStreamFrameInfoScaleFactor).map(|n| n.doubleValue());
        info.content_scale = number(SCStreamFrameInfoContentScale).map(|n| n.doubleValue());
        if let Some(v) = dict.objectForKey(SCStreamFrameInfoScreenRect) {
            let cf = &*(Retained::as_ptr(&v) as *const CFDictionary);
            let mut r = CGRect::default();
            if CGRectMakeWithDictionaryRepresentation(Some(cf), &mut r) {
                info.screen_rect = Some(to_rect(r));
            }
        }
    }
    info
}

/// The segment's first complete frame starts its sources' sound files, at its time.
fn start_segment_audio(shared: &Shared, sample: &CMSampleBuffer) {
    let mut slot = lock(&shared.audio);
    let Some(audio) = slot.as_mut().filter(|a| !a.started) else {
        return;
    };
    let complete = match frame_info(sample).status.map(SCFrameStatus) {
        Some(s) => s == SCFrameStatus::Complete,
        None => unsafe { sample.image_buffer() }.is_some(),
    };
    if complete {
        audio.start(unsafe { sample.presentation_time_stamp() });
    }
}

/// A source's sound: to its file for the segment (dropped before the segment's first frame).
/// Kept while stopping: the segment's movie goes on until its output is removed, and the
/// join cuts each part to its segment.
fn on_audio_sample(shared: &Shared, track: Track, sample: &CMSampleBuffer) {
    if let Some(audio) = lock(&shared.audio).as_mut() {
        audio.append(track, sample);
    }
}

/// One screen frame: take time, followed-window bounds, and a tap frame at ≤15 fps.
fn on_screen_sample(shared: &Shared, sample: &CMSampleBuffer) {
    if shared.stopping.load(Ordering::SeqCst) {
        return;
    }
    let info = frame_info(sample);
    let image = unsafe { sample.image_buffer() };
    let complete = match info.status.map(SCFrameStatus) {
        Some(SCFrameStatus::Complete) => true,
        Some(SCFrameStatus::Idle) => false,
        Some(SCFrameStatus::Stopped) => {
            // Pausing stops the stream too.
            if !lock(&shared.clock).is_paused() {
                shared.lost(StreamLoss::Source, "the recorded source went away".into());
            }
            return;
        }
        Some(_) => return,
        None => image.is_some(),
    };
    let pts = unsafe { sample.presentation_time_stamp().seconds() };
    let t_ms = {
        let mut clock = lock(&shared.clock);
        let Some(t) = clock.frame_time(pts, complete) else {
            return;
        };
        if !clock.should_send(t) {
            return;
        }
        t
    };

    let geometry = {
        let mut g = lock(&shared.geometry);
        if g.follows_window {
            if let Some(rect) = info.screen_rect.filter(|r| r.w >= 1.0 && r.h >= 1.0) {
                let scale = match (info.scale_factor, info.content_scale) {
                    (Some(f), Some(c)) if f > 0.0 && c > 0.0 => (f * c)
                        .min(g.size.0 as f64 / rect.w)
                        .min(g.size.1 as f64 / rect.h),
                    _ => g.base_scale,
                };
                let moved = (rect.x - g.rect.x).abs() > 0.5
                    || (rect.y - g.rect.y).abs() > 0.5
                    || (rect.w - g.rect.w).abs() > 0.5
                    || (rect.h - g.rect.h).abs() > 0.5
                    || (scale - g.scale).abs() > 1e-3;
                if moved {
                    g.rect = rect;
                    g.scale = scale;
                    shared.send(RecorderEvent::Bounds { rect, scale });
                }
            }
        }
        *g
    };

    let frame = match image.filter(|_| complete) {
        Some(buffer) => match small_frame(&buffer) {
            Some(f) => {
                let f = Arc::new(f);
                *lock(&shared.last) = Some(f.clone());
                f
            }
            None => return,
        },
        None => match lock(&shared.last).clone() {
            Some(f) => f,
            None => return,
        },
    };
    let (at, cursor_pt) = cursor_now();
    let cursor = cursor_box(at, cursor_pt, geometry.rect, geometry.scale, geometry.size);
    shared.send(RecorderEvent::Frame(TapFrame {
        t_ms,
        width: frame.width,
        height: frame.height,
        stride: frame.stride,
        bgra: frame.bgra.clone(),
        cursor,
    }));
}

/// The frame's BGRA pixels, scaled to the tap's long edge.
fn small_frame(buffer: &CVPixelBuffer) -> Option<SmallFrame> {
    let flags = CVPixelBufferLockFlags::ReadOnly;
    if unsafe { CVPixelBufferLockBaseAddress(buffer, flags) } != 0 {
        return None;
    }
    let (w, h) = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
    );
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let base = CVPixelBufferGetBaseAddress(buffer) as *const u8;
    let out = if base.is_null() || h == 0 {
        None
    } else {
        // SAFETY: the base address is locked and holds `stride * h` bytes.
        let src = unsafe { std::slice::from_raw_parts(base, stride * h) };
        downscale_bgra(src, w, h, stride, TAP_MAX_EDGE)
    };
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    let (bgra, width, height, stride) = out?;
    Some(SmallFrame {
        bgra,
        width,
        height,
        stride,
    })
}

/// The main display's height in points (Cocoa's y axis flips around it).
fn main_height() -> f64 {
    CGDisplayBounds(CGMainDisplayID()).size.height
}

/// The mouse in global points (top-left origin) and the cursor image's size in points.
fn cursor_now() -> (Point, Option<(f64, f64)>) {
    let p = NSEvent::mouseLocation();
    let at = flip_cocoa((p.x, p.y), main_height());
    // Deprecated, but the only way to see the cursor other apps show (I-beam, drag images).
    #[allow(deprecated)]
    let size = NSCursor::currentSystemCursor().map(|c| {
        let s = c.image().size();
        (s.width, s.height)
    });
    (at, size.filter(|s| s.0 > 0.0 && s.1 > 0.0))
}

// ---------------------------------------------------------------------------------------------
// Segments

#[derive(Default)]
struct SegmentState {
    started: bool,
    finished: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct SegmentSignal {
    state: Mutex<SegmentState>,
    changed: Condvar,
}

impl SegmentSignal {
    fn update(&self, f: impl FnOnce(&mut SegmentState)) {
        f(&mut lock(&self.state));
        self.changed.notify_all();
    }

    fn wait(&self, timeout: Duration, done: impl Fn(&SegmentState) -> bool) -> Result<(), String> {
        let guard = lock(&self.state);
        let (state, _) = self
            .changed
            .wait_timeout_while(guard, timeout, |s| !done(s) && s.error.is_none())
            .unwrap_or_else(|e| e.into_inner());
        match (&state.error, done(&state)) {
            (_, true) => Ok(()),
            (Some(e), _) => Err(e.clone()),
            (None, false) => Err("timed out".into()),
        }
    }
}

pub(super) struct SegmentIvars {
    signal: Arc<SegmentSignal>,
    shared: Arc<Shared>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the ivars are dropped with the object.
    #[unsafe(super(NSObject))]
    #[name = "SnapToCursorRecordingSegment"]
    #[ivars = SegmentIvars]
    pub(super) struct SegmentDelegate;

    unsafe impl NSObjectProtocol for SegmentDelegate {}

    unsafe impl SCRecordingOutputDelegate for SegmentDelegate {
        #[unsafe(method(recordingOutputDidStartRecording:))]
        fn did_start(&self, _output: &SCRecordingOutput) {
            self.ivars().signal.update(|s| s.started = true);
        }

        #[unsafe(method(recordingOutput:didFailWithError:))]
        fn did_fail(&self, _output: &SCRecordingOutput, error: &NSError) {
            let why = format!(
                "writing the recording failed: {}",
                error.localizedDescription()
            );
            eprintln!("recording: {why}");
            let iv = self.ivars();
            let started = lock(&iv.signal.state).started;
            iv.signal.update(|s| s.error = Some(why.clone()));
            // A failure mid-take ends it; one while starting is the caller's error.
            if started {
                iv.shared.lost(StreamLoss::Other, why);
            }
        }

        #[unsafe(method(recordingOutputDidFinishRecording:))]
        fn did_finish(&self, _output: &SCRecordingOutput) {
            self.ivars().signal.update(|s| s.finished = true);
        }
    }
);

/// One `segment_<n>.mov` being written. The output holds its delegate weakly, so the
/// segment keeps it.
pub(super) struct Segment {
    pub path: PathBuf,
    output: Retained<SCRecordingOutput>,
    _delegate: Retained<SegmentDelegate>,
    signal: Arc<SegmentSignal>,
}

impl Segment {
    /// Adds a recording output writing `path` to `stream` and waits until it writes.
    pub fn start(stream: &SCStream, path: &Path, shared: &Arc<Shared>) -> anyhow::Result<Segment> {
        let signal = Arc::new(SegmentSignal::default());
        let delegate = SegmentDelegate::alloc().set_ivars(SegmentIvars {
            signal: signal.clone(),
            shared: shared.clone(),
        });
        let delegate: Retained<SegmentDelegate> = unsafe { msg_send![super(delegate), init] };
        let config = unsafe { SCRecordingOutputConfiguration::new() };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        unsafe {
            config.setOutputURL(&url);
            if let Some(mov) = objc2_av_foundation::AVFileTypeQuickTimeMovie {
                config.setOutputFileType(mov);
            }
        }
        let output = unsafe {
            SCRecordingOutput::initWithConfiguration_delegate(
                SCRecordingOutput::alloc(),
                &config,
                ProtocolObject::from_ref(&*delegate),
            )
        };
        unsafe { stream.addRecordingOutput_error(&output) }
            .map_err(|e| anyhow!("starting the recording file: {}", e.localizedDescription()))?;
        Ok(Segment {
            path: path.to_path_buf(),
            output,
            _delegate: delegate,
            signal,
        })
    }

    /// Waits until the file is being written (after the stream has started).
    pub fn wait_started(&self) -> anyhow::Result<()> {
        self.signal
            .wait(TIMEOUT, |s| s.started)
            .map_err(|e| anyhow!("the recording didn't start: {e}"))
    }

    /// Removes the output from `stream` and waits (up to `timeout`) until the file is
    /// complete.
    pub fn finish(self, stream: &SCStream, timeout: Duration) -> anyhow::Result<PathBuf> {
        unsafe { stream.removeRecordingOutput_error(&self.output) }
            .map_err(|e| anyhow!("ending the recording file: {}", e.localizedDescription()))?;
        self.signal
            .wait(timeout, |s| s.finished)
            .map_err(|e| anyhow!("finishing {}: {e}", self.path.display()))?;
        Ok(self.path)
    }
}

// ---------------------------------------------------------------------------------------------
// Each source's sound of a segment

/// One source's sound file for a segment.
struct TrackWriter {
    path: PathBuf,
    writer: Retained<AVAssetWriter>,
    input: Retained<AVAssetWriterInput>,
    wrote: bool,
}

/// Each source's sound of one segment, written apart as AAC: `mic_<n>.m4a` and
/// `computer_<n>.m4a`, from the stream's own sample buffers. Both files start at the segment's
/// first screen frame, as the segment's movie does; sound before it is dropped.
pub(super) struct SegmentAudio {
    /// Mic, computer.
    writers: [Option<TrackWriter>; 2],
    started: bool,
    failed: Option<String>,
    /// Samples dropped because the encoder wasn't ready for them: mic, computer.
    dropped: [u64; 2],
    /// Samples skipped because they weren't uncompressed sound, which the AAC writer can't
    /// take (ScreenCaptureKit now and then hands the mic one): mic, computer.
    skipped: [u64; 2],
    /// Samples that came without a format description and were written as the mono float PCM
    /// their sizes showed: mic, computer.
    rebuilt: [u64; 2],
    /// The first skipped sample's format, per source (`None` inside: it had none).
    skipped_format: [Option<Option<SoundSampleFormat>>; 2],
    /// The format last seen per source, to log when it changes.
    seen_format: [Option<Option<SoundSampleFormat>>; 2],
    /// Tests: append without checking the format first, to reach the writer's exception.
    #[cfg(test)]
    unchecked: bool,
    /// Tests: the encoder of each source says it isn't ready (mic, computer).
    #[cfg(test)]
    busy: [bool; 2],
}

/// What is logged at a segment's finish when it dropped samples (`None` when none).
fn dropped_note(dropped: [u64; 2]) -> Option<String> {
    (dropped != [0, 0]).then(|| {
        format!(
            "recording: a segment's sound dropped {} mic and {} computer samples (the encoder was behind)",
            dropped[0], dropped[1]
        )
    })
}

/// What is logged at a segment's finish when samples were skipped (`None` when none).
fn skipped_note(
    skipped: [u64; 2],
    formats: &[Option<Option<SoundSampleFormat>>; 2],
) -> Option<String> {
    let part = |i: usize, name: &str| -> Option<String> {
        (skipped[i] > 0).then(|| {
            let format = match formats[i] {
                Some(Some(f)) => f.to_string(),
                _ => "no format".to_string(),
            };
            format!("{} {name} ({format})", skipped[i])
        })
    };
    let parts: Vec<String> = [part(0, "mic"), part(1, "computer")]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "recording: a segment's sound skipped samples that weren't uncompressed: {}",
            parts.join(", ")
        )
    })
}

/// The format of a sound sample, `None` when it has no audio format description.
fn sample_format(sample: &CMSampleBuffer) -> Option<SoundSampleFormat> {
    let desc = unsafe { sample.format_description() }?;
    // SAFETY: a sample buffer's format description; the call returns null for one that isn't
    // audio, and otherwise a pointer valid while `desc` lives.
    let asbd = unsafe { CMAudioFormatDescriptionGetStreamBasicDescription(&desc).as_ref() }?;
    Some(SoundSampleFormat {
        id: asbd.mFormatID,
        rate: asbd.mSampleRate,
        channels: asbd.mChannelsPerFrame,
        flags: asbd.mFormatFlags,
    })
}

/// What is logged at a segment's finish when samples came without a format description and
/// were written as the format their sizes showed (`None` when none).
fn rebuilt_note(rebuilt: [u64; 2]) -> Option<String> {
    (rebuilt != [0, 0]).then(|| {
        format!(
            "recording: a segment's sound came without a format: {} mic and {} computer samples written as mono float PCM",
            rebuilt[0], rebuilt[1]
        )
    })
}

/// `sample` with a format description for `format`, for a sample that came without one.
fn with_format(
    sample: &CMSampleBuffer,
    format: SoundSampleFormat,
) -> Option<CFRetained<CMSampleBuffer>> {
    let bytes_per_frame = 4 * format.channels;
    let asbd = AudioStreamBasicDescription {
        mSampleRate: format.rate,
        mFormatID: format.id,
        mFormatFlags: format.flags,
        mBytesPerPacket: bytes_per_frame,
        mFramesPerPacket: 1,
        mBytesPerFrame: bytes_per_frame,
        mChannelsPerFrame: format.channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    unsafe {
        let data = sample.data_buffer()?;
        let mut desc: *const CMAudioFormatDescription = std::ptr::null();
        let status = CMAudioFormatDescriptionCreate(
            None,
            NonNull::from(&asbd),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            None,
            NonNull::from(&mut desc),
        );
        let desc = CFRetained::from_raw(NonNull::new(desc as *mut CMAudioFormatDescription)?);
        if status != 0 {
            return None;
        }
        let mut out: *mut CMSampleBuffer = std::ptr::null_mut();
        let status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            None,
            &data,
            &desc,
            sample.num_samples(),
            sample.presentation_time_stamp(),
            std::ptr::null(),
            NonNull::from(&mut out),
        );
        let out = CFRetained::from_raw(NonNull::new(out)?);
        (status == 0).then_some(out)
    }
}

/// The sample as the writer can take it: as it came when it has a format, rebuilt with the
/// format its sizes show when it has none (`None`: it can't be told).
fn described(sample: &CMSampleBuffer) -> Option<CFRetained<CMSampleBuffer>> {
    let format = unsafe {
        let duration = sample.duration();
        formatless_pcm(
            sample.num_samples() as i64,
            sample.total_sample_size(),
            (duration.value, duration.timescale),
        )
    }?;
    with_format(sample, format)
}

// SAFETY: AVAssetWriter and its input may be used from any thread; the segment audio is only
// used behind its mutex.
unsafe impl Send for SegmentAudio {}

fn slot(t: Track) -> usize {
    match t {
        Track::Mic => 0,
        Track::Computer => 1,
    }
}

/// AAC at `rate` with `channels`, as the take's own sound.
fn aac_settings(rate: f64, channels: usize) -> Retained<NSDictionary<NSString, AnyObject>> {
    // kAudioFormatMPEG4AAC, 'aac '.
    let format = NSNumber::new_u32(u32::from_be_bytes(*b"aac "));
    let rate = NSNumber::new_f64(rate);
    let channels = NSNumber::new_usize(channels);
    let keys = [
        NSString::from_str("AVFormatIDKey"),
        NSString::from_str("AVSampleRateKey"),
        NSString::from_str("AVNumberOfChannelsKey"),
    ];
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let values: [&AnyObject; 3] = [&format, &rate, &channels];
    NSDictionary::from_slices(&keys, &values)
}

impl SegmentAudio {
    /// The files for segment `n` in `dir`, for both sources, AAC at `rate` with `channels`.
    pub fn new(dir: &Path, n: u32, rate: f64, channels: usize) -> anyhow::Result<SegmentAudio> {
        let m4a = unsafe { AVFileTypeAppleM4A }.ok_or_else(|| anyhow!("M4A isn't available"))?;
        let audio = unsafe { AVMediaTypeAudio }.ok_or_else(|| anyhow!("audio isn't available"))?;
        let settings = aac_settings(rate, channels);
        let open = |t: Track| -> anyhow::Result<TrackWriter> {
            let path = dir.join(audio_part_name(t, n));
            let _ = std::fs::remove_file(&path);
            let writer = unsafe {
                AVAssetWriter::initWithURL_fileType_error(
                    AVAssetWriter::alloc(),
                    &file_url(&path),
                    m4a,
                )
            }
            .map_err(|e| anyhow!("writing {}: {}", path.display(), e.localizedDescription()))?;
            let input = unsafe {
                AVAssetWriterInput::initWithMediaType_outputSettings(
                    AVAssetWriterInput::alloc(),
                    audio,
                    Some(&settings),
                )
            };
            unsafe {
                input.setExpectsMediaDataInRealTime(true);
                anyhow::ensure!(
                    writer.canAddInput(&input),
                    "{} can't take AAC",
                    path.display()
                );
                writer.addInput(&input);
            }
            Ok(TrackWriter {
                path,
                writer,
                input,
                wrote: false,
            })
        };
        Ok(SegmentAudio {
            writers: [Some(open(Track::Mic)?), Some(open(Track::Computer)?)],
            started: false,
            failed: None,
            dropped: [0, 0],
            skipped: [0, 0],
            rebuilt: [0, 0],
            skipped_format: [None, None],
            seen_format: [None, None],
            #[cfg(test)]
            unchecked: false,
            #[cfg(test)]
            busy: [false, false],
        })
    }

    /// Starts both files at `at`, the segment's first frame.
    pub fn start(&mut self, at: CMTime) {
        self.started = true;
        for w in self.writers.iter().flatten() {
            let ok = unsafe { w.writer.startWriting() };
            if !ok {
                self.failed
                    .get_or_insert_with(|| writer_error(&w.writer, &w.path));
                continue;
            }
            unsafe { w.writer.startSessionAtSourceTime(at) };
        }
    }

    /// Adds a sample of `track`'s sound; dropped before the start, or when the encoder is
    /// behind, and skipped when it isn't uncompressed sound. An Objective-C exception from the
    /// writer gives up that source's file for the segment, never the app or the take.
    pub fn append(&mut self, track: Track, sample: &CMSampleBuffer) {
        if !self.started || self.failed.is_some() {
            return;
        }
        let i = slot(track);
        let Some(w) = self.writers[i].as_mut() else {
            return;
        };
        if unsafe { w.writer.status() } != AVAssetWriterStatus::Writing {
            return;
        }
        let format = sample_format(sample);
        if self.seen_format[i] != Some(format) {
            self.seen_format[i] = Some(format);
            eprintln!(
                "recording: {track:?} sound is {}",
                format.map_or_else(|| "without a format".to_string(), |f| f.to_string())
            );
        }
        let rebuilt = if format.is_none() {
            described(sample)
        } else {
            None
        };
        let (sample, format) = match &rebuilt {
            Some(s) => {
                self.rebuilt[i] += 1;
                (&**s, sample_format(s))
            }
            None => (sample, format),
        };
        #[cfg(test)]
        let unchecked = self.unchecked;
        #[cfg(not(test))]
        let unchecked = false;
        if !unchecked && !format.is_some_and(|f| f.is_pcm()) {
            self.skipped[i] += 1;
            self.skipped_format[i].get_or_insert(format);
            return;
        }
        #[cfg(test)]
        let busy = self.busy[slot(track)];
        #[cfg(not(test))]
        let busy = false;
        if busy || !unsafe { w.input.isReadyForMoreMediaData() } {
            self.dropped[i] += 1;
            return;
        }
        let input = &w.input;
        // AVFoundation throws (NSInvalidArgumentException) for a sample it can't take, and an
        // Objective-C exception unwinding into Rust aborts the app.
        match objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            input.appendSampleBuffer(sample)
        })) {
            Ok(true) => w.wrote = true,
            Ok(false) => self.failed = Some(writer_error(&w.writer, &w.path)),
            Err(e) => {
                let why = e.map_or_else(|| "no reason given".to_string(), |e| e.to_string());
                let format =
                    format.map_or_else(|| "without a format".to_string(), |f| f.to_string());
                eprintln!(
                    "recording: the {track:?} sound of a segment is given up, its writer threw on a sample {format}: {why}"
                );
                if let Some(w) = self.writers[i].take() {
                    let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
                        w.writer.cancelWriting()
                    }));
                    let _ = std::fs::remove_file(&w.path);
                }
            }
        }
    }

    /// Waits until `track`'s encoder takes more (tests feed faster than real time).
    #[cfg(test)]
    pub fn wait_ready(&self, track: Track) {
        if let Some(w) = &self.writers[slot(track)] {
            for _ in 0..500 {
                if unsafe { w.input.isReadyForMoreMediaData() } {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// Completes the files: (mic, computer), `None` for a source with no sound in the
    /// segment (its file removed). An error when a file couldn't be written.
    pub fn finish(mut self) -> anyhow::Result<[Option<PathBuf>; 2]> {
        if let Some(note) = dropped_note(self.dropped) {
            eprintln!("{note}");
        }
        if let Some(note) = skipped_note(self.skipped, &self.skipped_format) {
            eprintln!("{note}");
        }
        if let Some(note) = rebuilt_note(self.rebuilt) {
            eprintln!("{note}");
        }
        let mut out: [Option<PathBuf>; 2] = [None, None];
        let mut error = self.failed.take().map(|e| anyhow!(e));
        for (i, w) in self.writers.iter_mut().enumerate() {
            let Some(w) = w.take() else { continue };
            let written = w.wrote && error.is_none() && {
                unsafe { w.input.markAsFinished() };
                match finish_writer(&w.writer) {
                    Ok(()) => true,
                    Err(e) => {
                        error = Some(e.context(format!("writing {}", w.path.display())));
                        false
                    }
                }
            };
            if written {
                out[i] = Some(w.path);
            } else {
                if unsafe { w.writer.status() } == AVAssetWriterStatus::Writing {
                    unsafe { w.writer.cancelWriting() };
                }
                let _ = std::fs::remove_file(&w.path);
            }
        }
        match error {
            Some(e) => {
                for p in out.iter().flatten() {
                    let _ = std::fs::remove_file(p);
                }
                Err(e)
            }
            None => Ok(out),
        }
    }
}

fn writer_error(writer: &AVAssetWriter, path: &Path) -> String {
    let why = unsafe { writer.error() }.map_or_else(
        || "no reason given".to_string(),
        |e| e.localizedDescription().to_string(),
    );
    format!("writing {}: {why}", path.display())
}

// ---------------------------------------------------------------------------------------------
// The stream

/// Waits for a ScreenCaptureKit call that answers through an error-only completion handler.
pub(super) fn wait_for(
    what: &str,
    timeout: Duration,
    call: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>),
) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::channel();
    let what_owned = what.to_string();
    let handler = RcBlock::new(move |error: *mut NSError| {
        let result = if error.is_null() {
            Ok(())
        } else {
            Err(ns_error(&what_owned, error).to_string())
        };
        let _ = tx.send(result);
    });
    call(&handler);
    rx.recv_timeout(timeout)
        .map_err(|_| anyhow!("{what} timed out"))?
        .map_err(|e| anyhow!(e))
}

/// A stream over `capture` with our handler as its screen (and audio) output and delegate.
pub(super) fn new_stream(
    capture: &Capture,
    handler: &StreamHandler,
    queue: &DispatchQueue,
    opts: &StartOptions,
) -> anyhow::Result<Retained<SCStream>> {
    let delegate = ProtocolObject::<dyn SCStreamDelegate>::from_ref(handler);
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &capture.filter,
            &capture.config,
            Some(delegate),
        )
    };
    let output = ProtocolObject::<dyn SCStreamOutput>::from_ref(handler);
    let mut kinds = vec![SCStreamOutputType::Screen];
    if opts.computer_audio && capture.sound.is_none() {
        kinds.push(SCStreamOutputType::Audio);
    }
    if opts.mic_device.is_some() {
        kinds.push(SCStreamOutputType::Microphone);
    }
    for kind in kinds {
        unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(output, kind, Some(queue)) }
            .map_err(|e| anyhow!("adding a stream output: {}", e.localizedDescription()))
            .context("setting up the screen recording")?;
    }
    Ok(stream)
}

/// A stream over `sound` with our handler as its audio output only: its samples go to the
/// segment's computer sound file. It has no delegate: if it stops on its own, the take goes on
/// without the computer audio from there.
pub(super) fn new_sound_stream(
    sound: &SoundCapture,
    handler: &StreamHandler,
    queue: &DispatchQueue,
) -> anyhow::Result<Retained<SCStream>> {
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &sound.filter,
            &sound.config,
            None,
        )
    };
    let output = ProtocolObject::<dyn SCStreamOutput>::from_ref(handler);
    unsafe {
        stream.addStreamOutput_type_sampleHandlerQueue_error(
            output,
            SCStreamOutputType::Audio,
            Some(queue),
        )
    }
    .map_err(|e| anyhow!("adding a stream output: {}", e.localizedDescription()))
    .context("setting up the computer audio")?;
    Ok(stream)
}

// ---------------------------------------------------------------------------------------------
// Clicks

/// The global monitor's token; only touched on the main thread.
struct MonitorToken(Retained<AnyObject>);
// SAFETY: created and removed on the main queue only; the other threads just move it.
unsafe impl Send for MonitorToken {}

/// A global left-mouse-down monitor sending `Click`. AppKit wants monitors added and
/// removed on the main thread, so both are queued there (in order); where the main queue
/// isn't serviced (tests) there are simply no clicks.
pub(super) struct ClickMonitor(Arc<Mutex<Option<MonitorToken>>>);

impl ClickMonitor {
    pub fn new() -> ClickMonitor {
        ClickMonitor(Arc::new(Mutex::new(None)))
    }

    pub fn install(&self, shared: Arc<Shared>) {
        let slot = self.0.clone();
        DispatchQueue::main().exec_async(move || {
            let block = RcBlock::new(move |event: NonNull<NSEvent>| {
                // When the click happened, on the host clock frames are presented on; the
                // time it is handled can be much later.
                let ts = unsafe { event.as_ref().timestamp() };
                let Some(t_ms) = lock(&shared.clock).event_time(ts) else {
                    return;
                };
                let p = NSEvent::mouseLocation();
                shared.send(RecorderEvent::Click {
                    at: flip_cocoa((p.x, p.y), main_height()),
                    t_ms,
                });
            });
            let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::LeftMouseDown,
                &block,
            );
            *lock(&slot) = token.map(MonitorToken);
        });
    }

    pub fn remove(&self) {
        let slot = self.0.clone();
        DispatchQueue::main().exec_async(move || {
            if let Some(token) = lock(&slot).take() {
                unsafe { NSEvent::removeMonitor(&token.0) };
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderTrackOutput, AVMediaTypeAudio, AVURLAsset,
    };
    use objc2_core_media::kCMTimeZero;

    use super::*;
    use crate::recording::macos_export::fixtures::{audio_track, tone_wav};

    /// The file's sound as stored: for a WAV, uncompressed sample buffers, as the stream hands
    /// them out; for an M4A, AAC ones.
    fn sample_buffers(wav: &Path) -> Vec<Retained<CMSampleBuffer>> {
        read_samples(wav, None)
    }

    /// The file's sound as 32-bit float PCM, as the mic's stream hands it out.
    fn float_samples(wav: &Path) -> Vec<Retained<CMSampleBuffer>> {
        let keys = [
            NSString::from_str("AVFormatIDKey"),
            NSString::from_str("AVLinearPCMIsFloatKey"),
            NSString::from_str("AVLinearPCMBitDepthKey"),
            NSString::from_str("AVLinearPCMIsNonInterleaved"),
            NSString::from_str("AVLinearPCMIsBigEndianKey"),
        ];
        let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
        let lpcm = NSNumber::new_u32(u32::from_be_bytes(*b"lpcm"));
        let yes = NSNumber::new_bool(true);
        let no = NSNumber::new_bool(false);
        let bits = NSNumber::new_u32(32);
        let values: [&AnyObject; 5] = [&lpcm, &yes, &bits, &no, &no];
        read_samples(wav, Some(&NSDictionary::from_slices(&keys, &values)))
    }

    /// `sample` without its format description, as ScreenCaptureKit now and then hands the mic's.
    fn formatless(sample: &CMSampleBuffer) -> CFRetained<CMSampleBuffer> {
        use objc2_core_media::CMSampleTimingInfo;
        unsafe {
            let data = sample.data_buffer().expect("data");
            let timing = CMSampleTimingInfo {
                duration: CMTime {
                    value: 1,
                    timescale: 48_000,
                    ..sample.duration()
                },
                presentationTimeStamp: sample.presentation_time_stamp(),
                decodeTimeStamp: sample.decode_time_stamp(),
            };
            let size = 4usize;
            let mut out: *mut CMSampleBuffer = std::ptr::null_mut();
            let status = CMSampleBuffer::create(
                None,
                Some(&data),
                true,
                None,
                std::ptr::null_mut(),
                None,
                sample.num_samples(),
                1,
                &timing,
                1,
                &size,
                NonNull::from(&mut out),
            );
            assert_eq!(status, 0, "a sample without a format");
            let out = CFRetained::from_raw(NonNull::new(out).unwrap());
            assert!(sample_format(&out).is_none());
            out
        }
    }

    fn read_samples(
        wav: &Path,
        settings: Option<&NSDictionary<NSString, AnyObject>>,
    ) -> Vec<Retained<CMSampleBuffer>> {
        unsafe {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&wav.to_string_lossy()));
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
            #[allow(deprecated)]
            let track = asset
                .tracksWithMediaType(AVMediaTypeAudio.unwrap())
                .firstObject()
                .expect("a sound track");
            let reader = AVAssetReader::initWithAsset_error(AVAssetReader::alloc(), &asset)
                .expect("a reader");
            let output = AVAssetReaderTrackOutput::initWithTrack_outputSettings(
                AVAssetReaderTrackOutput::alloc(),
                &track,
                settings,
            );
            reader.addOutput(&output);
            assert!(reader.startReading());
            std::iter::from_fn(|| output.copyNextSampleBuffer()).collect()
        }
    }

    #[test]
    fn segment_audio_writes_each_source_apart() {
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("mic.wav");
        tone_wav(&wav, 1000, 48_000, 1);
        let samples = sample_buffers(&wav);
        assert!(!samples.is_empty());
        let mut audio = SegmentAudio::new(d.path(), 1, 48_000.0, 2).expect("writers");
        // Before the segment's first frame: dropped.
        audio.append(Track::Mic, &samples[0]);
        audio.start(unsafe { kCMTimeZero });
        for s in &samples {
            audio.wait_ready(Track::Mic);
            audio.append(Track::Mic, s);
        }
        let [mic, computer] = audio.finish().expect("finished");
        assert_eq!(mic, Some(d.path().join("mic_1.m4a")));
        assert_eq!(computer, None, "no samples, no part");
        assert!(!d.path().join("computer_1.m4a").exists());
        let (secs, rate) = audio_track(&d.path().join("mic_1.m4a")).expect("the mic part");
        assert!((secs - 1.0).abs() < 0.05, "mic part of {secs} s");
        assert_eq!(rate, 48_000);
    }

    /// Samples the encoder wasn't ready for are counted and told at finish, per source.
    #[test]
    fn dropped_samples_are_told() {
        assert_eq!(dropped_note([0, 0]), None);
        assert_eq!(
            dropped_note([3, 0]).as_deref(),
            Some("recording: a segment's sound dropped 3 mic and 0 computer samples (the encoder was behind)")
        );
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("computer.wav");
        tone_wav(&wav, 1000, 48_000, 1);
        let samples = sample_buffers(&wav);
        let mut audio = SegmentAudio::new(d.path(), 3, 48_000.0, 2).expect("writers");
        assert_eq!(audio.dropped, [0, 0]);
        audio.start(unsafe { kCMTimeZero });
        // The computer's encoder is behind for two samples: those are dropped and counted for
        // it alone; once it catches up, the samples are written.
        audio.busy = [false, true];
        audio.append(Track::Computer, &samples[0]);
        audio.append(Track::Computer, &samples[0]);
        assert_eq!(audio.dropped, [0, 2]);
        audio.busy = [false, false];
        for s in &samples {
            audio.wait_ready(Track::Computer);
            audio.append(Track::Computer, s);
        }
        assert_eq!(audio.dropped, [0, 2]);
        assert_eq!(
            dropped_note(audio.dropped).as_deref(),
            Some("recording: a segment's sound dropped 0 mic and 2 computer samples (the encoder was behind)")
        );
        let [mic, computer] = audio.finish().expect("finished");
        assert_eq!(mic, None);
        assert_eq!(computer, Some(d.path().join("computer_3.m4a")));
    }

    /// Writes a second of tone as `mic_<n>.m4a` in `dir`, for AAC sample buffers.
    fn aac_part(dir: &Path, n: u32) -> PathBuf {
        let wav = dir.join("tone.wav");
        tone_wav(&wav, 1000, 48_000, 1);
        let mut audio = SegmentAudio::new(dir, n, 48_000.0, 2).expect("writers");
        audio.start(unsafe { kCMTimeZero });
        for s in &sample_buffers(&wav) {
            audio.wait_ready(Track::Mic);
            audio.append(Track::Mic, s);
        }
        let [mic, _] = audio.finish().expect("finished");
        mic.expect("the AAC part")
    }

    /// Compressed sound (as ScreenCaptureKit now and then hands the mic) is skipped and counted,
    /// and the source's file still takes the uncompressed samples around it.
    #[test]
    fn compressed_samples_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        let aac = sample_buffers(&aac_part(d.path(), 9));
        let format = sample_format(&aac[0]).expect("a format");
        assert_eq!(format.id, u32::from_be_bytes(*b"aac "));
        assert!(!format.is_pcm());
        let wav = d.path().join("tone.wav");
        let pcm = sample_buffers(&wav);
        assert!(sample_format(&pcm[0]).expect("a format").is_pcm());

        let mut audio = SegmentAudio::new(d.path(), 1, 48_000.0, 2).expect("writers");
        audio.start(unsafe { kCMTimeZero });
        audio.append(Track::Mic, &aac[0]);
        audio.append(Track::Mic, &aac[1]);
        assert_eq!(audio.skipped, [2, 0]);
        assert!(audio.failed.is_none());
        assert_eq!(
            skipped_note(audio.skipped, &audio.skipped_format).as_deref(),
            Some("recording: a segment's sound skipped samples that weren't uncompressed: 2 mic ('aac ' 48000 Hz 2 ch flags 0x0)")
        );
        for s in &pcm {
            audio.wait_ready(Track::Mic);
            audio.append(Track::Mic, s);
        }
        let [mic, computer] = audio.finish().expect("finished");
        assert_eq!(mic, Some(d.path().join("mic_1.m4a")));
        assert_eq!(computer, None);
        let (secs, _) = audio_track(&d.path().join("mic_1.m4a")).expect("the mic part");
        assert!((secs - 1.0).abs() < 0.05, "mic part of {secs} s");
    }

    /// Mic samples that come without a format description, holding mono float PCM, are written
    /// as that: the mic's file is whole.
    #[test]
    fn formatless_mono_float_samples_are_written() {
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("tone.wav");
        tone_wav(&wav, 1000, 48_000, 1);
        let bare: Vec<_> = float_samples(&wav).iter().map(|s| formatless(s)).collect();
        assert!(!bare.is_empty());
        let mut audio = SegmentAudio::new(d.path(), 1, 48_000.0, 2).expect("writers");
        audio.start(unsafe { kCMTimeZero });
        for s in &bare {
            audio.wait_ready(Track::Mic);
            audio.append(Track::Mic, s);
        }
        assert_eq!(audio.skipped, [0, 0]);
        assert_eq!(audio.rebuilt, [bare.len() as u64, 0]);
        assert_eq!(
            rebuilt_note(audio.rebuilt),
            Some(format!(
                "recording: a segment's sound came without a format: {} mic and 0 computer samples written as mono float PCM",
                bare.len()
            ))
        );
        let [mic, _] = audio.finish().expect("finished");
        assert_eq!(mic, Some(d.path().join("mic_1.m4a")));
        let (secs, rate) = audio_track(&d.path().join("mic_1.m4a")).expect("the mic part");
        assert!((secs - 1.0).abs() < 0.05, "mic part of {secs} s");
        assert_eq!(rate, 48_000);
    }

    /// When the writer throws all the same, the exception is caught: that source's file is
    /// given up for the segment, the other source's is kept, and nothing aborts.
    #[test]
    fn a_writer_exception_gives_up_that_source_only() {
        let d = tempfile::tempdir().unwrap();
        let aac = sample_buffers(&aac_part(d.path(), 9));
        let pcm = sample_buffers(&d.path().join("tone.wav"));
        let mut audio = SegmentAudio::new(d.path(), 1, 48_000.0, 2).expect("writers");
        audio.unchecked = true;
        audio.start(unsafe { kCMTimeZero });
        audio.append(Track::Mic, &aac[0]);
        assert!(audio.writers[0].is_none(), "the mic's writer is given up");
        assert!(audio.failed.is_none());
        // Later mic samples are ignored; the computer's are written.
        audio.append(Track::Mic, &pcm[0]);
        for s in &pcm {
            audio.wait_ready(Track::Computer);
            audio.append(Track::Computer, s);
        }
        let [mic, computer] = audio.finish().expect("finished");
        assert_eq!(mic, None);
        assert!(!d.path().join("mic_1.m4a").exists());
        assert_eq!(computer, Some(d.path().join("computer_1.m4a")));
    }

    #[test]
    fn segment_audio_without_a_first_frame_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let audio = SegmentAudio::new(d.path(), 2, 48_000.0, 2).expect("writers");
        assert_eq!(audio.finish().expect("finished"), [None, None]);
        assert!(!d.path().join("mic_2.m4a").exists());
        assert!(!d.path().join("computer_2.m4a").exists());
    }
}
