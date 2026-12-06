//! The Windows grabber's pure rules: physical pixels and points per display, which top-level
//! windows the picker offers, and pixel order. Plain data, so they are tested on every OS.
//!
//! Windows places displays in one space of physical pixels; each display has its own scale
//! (125%, 150%…). The picker's pages work in CSS pixels, which are a display's physical pixels
//! divided by its scale. So a display's frame in points keeps its physical top-left and divides
//! its size by its scale: points are exact within a display, and displays never overlap (with
//! mixed scales they leave gaps, which no point of any display falls into). A window is mapped
//! through the display holding most of it.

use super::{Point, Rect};

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PhysRect {
    /// From `RECT`-style edges.
    pub fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> PhysRect {
        PhysRect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        }
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn overlap(&self, o: &PhysRect) -> i64 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if w > 0 && h > 0 {
            w as i64 * h as i64
        } else {
            0
        }
    }

    /// The squared distance from a point to this rect (0 inside).
    fn distance2(&self, x: i32, y: i32) -> i64 {
        let dx = (self.x - x).max(0).max(x - (self.x + self.w - 1)) as i64;
        let dy = (self.y - y).max(0).max(y - (self.y + self.h - 1)) as i64;
        dx * dx + dy * dy
    }
}

/// One display: its id, its rectangle in physical pixels, and its scale (1.5 at 150%).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub id: u32,
    pub phys: PhysRect,
    pub scale: f64,
}

impl Monitor {
    /// The display's frame in points: its physical top-left, its size divided by its scale.
    pub fn frame(&self) -> Rect {
        Rect {
            x: self.phys.x as f64,
            y: self.phys.y as f64,
            w: self.phys.w as f64 / self.scale,
            h: self.phys.h as f64 / self.scale,
        }
    }

    fn to_points(self, x: f64, y: f64) -> Point {
        Point {
            x: self.phys.x as f64 + (x - self.phys.x as f64) / self.scale,
            y: self.phys.y as f64 + (y - self.phys.y as f64) / self.scale,
        }
    }

    fn to_physical(self, p: Point) -> (f64, f64) {
        (
            self.phys.x as f64 + (p.x - self.phys.x as f64) * self.scale,
            self.phys.y as f64 + (p.y - self.phys.y as f64) * self.scale,
        )
    }
}

/// A display's scale from its DPI (96 is 100%); 1 when the DPI is unknown.
pub fn scale_of_dpi(dpi: u32) -> f64 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f64 / 96.0
    }
}

/// A display's id from its device name (`\\.\DISPLAY2` → 2), stable while the display stays
/// connected; `1000 + index` for a name without a number.
pub fn display_id(device_name: &str, index: usize) -> u32 {
    let digits: String = device_name
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().unwrap_or(1000 + index as u32)
}

/// The display holding a physical point, else the nearest one.
fn monitor_at(monitors: &[Monitor], x: i32, y: i32) -> Option<&Monitor> {
    monitors
        .iter()
        .find(|m| m.phys.contains(x, y))
        .or_else(|| monitors.iter().min_by_key(|m| m.phys.distance2(x, y)))
}

/// A physical point (the mouse) in points, through the display it is on.
pub fn point_to_points(monitors: &[Monitor], x: i32, y: i32) -> Option<Point> {
    monitor_at(monitors, x, y).map(|m| m.to_points(x as f64, y as f64))
}

/// A physical rectangle (a window) in points, through the display holding most of it (the
/// nearest one when it is on none).
pub fn rect_to_points(monitors: &[Monitor], r: PhysRect) -> Option<Rect> {
    let m = monitors
        .iter()
        .filter(|m| m.phys.overlap(&r) > 0)
        .max_by_key(|m| m.phys.overlap(&r))
        .or_else(|| monitor_at(monitors, r.x + r.w / 2, r.y + r.h / 2))?;
    let a = m.to_points(r.x as f64, r.y as f64);
    let b = m.to_points((r.x + r.w) as f64, (r.y + r.h) as f64);
    Some(Rect {
        x: a.x,
        y: a.y,
        w: b.x - a.x,
        h: b.y - a.y,
    })
}

