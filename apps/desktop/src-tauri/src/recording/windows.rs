//! The Windows recorder, on Windows.Graphics.Capture through the vendored `scap-direct3d`
//! crate. For now only the capture item of a monitor (the recorder comes in a later task).

use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

// The recorder (a later task) captures with it; until then only the tests do.
use scap_direct3d as _;

/// The capture item for a whole monitor.
#[cfg_attr(not(test), allow(dead_code))]
pub fn monitor_item(monitor: HMONITOR) -> windows::core::Result<GraphicsCaptureItem> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    unsafe { interop.CreateForMonitor(monitor) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    use scap_direct3d::{Capturer, PixelFormat, Settings};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};

    /// Needs a desktop session: run with `-- --ignored win_capturer`.
    #[test]
    #[ignore]
    fn win_capturer_gets_frames_of_the_primary_monitor() {
        let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let item = monitor_item(monitor).expect("capture item for the primary monitor");
        let settings = Settings {
            is_border_required: Some(false),
            is_cursor_capture_enabled: Some(true),
            crop: Some(D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: 200,
                bottom: 100,
                back: 1,
            }),
            pixel_format: PixelFormat::B8G8R8A8Unorm,
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let mut capturer = Capturer::new(
            item,
            settings,
            move |frame| {
                let buffer = frame.as_buffer()?;
                let _ = tx.send((buffer.width(), buffer.height(), buffer.data().len()));
                Ok(())
            },
            || Ok(()),
            None,
        )
        .expect("capturer");
        capturer.start().expect("start");
        let got = rx.recv_timeout(Duration::from_secs(2));
        capturer.stop().expect("stop");
        let (w, h, len) = got.expect("a frame within 2 s");
        assert_eq!((w, h), (200, 100));
        assert!(len >= 200 * 4 * 100, "{len} bytes");
    }
}
