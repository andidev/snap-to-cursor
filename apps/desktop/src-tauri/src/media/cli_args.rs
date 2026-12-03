//! Command lines for the tools the Linux backend runs (`ffprobe`, `ffmpeg`, `heif-dec`), and the
//! parsing of their output. Pure functions, so they are tested on every OS.

use std::ffi::OsString;
use std::path::Path;

use anyhow::{anyhow, Context};

pub const NO_FFMPEG: &str =
    "Your PC can't read this video without ffmpeg. Install it with: sudo apt install ffmpeg";
pub const NO_HEIF: &str = "Your PC can't read HEIC photos without libheif. Install it with: sudo apt install libheif-examples";

pub fn ffprobe_duration_args(path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(path.into());
    args
}

pub fn parse_ffprobe_duration(stdout: &str) -> anyhow::Result<f64> {
    let text = stdout.trim();
    let secs: f64 = text
        .parse()
        .with_context(|| format!("ffprobe gave no duration (got {text:?})"))?;
    if secs.is_nan() || secs < 0.0 {
        return Err(anyhow!("ffprobe gave an invalid duration ({text:?})"));
    }
    Ok(secs)
}

/// One frame at `secs`. `-ss` before `-i` seeks fast; ffmpeg applies the rotation by default.
pub fn ffmpeg_frame_args(path: &Path, secs: f64, out: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-v", "error", "-ss"].iter().map(OsString::from).collect();
    args.push(format!("{secs:.3}").into());
    args.push("-i".into());
    args.push(path.into());
    args.extend(["-frames:v", "1", "-y"].iter().map(OsString::from));
    args.push(out.into());
    args
}

/// `tool` is `heif-dec` or `heif-convert`; both take the input, then the output PNG.
pub fn heif_dec_args(_tool: &str, path: &Path, out: &Path) -> Vec<OsString> {
    vec![path.into(), out.into()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn ffmpeg_frame_args_seek_before_input() {
        let args = ffmpeg_frame_args(Path::new("/v.mov"), 1.5, Path::new("/o.png"));
        let want: Vec<OsString> = [
            "-v",
            "error",
            "-ss",
            "1.500",
            "-i",
            "/v.mov",
            "-frames:v",
            "1",
            "-y",
            "/o.png",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        assert_eq!(args, want);
    }

    #[test]
    fn ffprobe_duration_args_ask_for_format_duration() {
        let args = ffprobe_duration_args(Path::new("/v.mov"));
        assert_eq!(args.last().unwrap(), "/v.mov");
        assert!(args.contains(&OsString::from("format=duration")));
    }

    #[test]
    fn heif_dec_args_are_input_then_output() {
        let args = heif_dec_args("heif-dec", Path::new("/a.heic"), Path::new("/o.png"));
        assert_eq!(
            args,
            vec![OsString::from("/a.heic"), OsString::from("/o.png")]
        );
    }

    #[test]
    fn parse_ffprobe_duration_rejects_na() {
        assert_eq!(parse_ffprobe_duration("12.345\n").unwrap(), 12.345);
        assert!(parse_ffprobe_duration("N/A\n").is_err());
        assert!(parse_ffprobe_duration("").is_err());
        assert!(parse_ffprobe_duration("-1.0\n").is_err());
        assert!(parse_ffprobe_duration("NaN\n").is_err());
    }
}
