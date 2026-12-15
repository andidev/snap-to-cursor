//! The macOS grabber: every display and the on-screen window list at one instant,
//! through ScreenCaptureKit (`SCScreenshotManager` needs macOS 14).
//!
//! ScreenCaptureKit answers through completion handlers on its own queues; each call
//! here is bridged to a blocking wait on a channel with a timeout.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::AllocAnyThread;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGDisplayBounds,
    CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGGetActiveDisplayList, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRequestScreenCaptureAccess, CGWindowListCreate, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSError, NSOperatingSystemVersion, NSProcessInfo};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCScreenshotManager, SCShareableContent,
    SCStreamConfiguration, SCWindow,
};

use super::{CapturePermission, DisplayShot, Frozen, Point, Rect, ScreenGrabber, WindowInfo};

/// How long one ScreenCaptureKit call may take before the grab gives up.
const TIMEOUT: Duration = Duration::from_secs(3);
/// How many times the grab asks for the window list before going on without every overlay
/// in it, and how long it waits between asks.
const LIST_ATTEMPTS: u32 = 8;
const LIST_RETRY: Duration = Duration::from_millis(25);

pub struct MacGrabber;

/// macOS 14 or later, checked at run time.
pub fn os_supported() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 0,
        patchVersion: 0,
    })
}

impl ScreenGrabber for MacGrabber {
    fn permission(&self) -> CapturePermission {
        if !os_supported() {
            CapturePermission::Unsupported
        } else if CGPreflightScreenCaptureAccess() {
            CapturePermission::Granted
        } else {
            CapturePermission::Denied
        }
    }

    fn request_permission(&self) {
        if os_supported() {
            CGRequestScreenCaptureAccess();
        }
    }

    fn grab(&self) -> anyhow::Result<Frozen> {
        anyhow::ensure!(os_supported(), "screenshots need macOS 14 or later");
        let started = Instant::now();
        // Connects this process to the window server before ScreenCaptureKit is used.
        let _ = CGMainDisplayID();
        let (frozen, t) = autoreleasepool(|_| grab_all())?;
        eprintln!(
            "grab: {} displays in {} ms (shareable content {} ms, window list {} ms, \
             screenshots {} ms, to RGBA {} ms)",
            frozen.displays.len(),
            started.elapsed().as_millis(),
            t.content,
            t.window_list,
            t.screenshots,
            t.convert,
        );
        Ok(frozen)
    }
}

/// Moves a ScreenCaptureKit result from its completion queue to the waiting thread.
struct Sendable<T>(T);
// SAFETY: the wrapped objects are immutable results handed over once; the
// completion handler gives up its reference when it sends.
unsafe impl<T> Send for Sendable<T> {}

fn ns_error(what: &str, error: *mut NSError) -> anyhow::Error {
    match unsafe { error.as_ref() } {
        Some(e) => anyhow!("{what}: {}", e.localizedDescription()),
        None => anyhow!("{what}: no result"),
    }
}

/// Fetches the shareable content once, so ScreenCaptureKit's first-use setup is paid at
/// launch rather than on the first ⌘⇧1. Only call with permission already granted.
pub fn warm_up() {
    let started = Instant::now();
    let _ = CGMainDisplayID();
    match autoreleasepool(|_| shareable_content().map(|_| ())) {
        Ok(()) => eprintln!("screenshot: warm-up {} ms", started.elapsed().as_millis()),
        Err(e) => eprintln!("screenshot: warm-up failed: {e:#}"),
    }
}

/// Every active display's id and frame in global points. Cheap and needs no permission.
pub fn display_frames() -> Vec<(u32, Rect)> {
    const MAX: usize = 32;
    let mut ids = [0u32; MAX];
    let mut count = 0u32;
    let err = unsafe { CGGetActiveDisplayList(MAX as u32, ids.as_mut_ptr(), &mut count) };
    if err.0 != 0 {
        return Vec::new();
    }
    ids[..count as usize]
        .iter()
        .map(|&id| (id, to_rect(CGDisplayBounds(id))))
        .collect()
}

/// A display's pixels per point (2 on Retina), from its current mode; 1 when unknown.
pub fn display_scale(id: u32) -> f64 {
    let Some(mode) = CGDisplayCopyDisplayMode(id) else {
        return 1.0;
    };
    let (px, pt) = (
        CGDisplayMode::pixel_width(Some(&mode)),
        CGDisplayMode::width(Some(&mode)),
    );
    if px == 0 || pt == 0 {
        1.0
    } else {
        px as f64 / pt as f64
    }
}

