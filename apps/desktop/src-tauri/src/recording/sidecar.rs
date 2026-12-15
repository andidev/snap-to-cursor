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
}
