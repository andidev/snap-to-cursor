//! The two sources of a take that recorded both, each alone beside the take (`mic.<ext>`,
//! `computer.<ext>`), and which sound an export uses once the owner has muted one.

use std::path::{Path, PathBuf};

use crate::recording::model::{Audio, Muted};

/// One of a take's two sound sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Mic,
    Computer,
}

/// The sound an export puts in the video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportAudio {
    /// The take's own sound (nothing muted).
    Take,
    /// This sidecar's sound alone (the other source is muted).
    Only(PathBuf),
    /// No sound (both muted).
    Silent,
}

/// The file name a track's sidecar has, without its extension.
pub fn stem(t: Track) -> &'static str {
    match t {
        Track::Mic => "mic",
        Track::Computer => "computer",
    }
}

/// The track's sidecar in the take's folder: `<stem>.m4a` (Mac, Windows), else `<stem>.webm`
/// (Linux), whichever exists.
pub fn path(dir: &Path, t: Track) -> Option<PathBuf> {
    ["m4a", "webm"]
        .iter()
        .map(|ext| dir.join(format!("{}.{ext}", stem(t))))
        .find(|p| p.exists())
}

/// Both sidecars are there: the take can be muted per source.
pub fn both(dir: &Path) -> bool {
    path(dir, Track::Mic).is_some() && path(dir, Track::Computer).is_some()
}

/// The sound an export of the take in `dir` uses, given what is muted. Muting one source keeps
/// the other's sidecar; that sidecar missing is an error. A take that never had a source on
/// exports silent (its video may carry a silent audio track).
pub fn export_audio(dir: &Path, audio: Audio, muted: Muted) -> anyhow::Result<ExportAudio> {
    if audio == Audio::None {
        return Ok(ExportAudio::Silent);
    }
    let keep = match (muted.mic, muted.computer) {
        (false, false) => return Ok(ExportAudio::Take),
        (true, true) => return Ok(ExportAudio::Silent),
        (true, false) => Track::Computer,
        (false, true) => Track::Mic,
    };
    match path(dir, keep) {
        Some(p) => Ok(ExportAudio::Only(p)),
        None => anyhow::bail!("the recording's {} sound is missing", stem(keep)),
    }
}

/// Removes what a per-source job cut short by a quit left in finished takes' folders: the
/// per-segment pieces (`mic_<n>.m4a`, `computer_<n>.m4a`) and `*.m4a.part` / `*.silence.wav`.
/// Folders without a take file are left alone. Returns how many files it removed; read errors
/// are skipped.
pub fn remove_leftovers(captures: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(captures) else {
        return 0;
    };
    let mut removed = 0;
    for dir in entries.flatten().map(|e| e.path()) {
        let is_take_dir = dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("rec_"));
        if !is_take_dir || !crate::recording::take_path(&dir).is_file() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for f in files.flatten() {
            let name = f.file_name();
            let Some(name) = name.to_str() else { continue };
            if is_leftover(name) && std::fs::remove_file(f.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// The marker a take discarded while its per-source job still ran leaves in its folder: the job
/// removes the folder when it ends; a quit before that leaves it for launch to remove.
pub const DISCARDED: &str = "discarded";

/// Removes the take folders (`rec_*`) holding [`DISCARDED`]: takes discarded while their
/// per-source job ran, left by a quit before it ended. Runs before the recordings are recovered,
/// so a discarded take never comes back. Returns how many it removed.
pub fn remove_discarded(captures: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(captures) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|dir| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("rec_"))
                && dir.join(DISCARDED).is_file()
        })
        .filter(|dir| std::fs::remove_dir_all(dir).is_ok())
        .count()
}

