//! Picker rules: turning pointer gestures into a selection and cropping it
//! out of the frozen displays. Pure; no OS calls.

use super::{DisplayShot, Frozen, Point, Rect, WindowInfo};

/// Movement of at least this many points on either axis makes a drag.
pub const DRAG_THRESHOLD_PT: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Click(Point),
    Drag(Point, Point),
    /// The Return key: the whole display under the pointer.
    Enter(Point),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selection {
    Window { display: u32, rect: Rect },
    Area { display: u32, rect: Rect },
    Display { display: u32 },
}

/// A press and release within the threshold is a click, otherwise a drag.
pub fn classify(down: Point, up: Point) -> Gesture {
    if (up.x - down.x).abs() >= DRAG_THRESHOLD_PT || (up.y - down.y).abs() >= DRAG_THRESHOLD_PT {
        Gesture::Drag(down, up)
    } else {
        Gesture::Click(up)
    }
}

/// The frontmost normal window (layer 0, not ours) under `p`.
pub fn window_at(windows: &[WindowInfo], p: Point, own_pid: i32) -> Option<&WindowInfo> {
    windows
        .iter()
        .find(|w| w.layer == 0 && w.pid != own_pid && w.frame.contains(p))
}

fn display_at(displays: &[DisplayShot], p: Point) -> Option<&DisplayShot> {
    displays.iter().find(|d| d.frame.contains(p))
}

pub fn resolve(
    g: &Gesture,
    displays: &[DisplayShot],
    windows: &[WindowInfo],
    own_pid: i32,
) -> Option<Selection> {
    match *g {
        Gesture::Enter(p) => display_at(displays, p).map(|d| Selection::Display { display: d.id }),
        Gesture::Click(p) => {
            let d = display_at(displays, p)?;
            match window_at(windows, p, own_pid) {
                Some(w) => w
                    .frame
                    .intersect(&d.frame)
                    .map(|rect| Selection::Window { display: d.id, rect }),
                None => Some(Selection::Display { display: d.id }),
            }
        }
        Gesture::Drag(a, b) => {
            let d = display_at(displays, a)?;
            let rect = Rect {
                x: a.x.min(b.x),
                y: a.y.min(b.y),
                w: (a.x - b.x).abs(),
                h: (a.y - b.y).abs(),
            };
            rect.intersect(&d.frame)
                .map(|rect| Selection::Area { display: d.id, rect })
        }
    }
}

