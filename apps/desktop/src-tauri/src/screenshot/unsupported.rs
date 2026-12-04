//! Windows and Linux: screenshots are not available; everything reports that.

use super::{CapturePermission, ClipboardSnapshot, Frozen, ScreenGrabber, ScreenshotClipboard};

pub struct Unsupported;

const MSG: &str = "screenshots are not supported on this OS";

impl ScreenGrabber for Unsupported {
    fn permission(&self) -> CapturePermission {
        CapturePermission::Unsupported
    }
    fn request_permission(&self) {}
    fn grab(&self) -> anyhow::Result<Frozen> {
        anyhow::bail!(MSG)
    }
}

impl ScreenshotClipboard for Unsupported {
    fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            items: Vec::new(),
            change_count: 0,
        }
    }
    fn write_png(&self, _png: &[u8]) -> anyhow::Result<i64> {
        anyhow::bail!(MSG)
    }
    fn change_count(&self) -> i64 {
        0
    }
    fn restore(&self, _snap: &ClipboardSnapshot) -> anyhow::Result<()> {
        anyhow::bail!(MSG)
    }
}
