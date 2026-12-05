//! Token test, arm B (scripts/eval/recording-tokens): stills from a video at a fixed rate
//! (default 1 fps, at 0 s, 1 s, 2 s, ...) through the app's own `frames_between`, saved as
//! agent JPEGs (`to_agent_jpeg`: long edge at most 1568 px). No ffmpeg.
//!
//! ```text
//! cargo run --example frames_1fps -- VIDEO OUT_DIR [FPS]
//! ```
//! Prints one written path per line.

use std::path::PathBuf;

use snaptocursor::media::{to_agent_jpeg, MediaBackend, PlatformMedia};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: frames_1fps VIDEO OUT_DIR [FPS]";
    let video = PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!(usage))?);
    let out = PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!(usage))?);
    let fps: f64 = args.next().map(|s| s.parse()).transpose()?.unwrap_or(1.0);
    anyhow::ensure!(fps > 0.0, "FPS must be positive");

    let media = PlatformMedia;
    let duration = media.video_duration_secs(&video)?;
    let times: Vec<f64> = (0..)
        .map(|i| i as f64 / fps)
        .take_while(|t| *t < duration)
        .collect();
    std::fs::create_dir_all(&out)?;
    let frames = media.frames_between(&video, &times)?;
    for (i, (t, frame)) in times.iter().zip(frames).enumerate() {
        let path = out.join(format!("frame_{:03}_t{t:05.1}s.jpg", i + 1));
        match frame {
            Ok(img) => {
                std::fs::write(&path, to_agent_jpeg(&img))?;
                println!("{}", path.display());
            }
            Err(e) => eprintln!("frame at {t:.1}s: {e:#}"),
        }
    }
    Ok(())
}
