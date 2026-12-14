//! Linux media decoding through the system's own tools: `ffprobe` and `ffmpeg` for video,
//! `heif-dec` (or `heif-convert`) for HEIC. JPEG and PNG are read in-process. A tool that is not
//! installed is reported as [`MissingCodec`] naming the package to install.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use image::{DynamicImage, ImageDecoder, ImageReader};

use super::cli_args::{
    ffmpeg_frame_args, ffprobe_duration_args, heif_dec_args, parse_ffprobe_duration, NO_FFMPEG,
    NO_HEIF,
};
use super::{MediaBackend, MissingCodec};
use crate::config::MEDIA_TOOL_TIMEOUT;

/// Finds and runs the tools on a search path (`$PATH` for the app, a temp dir in tests).
pub(crate) struct Tools {
    search_path: Option<OsString>,
    timeout: Duration,
}

impl Tools {
    pub(crate) fn from_env() -> Self {
        Self {
            search_path: std::env::var_os("PATH"),
            timeout: MEDIA_TOOL_TIMEOUT,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_search_path(search_path: OsString) -> Self {
        Self {
            search_path: Some(search_path),
            timeout: MEDIA_TOOL_TIMEOUT,
        }
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let dirs = self.search_path.as_ref()?;
        std::env::split_paths(dirs)
            .map(|dir| dir.join(name))
            .find(|p| {
                p.metadata()
                    .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                    .unwrap_or(false)
            })
    }

    /// Runs `name`, returning its stdout. Not installed: `MissingCodec(missing)`.
    fn run(&self, name: &str, args: &[OsString], missing: &str) -> anyhow::Result<Vec<u8>> {
        let tool = self
            .find(name)
            .ok_or_else(|| anyhow::Error::new(MissingCodec(missing.to_string())))?;
        run_tool(&tool, name, args, self.timeout)
    }

    fn duration(&self, path: &Path) -> anyhow::Result<f64> {
        let out = self.run("ffprobe", &ffprobe_duration_args(path), NO_FFMPEG)?;
        parse_ffprobe_duration(&String::from_utf8_lossy(&out))
    }

    fn frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        let duration = self.duration(path)?;
        let dir = tempfile::tempdir().context("creating a temp dir for video frames")?;
        let mut frames = Vec::with_capacity(n as usize);
        for i in 0..n {
            let t = (i as f64 + 0.5) * duration / n as f64;
            let out = dir.path().join(format!("frame{i}.png"));
            self.run("ffmpeg", &ffmpeg_frame_args(path, t, &out), NO_FFMPEG)?;
            frames
                .push(image::open(&out).with_context(|| format!("reading the frame at {t:.3}s"))?);
        }
        Ok(frames)
    }

    fn heic(&self, path: &Path) -> anyhow::Result<DynamicImage> {
        let tool = ["heif-dec", "heif-convert"]
            .into_iter()
            .find(|name| self.find(name).is_some())
            .ok_or_else(|| anyhow::Error::new(MissingCodec(NO_HEIF.to_string())))?;
        let dir = tempfile::tempdir().context("creating a temp dir for the HEIC photo")?;
        let out = dir.path().join("out.png");
        self.run(tool, &heif_dec_args(tool, path, &out), NO_HEIF)?;
        // libheif applies the photo's rotation itself, so no orientation is applied here.
        image::open(&out).context("reading the converted HEIC photo")
    }
}

/// Runs one tool by absolute path; kills it after `timeout`.
fn run_tool(
    tool: &Path,
    name: &str,
    args: &[OsString],
    timeout: Duration,
) -> anyhow::Result<Vec<u8>> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {name}"))?;
    // Drain both pipes on threads so a chatty tool cannot block on a full pipe.
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    };
    let stdout = drain(Box::new(child.stdout.take().expect("stdout is piped")));
    let stderr = drain(Box::new(child.stderr.take().expect("stderr is piped")));

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!(
                "{name} timed out after {:.1}s",
                timeout.as_secs_f32()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    if !status.success() {
        return Err(anyhow!(
            "{name} failed ({status}): {}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    Ok(stdout)
}

fn is_heic(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "heic" | "heif"))
        .unwrap_or(false)
}

/// A WebM (our screen recordings): its length is read with GStreamer, not ffprobe. Frame
/// stepping is GStreamer's for every video.
fn is_webm(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("webm"))
}

/// JPEG or PNG, upright according to its EXIF orientation.
fn decode_still(path: &Path) -> anyhow::Result<DynamicImage> {
    let mut decoder = ImageReader::open(path)
        .with_context(|| format!("opening {}", path.display()))?
        .with_guessed_format()?
        .into_decoder()
        .context("decoding the image")?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder).context("decoding the image")?;
    img.apply_orientation(orientation);
    Ok(img)
}

pub struct LinuxMedia;

impl MediaBackend for LinuxMedia {
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage> {
        if is_heic(path) {
            Tools::from_env().heic(path)
        } else {
            decode_still(path)
        }
    }

    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Tools::from_env().frames(path, n)
    }

    fn frames_between(
        &self,
        path: &Path,
        times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        // GStreamer, as the editor plays and exports it: a phone's video steps upright too.
        crate::recording::linux_gst::frames_between(path, times_s)
    }

    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64> {
        if is_webm(path) {
            return crate::recording::linux_gst::duration_secs(path);
        }
        Tools::from_env().duration(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tool_is_missing_codec() {
        let empty = tempfile::tempdir().unwrap();
        let tools = Tools::with_search_path(empty.path().into());
        let err = tools.duration(Path::new("/v.mov")).unwrap_err();
        let missing = err.downcast_ref::<MissingCodec>().expect("MissingCodec");
        assert_eq!(missing.to_string(), NO_FFMPEG);
    }

    #[test]
    fn only_webm_goes_to_gstreamer() {
        assert!(is_webm(Path::new("/r/take.webm")));
        assert!(is_webm(Path::new("/r/TAKE.WEBM")));
        assert!(!is_webm(Path::new("/r/v.mov")));
        assert!(!is_webm(Path::new("/r/v.mp4")));
    }

    #[test]
    fn missing_heif_tool_is_missing_codec() {
        let empty = tempfile::tempdir().unwrap();
        let tools = Tools::with_search_path(empty.path().into());
        let err = tools.heic(Path::new("/a.heic")).unwrap_err();
        assert_eq!(
            err.downcast_ref::<MissingCodec>().unwrap().to_string(),
            NO_HEIF
        );
    }

    #[test]
    fn tool_failure_is_plain_error() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("ffprobe");
        std::fs::write(&script, "#!/bin/sh\necho boom >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tools = Tools::with_search_path(dir.path().into());
        let err = tools.duration(Path::new("/v.mov")).unwrap_err();
        assert!(err.downcast_ref::<MissingCodec>().is_none());
        assert!(err.to_string().contains("boom"), "{err:#}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn hung_tool_is_killed_at_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("ffprobe");
        std::fs::write(
            &script,
            "#!/bin/sh
sleep 30
",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tools =
            Tools::with_search_path(dir.path().into()).with_timeout(Duration::from_millis(300));
        let started = Instant::now();
        let err = tools.duration(Path::new("/v.mov")).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(err.to_string().contains("timed out"), "{err:#}");
    }
}
