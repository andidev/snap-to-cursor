//! Drill-down: plans which times of the take to decode for a kept-range query, and renders them.

use std::path::Path;

use anyhow::bail;

use image::{DynamicImage, GenericImageView};

use crate::media::{to_agent_jpeg, MediaBackend};
use crate::recording::model::Trim;

/// Most images one call returns.
pub const MAX_FRAMES: u32 = 20;
/// Images one call returns when `max` is not given: enough for a short range around a moment.
pub const DEFAULT_MAX: u32 = 8;
const DEFAULT_FPS: u32 = 10;
/// Long edge of one returned image, in px. A retina recording at half size is still 1 px per
/// point, so text stays readable; anything larger costs tokens and adds nothing.
pub const FRAME_LONG_EDGE: u32 = 1024;
/// Total pixels of the images one call returns (about 4,000 image tokens). Past this every
/// image is scaled down by the same factor, so a wide uncropped range stays affordable and a
/// crop is the way to see detail.
pub const CALL_PIXELS: u64 = 3_000_000;

/// A drill-down request. `from_ms`/`to_ms` are kept-range time; `crop` is (x, y, w, h) in
/// recording pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramesQuery {
    pub from_ms: u64,
    pub to_ms: u64,
    pub fps: Option<u32>,
    pub crop: Option<(u32, u32, u32, u32)>,
    pub max: Option<u32>,
}

/// Times to decode, in take time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramesPlan {
    pub times_ms: Vec<u64>,
    pub thinned: bool,
}

/// Kept-range time in, take time out. At most `min(max, 20)` times (`max` defaults to 8); when the range holds more
/// frames than that, they are spread evenly across it and `thinned` is set.
pub fn plan(q: &FramesQuery, trim: Trim, take_fps: u32) -> FramesPlan {
    let kept = trim.end_ms.saturating_sub(trim.start_ms);
    let from = q.from_ms.min(kept);
    let to = q.to_ms.min(kept);
    if from >= kept {
        return FramesPlan {
            times_ms: vec![],
            thinned: false,
        };
    }
    let span = to.saturating_sub(from);
    let fps = u64::from(q.fps.unwrap_or(DEFAULT_FPS).min(take_fps).max(1));
    let cap = u64::from(q.max.unwrap_or(DEFAULT_MAX).clamp(1, MAX_FRAMES));
    let wanted = (span * fps / 1000).max(1);
    let (times, thinned) = if wanted > cap {
        let t: Vec<u64> = (0..cap)
            .map(|i| from + ((2 * i + 1) * span + cap) / (2 * cap))
            .collect();
        (t, true)
    } else {
        let t: Vec<u64> = (0..wanted)
            .map(|i| from + (i * 1000 + fps / 2) / fps)
            .collect();
        (t, false)
    };
    FramesPlan {
        times_ms: times.into_iter().map(|t| t + trim.start_ms).collect(),
        thinned,
    }
}

/// Crops `img` to (x, y, w, h), clamping a rectangle that runs partly past the frame. A crop that
/// is empty or does not touch the frame is an error naming the frame size.
fn crop_to(img: DynamicImage, crop: (u32, u32, u32, u32)) -> anyhow::Result<DynamicImage> {
    let (fw, fh) = img.dimensions();
    let (x, y, w, h) = crop;
    if w == 0 || h == 0 || x >= fw || y >= fh {
        bail!("The crop ({x}, {y}, {w}\u{d7}{h}) is outside the {fw}\u{d7}{fh} recording.");
    }
    Ok(img.crop_imm(x, y, w.min(fw - x), h.min(fh - y)))
}

/// What a drill-down call got: JPEGs paired with their take-time ms, the times that could
/// not be decoded, with why, and the scale the images were shown at (1.0: recording pixels).
#[derive(Debug)]
pub struct Rendered {
    pub frames: Vec<(u64, Vec<u8>)>,
    pub failed: Vec<(u64, String)>,
    pub scale: f64,
}

/// One scale for every image of a call: long edge at most `FRAME_LONG_EDGE`, all together at
/// most `CALL_PIXELS`. Never above 1.
pub fn call_scale(sizes: &[(u32, u32)]) -> f64 {
    let long = sizes.iter().map(|&(w, h)| w.max(h)).max().unwrap_or(0);
    let total: u64 = sizes
        .iter()
        .map(|&(w, h)| u64::from(w) * u64::from(h))
        .sum();
    let mut s: f64 = 1.0;
    if long > FRAME_LONG_EDGE {
        s = s.min(f64::from(FRAME_LONG_EDGE) / f64::from(long));
    }
    if total > 0 {
        s = s.min((CALL_PIXELS as f64 / total as f64).sqrt());
    }
    s.min(1.0)
}