/// A rectangle in points (an overlay, the editor) in physical pixels, through the display its
/// centre is on (the nearest one when it is on none).
pub fn rect_to_physical(monitors: &[Monitor], r: Rect) -> Option<PhysRect> {
    let centre = Point {
        x: r.x + r.w / 2.0,
        y: r.y + r.h / 2.0,
    };
    let m = monitors
        .iter()
        .find(|m| m.frame().contains(centre))
        .or_else(|| {
            monitors.iter().min_by(|a, b| {
                let d = |m: &Monitor| {
                    let f = m.frame();
                    let dx = (f.x - centre.x).max(0.).max(centre.x - (f.x + f.w));
                    let dy = (f.y - centre.y).max(0.).max(centre.y - (f.y + f.h));
                    dx * dx + dy * dy
                };
                d(a).total_cmp(&d(b))
            })
        })?;
    let (x0, y0) = m.to_physical(Point { x: r.x, y: r.y });
    let (x1, y1) = m.to_physical(Point {
        x: r.x + r.w,
        y: r.y + r.h,
    });
    let (x0, y0) = (x0.round() as i32, y0.round() as i32);
    Some(PhysRect {
        x: x0,
        y: y0,
        w: x1.round() as i32 - x0,
        h: y1.round() as i32 - y0,
    })
}

/// What the grab knows of a top-level window before deciding whether to offer it.
#[derive(Clone, Debug, Default)]
pub struct WindowFacts {
    pub visible: bool,
    pub minimized: bool,
    /// Hidden by the system: a suspended Store app, a window on another virtual desktop.
    pub cloaked: bool,
    pub class: String,
    pub ex_style: u32,
    pub w: i32,
    pub h: i32,
}

const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// The desktop's own windows: the taskbars, the desktop and its wallpaper layer.
const SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
];

/// Whether a window is on screen at all; windows that aren't are left out of the list.
pub fn on_screen(f: &WindowFacts) -> bool {
    f.visible && !f.minimized && !f.cloaked && f.w > 0 && f.h > 0
}

/// The picker's layer for an on-screen window: 0 for an app's window, which a click can take;
/// 1 for the taskbar, the desktop, tool palettes and click-through overlays, which it can't
/// (as macOS's menu bar and Dock aren't).
pub fn layer(f: &WindowFacts) -> i32 {
    let tool = f.ex_style & WS_EX_TOOLWINDOW != 0 && f.ex_style & WS_EX_APPWINDOW == 0;
    let click_through = f.ex_style & WS_EX_TRANSPARENT != 0;
    let passive = f.ex_style & WS_EX_NOACTIVATE != 0 && f.ex_style & WS_EX_APPWINDOW == 0;
    if SHELL_CLASSES.contains(&f.class.as_str()) || tool || click_through || passive {
        1
    } else {
        0
    }
}

/// GDI's top-down BGRA (its alpha undefined) as opaque RGBA, in place.
pub fn bgra_to_rgba(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
}