/// The selection as x, y, w, h in `d`'s image pixels: floor the origin, ceil
/// the far edge, clamp to the image.
pub fn crop_rect(sel: &Selection, d: &DisplayShot) -> (u32, u32, u32, u32) {
    let rect = match sel {
        Selection::Window { rect, .. } | Selection::Area { rect, .. } => *rect,
        Selection::Display { .. } => d.frame,
    };
    let (iw, ih) = (d.image.width() as f64, d.image.height() as f64);
    let x0 = ((rect.x - d.frame.x) * d.scale).floor().clamp(0.0, iw);
    let y0 = ((rect.y - d.frame.y) * d.scale).floor().clamp(0.0, ih);
    let x1 = ((rect.x + rect.w - d.frame.x) * d.scale).ceil().clamp(x0, iw);
    let y1 = ((rect.y + rect.h - d.frame.y) * d.scale).ceil().clamp(y0, ih);
    (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
}

pub fn crop(frozen: &Frozen, sel: &Selection) -> Option<image::RgbaImage> {
    let id = match sel {
        Selection::Window { display, .. }
        | Selection::Area { display, .. }
        | Selection::Display { display } => *display,
    };
    let d = frozen.displays.iter().find(|d| d.id == id)?;
    let (x, y, w, h) = crop_rect(sel, d);
    if w == 0 || h == 0 {
        return None;
    }
    // Row by row: `imageops::crop_imm` copies pixel by pixel, which takes ~400 ms for a 5K
    // display in a debug build.
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    let stride = d.image.width() as usize * 4;
    let raw = d.image.as_raw();
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = row * stride + x * 4;
        out.extend_from_slice(&raw[start..start + w * 4]);
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: i32 = 100;

    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn shot(id: u32, frame: Rect, scale: f64) -> DisplayShot {
        DisplayShot {
            id,
            frame,
            scale,
            image: image::RgbaImage::new((frame.w * scale) as u32, (frame.h * scale) as u32),
        }
    }

    fn win(id: u32, frame: Rect, pid: i32, app: &str, layer: i32) -> WindowInfo {
        WindowInfo {
            id,
            frame,
            pid,
            app: app.into(),
            title: String::new(),
            layer,
        }
    }

    #[test]
    fn small_move_is_a_click() {
        assert!(matches!(classify(p(10., 10.), p(13., 12.)), Gesture::Click(_)));
    }

    #[test]
    fn four_points_is_a_drag() {
        assert!(matches!(classify(p(10., 10.), p(14., 10.)), Gesture::Drag(..)));
    }

    #[test]
    fn hover_skips_own_and_non_normal_layers() {
        let wins = [
            win(1, r(0., 0., 500., 500.), OWN, "SnapToCursor", 0),
            win(2, r(0., 0., 500., 30.), 7, "Menubar", 25),
            win(3, r(0., 0., 500., 500.), 8, "Safari", 0),
        ];
        assert_eq!(window_at(&wins, p(50., 20.), OWN).unwrap().app, "Safari");
    }

    #[test]
    fn click_on_window_takes_window_clipped_to_display() {
        let ds = [shot(1, r(0., 0., 1920., 1080.), 1.)];
        let wins = [win(1, r(1800., 100., 600., 400.), 8, "Safari", 0)];
        match resolve(&Gesture::Click(p(1850., 200.)), &ds, &wins, OWN) {
            Some(Selection::Window { display: 1, rect }) => assert_eq!(rect.w, 120.),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn click_on_desktop_takes_display() {
        let ds = [shot(1, r(0., 0., 1920., 1080.), 1.)];
        assert_eq!(
            resolve(&Gesture::Click(p(5., 5.)), &ds, &[], OWN),
            Some(Selection::Display { display: 1 })
        );
    }

    #[test]
    fn enter_takes_display_under_pointer() {
        let ds = [
            shot(1, r(0., 0., 100., 100.), 1.),
            shot(2, r(100., 0., 100., 100.), 1.),
        ];
        assert_eq!(
            resolve(&Gesture::Enter(p(150., 50.)), &ds, &[], OWN),
            Some(Selection::Display { display: 2 })
        );
    }

    #[test]
    fn drag_backwards_is_normalised_and_clipped_to_start_display() {
        let ds = [
            shot(1, r(0., 0., 1000., 800.), 1.),
            shot(2, r(1000., 0., 1000., 800.), 1.),
        ];
        // Starts on display 1, ends past its right edge and up-left of the start.
        let g = Gesture::Drag(p(900., 500.), p(1100., 300.));
        assert_eq!(
            resolve(&g, &ds, &[], OWN),
            Some(Selection::Area { display: 1, rect: r(900., 300., 100., 200.) })
        );
        let g = Gesture::Drag(p(200., 400.), p(100., 100.));
        assert_eq!(
            resolve(&g, &ds, &[], OWN),
            Some(Selection::Area { display: 1, rect: r(100., 100., 100., 300.) })
        );
    }

    #[test]
    fn crop_rect_scales_points_to_pixels() {
        let d = shot(1, r(0., 0., 1512., 982.), 2.);
        let sel = Selection::Area { display: 1, rect: r(10.5, 20., 100., 50.) };
        assert_eq!(crop_rect(&sel, &d), (21, 40, 200, 100));
    }

    #[test]
    fn negative_origin_display_hits_and_crops() {
        let ds = [
            shot(1, r(0., 0., 1512., 982.), 2.),
            shot(2, r(-1920., -200., 1920., 1080.), 1.),
        ];
        let wins = [win(1, r(-1000., 0., 400., 300.), 8, "Safari", 0)];
        let sel = resolve(&Gesture::Click(p(-900., 10.)), &ds, &wins, OWN).unwrap();
        assert_eq!(sel, Selection::Window { display: 2, rect: r(-1000., 0., 400., 300.) });
        assert_eq!(crop_rect(&sel, &ds[1]), (920, 200, 400, 300));
    }

    #[test]
    fn point_off_every_display_is_none() {
        let ds = [shot(1, r(0., 0., 100., 100.), 1.)];
        assert_eq!(resolve(&Gesture::Click(p(500., 500.)), &ds, &[], OWN), None);
        assert_eq!(resolve(&Gesture::Enter(p(-1., 5.)), &ds, &[], OWN), None);
        assert_eq!(resolve(&Gesture::Drag(p(500., 500.), p(600., 600.)), &ds, &[], OWN), None);
    }

    #[test]
    fn crop_returns_selected_pixels() {
        let mut d = shot(1, r(0., 0., 10., 10.), 2.);
        d.image.put_pixel(4, 6, image::Rgba([1, 2, 3, 255]));
        let frozen = Frozen { displays: vec![d], windows: vec![] };
        let sel = Selection::Area { display: 1, rect: r(2., 3., 2., 2.) };
        let img = crop(&frozen, &sel).unwrap();
        assert_eq!(img.dimensions(), (4, 4));
        assert_eq!(img.get_pixel(0, 0).0, [1, 2, 3, 255]);
    }
}
