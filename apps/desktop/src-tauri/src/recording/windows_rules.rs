//! The Windows recorder's pure parts, apart from the Win32 calls so they can be tested
//! without hardware: crop box, the physical-to-logical point mapping and the microphone
//! consent mapping. Frame fitting, the click ring, pacing and the audio mix are in
//! `capture_rules`.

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
    fn consent_value_maps_to_permission() {
        assert_eq!(consent(Some("Allow"), Some("Allow")), Permission::Allowed);
        assert_eq!(consent(Some("Deny"), None), Permission::Denied);
        assert_eq!(consent(Some("Deny"), Some("Allow")), Permission::Denied);
        assert_eq!(consent(Some("Allow"), Some("Deny")), Permission::Denied);
        assert_eq!(consent(None, None), Permission::Allowed);
    }
}