/// The mouse pointer in global points (top-left origin, y down).
pub fn mouse_location() -> Option<Point> {
    let event = CGEvent::new(None)?;
    let p = CGEvent::location(Some(&event));
    Some(Point { x: p.x, y: p.y })
}

/// Where a grab's time went, in ms, to find out why grabs slow down over a session. The window
/// list runs while the screenshots are taken: `screenshots` counts from their start to the last.
struct GrabTimes {
    content: u128,
    window_list: u128,
    screenshots: u128,
    convert: u128,
}

fn grab_all() -> anyhow::Result<(Frozen, GrabTimes)> {
    let started = Instant::now();
    // The picker overlays never appear in the image; SnapToCursor's other windows (Settings,
    // pairing, its menu bar icon) do. The filter leaves out our whole app except those windows,
    // so an overlay that isn't listed yet (still being shown) stays out too.
    // ScreenCaptureKit can list the windows from just before the overlays were shown: then it
    // has no overlay (and Settings would be left out with the rest of the app), or, on a
    // full-screen Space, not our app at all (and the overlay would be in the image). The grab
    // runs right after the overlays are shown, so ask again, briefly, until all are listed.
    let own_pid = std::process::id() as i32;
    let mut attempt = 1;
    let (content, own_apps, kept, overlays) = loop {
        let content = shareable_content()?;
        let own_apps: Vec<Retained<SCRunningApplication>> = unsafe { content.applications() }
            .iter()
            .filter(|a| unsafe { a.processID() } == own_pid)
            .collect();
        let listed: Vec<(i32, String)> = unsafe { content.windows() }
            .iter()
            .map(|w| unsafe {
                (
                    w.owningApplication().map_or(0, |a| a.processID()),
                    w.title().map_or_else(String::new, |t| t.to_string()),
                )
            })
            .collect();
        let (kept, overlays) = own_windows_to_keep(&listed, own_pid);
        let displays = unsafe { content.displays() }.count();
        if listing_complete(overlays, displays, !own_apps.is_empty()) || attempt == LIST_ATTEMPTS {
            break (content, own_apps, kept, overlays);
        }
        attempt += 1;
        std::thread::sleep(LIST_RETRY);
    };
    let content_ms = started.elapsed().as_millis();
    if attempt > 1 {
        eprintln!(
            "grab: overlays listed after {attempt} tries ({overlays} overlays, our app {})",
            if own_apps.is_empty() {
                "missing"
            } else {
                "found"
            }
        );
    }
    let sc_displays = unsafe { content.displays() };
    let sc_windows = unsafe { content.windows() };
    let own_apps = NSArray::from_retained_slice(&own_apps);
    if overlays == 0 {
        eprintln!("grab: no picker overlay listed yet; leaving all of SnapToCursor out");
    }
    let kept: Vec<Retained<SCWindow>> = if overlays == 0 {
        Vec::new()
    } else {
        kept.iter().map(|&i| sc_windows.objectAtIndex(i)).collect()
    };
    let kept = NSArray::from_retained_slice(&kept);

    // Start every display's capture, then wait for them together.
    let shots_started = Instant::now();
    let (tx, rx) = mpsc::channel::<(usize, anyhow::Result<Sendable<Retained<CGImage>>>)>();
    let mut pending = Vec::new();
    for (i, display) in sc_displays.iter().enumerate() {
        let (frame, scale, filter, config) = display_capture(&display, &own_apps, &kept);
        let tx = tx.clone();
        let handler = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            let result = unsafe { Retained::retain(image) }
                .map(Sendable)
                .ok_or_else(|| ns_error("capturing a display", error));
            let _ = tx.send((i, result));
        });
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&handler),
            );
        }
        pending.push((unsafe { display.displayID() }, frame, scale));
    }
    drop(tx);

    // Meanwhile, the window list, frontmost first.
    let list_started = Instant::now();
    let windows = window_list(&sc_windows);
    let window_list_ms = list_started.elapsed().as_millis();

    let deadline = Instant::now() + TIMEOUT;
    let mut images: Vec<Option<Retained<CGImage>>> = vec![None; pending.len()];
    for _ in 0..pending.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        let (i, result) = rx
            .recv_timeout(left)
            .map_err(|_| anyhow!("capturing the displays timed out"))?;
        images[i] = Some(result?.0);
    }
    let screenshots_ms = shots_started.elapsed().as_millis();
    let convert_started = Instant::now();

    let displays = pending
        .into_iter()
        .zip(images)
        .map(|((id, frame, scale), image)| {
            let image = image.ok_or_else(|| anyhow!("display {id} returned no image"))?;
            Ok(DisplayShot {
                id,
                frame,
                scale,
                image: to_rgba(&image).with_context(|| format!("converting display {id}"))?,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let times = GrabTimes {
        content: content_ms,
        window_list: window_list_ms,
        screenshots: screenshots_ms,
        convert: convert_started.elapsed().as_millis(),
    };
    Ok((Frozen { displays, windows }, times))
}

/// On-screen windows only, without desktop windows.
fn shareable_content() -> anyhow::Result<Retained<SCShareableContent>> {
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
            true, true, &handler,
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

/// Whether the window list is the one from after the overlays were shown: our app is in it,
/// with an overlay on every display.
fn listing_complete(overlays: usize, displays: usize, own_app_listed: bool) -> bool {
    own_app_listed && overlays >= displays.max(1)
}

/// Which of our own listed windows (`(pid, title)` per window) to keep in the image: their
/// indexes, all but the picker overlays, the capture card and the recording controls, and how
/// many overlays were found. The controls stay out as they do on Windows: the picker (and so
/// its frozen image) is in a recording made meanwhile, which never shows the controls.
fn own_windows_to_keep(windows: &[(i32, String)], own_pid: i32) -> (Vec<usize>, usize) {
    let mut kept = Vec::new();
    let mut overlays = 0;
    for (i, (pid, title)) in windows.iter().enumerate() {
        if *pid != own_pid {
            continue;
        }
        if title == super::OVERLAY_TITLE {
            overlays += 1;
        } else if title == crate::card::CARD_TITLE
            || title == crate::recording::recorder::RECORDING_CONTROLS_TITLE
        {
            continue;
        } else {
            kept.push(i);
        }
    }
    (kept, overlays)
}

/// The display's frame in global points, its scale, and the filter and
/// configuration that capture it at its native pixel size without the cursor
/// and without the windows of `excluded` apps, except the `excepted` windows.
fn display_capture(
    display: &SCDisplay,
    excluded: &NSArray<SCRunningApplication>,
    excepted: &NSArray<SCWindow>,
) -> (
    Rect,
    f64,
    Retained<SCContentFilter>,
    Retained<SCStreamConfiguration>,
) {
    // CGDisplayBounds is in global points with the origin at the main display's top-left.
    let frame = to_rect(CGDisplayBounds(unsafe { display.displayID() }));
    let filter = unsafe {
        SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            display,
            excluded,
            excepted,
        )
    };
    let scale = unsafe { SCShareableContent::infoForFilter(&filter).pointPixelScale() } as f64;
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth((frame.w * scale).round() as usize);
        config.setHeight((frame.h * scale).round() as usize);
        config.setShowsCursor(false);
        config.setColorSpaceName(kCGColorSpaceSRGB);
    }
    (frame, scale, filter, config)
}

/// ScreenCaptureKit's windows, ordered frontmost first by the window server's
/// on-screen list. `SCWindow.frame` is in the same global top-left-origin points
/// as `CGDisplayBounds`.
fn window_list(sc_windows: &NSArray<SCWindow>) -> Vec<WindowInfo> {
    let order: Vec<u32> = CGWindowListCreate(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
    .map(|ids| {
        // The array holds window ids as raw values, not CFNumbers.
        (0..ids.count())
            .map(|i| unsafe { ids.value_at_index(i) } as usize as u32)
            .collect()
    })
    .unwrap_or_default();

    let mut windows: Vec<WindowInfo> = sc_windows
        .iter()
        .map(|w| unsafe {
            let app = w.owningApplication();
            WindowInfo {
                id: w.windowID(),
                frame: to_rect(w.frame()),
                pid: app.as_ref().map_or(0, |a| a.processID()),
                app: app.map_or_else(String::new, |a| a.applicationName().to_string()),
                title: w.title().map_or_else(String::new, |t| t.to_string()),
                layer: w.windowLayer() as i32,
            }
        })
        .collect();
    // Windows missing from the order list go last, in ScreenCaptureKit's order.
    windows.sort_by_key(|w| {
        order
            .iter()
            .position(|&id| id == w.id)
            .unwrap_or(usize::MAX)
    });
    windows
}

/// Draws the captured image into an sRGB RGBA bitmap.
fn to_rgba(image: &CGImage) -> anyhow::Result<image::RgbaImage> {
    let w = CGImage::width(Some(image));
    let h = CGImage::height(Some(image));
    let mut buf = vec![0u8; w * h * 4];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    let ctx = unsafe {
        CGBitmapContextCreate(
            buf.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space.as_deref(),
            CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0,
        )
    }
    .ok_or_else(|| anyhow!("could not create a {w}x{h} bitmap"))?;
    CGContext::draw_image(
        Some(&ctx),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)),
        Some(image),
    );
    drop(ctx);
    image::RgbaImage::from_raw(w as u32, h as u32, buf).ok_or_else(|| anyhow!("bitmap size"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_picker_overlays_are_left_out() {
        let own = 7;
        let w = |pid: i32, title: &str| (pid, title.to_string());
        let listed = [
            w(own, crate::screenshot::OVERLAY_TITLE),
            w(own, "SnapToCursor Settings"),
            w(3, "Safari"),
            w(own, ""),
            w(own, crate::screenshot::OVERLAY_TITLE),
            w(3, crate::screenshot::OVERLAY_TITLE),
        ];
        assert_eq!(own_windows_to_keep(&listed, own), (vec![1, 3], 2));
        // No overlay listed: the caller leaves the whole app out.
        assert_eq!(
            own_windows_to_keep(&[w(own, "SnapToCursor Settings")], own),
            (vec![0], 0)
        );
    }

    #[test]
    fn own_windows_to_keep_drops_the_card() {
        let own = 7;
        let listed = [
            (own, crate::screenshot::OVERLAY_TITLE.to_string()),
            (own, crate::card::CARD_TITLE.to_string()),
            (own, "SnapToCursor Settings".to_string()),
        ];
        assert_eq!(own_windows_to_keep(&listed, own), (vec![2], 1));
    }

    #[test]
    fn own_windows_to_keep_drops_the_recording_controls() {
        let own = 7;
        let listed = [
            (own, crate::screenshot::OVERLAY_TITLE.to_string()),
            (own, crate::recording::recorder::RECORDING_CONTROLS_TITLE.to_string()),
            (own, "SnapToCursor Settings".to_string()),
        ];
        assert_eq!(own_windows_to_keep(&listed, own), (vec![2], 1));
    }

    #[test]
    fn the_list_is_complete_once_our_app_and_every_overlay_are_in_it() {
        assert!(listing_complete(2, 2, true));
        assert!(listing_complete(1, 1, true));
        // An overlay still being shown: ask again.
        assert!(!listing_complete(1, 2, true));
        assert!(!listing_complete(0, 1, true));
        // Our app not listed yet (a new full-screen Space): ask again.
        assert!(!listing_complete(1, 1, false));
        // No displays listed: still needs an overlay.
        assert!(!listing_complete(0, 0, true));
    }

    /// Run by hand on a Mac with Screen Recording permission:
    /// `cargo test grabs_every_display -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn grabs_every_display() {
        let grabber = MacGrabber;
        assert_eq!(grabber.permission(), CapturePermission::Granted);
        let frozen = grabber.grab().unwrap();
        assert!(!frozen.displays.is_empty());
        for d in &frozen.displays {
            eprintln!(
                "display {}: frame {:?}, scale {}, image {}x{}",
                d.id,
                d.frame,
                d.scale,
                d.image.width(),
                d.image.height()
            );
            assert_eq!(d.image.width(), (d.frame.w * d.scale).round() as u32);
            assert_eq!(d.image.height(), (d.frame.h * d.scale).round() as u32);
            let first = d.image.get_pixel(0, 0);
            assert!(
                d.image.pixels().any(|p| p != first),
                "display {} came back as one flat colour",
                d.id
            );
        }
        // A second grab shows the warm cost (the first includes ScreenCaptureKit's setup).
        grabber.grab().unwrap();
        for w in frozen.windows.iter().take(15) {
            eprintln!(
                "window {} layer {} pid {} {:?} {:?} {:?}",
                w.id, w.layer, w.pid, w.app, w.title, w.frame
            );
        }
    }
}