/// The taskbar's bottom inset in points, from the physical pixels between a display's bottom
/// edge and its work area's (zero for a bar at another edge).
pub fn taskbar_inset(gap_px: i32, scale: f64) -> f64 {
    f64::from(gap_px.max(0)) / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_inset_in_points() {
        // Monitor bottom 1600, work bottom 1528, at 150%.
        assert_eq!(taskbar_inset(1600 - 1528, 1.5), 48.0);
        // A taskbar on the left leaves the work bottom at the monitor's.
        assert_eq!(taskbar_inset(0, 1.5), 0.0);
        assert_eq!(taskbar_inset(-4, 1.0), 0.0);
    }

    fn mon(id: u32, x: i32, y: i32, w: i32, h: i32, scale: f64) -> Monitor {
        Monitor {
            id,
            phys: PhysRect { x, y, w, h },
            scale,
        }
    }

    #[test]
    fn a_frame_keeps_its_physical_origin_and_shrinks_by_its_scale() {
        let m = mon(1, 0, 0, 3840, 2160, 1.5);
        assert_eq!(
            m.frame(),
            Rect {
                x: 0.,
                y: 0.,
                w: 2560.,
                h: 1440.
            }
        );
        let left = mon(2, -1920, 100, 1920, 1080, 1.0);
        assert_eq!(left.frame().x, -1920.);
        assert_eq!(left.frame().y, 100.);
    }

    #[test]
    fn mixed_scales_never_overlap() {
        // 100% on the left, 150% to its right: in points the right one starts where it
        // physically does, so the left one (0..1920) and it (1920..) don't overlap.
        let ms = [
            mon(1, 0, 0, 1920, 1080, 1.0),
            mon(2, 1920, 0, 3840, 2160, 1.5),
        ];
        let a = ms[0].frame();
        let b = ms[1].frame();
        assert!(a.intersect(&b).is_none());
        // The mouse at physical (1920 + 300, 150) is 200, 100 pt into the second display.
        assert_eq!(
            point_to_points(&ms, 2220, 150),
            Some(Point {
                x: 1920. + 200.,
                y: 100.
            })
        );
        assert!(b.contains(point_to_points(&ms, 2220, 150).unwrap()));
        assert!(a.contains(point_to_points(&ms, 1919, 1079).unwrap()));
    }

    #[test]
    fn windows_map_through_the_display_holding_most_of_them() {
        let ms = [
            mon(1, 0, 0, 1920, 1080, 1.0),
            mon(2, 1920, 0, 3840, 2160, 2.0),
        ];
        // Mostly on the 200% display.
        let r = rect_to_points(&ms, PhysRect::from_edges(1820, 200, 3020, 1000)).unwrap();
        assert_eq!(
            r,
            Rect {
                x: 1920. - 50.,
                y: 100.,
                w: 600.,
                h: 400.
            }
        );
        // Wholly on the 100% display: unchanged.
        let r = rect_to_points(&ms, PhysRect::from_edges(10, 20, 110, 220)).unwrap();
        assert_eq!(
            r,
            Rect {
                x: 10.,
                y: 20.,
                w: 100.,
                h: 200.
            }
        );
        // Off every display: through the nearest.
        assert!(rect_to_points(&ms, PhysRect::from_edges(-500, -500, -400, -400)).is_some());
        assert_eq!(rect_to_points(&[], PhysRect::from_edges(0, 0, 1, 1)), None);
    }

    #[test]
    fn points_and_physical_round_trip_on_one_display() {
        let ms = [
            mon(1, 0, 0, 1920, 1080, 1.0),
            mon(2, 1920, -200, 2880, 1620, 1.5),
        ];
        let p = PhysRect::from_edges(2000, -100, 2600, 500);
        let pt = rect_to_points(&ms, p).unwrap();
        assert_eq!(rect_to_physical(&ms, pt), Some(p));
        // A display's whole frame is the display.
        assert_eq!(rect_to_physical(&ms, ms[1].frame()), Some(ms[1].phys));
        assert_eq!(rect_to_physical(&ms, ms[0].frame()), Some(ms[0].phys));
    }

    #[test]
    fn ids_come_from_the_device_name() {
        assert_eq!(display_id(r"\\.\DISPLAY1", 0), 1);
        assert_eq!(display_id(r"\\.\DISPLAY12", 3), 12);
        assert_eq!(display_id("", 2), 1002);
        assert_eq!(display_id(r"\\.\DISPLAYX", 0), 1000);
    }

    #[test]
    fn dpi_gives_the_scale() {
        assert_eq!(scale_of_dpi(96), 1.0);
        assert_eq!(scale_of_dpi(144), 1.5);
        assert_eq!(scale_of_dpi(0), 1.0);
    }

    fn facts(class: &str, ex_style: u32) -> WindowFacts {
        WindowFacts {
            visible: true,
            class: class.into(),
            ex_style,
            w: 800,
            h: 600,
            ..WindowFacts::default()
        }
    }

    #[test]
    fn only_app_windows_can_be_clicked() {
        assert_eq!(layer(&facts("Chrome_WidgetWin_1", 0)), 0);
        assert_eq!(layer(&facts("Shell_TrayWnd", 0)), 1);
        assert_eq!(layer(&facts("Progman", 0)), 1);
        assert_eq!(layer(&facts("Palette", WS_EX_TOOLWINDOW)), 1);
        // A tool window that asks for a taskbar button is an app window.
        assert_eq!(layer(&facts("X", WS_EX_TOOLWINDOW | WS_EX_APPWINDOW)), 0);
        // Click-through overlays (game and recording overlays).
        assert_eq!(layer(&facts("Overlay", WS_EX_TRANSPARENT)), 1);
        assert_eq!(layer(&facts("Toast", WS_EX_NOACTIVATE)), 1);
    }

    #[test]
    fn hidden_minimized_and_cloaked_windows_are_off_screen() {
        assert!(on_screen(&facts("A", 0)));
        let mut f = facts("A", 0);
        f.cloaked = true;
        assert!(!on_screen(&f));
        let mut f = facts("A", 0);
        f.minimized = true;
        assert!(!on_screen(&f));
        let mut f = facts("A", 0);
        f.visible = false;
        assert!(!on_screen(&f));
        let mut f = facts("A", 0);
        f.w = 0;
        assert!(!on_screen(&f));
    }

    #[test]
    fn pixels_turn_from_bgra_to_opaque_rgba() {
        let mut px = vec![1, 2, 3, 0, 10, 20, 30, 7];
        bgra_to_rgba(&mut px);
        assert_eq!(px, vec![3, 2, 1, 255, 30, 20, 10, 255]);
    }
}
