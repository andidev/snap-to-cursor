//! The Mac recorder's AVFoundation side: segment lengths, joining segments into the take
//! with a passthrough composition, the trimmed MP4 export, and microphone permission.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AllocAnyThread;
use objc2_av_foundation::{
    AVAsset, AVAssetExportPresetAppleM4A, AVAssetExportPresetPassthrough, AVAssetExportSession,
    AVAssetExportSessionStatus, AVFileTypeAppleM4A,
    AVAuthorizationStatus, AVCaptureDevice, AVFileType, AVFileTypeMPEG4, AVFileTypeQuickTimeMovie,
    AVMediaTypeAudio, AVMutableComposition, AVURLAsset,
};
use objc2_core_media::{kCMTimeZero, CMTime, CMTimeRange};
use objc2_foundation::{NSString, NSURL};

use super::macos_rules::{join_plan, JoinPlan};
use crate::recording::model::Trim;
use crate::recording::recorder::Permission;

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn asset(path: &Path) -> Retained<AVURLAsset> {
    unsafe { AVURLAsset::URLAssetWithURL_options(&file_url(path), None) }
}

/// A movie's length in ms; `None` when the file is missing or unreadable.
pub(super) fn duration_ms(path: &Path) -> Option<u64> {
    if !path.is_file() {
        return None;
    }
    #[allow(deprecated)] // the synchronous getter; this runs off the main thread
    let d = unsafe { asset(path).duration() };
    let s = unsafe { d.seconds() };
    (s.is_finite() && s >= 0.0).then(|| (s * 1000.0).round() as u64)
}

/// Whether the movie has an audio track.
pub(super) fn has_audio(path: &Path) -> bool {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return false;
    };
    #[allow(deprecated)]
    let tracks = unsafe { asset(path).tracksWithMediaType(audio) };
    tracks.count() > 0
}

/// Runs a passthrough export of `asset` (the whole of it, or `range`) to `out` and waits,
/// reporting progress 0..=100.
fn export(
    asset: &AVAsset,
    range: Option<CMTimeRange>,
    out: &Path,
    file_type: &AVFileType,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    export_with(asset, unsafe { AVAssetExportPresetPassthrough }, range, out, file_type, progress)
}

/// [`export`] with another preset.
fn export_with(
    asset: &AVAsset,
    preset: &NSString,
    range: Option<CMTimeRange>,
    out: &Path,
    file_type: &AVFileType,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(out);
    let session = unsafe {
        AVAssetExportSession::initWithAsset_presetName(
            AVAssetExportSession::alloc(),
            asset,
            preset,
        )
    }
    .ok_or_else(|| anyhow!("this recording can't be exported"))?;
    unsafe {
        session.setOutputURL(Some(&file_url(out)));
        session.setOutputFileType(Some(file_type));
        if let Some(r) = range {
            session.setTimeRange(r);
        }
    }
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let done = RcBlock::new(move || {
        let _ = tx.send(());
    });
    unsafe { session.exportAsynchronouslyWithCompletionHandler(&done) };
    let started = Instant::now();
    let mut last = None;
    loop {
        let finished = rx.recv_timeout(Duration::from_millis(100)).is_ok();
        let p = (unsafe { session.progress() }.clamp(0.0, 1.0) * 100.0).round() as u8;
        if last != Some(p) {
            progress(p);
            last = Some(p);
        }
        if finished {
            break;
        }
        if started.elapsed() > Duration::from_secs(60 * 30) {
            unsafe { session.cancelExport() };
            anyhow::bail!("the export took too long");
        }
    }
    match unsafe { session.status() } {
        AVAssetExportSessionStatus::Completed => {
            if last != Some(100) {
                progress(100);
            }
            Ok(())
        }
        status => {
            let _ = std::fs::remove_file(out);
            let why = unsafe { session.error() }.map_or_else(
                || format!("export status {}", status.0),
                |e| e.localizedDescription().to_string(),
            );
            Err(anyhow!(why))
        }
    }
}

