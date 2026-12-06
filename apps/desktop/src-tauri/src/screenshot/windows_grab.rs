//! The Windows grabber: every display through GDI and the top-level window list, at one
//! instant. Windows needs no permission for this. The picker overlays are left out of the
//! image by their display affinity (see [`super::windows_overlay`]), not by a filter here.
//!
//! The process is per-monitor DPI aware (tao makes it so), so every coordinate Win32 gives here
//! is in physical pixels; [`windows_rules`](super::windows_rules) turns them into points.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use anyhow::anyhow;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, SRCCOPY,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetCursorPos, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
};

use super::windows_rules::{self as rules, Monitor, PhysRect, WindowFacts};
use super::{CapturePermission, DisplayShot, Frozen, Point, Rect, ScreenGrabber, WindowInfo};

pub struct WinGrabber;

impl ScreenGrabber for WinGrabber {
    fn permission(&self) -> CapturePermission {
        CapturePermission::Granted
    }

    fn request_permission(&self) {}

    fn grab(&self) -> anyhow::Result<Frozen> {
        let started = Instant::now();
        let monitors = monitors();
        anyhow::ensure!(!monitors.is_empty(), "no display to capture");
        let windows_started = Instant::now();
        let windows = window_list(&monitors);
        let windows_ms = windows_started.elapsed().as_millis();
        let shots_started = Instant::now();
        let displays = monitors
            .iter()
            .map(|m| {
                Ok(DisplayShot {
                    id: m.id,
                    frame: m.frame(),
                    scale: m.scale,
                    image: capture(m.phys)?,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        eprintln!(
            "grab: {} displays in {} ms (window list {} ms, {} windows; screenshots {} ms)",
            displays.len(),
            started.elapsed().as_millis(),
            windows_ms,
            windows.len(),
            shots_started.elapsed().as_millis(),
        );
        Ok(Frozen { displays, windows })
    }
}

/// Every display, in the order Windows lists them.
pub fn monitors() -> Vec<Monitor> {
    listed().into_iter().map(|(m, _)| m).collect()
}

/// The taskbar's (or any docked bar's) bottom inset on each of `displays`, in points: what the
/// picker's toolbar and the recording controls keep clear of. Zero where the bar is at
/// another edge or hidden.
pub fn bottom_insets(displays: &[(u32, Rect)]) -> std::collections::HashMap<u32, f64> {
    listed()
        .into_iter()
        .filter(|(m, _)| displays.iter().any(|&(id, _)| id == m.id))
        .map(|(m, gap)| (m.id, rules::taskbar_inset(gap, m.scale)))
        .collect()
}

/// Every display with the physical pixels between its bottom edge and its work area's.
fn listed() -> Vec<(Monitor, i32)> {
    unsafe extern "system" fn each(
        monitor: HMONITOR,
        _dc: HDC,
        _clip: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` is the `Vec<HMONITOR>` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        found.push(monitor);
        true.into()
    }
    let mut found: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut found as *mut Vec<HMONITOR> as isize),
        )
    };
    found
        .into_iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `info` is a MONITORINFOEXW with its size set, as GetMonitorInfoW allows.
            let ok = unsafe {
                GetMonitorInfoW(h, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO)
            };
            if !ok.as_bool() {
                return None;
            }
            let r = info.monitorInfo.rcMonitor;
            let name_len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..name_len]);
            let (mut dx, mut dy) = (0u32, 0u32);
            // SAFETY: plain query with out-parameters.
            let dpi = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }
                .map_or(96, |_| dx);
            let monitor = Monitor {
                id: rules::display_id(&name, i),
                phys: PhysRect::from_edges(r.left, r.top, r.right, r.bottom),
                scale: rules::scale_of_dpi(dpi),
            };
            Some((monitor, r.bottom - info.monitorInfo.rcWork.bottom))
        })
        .collect()
}

/// Every display's id and frame in points.
pub fn display_frames() -> Vec<(u32, Rect)> {
    monitors().iter().map(|m| (m.id, m.frame())).collect()
}

/// A display's scale (1.5 at 150%); 1 when unknown.
pub fn display_scale(id: u32) -> f64 {
    monitors()
        .iter()
        .find(|m| m.id == id)
        .map_or(1.0, |m| m.scale)
}

/// The mouse pointer in points.
pub fn mouse_location() -> Option<Point> {
    let mut p = POINT::default();
    // SAFETY: plain query with an out-parameter.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    rules::point_to_points(&monitors(), p.x, p.y)
}

/// A rectangle in points as physical pixels, for placing a window.
pub fn to_physical(r: Rect) -> Option<PhysRect> {
    rules::rect_to_physical(&monitors(), r)
}

/// Copies one display's pixels from the screen. With desktop composition (every supported
/// Windows) this is the composed screen as shown, layered windows included.
fn capture(r: PhysRect) -> anyhow::Result<image::RgbaImage> {
    anyhow::ensure!(r.w > 0 && r.h > 0, "display has no size");
    // SAFETY: every GDI object made here is released before returning; `bits` points into the
    // DIB section, which lives until DeleteObject, and is copied out before that.
    unsafe {
        let screen = GetDC(None);
        anyhow::ensure!(!screen.is_invalid(), "could not open the screen");
        let mem = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.w,
                // Negative: top-down rows, as `image` stores them.
                biHeight: -r.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let result = (|| {
            let bitmap = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| anyhow!("could not make a {}x{} bitmap: {e}", r.w, r.h))?;
            let old = SelectObject(mem, bitmap.into());
            let blit = BitBlt(
                mem,
                0,
                0,
                r.w,
                r.h,
                Some(screen),
                r.x,
                r.y,
                SRCCOPY | CAPTUREBLT,
            );
            let copied = blit.is_ok().then(|| {
                let len = r.w as usize * r.h as usize * 4;
                std::slice::from_raw_parts(bits as *const u8, len).to_vec()
            });
            SelectObject(mem, old);
            let _ = DeleteObject(bitmap.into());
            blit.map_err(|e| anyhow!("could not copy the screen: {e}"))?;
            copied.ok_or_else(|| anyhow!("could not copy the screen"))
        })();
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let mut px = result?;
        rules::bgra_to_rgba(&mut px);
        image::RgbaImage::from_raw(r.w as u32, r.h as u32, px).ok_or_else(|| anyhow!("bitmap size"))
    }
}

/// The on-screen top-level windows, frontmost first (EnumWindows walks the Z order from the
/// top), with their visible frames (without the invisible resize borders) in points.
fn window_list(monitors: &[Monitor]) -> Vec<WindowInfo> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec<HWND>` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        true.into()
    }
    let mut hwnds: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `hwnds`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut hwnds as *mut Vec<HWND> as isize)) };
    let mut names: HashMap<u32, String> = HashMap::new();
    hwnds
        .into_iter()
        .filter_map(|hwnd| {
            let (facts, frame) = window_facts(hwnd)?;
            if !rules::on_screen(&facts) {
                return None;
            }
            let mut pid = 0u32;
            // SAFETY: plain query with an out-parameter.
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            let app = names.entry(pid).or_insert_with(|| app_name(pid)).clone();
            Some(WindowInfo {
                id: hwnd.0 as usize as u32,
                frame: rules::rect_to_points(monitors, frame)?,
                pid: pid as i32,
                app,
                title: window_text(hwnd),
                layer: rules::layer(&facts),
            })
        })
        .collect()
}

fn window_facts(hwnd: HWND) -> Option<(WindowFacts, PhysRect)> {
    // SAFETY: plain queries on a window handle; a window closed meanwhile only fails them.
    unsafe {
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut bounds as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        let mut class = [0u16; 256];
        let n = GetClassNameW(hwnd, &mut class);
        let frame = PhysRect::from_edges(bounds.left, bounds.top, bounds.right, bounds.bottom);
        Some((
            WindowFacts {
                visible: IsWindowVisible(hwnd).as_bool(),
                minimized: IsIconic(hwnd).as_bool(),
                cloaked: cloaked != 0,
                class: String::from_utf16_lossy(&class[..n.max(0) as usize]),
                ex_style: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
                w: frame.w,
                h: frame.h,
            },
            frame,
        ))
    }
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: the buffer's length is passed with it.
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The process's exe name without `.exe` (`chrome`, `notepad`); empty when it can't be read.
fn app_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    // SAFETY: the handle is closed before returning; the buffer's length is passed with it.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return String::new();
        }
        buf.truncate(len as usize);
        let path = String::from_utf16_lossy(&buf);
        Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run by hand on Windows: `cargo test windows_grab -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn grabs_every_display_and_lists_windows() {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        // As the app is (tao sets it): physical pixels everywhere.
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let frozen = WinGrabber.grab().unwrap();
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
        WinGrabber.grab().unwrap();
        for w in frozen.windows.iter().take(25) {
            eprintln!(
                "window {} layer {} pid {} {:?} {:?} {:?}",
                w.id, w.layer, w.pid, w.app, w.title, w.frame
            );
        }
        assert!(frozen.windows.iter().any(|w| w.layer == 0));
        eprintln!("mouse at {:?}", mouse_location());
    }
}