fn is_leftover(name: &str) -> bool {
    if name.ends_with(".m4a.part") || name.ends_with(".silence.wav") {
        return true;
    }
    [Track::Mic, Track::Computer].iter().any(|&t| {
        name.strip_prefix(stem(t))
            .and_then(|r| r.strip_prefix('_'))
            .and_then(|r| r.strip_suffix(".m4a"))
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[&str]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for f in files {
            std::fs::write(d.path().join(f), b"x").unwrap();
        }
        d
    }

    fn m(mic: bool, computer: bool) -> Muted {
        Muted { mic, computer }
    }

    #[test]
    fn export_audio_picks_by_mutes() {
        let d = dir_with(&["mic.m4a", "computer.m4a"]);
        let p = d.path();
        assert_eq!(export_audio(p, Audio::Both, m(false, false)).unwrap(), ExportAudio::Take);
        assert_eq!(
            export_audio(p, Audio::Both, m(true, false)).unwrap(),
            ExportAudio::Only(p.join("computer.m4a"))
        );
        assert_eq!(
            export_audio(p, Audio::Both, m(false, true)).unwrap(),
            ExportAudio::Only(p.join("mic.m4a"))
        );
        assert_eq!(export_audio(p, Audio::Both, m(true, true)).unwrap(), ExportAudio::Silent);
    }

    #[test]
    fn export_audio_of_a_take_without_sound_is_silent() {
        let d = dir_with(&[]);
        let p = d.path();
        assert_eq!(
            export_audio(p, Audio::None, m(false, false)).unwrap(),
            ExportAudio::Silent
        );
        assert_eq!(
            export_audio(p, Audio::Both, m(false, false)).unwrap(),
            ExportAudio::Take
        );
    }

    #[test]
    fn export_audio_errors_without_the_kept_sidecar() {
        let d = dir_with(&["mic.m4a"]);
        assert!(export_audio(d.path(), Audio::Both, m(false, true)).is_ok());
        assert!(export_audio(d.path(), Audio::Both, m(true, false)).is_err());
    }

    #[test]
    fn path_finds_webm_too() {
        let d = dir_with(&["computer.webm"]);
        assert_eq!(
            path(d.path(), Track::Computer),
            Some(d.path().join("computer.webm"))
        );
        assert_eq!(path(d.path(), Track::Mic), None);
        assert!(!both(d.path()));
    }

    #[test]
    fn leftovers_of_a_quit_job_are_removed_and_nothing_else() {
        let c = tempfile::tempdir().unwrap();
        let done = c.path().join("rec_1");
        let live = c.path().join("rec_2");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::create_dir_all(&live).unwrap();
        for f in [
            "take.mov",
            "mic_1.m4a",
            "computer_2.m4a",
            "mic.m4a.part",
            "computer.silence.wav",
            "mic.m4a",
            "record.json",
        ] {
            std::fs::write(done.join(f), b"x").unwrap();
        }
        std::fs::write(live.join("mic_1.m4a"), b"x").unwrap();

        assert_eq!(remove_leftovers(c.path()), 4);

        let mut left: Vec<String> = std::fs::read_dir(&done)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["mic.m4a", "record.json", "take.mov"]);
        assert!(live.join("mic_1.m4a").exists());
        assert_eq!(remove_leftovers(&c.path().join("missing")), 0);
    }

    #[test]
    fn remove_discarded_removes_only_marked_take_folders() {
        let c = tempfile::tempdir().unwrap();
        let marked = c.path().join("rec_1");
        std::fs::create_dir(&marked).unwrap();
        std::fs::write(marked.join("take.mov"), b"x").unwrap();
        std::fs::write(marked.join(DISCARDED), b"").unwrap();
        let kept = c.path().join("rec_2");
        std::fs::create_dir(&kept).unwrap();
        std::fs::write(kept.join("take.mov"), b"x").unwrap();
        let other = c.path().join("shot_3");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join(DISCARDED), b"").unwrap();

        assert_eq!(remove_discarded(c.path()), 1);
        assert!(!marked.exists());
        assert!(kept.join("take.mov").exists());
        assert!(other.join(DISCARDED).exists());
        assert_eq!(remove_discarded(&c.path().join("missing")), 0);
    }
}
