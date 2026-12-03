//! Screenshot feature: shared geometry and capture types. The picker rules in
//! [`picker`] are pure and platform-neutral; OS capture backends build on these types.

pub mod picker;
pub mod settings;

use serde::{Deserialize, Serialize};

/// A global point in points: origin at the main display's top-left, y down.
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
