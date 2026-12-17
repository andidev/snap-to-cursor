//! Screenshot feature: shared geometry and capture types. The picker rules in
//! [`picker`] are pure and platform-neutral; OS capture backends build on these types.

mod encode;
#[cfg(target_os = "linux")]
mod linux_clipboard;
#[cfg(target_os = "linux")]
pub(crate) mod linux_grab;
#[cfg(target_os = "linux")]
mod linux_overlay;
#[cfg(any(target_os = "linux", test))]
pub mod linux_rules;
#[cfg(target_os = "linux")]
pub(crate) mod linux_shortcut;
#[cfg(target_os = "macos")]
mod macos_clipboard;
#[cfg(target_os = "macos")]
mod macos_grab;
#[cfg(target_os = "macos")]
pub(crate) mod macos_overlay;
pub mod open;
pub mod picker;
pub mod session;
pub mod settings;
pub mod ui;
#[cfg(target_os = "windows")]
mod windows_clipboard;
#[cfg(target_os = "windows")]
pub(crate) mod windows_grab;
#[cfg(target_os = "windows")]
mod windows_overlay;
#[cfg(any(target_os = "windows", test))]
mod windows_rules;

/// The argument that takes a screenshot (Linux: what GNOME's custom shortcut runs).
#[cfg(target_os = "linux")]
pub use linux_grab::leave_app_scope;
#[cfg(target_os = "linux")]
pub use linux_rules::{RECORD_ARG, SCREENSHOT_ARG};

/// The picker overlays' window title. The grab leaves windows with this title out of the image;
/// SnapToCursor's other windows (Settings, pairing) appear like any app's.
pub const OVERLAY_TITLE: &str = "SnapToCursor Picker";

use std::sync::Arc;

pub use crate::delivery::History;

use serde::{Deserialize, Serialize};

/// A global point in points: origin at the main display's top-left, y down. On Windows a
/// display's points are its physical pixels divided by its scale, from its physical top-left
/// (see `windows_rules`); on Linux they are GTK's logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A global rectangle in points (same coordinate space as [`Point`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// Half-open: the left and top edges are inside, the right and bottom are not.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.x + self.w && p.y >= self.y && p.y < self.y + self.h
    }

    /// The overlap of two rects, or `None` when it is empty.
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        (x1 > x0 && y1 > y0).then_some(Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }
}

/// One display frozen at the moment the picker opened.
pub struct DisplayShot {
    pub id: u32,
    pub frame: Rect,
    /// Image pixels per point (2.0 on Retina).
    pub scale: f64,
    pub image: image::RgbaImage,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub id: u32,
    pub frame: Rect,
    pub pid: i32,
    pub app: String,
    pub title: String,
    pub layer: i32,
}

/// Everything captured when the picker opens. `windows` are frontmost first.
pub struct Frozen {
    pub displays: Vec<DisplayShot>,
    pub windows: Vec<WindowInfo>,
}

/// Whether this process may capture the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapturePermission {
    Granted,
    Denied,
    Unsupported,
}

/// The OS capture backend: grabs every display and the window list at one instant.
pub trait ScreenGrabber: Send + Sync {
    /// Preflight only; never shows a prompt.
    fn permission(&self) -> CapturePermission;
    /// Shows the system's Screen Recording prompt.
    fn request_permission(&self);
    /// All displays and on-screen windows, at one instant.
    fn grab(&self) -> anyhow::Result<Frozen>;
}

/// Every readable type of every clipboard item, so the clipboard can be put back.
pub struct ClipboardSnapshot {
    /// Per item, its `(type, data)` pairs.
    pub items: Vec<Vec<(String, Vec<u8>)>>,
    pub change_count: i64,
}

/// The clipboard as the screenshot session uses it.
pub trait ScreenshotClipboard: Send + Sync {
    /// Every readable type of every item.
    fn snapshot(&self) -> ClipboardSnapshot;
    /// Writes `public.png` + `public.tiff`; returns the change count after the write. With
    /// [`History::Skip`] the write is marked so clipboard history leaves it out.
    fn write_png(&self, png: &[u8], history: History) -> anyhow::Result<i64>;
    fn change_count(&self) -> i64;
    /// Whether clipboard history here leaves out writes marked [`History::Skip`]. Where it
    /// doesn't (GNOME's Clipboard Indicator), the editor makes no live copies.
    fn honors_no_history(&self) -> bool {
        true
    }
    /// Always left out of clipboard history: what it puts back is in the history already.
    fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()>;
}

/// Screenshots need macOS 14 (ScreenCaptureKit's screenshot API); every supported Windows has
/// them; Linux needs a desktop session (the grab goes through the xdg Screenshot portal).
pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_grab::os_supported()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux_grab::os_supported()
    }
}

pub fn platform_grabber() -> Arc<dyn ScreenGrabber> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(macos_grab::MacGrabber)
    }
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows_grab::WinGrabber)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux_grab::PortalGrabber)
    }
}

pub fn platform_clipboard() -> Arc<dyn ScreenshotClipboard> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(macos_clipboard::MacClipboard::general())
    }
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows_clipboard::WinClipboard)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux_clipboard::LinuxClipboard::default())
    }
}

/// Every active display's id and frame in global points.
pub fn display_frames() -> Vec<(u32, Rect)> {
    #[cfg(target_os = "macos")]
    {
        macos_grab::display_frames()
    }
    #[cfg(target_os = "windows")]
    {
        windows_grab::display_frames()
    }
    #[cfg(target_os = "linux")]
    {
        linux_grab::display_frames()
    }
}

/// A display's pixels per point (2 on Retina, 1.5 at 150% on Windows); 1 when unknown.
pub fn display_scale(display: u32) -> f64 {
    #[cfg(target_os = "macos")]
    {
        macos_grab::display_scale(display)
    }
    #[cfg(target_os = "windows")]
    {
        windows_grab::display_scale(display)
    }
    #[cfg(target_os = "linux")]
    {
        linux_grab::display_scale(display)
    }
}

/// The mouse pointer in global points, when the OS can tell (not on Wayland).
pub fn mouse_location() -> Option<Point> {
    #[cfg(target_os = "macos")]
    {
        macos_grab::mouse_location()
    }
    #[cfg(target_os = "windows")]
    {
        windows_grab::mouse_location()
    }
    #[cfg(target_os = "linux")]
    {
        linux_grab::mouse_location()
    }
}

/// Pays the capture backend's first-use setup ahead of the first grab. Blocks; call it on a
/// background thread, and only with permission already granted (it never prompts).
pub fn warm_up() {
    #[cfg(target_os = "macos")]
    macos_grab::warm_up();
}
