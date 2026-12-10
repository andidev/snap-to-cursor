//! Prunes the app's working capture store, which agents are handed paths into, so it would
//! otherwise grow forever. With "Delete old captures" on, also the files SnapToCursor saved
//! into the save folder: those in its saved list (see `delivery::saved_list`), and those with
//! the names it gave before that list (`SnapToCursor <timestamp>…`). Nothing else there.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::delivery::DeliverySettings;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Delete the files directly in `dir` last modified more than `days` days before `now`, and
/// the `rec_*` recording folders whose `record.json` was. Other folders and anything
/// unreadable are left alone. Returns how many files and recording folders were deleted.
pub fn prune(dir: &Path, days: u32, now: SystemTime) -> usize {
    let Some(cutoff) = now.checked_sub(DAY * days) else {
        return 0;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let old = |m: std::fs::Metadata| m.modified().ok().is_some_and(|t| t < cutoff);
    entries
        .flatten()
        .filter(|e| {
            let Ok(meta) = e.metadata() else {
                return false;
            };
            if meta.is_file() {
                old(meta) && std::fs::remove_file(e.path()).is_ok()
            } else {
                let is_rec = e.file_name().to_string_lossy().starts_with("rec_");
                is_rec
                    && std::fs::metadata(e.path().join("record.json")).is_ok_and(old)
                    && std::fs::remove_dir_all(e.path()).is_ok()
            }
        })
        .count()
}

/// Delete the files directly in the save folder `dir` that SnapToCursor saved there under its
/// old names (`SnapToCursor <timestamp>…`, before the saved list) and last modified more than `days` days before `now`. Nothing
/// else in the folder, and no subfolder, is touched. Returns how many were deleted.
pub fn prune_saved(dir: &Path, days: u32, now: SystemTime) -> usize {
    let Some(cutoff) = now.checked_sub(DAY * days) else {
        return 0;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| ours(&e.file_name().to_string_lossy()))
        .filter(|e| {
            e.metadata().is_ok_and(|m| {
                m.is_file() && m.modified().ok().is_some_and(|t| t < cutoff)
            }) && std::fs::remove_file(e.path()).is_ok()
        })
        .count()
}

/// `SnapToCursor 2026-12-10 at 09.32.35.png`, or with ` (2)` before the extension.
fn ours(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("SnapToCursor ") else {
        return false;
    };
    let b = rest.as_bytes();
    b.len() >= 22
        && rest.is_char_boundary(22)
        && chrono::NaiveDateTime::parse_from_str(&rest[..22], "%Y-%m-%d at %H.%M.%S").is_ok()
}

/// Prune at launch, once a day, and whenever the settings change (a shorter period takes
/// effect at once). Runs for the life of the app.
pub async fn run(dir: PathBuf, downloads: Option<PathBuf>, settings: Arc<DeliverySettings>) {
    let mut changes = settings.subscribe();
    loop {
        let cfg = settings.get();
        let store_days = match (cfg.cleanup_days, cfg.saved_days) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let saved = cfg.saved_days.zip(cfg.folder.or_else(|| downloads.clone()));
        let dir = dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(days) = store_days {
                prune(&dir, days, SystemTime::now());
            }
            if let Some((days, folder)) = saved {
                prune_saved(&folder, days, SystemTime::now());
                if let Some(cutoff) = SystemTime::now().checked_sub(DAY * days) {
                    crate::delivery::saved_list::prune(cutoff);
                }
            }
        })
        .await;
        tokio::select! {
            _ = tokio::time::sleep(DAY) => {}
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_saved_deletes_only_our_old_files() {
        let d = tempfile::tempdir().unwrap();
        let week = DAY * 8;
        let old_ours = touch(d.path(), "SnapToCursor 2026-12-01 at 23.20.03.png", week);
        let old_dup = touch(d.path(), "SnapToCursor 2026-12-01 at 23.20.03 (2).mp4", week);
        let new_ours = touch(d.path(), "SnapToCursor 2026-12-10 at 09.00.00.png", DAY / 2);
        let old_theirs = touch(d.path(), "holiday.png", week);
        let old_named = touch(d.path(), "SnapToCursor notes.txt", week);
        std::fs::create_dir(d.path().join("SnapToCursor 2026-12-01 at 23.20.03 dir")).unwrap();
        assert_eq!(prune_saved(d.path(), 7, SystemTime::now()), 2);
        assert!(!old_ours.exists() && !old_dup.exists());
        assert!(new_ours.exists() && old_theirs.exists() && old_named.exists());
        assert!(d.path().join("SnapToCursor 2026-12-01 at 23.20.03 dir").exists());
    }

    fn touch(dir: &Path, name: &str, age: Duration) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, b"x").unwrap();
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(SystemTime::now() - age).unwrap();
        p
    }

    #[test]
    fn deletes_only_files_older_than_the_period() {
        let d = tempfile::tempdir().unwrap();
        let old = touch(d.path(), "old.jpg", DAY * 8);
        let fresh = touch(d.path(), "fresh.jpg", DAY * 6);
        let sub = d.path().join("keep");
        std::fs::create_dir(&sub).unwrap();
        assert_eq!(prune(d.path(), 7, SystemTime::now()), 1);
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(sub.is_dir());
    }

    #[test]
    fn prune_deletes_old_recording_folders_only() {
        let d = tempfile::tempdir().unwrap();
        for (name, age) in [("rec_a", 8), ("rec_b", 1), ("other", 8)] {
            let dir = d.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            touch(&dir, "record.json", DAY * age);
        }
        touch(d.path(), "old.jpg", DAY * 8);
        assert_eq!(prune(d.path(), 7, SystemTime::now()), 2);
        assert!(!d.path().join("rec_a").exists());
        assert!(d.path().join("rec_b").is_dir());
        assert!(d.path().join("other").is_dir());
        assert!(!d.path().join("old.jpg").exists());
    }

    #[test]
    fn a_missing_folder_is_fine() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(prune(&d.path().join("nope"), 7, SystemTime::now()), 0);
    }

    #[tokio::test]
    async fn run_prunes_at_start_and_again_when_the_period_shortens() {
        let d = tempfile::tempdir().unwrap();
        let captures = d.path().join("captures");
        std::fs::create_dir(&captures).unwrap();
        let ancient = touch(&captures, "ancient.jpg", DAY * 30);
        let recent = touch(&captures, "recent.jpg", DAY * 3);
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        tokio::spawn(run(captures.clone(), None, settings.clone()));
        let gone = |p: PathBuf| async move {
            for _ in 0..100 {
                if !p.exists() {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            false
        };
        assert!(gone(ancient).await, "the 30-day-old file survived launch");
        assert!(recent.exists());
        settings.set_cleanup_days(Some(1)).unwrap();
        assert!(gone(recent).await, "shortening to 1 day did not prune");
    }

    #[tokio::test]
    async fn off_keeps_everything() {
        let d = tempfile::tempdir().unwrap();
        let ancient = touch(d.path(), "ancient.jpg", DAY * 400);
        let settings = DeliverySettings::load(&d.path().join("delivery.json"));
        settings.set_cleanup_days(None).unwrap();
        tokio::spawn(run(d.path().to_path_buf(), None, settings));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(ancient.exists());
    }
}
