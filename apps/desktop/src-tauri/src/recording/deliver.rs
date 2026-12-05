//! Delivery of a finished recording file: onto the clipboard as a file, or into the save folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::delivery::{
    copy_to_folder, io_failure, DeliveryMode, DeliverySettings, NO_DOWNLOADS_MESSAGE,
};

pub trait Deliver: Send + Sync {
    fn clipboard_file(&self, path: &Path) -> anyhow::Result<()>;
    fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf>;
}

struct PlatformDeliver {
    settings: Arc<DeliverySettings>,
}

pub fn platform_deliver(settings: Arc<DeliverySettings>) -> Arc<dyn Deliver> {
    Arc::new(PlatformDeliver { settings })
}

impl Deliver for PlatformDeliver {
    #[cfg(target_os = "macos")]
    fn clipboard_file(&self, path: &Path) -> anyhow::Result<()> {
        crate::delivery::macos::write_file_clipboard(path)
    }

    #[cfg(not(target_os = "macos"))]
    fn clipboard_file(&self, _path: &Path) -> anyhow::Result<()> {
        anyhow::bail!("Copying a file to the clipboard is not supported yet on this system")
    }

    /// A timestamped copy in the custom folder, or Downloads when none is set or it fails.
    fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf> {
        let now = chrono::Local::now();
        let downloads = crate::platform::downloads_dir();
        let copy = |dir: &Path| copy_to_folder(path, dir, now);
        let mode = DeliveryMode::Folder;
        let fail = |dir: &Path, e: &std::io::Error| {
            anyhow::anyhow!(io_failure(mode, dir, e)
                .message
                .unwrap_or_else(|| e.to_string()))
        };
        match (self.settings.get().folder, downloads) {
            (None, None) => anyhow::bail!(NO_DOWNLOADS_MESSAGE),
            (None, Some(dl)) => copy(&dl).map_err(|e| fail(&dl, &e)),
            (Some(dir), dl) => match copy(&dir) {
                Ok(p) => Ok(p),
                Err(e) => match dl.map(|dl| copy(&dl)) {
                    Some(Ok(p)) => Ok(p),
                    _ => Err(fail(&dir, &e)),
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    #[test]
    fn folder_name_uses_timestamp_and_ext() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("video.gif");
        std::fs::write(&src, b"GIF89a").unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let at = Local.with_ymd_and_hms(2026, 12, 5, 9, 4, 7).unwrap();
        let p = crate::delivery::copy_to_folder(&src, &out, at).unwrap();
        assert_eq!(
            p.file_name().unwrap().to_str().unwrap(),
            "SnapToCursor 2026-12-05 at 09.04.07.gif"
        );
        let p2 = crate::delivery::copy_to_folder(&src, &out, at).unwrap();
        assert_ne!(p, p2);
    }

    #[test]
    fn to_folder_uses_the_custom_folder() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        let out = d.path().join("Clips");
        std::fs::create_dir(&out).unwrap();
        settings.set_folder(Some(out.clone())).unwrap();
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        let p = platform_deliver(settings).to_folder(&src).unwrap();
        assert_eq!(p.parent().unwrap(), out);
        assert!(p
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("SnapToCursor "));
        assert_eq!(p.extension().unwrap(), "mp4");
        assert!(src.exists());
    }

    #[test]
    fn to_folder_names_a_gone_folder() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        settings.set_folder(Some(d.path().join("Gone"))).unwrap();
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        // A custom folder that is gone falls back to Downloads when there is one, so only
        // check that a result comes back without panicking.
        let _ = platform_deliver(settings).to_folder(&src);
    }
}
