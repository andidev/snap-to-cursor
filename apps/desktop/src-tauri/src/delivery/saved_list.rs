//! The files SnapToCursor saved into the save folder (or Downloads), so "Delete old captures"
//! deletes only those: a file of the same name that isn't ours (macOS's own `Screenshot …`) is
//! never touched, and one the owner renamed or changed has become theirs and stays.
//!
//! One line per file: modified time (ns since the epoch), size, path, separated by tabs.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The list's file, once the app has set it up; `None` in tests (nothing is noted).
static LIST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Notes go to `path` from now on (the app's data folder).
pub fn init(path: PathBuf) {
    *LIST.lock().unwrap() = Some(path);
}

/// Notes a file just saved. Failures are logged: the file is saved either way.
pub fn note(saved: &Path) {
    let list = LIST.lock().unwrap();
    if let Some(list) = list.as_deref() {
        if let Err(e) = note_in(list, saved) {
            eprintln!("saved list: could not note {}: {e}", saved.display());
        }
    }
}

/// Deletes the noted files last modified before `cutoff` (see [`prune_in`]).
pub fn prune(cutoff: SystemTime) -> usize {
    let list = LIST.lock().unwrap();
    list.as_deref().map_or(0, |l| prune_in(l, cutoff))
}

fn stamp(path: &Path) -> std::io::Result<(u128, u64)> {
    let m = std::fs::metadata(path)?;
    let t = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok((t.as_nanos(), m.len()))
}

pub fn note_in(list: &Path, saved: &Path) -> std::io::Result<()> {
    let (t, len) = stamp(saved)?;
    if let Some(dir) = list.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(list)?;
    writeln!(f, "{t}\t{len}\t{}", saved.display())
}

/// Deletes the noted files that are still as they were saved and last modified before
/// `cutoff`. Entries whose file is gone, renamed or changed are dropped (the file stays).
/// Returns how many were deleted.
pub fn prune_in(list: &Path, cutoff: SystemTime) -> usize {
    let Ok(text) = std::fs::read_to_string(list) else {
        return 0;
    };
    let cutoff = cutoff.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let mut kept = String::new();
    let mut deleted = 0;
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(t), Some(len), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(t), Ok(len)) = (t.parse::<u128>(), len.parse::<u64>()) else {
            continue;
        };
        let path = Path::new(path);
        // Gone, or not the file we saved any more: not ours to delete.
        if !path.is_file() || stamp(path).ok() != Some((t, len)) {
            continue;
        }
        if t < cutoff && std::fs::remove_file(path).is_ok() {
            deleted += 1;
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    let tmp = list.with_extension("tmp");
    if std::fs::write(&tmp, kept).and_then(|_| std::fs::rename(&tmp, list)).is_err() {
        eprintln!("saved list: could not rewrite {}", list.display());
    }
    deleted
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    /// A file last modified `age` ago.
    fn file(dir: &Path, name: &str, age: Duration) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, name).unwrap();
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(SystemTime::now() - age).unwrap();
        p
    }

    #[test]
    fn deletes_only_old_files_it_saved_that_are_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let list = d.path().join("data/saved.tsv");
        let week = DAY * 7;
        let old = file(d.path(), "Screenshot 2026-12-01 at 10.00.00.png", week);
        let renamed = file(d.path(), "Screenshot 2026-12-01 at 10.00.01.png", week);
        let changed = file(d.path(), "Screenshot 2026-12-01 at 10.00.02.png", week);
        let fresh = file(d.path(), "Screenshot 2026-12-09 at 10.00.03.png", DAY / 2);
        for p in [&old, &renamed, &changed, &fresh] {
            note_in(&list, p).unwrap();
        }
        // macOS's own screenshot of the same shape, never noted.
        let not_ours = file(d.path(), "Screenshot 2026-12-01 at 09.00.00.png", week);
        let moved = d.path().join("mine.png");
        std::fs::rename(&renamed, &moved).unwrap();
        std::fs::write(&changed, "changed by the owner").unwrap();

        assert_eq!(prune_in(&list, SystemTime::now() - DAY), 1);
        assert!(!old.exists());
        assert!(moved.exists() && changed.exists() && fresh.exists() && not_ours.exists());
        // Only the fresh one is still listed; a second run deletes nothing.
        let left = std::fs::read_to_string(&list).unwrap();
        assert_eq!(left.lines().count(), 1);
        assert!(left.contains("10.00.03.png"));
        assert_eq!(prune_in(&list, SystemTime::now() - DAY), 0);
    }

    #[test]
    fn no_list_deletes_nothing() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(prune_in(&d.path().join("none.tsv"), SystemTime::now()), 0);
    }
}