/// Decodes the planned frames at full resolution, crops them, and encodes agent JPEGs. One
/// undecodable frame goes to `failed` and the rest are kept. A crop that is empty or outside the
/// recording is an error.
pub fn render(
    media: &dyn MediaBackend,
    take: &Path,
    plan: &FramesPlan,
    crop: Option<(u32, u32, u32, u32)>,
) -> anyhow::Result<Rendered> {
    if let Some((x, y, w, h)) = crop {
        if w == 0 || h == 0 {
            bail!("The crop ({x}, {y}, {w}\u{d7}{h}) is empty.");
        }
    }
    let secs: Vec<f64> = plan.times_ms.iter().map(|&t| t as f64 / 1000.0).collect();
    let images = media.frames_between(take, &secs)?;
    if images.len() != plan.times_ms.len() {
        bail!(
            "decoder returned {} frames for {} times",
            images.len(),
            plan.times_ms.len()
        );
    }
    let mut out = Rendered {
        frames: vec![],
        failed: vec![],
        scale: 1.0,
    };
    let mut ok = vec![];
    for (&t, img) in plan.times_ms.iter().zip(images) {
        match img {
            Err(e) => out.failed.push((t, format!("{e:#}"))),
            Ok(img) => ok.push((
                t,
                match crop {
                    Some(c) => crop_to(img, c)?,
                    None => img,
                },
            )),
        }
    }
    let sizes: Vec<(u32, u32)> = ok.iter().map(|(_, i)| i.dimensions()).collect();
    out.scale = call_scale(&sizes);
    for (t, img) in ok {
        let img = if out.scale < 1.0 {
            let (w, h) = img.dimensions();
            let w = ((f64::from(w) * out.scale).round() as u32).max(1);
            let h = ((f64::from(h) * out.scale).round() as u32).max(1);
            img.resize_exact(w, h, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        out.frames.push((t, to_agent_jpeg(&img)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trim() -> Trim {
        Trim {
            start_ms: 1000,
            end_ms: 21000,
        }
    }
    fn q(from_ms: u64, to_ms: u64) -> FramesQuery {
        FramesQuery {
            from_ms,
            to_ms,
            fps: None,
            crop: None,
            max: None,
        }
    }

    #[test]
    fn plan_every_frame_of_a_short_range() {
        let p = plan(
            &FramesQuery {
                fps: Some(30),
                max: Some(20),
                ..q(6000, 6600)
            },
            trim(),
            30,
        );
        assert_eq!(p.times_ms.len(), 18);
        assert_eq!(p.times_ms[0], 7000);
        assert_eq!(p.times_ms[1], 7033);
        assert_eq!(p.times_ms[17], 7567);
        assert!(!p.thinned);
    }

    #[test]
    fn plan_thins_to_twenty() {
        let p = plan(
            &FramesQuery {
                fps: Some(30),
                max: Some(20),
                ..q(0, 15000)
            },
            trim(),
            30,
        );
        assert_eq!(p.times_ms.len(), 20);
        assert!(p.thinned);
        assert!(p.times_ms.windows(2).all(|w| w[1] > w[0]));
        let gaps: Vec<i64> = p
            .times_ms
            .windows(2)
            .map(|w| w[1] as i64 - w[0] as i64)
            .collect();
        assert!(gaps.iter().all(|g| (g - 750).abs() <= 1), "{gaps:?}");
        assert!(p.times_ms[0] >= 1000 && *p.times_ms.last().unwrap() < 16000);
    }

    #[test]
    fn plan_clamps_to_kept_range() {
        // Kept range is 20 s long; asking past it stops at the end (take time 21 s).
        let p = plan(
            &FramesQuery {
                max: Some(20),
                ..q(19000, 90000)
            },
            trim(),
            30,
        );
        assert_eq!(
            p.times_ms,
            vec![20000, 20100, 20200, 20300, 20400, 20500, 20600, 20700, 20800, 20900]
        );
        assert!(!p.thinned);
        // Entirely past the end: nothing.
        assert!(plan(&q(30000, 40000), trim(), 30).times_ms.is_empty());
    }

    #[test]
    fn plan_respects_take_fps_and_max() {
        let p = plan(
            &FramesQuery {
                fps: Some(60),
                max: Some(20),
                ..q(0, 500)
            },
            trim(),
            30,
        );
        assert_eq!(p.times_ms.len(), 15);
        let p = plan(
            &FramesQuery {
                max: Some(5),
                ..q(0, 10000)
            },
            trim(),
            30,
        );
        assert_eq!(p.times_ms.len(), 5);
        assert!(p.thinned);
        let p = plan(
            &FramesQuery {
                max: Some(99),
                fps: Some(30),
                ..q(0, 10000)
            },
            trim(),
            30,
        );
        assert_eq!(p.times_ms.len(), 20);
    }

    #[test]
    fn plan_defaults_to_eight() {
        let p = plan(&q(0, 5000), trim(), 30);
        assert_eq!(p.times_ms.len(), 8);
        assert!(p.thinned);
        let p = plan(&q(0, 500), trim(), 30);
        assert_eq!(p.times_ms.len(), 5);
        assert!(!p.thinned);
    }

    #[test]
    fn call_scale_caps_long_edge_and_total() {
        assert_eq!(call_scale(&[(700, 300); 8]), 1.0);
        assert!((call_scale(&[(2048, 1000)]) - 0.5).abs() < 1e-9);
        // Eight uncropped 1920x1320 frames share 3 MP.
        let s = call_scale(&[(1920, 1320); 8]);
        let total = 8.0 * 1920.0 * 1320.0 * s * s;
        assert!(
            total <= CALL_PIXELS as f64 + 1.0 && total > 2_900_000.0,
            "{s}"
        );
        assert_eq!(call_scale(&[]), 1.0);
    }

    #[test]
    fn crop_is_clamped_to_the_frame() {
        let img = DynamicImage::new_rgb8(200, 100);
        let d = |c| crop_to(img.clone(), c).unwrap().dimensions();
        assert_eq!(d((10, 10, 100, 50)), (100, 50));
        assert_eq!(d((150, 80, 100, 50)), (50, 20));
    }

    /// Returns a 2240x1680 frame per time, except the times listed in `bad`.
    struct Fake {
        bad: Vec<f64>,
        short: bool,
    }
    impl MediaBackend for Fake {
        fn decode(&self, _: &Path) -> anyhow::Result<DynamicImage> {
            unimplemented!()
        }
        fn video_frames(&self, _: &Path, _: u32) -> anyhow::Result<Vec<DynamicImage>> {
            unimplemented!()
        }
        fn frames_between(
            &self,
            _: &Path,
            times_s: &[f64],
        ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
            let mut v: Vec<_> = times_s
                .iter()
                .map(|t| {
                    if self.bad.contains(t) {
                        Err(anyhow::anyhow!("no frame at {t}"))
                    } else {
                        Ok(DynamicImage::new_rgb8(2240, 1680))
                    }
                })
                .collect();
            if self.short {
                v.pop();
            }
            Ok(v)
        }
        fn video_duration_secs(&self, _: &Path) -> anyhow::Result<f64> {
            Ok(1.0)
        }
    }

    fn five() -> FramesPlan {
        FramesPlan {
            times_ms: vec![1000, 1100, 1200, 1300, 1400],
            thinned: false,
        }
    }

    #[test]
    fn one_bad_frame_keeps_the_rest() {
        let m = Fake {
            bad: vec![1.2],
            short: false,
        };
        let r = render(&m, Path::new("t.mov"), &five(), None).unwrap();
        // Four 2240x1680 frames: long edge 1024 would be 4 x 0.73 MP; the 3 MP budget is less.
        assert!(r.scale < 1024.0 / 2240.0, "{}", r.scale);
        let img = image::load_from_memory(&r.frames[0].1).unwrap();
        assert!(
            img.width() < 1024 && img.width() > 800,
            "{:?}",
            img.dimensions()
        );
        let ok: Vec<u64> = r.frames.iter().map(|f| f.0).collect();
        assert_eq!(ok, vec![1000, 1100, 1300, 1400]);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, 1200);
        assert!(r.failed[0].1.contains("no frame"));
    }

    #[test]
    fn render_crops_and_pairs_times() {
        let m = Fake {
            bad: vec![],
            short: false,
        };
        let r = render(&m, Path::new("t.mov"), &five(), Some((100, 100, 100, 50))).unwrap();
        assert_eq!(r.frames.len(), 5);
        assert_eq!(r.frames[2].0, 1200);
        for (_, jpg) in &r.frames {
            let img = image::load_from_memory(jpg).unwrap();
            assert_eq!(img.dimensions(), (100, 50));
        }
    }

    #[test]
    fn crop_outside_the_frame_is_an_error() {
        let m = Fake {
            bad: vec![],
            short: false,
        };
        let e = render(&m, Path::new("t.mov"), &five(), Some((3000, 10, 100, 50))).unwrap_err();
        assert!(e.to_string().contains("2240\u{d7}1680"), "{e}");
    }

    #[test]
    fn zero_size_crop_is_an_error() {
        let m = Fake {
            bad: vec![],
            short: false,
        };
        assert!(render(&m, Path::new("t.mov"), &five(), Some((0, 0, 0, 50))).is_err());
        assert!(render(&m, Path::new("t.mov"), &five(), Some((0, 0, 50, 0))).is_err());
    }

    #[test]
    fn wrong_backend_length_is_an_error() {
        let m = Fake {
            bad: vec![],
            short: true,
        };
        assert!(render(&m, Path::new("t.mov"), &five(), None).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn crop_reads_full_resolution() {
        use crate::media::PlatformMedia;
        use crate::recording::model::Source;
        use crate::recording::recorder::{platform_recorder, StartOptions};
        use objc2_core_graphics::CGMainDisplayID;

        let dir = tempfile::tempdir().unwrap();
        let r = platform_recorder(std::path::Path::new(""));
        let (tx, _rx) = std::sync::mpsc::channel();
        let opts = StartOptions {
            source: Source::Display {
                id: CGMainDisplayID(),
            },
            fps: 30,
            mic_device: None,
            computer_audio: false,
            show_clicks: false,
            exclude_window_titles: vec![],
        };
        r.start(dir.path(), opts, tx).expect("start");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let info = r.stop().expect("stop");
        let take_trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        let p = plan(&q(200, 700), take_trim, info.fps);
        assert!(!p.times_ms.is_empty());
        let jpegs = render(&PlatformMedia, &info.path, &p, Some((20, 20, 100, 50))).unwrap();
        assert!(jpegs.failed.is_empty(), "{:?}", jpegs.failed);
        assert_eq!(jpegs.frames.len(), p.times_ms.len());
        for (_, jpg) in &jpegs.frames {
            let img = image::load_from_memory(jpg).unwrap();
            assert_eq!(
                img.dimensions(),
                (100, 50),
                "take is {}x{}",
                info.width,
                info.height
            );
        }
        // Uncropped frames are the take's pixel size, not downscaled below it.
        let full = PlatformMedia.frames_between(&info.path, &[0.5]).unwrap();
        assert_eq!(
            full[0].as_ref().unwrap().dimensions(),
            (info.width, info.height)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
    fn lx_crop_reads_full_resolution() {
        use crate::media::PlatformMedia;
        use crate::recording::linux::tests::{hardware, main_display, recorder};
        use crate::recording::recorder::Recorder;

        let _hw = hardware();
        let dir = tempfile::tempdir().unwrap();
        let r = recorder();
        let (tx, _rx) = std::sync::mpsc::channel();
        r.start(dir.path(), main_display(), tx).expect("start");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let info = r.stop().expect("stop");
        let take_trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        let p = plan(&q(200, 700), take_trim, info.fps);
        assert!(!p.times_ms.is_empty());
        let jpegs = render(&PlatformMedia, &info.path, &p, Some((20, 20, 100, 50))).unwrap();
        assert!(jpegs.failed.is_empty(), "{:?}", jpegs.failed);
        assert_eq!(jpegs.frames.len(), p.times_ms.len());
        for (_, jpg) in &jpegs.frames {
            let img = image::load_from_memory(jpg).unwrap();
            assert_eq!(
                img.dimensions(),
                (100, 50),
                "take is {}x{}",
                info.width,
                info.height
            );
        }
        // Uncropped frames are the take's pixel size, not downscaled below it.
        let full = PlatformMedia.frames_between(&info.path, &[0.5]).unwrap();
        assert_eq!(
            full[0].as_ref().unwrap().dimensions(),
            (info.width, info.height)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore]
    fn win_crop_reads_full_resolution() {
        use crate::media::PlatformMedia;
        use crate::recording::model::Source;
        use crate::recording::recorder::{platform_recorder, StartOptions};
        use crate::recording::windows::tests::{hardware, primary};

        let _hw = hardware();
        let dir = tempfile::tempdir().unwrap();
        let r = platform_recorder(std::path::Path::new(""));
        let (tx, _rx) = std::sync::mpsc::channel();
        let opts = StartOptions {
            source: Source::Display { id: primary().0 },
            fps: 30,
            mic_device: None,
            computer_audio: false,
            show_clicks: false,
            exclude_window_titles: vec![],
        };
        r.start(dir.path(), opts, tx).expect("start");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let info = r.stop().expect("stop");
        let take_trim = Trim {
            start_ms: 0,
            end_ms: info.duration_ms,
        };
        let p = plan(&q(200, 700), take_trim, info.fps);
        assert!(!p.times_ms.is_empty());
        let jpegs = render(&PlatformMedia, &info.path, &p, Some((20, 20, 100, 50))).unwrap();
        assert!(jpegs.failed.is_empty(), "{:?}", jpegs.failed);
        assert_eq!(jpegs.frames.len(), p.times_ms.len());
        for (_, jpg) in &jpegs.frames {
            let img = image::load_from_memory(jpg).unwrap();
            assert_eq!(
                img.dimensions(),
                (100, 50),
                "take is {}x{}",
                info.width,
                info.height
            );
        }
        // Uncropped frames are the take's pixel size, not downscaled below it.
        let full = PlatformMedia.frames_between(&info.path, &[0.5]).unwrap();
        assert_eq!(
            full[0].as_ref().unwrap().dimensions(),
            (info.width, info.height)
        );
    }
}
