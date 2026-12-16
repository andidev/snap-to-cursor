//! Screen recording: the data model and (in later tasks) the recorder, session and export.

pub mod events;
pub mod model;
pub mod motion;
pub mod settings;
pub mod tap;
pub mod timing;
#[cfg(test)]
pub(crate) mod test_tone;
// Used by the Mac, Windows and Linux recorders.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows", target_os = "linux")), allow(dead_code))]
mod capture_rules;
pub mod contact;
pub mod deliver;
pub mod frames;
pub mod gif;
pub mod keys;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod linux_gst;
#[cfg(target_os = "linux")]
pub mod linux_audio;
#[cfg(target_os = "linux")]
pub mod linux_capture;
#[cfg(target_os = "linux")]
mod linux_clicks;
#[cfg(target_os = "linux")]
mod linux_rules;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
mod macos_export;
#[cfg(target_os = "macos")]
mod macos_rules;
#[cfg(target_os = "macos")]
mod macos_stream;
pub mod meter;
pub mod recorder;
pub mod serve;
pub mod session;
pub mod sidecar;
pub mod sidecar_jobs;
pub mod tray;
pub mod ui;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
mod windows_audio;
#[cfg(target_os = "windows")]
mod windows_capture;
#[cfg(target_os = "windows")]
pub(crate) mod windows_encode;
#[cfg(target_os = "windows")]
mod windows_hooks;
#[cfg(target_os = "windows")]
mod windows_rules;
#[cfg(target_os = "windows")]
mod windows_writer;

/// The take in a recording's folder: `take.mp4` (Windows) if it exists, else `take.webm`
/// (Linux), else `take.mov` (Mac).
pub fn take_path(dir: &std::path::Path) -> std::path::PathBuf {
    for name in ["take.mp4", "take.webm"] {
        let p = dir.join(name);
        if p.exists() {
            return p;
        }
    }
    dir.join("take.mov")
}

/// The MIME type of a take: `video/mp4` for `.mp4` (Windows), `video/webm` for `.webm`
/// (Linux), else `video/quicktime` (Mac).
pub fn take_mime(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "video/quicktime",
    }
}

/// A video file the video editor opens from a card's Edit: `.mp4`, `.mov` or `.m4v`, any case.
pub fn is_video_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["mp4", "mov", "m4v"]
            .iter()
            .any(|v| e.eq_ignore_ascii_case(v))
    })
}

#[cfg(test)]
mod take_path_tests {
    use super::*;

    #[test]
    fn take_path_prefers_mp4() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("take.mov"), b"x").unwrap();
        assert_eq!(take_path(d.path()), d.path().join("take.mov"));
        std::fs::write(d.path().join("take.mp4"), b"x").unwrap();
        assert_eq!(take_path(d.path()), d.path().join("take.mp4"));
    }

    #[test]
    fn take_path_finds_webm() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("take.webm"), b"x").unwrap();
        assert_eq!(take_path(d.path()), d.path().join("take.webm"));
        std::fs::write(d.path().join("take.mp4"), b"x").unwrap();
        assert_eq!(take_path(d.path()), d.path().join("take.mp4"));
        assert_eq!(take_mime(&d.path().join("take.webm")), "video/webm");
    }
}
