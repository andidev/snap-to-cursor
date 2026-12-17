//! Delivery of a finished recording file: onto the clipboard as a file, or into the save folder.

use crate::store::CaptureKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::delivery::{
    copy_to_folder, copy_to_folder_as, io_failure, DeliveryMode, DeliverySettings, History,
    NO_DOWNLOADS_MESSAGE,
};

pub trait Deliver: Send + Sync {
    /// Puts `path` on the clipboard as a file; [`History::Skip`] keeps it out of clipboard
    /// history (the take copied at Stop, before Done copies the export).
    fn clipboard_file(&self, path: &Path, history: History) -> anyhow::Result<()>;
    /// Empties the clipboard if it still holds `path` as [`Self::clipboard_file`] put it there
    /// (nothing copied since); else leaves it alone.
    fn clear_clipboard_file(&self, path: &Path) -> anyhow::Result<()>;
    fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf>;
    /// A copy named `name` in `dir`; a name taken gets ` (2)`, ` (3)`, …
    fn to_folder_as(&self, path: &Path, dir: &Path, name: &str) -> anyhow::Result<PathBuf>;
}

struct PlatformDeliver {
    settings: Arc<DeliverySettings>,
    /// Where "Save to folder" lands when no custom folder is set, or it fails.
    downloads: Option<PathBuf>,
}

pub fn platform_deliver(settings: Arc<DeliverySettings>) -> Arc<dyn Deliver> {
    with_downloads(settings, crate::platform::downloads_dir())
}

fn with_downloads(settings: Arc<DeliverySettings>, downloads: Option<PathBuf>) -> Arc<dyn Deliver> {
    Arc::new(PlatformDeliver {
        settings,
        downloads,
    })
}

impl Deliver for PlatformDeliver {
    #[cfg(target_os = "macos")]
    fn clipboard_file(&self, path: &Path, history: History) -> anyhow::Result<()> {
        crate::delivery::macos::write_file_clipboard(path, history)
    }

    #[cfg(target_os = "windows")]
    fn clipboard_file(&self, path: &Path, history: History) -> anyhow::Result<()> {
        crate::delivery::windows::write_file_clipboard(path, history)
    }

    #[cfg(target_os = "linux")]
    fn clipboard_file(&self, path: &Path, history: History) -> anyhow::Result<()> {
        crate::delivery::linux::write_file_clipboard(path, history)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn clipboard_file(&self, _path: &Path, _history: History) -> anyhow::Result<()> {
        anyhow::bail!("Copying a file to the clipboard is not supported yet on this system")
    }

    #[cfg(target_os = "macos")]
    fn clear_clipboard_file(&self, path: &Path) -> anyhow::Result<()> {
        crate::delivery::macos::clear_file_clipboard(path)
    }

    #[cfg(target_os = "windows")]
    fn clear_clipboard_file(&self, path: &Path) -> anyhow::Result<()> {
        crate::delivery::windows::clear_file_clipboard(path)
    }

    #[cfg(target_os = "linux")]
    fn clear_clipboard_file(&self, path: &Path) -> anyhow::Result<()> {
        crate::delivery::linux::clear_file_clipboard(path)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn clear_clipboard_file(&self, _path: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    /// A timestamped copy in the custom folder, or Downloads when none is set or it fails.
    fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf> {
        let now = chrono::Local::now();
        let downloads = self.downloads.clone();
        let copy = |dir: &Path| copy_to_folder(path, dir, CaptureKind::Recording, now);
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

    fn to_folder_as(&self, path: &Path, dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
        copy_to_folder_as(path, dir, name).map_err(|e| {
            anyhow::anyhow!(io_failure(DeliveryMode::Folder, dir, &e)
                .message
                .unwrap_or_else(|| e.to_string()))
        })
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
        let p = crate::delivery::copy_to_folder(&src, &out, CaptureKind::Recording, at).unwrap();
        assert_eq!(
            p.file_name().unwrap().to_str().unwrap(),
            "Screen Recording 2026-12-05 at 09.04.07.gif"
        );
        let p2 = crate::delivery::copy_to_folder(&src, &out, CaptureKind::Recording, at).unwrap();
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
        let p = with_downloads(settings, None).to_folder(&src).unwrap();
        assert_eq!(p.parent().unwrap(), out);
        assert!(p
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("Screen Recording "));
        assert_eq!(p.extension().unwrap(), "mp4");
        assert!(src.exists());
    }

    #[test]
    fn gone_folder_falls_back_to_downloads() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        settings.set_folder(Some(d.path().join("Gone"))).unwrap();
        let dl = d.path().join("Downloads");
        std::fs::create_dir(&dl).unwrap();
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        let p = with_downloads(settings, Some(dl.clone()))
            .to_folder(&src)
            .unwrap();
        assert_eq!(p.parent().unwrap(), dl);
    }

    #[test]
    fn gone_folder_without_downloads_names_the_folder() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        settings.set_folder(Some(d.path().join("Gone"))).unwrap();
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        let e = with_downloads(settings, None).to_folder(&src).unwrap_err();
        assert!(e.to_string().contains("The folder Gone is gone"), "{e}");
    }

    #[test]
    fn to_folder_as_names_the_copy_and_numbers_a_clash() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        let out = d.path().join("phone");
        std::fs::create_dir(&out).unwrap();
        let deliver = with_downloads(settings, None);
        let a = deliver
            .to_folder_as(&src, &out, "IMG_2 edited.mp4")
            .unwrap();
        let b = deliver
            .to_folder_as(&src, &out, "IMG_2 edited.mp4")
            .unwrap();
        assert_eq!(a, out.join("IMG_2 edited.mp4"));
        assert_eq!(b, out.join("IMG_2 edited (2).mp4"));
        let e = deliver
            .to_folder_as(&src, &d.path().join("Gone"), "x.mp4")
            .unwrap_err();
        assert!(e.to_string().contains("The folder Gone is gone"), "{e}");
    }

    #[test]
    fn no_folder_and_no_downloads_says_so() {
        let d = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        let src = d.path().join("video.mp4");
        std::fs::write(&src, b"mp4").unwrap();
        let e = with_downloads(settings, None).to_folder(&src).unwrap_err();
        assert_eq!(e.to_string(), crate::delivery::NO_DOWNLOADS_MESSAGE);
    }
}
