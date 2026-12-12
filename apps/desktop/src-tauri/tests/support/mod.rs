//! Shared test wiring for the phone server: delivery deps with a no-op paste
//! backend and a fake media backend, so no test touches the clipboard, posts a
//! keystroke or decodes real media.

// Each test crate uses only part of this module.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;
use snaptocursor::delivery::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, DeliverySettings,
    LatestCapture, PasteInput,
};
use snaptocursor::media::MediaBackend;
use snaptocursor::phone_server::DeliveryDeps;

/// Never touches the clipboard: every paste reports "copied, no target".
pub struct NoopDelivery;

impl Delivery for NoopDelivery {
    fn paste(&self, _cap: &PasteInput) -> DeliveryResult {
        DeliveryResult {
            mode: DeliveryMode::Paste,
            result: DeliveryOutcome::Copied,
            app: None,
            folder: None,
            message: None,
            reason: Some(CopyReason::NoTarget),
            kind: None,
        }
    }

    fn copy(&self, _cap: &PasteInput) -> Result<(), String> {
        Ok(())
    }
}

/// Small blank images, one-second videos.
pub struct StubMedia;

impl MediaBackend for StubMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Ok(DynamicImage::new_rgb8(64, 48))
    }
    fn video_frames(&self, _path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Ok((0..n).map(|_| DynamicImage::new_rgb8(16, 9)).collect())
    }
    fn frames_between(
        &self,
        _path: &Path,
        _times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        anyhow::bail!("no frames")
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        Ok(1.0)
    }
}

/// Delivery wiring the phone server needs, rooted in the test's temp `dir`.
pub fn delivery_deps(dir: &Path, latest: Arc<LatestCapture>) -> DeliveryDeps {
    DeliveryDeps {
        delivery: DeliverySettings::load(&dir.join("delivery.json")),
        deliverer: Arc::new(NoopDelivery),
        latest,
        media: Arc::new(StubMedia),
        downloads_dir: Some(dir.join("Downloads")),
    }
}

pub mod phone_client;