/// Joins the segments into `take` (renaming a single one) and removes them. Returns the
/// take's length in ms.
pub(super) fn join_segments(segments: &[std::path::PathBuf], take: &Path) -> anyhow::Result<u64> {
    let listed: Vec<_> = segments
        .iter()
        .map(|p| (p.clone(), duration_ms(p)))
        .collect();
    match join_plan(&listed) {
        JoinPlan::Empty => anyhow::bail!("nothing was recorded"),
        JoinPlan::Rename(one) => std::fs::rename(&one, take)?,
        JoinPlan::Compose(parts) => {
            let composition = unsafe { AVMutableComposition::composition() };
            let mut at: CMTime = unsafe { kCMTimeZero };
            for part in &parts {
                let a = asset(part);
                #[allow(deprecated)]
                let d = unsafe { a.duration() };
                let range = unsafe { CMTimeRange::new(kCMTimeZero, d) };
                #[allow(deprecated)] // the synchronous form; this runs off the main thread
                unsafe { composition.insertTimeRange_ofAsset_atTime_error(range, &a, at) }
                    .map_err(|e| {
                        anyhow!("joining {}: {}", part.display(), e.localizedDescription())
                    })?;
                at = unsafe { at.add(d) };
            }
            let mov = unsafe { AVFileTypeQuickTimeMovie }
                .ok_or_else(|| anyhow!("QuickTime movies aren't available"))?;
            export(&composition, None, take, mov, &|_| {})?;
        }
    }
    for s in segments {
        let _ = std::fs::remove_file(s);
    }
    duration_ms(take).ok_or_else(|| anyhow!("the joined recording can't be read"))
}

/// The take's sound alone as an M4A (AAC), for the editor to play beside the muted video: a
/// `<video>` with sound holds its picture while the audio output starts, on every play.
pub(super) fn audio_m4a(take: &Path, out: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(take.is_file(), "the recording file is missing");
    anyhow::ensure!(has_audio(take), "the recording has no sound");
    let m4a = unsafe { AVFileTypeAppleM4A }.ok_or_else(|| anyhow!("M4A isn't available"))?;
    // Written beside and renamed, so a half-written file is never served.
    let part = out.with_extension("m4a.part");
    export_with(&asset(take), unsafe { AVAssetExportPresetAppleM4A }, None, &part, m4a, &|_| {})?;
    std::fs::rename(&part, out)?;
    Ok(())
}

/// The trimmed MP4: a passthrough copy of `trim` of `take`.
pub(super) fn export_mp4(
    take: &Path,
    trim: Trim,
    out: &Path,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    anyhow::ensure!(take.is_file(), "the recording file is missing");
    anyhow::ensure!(trim.end_ms > trim.start_ms, "the kept range is empty");
    let ms = |v: u64| unsafe { CMTime::with_seconds(v as f64 / 1000.0, 600_000) };
    let range = unsafe { CMTimeRange::new(ms(trim.start_ms), ms(trim.end_ms - trim.start_ms)) };
    let mp4 = unsafe { AVFileTypeMPEG4 }.ok_or_else(|| anyhow!("MP4 isn't available"))?;
    export(&asset(take), Some(range), out, mp4, progress)
}

pub(super) fn mic_permission() -> Permission {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Permission::Denied;
    };
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::NotDetermined => Permission::NotAsked,
        AVAuthorizationStatus::Authorized => Permission::Allowed,
        _ => Permission::Denied,
    }
}

/// Shows the system's microphone prompt (once); the answer is read back with
/// [`mic_permission`].
pub(super) fn request_mic() {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return;
    };
    let handler = RcBlock::new(|granted: Bool| {
        eprintln!(
            "recording: microphone access {}",
            if granted.as_bool() {
                "allowed"
            } else {
                "denied"
            }
        );
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
}

/// The microphones the Mac has now: `AVCaptureDevice.devicesWithMediaType(audio)`, as
/// (unique id, name). Deprecated in favour of a discovery session, which Settings doesn't
/// need: it lists the devices when it opens and on each refresh.
#[allow(deprecated)]
pub(super) fn mic_devices() -> Vec<(String, String)> {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Vec::new();
    };
    let devices = unsafe { AVCaptureDevice::devicesWithMediaType(audio) };
    devices
        .iter()
        .map(|d| unsafe { (d.uniqueID().to_string(), d.localizedName().to_string()) })
        .collect()
}
