//! The Mac recorder's AVFoundation side: segment lengths, joining segments into the take
//! with a passthrough composition, joining a source's parts into its sidecar, the trimmed MP4
//! export (with the take's sound, one sidecar's or none), and microphone permission.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AllocAnyThread;
use objc2_av_foundation::{
    AVAsset, AVAssetExportPresetAppleM4A, AVAssetExportPresetPassthrough, AVAssetExportSession,
    AVAssetExportSessionStatus, AVAssetTrack, AVAssetWriter, AVAssetWriterStatus,
    AVAuthorizationStatus, AVCaptureDevice, AVFileType, AVFileTypeAppleM4A, AVFileTypeMPEG4,
    AVFileTypeQuickTimeMovie, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
    AVMutableComposition, AVMutableCompositionTrack, AVURLAsset,
};
use objc2_core_media::{kCMPersistentTrackID_Invalid, kCMTimeZero, CMTime, CMTimeRange};
use objc2_foundation::{NSString, NSURL};

use super::macos_rules::{join_plan, JoinPlan, JoinStep};
use crate::recording::model::Trim;
use crate::recording::recorder::Permission;
use crate::recording::sidecar::ExportAudio;

pub(super) fn file_url(path: &Path) -> Retained<NSURL> {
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

/// The asset's first track of `kind`.
fn first_track(asset: &AVAsset, kind: Option<&AVMediaType>) -> Option<Retained<AVAssetTrack>> {
    #[allow(deprecated)] // the synchronous getter; this runs off the main thread
    let tracks = unsafe { asset.tracksWithMediaType(kind?) };
    tracks.firstObject()
}

/// How many audio tracks the movie has.
pub(super) fn audio_tracks(path: &Path) -> usize {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return 0;
    };
    #[allow(deprecated)]
    let tracks = unsafe { asset(path).tracksWithMediaType(audio) };
    tracks.count()
}

/// Each audio track of the movie as (its samples' bytes, start ms, end ms), for tests.
#[cfg(test)]
pub(super) fn audio_track_spans(path: &Path) -> Vec<(i64, u64, u64)> {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Vec::new();
    };
    #[allow(deprecated)]
    let tracks = unsafe { asset(path).tracksWithMediaType(audio) };
    let ms = |t: CMTime| (unsafe { t.seconds() } * 1000.0).round().max(0.0) as u64;
    tracks
        .iter()
        .map(|t| {
            #[allow(deprecated)]
            let r = unsafe { t.timeRange() };
            let start = ms(r.start);
            (
                unsafe { t.totalSampleDataLength() },
                start,
                start + ms(r.duration),
            )
        })
        .collect()
}

/// Whether the movie has an audio track.
pub(super) fn has_audio(path: &Path) -> bool {
    audio_tracks(path) > 0
}

/// A new empty track of `kind` in `composition`.
fn add_track(
    composition: &AVMutableComposition,
    kind: &AVMediaType,
) -> anyhow::Result<Retained<AVMutableCompositionTrack>> {
    let id = kCMPersistentTrackID_Invalid;
    unsafe { composition.addMutableTrackWithMediaType_preferredTrackID(kind, id) }
        .ok_or_else(|| anyhow!("the recording can't be exported"))
}

fn ms_time(ms: u64) -> CMTime {
    unsafe { CMTime::new(ms as i64, 1000) }
}

/// Waits for an asset writer to finish its file.
pub(super) fn finish_writer(writer: &AVAssetWriter) -> anyhow::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let done = RcBlock::new(move || {
        let _ = tx.send(());
    });
    unsafe { writer.finishWritingWithCompletionHandler(&done) };
    rx.recv_timeout(Duration::from_secs(30))
        .map_err(|_| anyhow!("finishing the sound file timed out"))?;
    match unsafe { writer.status() } {
        AVAssetWriterStatus::Completed => Ok(()),
        status => Err(unsafe { writer.error() }.map_or_else(
            || anyhow!("writer status {}", status.0),
            |e| anyhow!("{}", e.localizedDescription()),
        )),
    }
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

/// Joins the segments, each with its length as [`duration_ms`] read it, into `take` (renaming
/// a single one) and removes them. Returns the take's length in ms.
///
/// `sound`, when given, is a sound file as long as the take (a window's computer audio, written
/// apart from its picture): its first audio track joins the take as one more audio track.
pub(super) fn join_segments(
    listed: &[(std::path::PathBuf, Option<u64>)],
    take: &Path,
    sound: Option<&Path>,
) -> anyhow::Result<u64> {
    let plan = match (join_plan(listed), sound) {
        // A single segment is composed too when a sound is added to it.
        (JoinPlan::Rename(one), Some(_)) => JoinPlan::Compose(vec![one]),
        (plan, _) => plan,
    };
    match plan {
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
            if let Some(sound) = sound {
                add_sound(&composition, sound, at)?;
            }
            let mov = unsafe { AVFileTypeQuickTimeMovie }
                .ok_or_else(|| anyhow!("QuickTime movies aren't available"))?;
            export(&composition, None, take, mov, &|_| {})?;
        }
    }
    for (s, _) in listed {
        let _ = std::fs::remove_file(s);
    }
    duration_ms(take).ok_or_else(|| anyhow!("the joined recording can't be read"))
}

/// Adds `sound`'s first audio track to `composition` as a track of its own, from the start,
/// cut to `length`.
fn add_sound(
    composition: &AVMutableComposition,
    sound: &Path,
    length: CMTime,
) -> anyhow::Result<()> {
    let audio = unsafe { AVMediaTypeAudio }.ok_or_else(|| anyhow!("audio isn't available"))?;
    let s = asset(sound);
    let from =
        first_track(&s, Some(audio)).ok_or_else(|| anyhow!("{} has no sound", sound.display()))?;
    #[allow(deprecated)]
    let end = unsafe { s.duration().minimum(length) };
    let track = add_track(composition, audio)?;
    let range = unsafe { CMTimeRange::new(kCMTimeZero, end) };
    unsafe { track.insertTimeRange_ofTrack_atTime_error(range, &from, kCMTimeZero) }
        .map_err(|e| anyhow!("joining {}: {}", sound.display(), e.localizedDescription()))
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

/// Silence for the sidecars' gaps: a WAV of `SILENCE_MS` in the take's sound format, inserted
/// as often as a gap needs. An empty edit would do in the middle, but the export drops one at
/// the end.
const SILENCE_MS: u64 = 5000;

/// A sound's sample rate (Hz) and channels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SoundFormat {
    pub rate: f64,
    pub channels: usize,
}

fn write_silence(path: &Path, format: SoundFormat) -> anyhow::Result<()> {
    let rate = format.rate.round().max(1.0) as u32;
    let channels = format.channels.clamp(1, 8) as u16;
    let bytes = (rate as u64 * SILENCE_MS / 1000) as u32 * channels as u32 * 2;
    let mut b = Vec::with_capacity(44 + bytes as usize);
    b.extend(b"RIFF");
    b.extend((36 + bytes).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * channels as u32 * 2).to_le_bytes());
    b.extend((channels * 2).to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(bytes.to_le_bytes());
    b.resize(44 + bytes as usize, 0);
    std::fs::write(path, b)?;
    Ok(())
}

/// Joins a source's per-segment parts into its sidecar `out` (AAC in an M4A, re-encoded at
/// the parts' own rate and channels): each part for its segment's length (cut, or padded
/// with silence), silence where a segment has none. The silence is in `format`, the take's
/// sound format, as the parts are. A source never heard (muted or lost for the whole take) is
/// silence as long as the take.
pub(super) fn join_sidecar(
    steps: &[JoinStep],
    format: SoundFormat,
    out: &Path,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        steps.iter().any(|s| match s {
            JoinStep::Insert(_, ms) | JoinStep::Empty(ms) => *ms > 0,
        }),
        "nothing was recorded"
    );
    let silence_file = out.with_extension("silence.wav");
    let result = join_sidecar_with(steps, format, out, &silence_file);
    let _ = std::fs::remove_file(&silence_file);
    result
}

fn join_sidecar_with(
    steps: &[JoinStep],
    format: SoundFormat,
    out: &Path,
    silence_file: &Path,
) -> anyhow::Result<()> {
    let audio = unsafe { AVMediaTypeAudio }.ok_or_else(|| anyhow!("audio isn't available"))?;
    let composition = unsafe { AVMutableComposition::composition() };
    let track = add_track(&composition, audio)?;
    let insert = |source: &AVAssetTrack, len: CMTime, at: u64, what: &Path| -> anyhow::Result<()> {
        let range = unsafe { CMTimeRange::new(kCMTimeZero, len) };
        unsafe { track.insertTimeRange_ofTrack_atTime_error(range, source, ms_time(at)) }
            .map_err(|e| anyhow!("joining {}: {}", what.display(), e.localizedDescription()))
    };
    let mut silence: Option<(Retained<AVURLAsset>, Retained<AVAssetTrack>)> = None;
    let mut at = 0u64;
    for step in steps {
        let (part, ms) = match step {
            JoinStep::Insert(p, ms) => (Some(p), *ms),
            JoinStep::Empty(ms) => (None, *ms),
        };
        let mut filled = 0u64;
        if let Some(p) = part {
            let a = asset(p);
            let source = first_track(&a, Some(audio))
                .ok_or_else(|| anyhow!("{} has no sound", p.display()))?;
            #[allow(deprecated)]
            let d = unsafe { a.duration() };
            filled = ((unsafe { d.seconds() } * 1000.0).floor().max(0.0) as u64).min(ms);
            insert(&source, ms_time(filled), at, p)?;
        }
        while filled < ms {
            if silence.is_none() {
                write_silence(silence_file, format)?;
                let a = asset(silence_file);
                let t = first_track(&a, Some(audio)).ok_or_else(|| anyhow!("no silence"))?;
                silence = Some((a, t));
            }
            let (_, t) = silence.as_ref().expect("silence");
            let len = (ms - filled).min(SILENCE_MS);
            insert(t, ms_time(len), at + filled, silence_file)?;
            filled += len;
        }
        at += ms;
    }
    let m4a = unsafe { AVFileTypeAppleM4A }.ok_or_else(|| anyhow!("M4A isn't available"))?;
    // Passthrough can't join AAC with its encoder delays into an M4A: re-encoded.
    export_with(
        &composition,
        unsafe { AVAssetExportPresetAppleM4A },
        None,
        out,
        m4a,
        &|_| {},
    )
}

/// A passthrough export of `picture`'s video (over `range`, else all of it) with `sound`'s
/// first audio track over the same range, or no sound.
fn compose(
    picture: &Path,
    sound: Option<&Path>,
    range: Option<CMTimeRange>,
    out: &Path,
    file_type: &AVFileType,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    let video = unsafe { AVMediaTypeVideo }.ok_or_else(|| anyhow!("video isn't available"))?;
    let audio = unsafe { AVMediaTypeAudio }.ok_or_else(|| anyhow!("audio isn't available"))?;
    let p = asset(picture);
    let source =
        first_track(&p, Some(video)).ok_or_else(|| anyhow!("the recording has no picture"))?;
    #[allow(deprecated)]
    let whole = unsafe { CMTimeRange::new(kCMTimeZero, p.duration()) };
    let range = range.unwrap_or(whole);
    let composition = unsafe { AVMutableComposition::composition() };
    let track = add_track(&composition, video)?;
    unsafe { track.insertTimeRange_ofTrack_atTime_error(range, &source, kCMTimeZero) }
        .map_err(|e| anyhow!("exporting the picture: {}", e.localizedDescription()))?;
    // A rotated picture (a phone's portrait video) stays rotated: the composition's track
    // starts as the identity.
    unsafe { track.setPreferredTransform(source.preferredTransform()) };
    if let Some(sound) = sound {
        let s = asset(sound);
        let from =
            first_track(&s, Some(audio)).ok_or_else(|| anyhow!("the sound file has no sound"))?;
        #[allow(deprecated)]
        let end = unsafe { s.duration() };
        // The sound's part of the range: it may end before the picture.
        let start = unsafe { range.start.minimum(end) };
        let stop = unsafe { range.start.add(range.duration).minimum(end) };
        let len = unsafe { stop.subtract(start) };
        if unsafe { len.seconds() } > 0.0 {
            let t = add_track(&composition, audio)?;
            let part = unsafe { CMTimeRange::new(start, len) };
            unsafe { t.insertTimeRange_ofTrack_atTime_error(part, &from, kCMTimeZero) }
                .map_err(|e| anyhow!("exporting the sound: {}", e.localizedDescription()))?;
        } else {
            // The sound ends before the range starts: the video goes out without a sound track
            // rather than failing (the kept source was silent there anyway).
            eprintln!(
                "recording: {} has no sound in the kept range; the video has none",
                sound.display()
            );
        }
    }
    export(&composition, None, out, file_type, progress)
}

/// The trimmed MP4: `trim` of `take` with the take's own sound, one sidecar's sound alone, or
/// no sound. The take's own sound is a passthrough copy, unless the take has more than one
/// audio track: then they are mixed into one first, so the MP4 has a single track.
pub(super) fn export_mp4(
    take: &Path,
    trim: Trim,
    audio: &ExportAudio,
    out: &Path,
    progress: &dyn Fn(u8),
) -> anyhow::Result<()> {
    anyhow::ensure!(take.is_file(), "the recording file is missing");
    anyhow::ensure!(trim.end_ms > trim.start_ms, "the kept range is empty");
    let ms = |v: u64| unsafe { CMTime::with_seconds(v as f64 / 1000.0, 600_000) };
    let range = unsafe { CMTimeRange::new(ms(trim.start_ms), ms(trim.end_ms - trim.start_ms)) };
    let mp4 = unsafe { AVFileTypeMPEG4 }.ok_or_else(|| anyhow!("MP4 isn't available"))?;
    match audio {
        ExportAudio::Take if audio_tracks(take) > 1 => mixed_sound(take, out, |mix| {
            compose(take, Some(mix), Some(range), out, mp4, progress)
        }),
        ExportAudio::Take => export(&asset(take), Some(range), out, mp4, progress),
        ExportAudio::Only(sound) => {
            anyhow::ensure!(sound.is_file(), "the recording's kept sound is missing");
            compose(take, Some(sound), Some(range), out, mp4, progress)
        }
        ExportAudio::Silent => compose(take, None, Some(range), out, mp4, progress),
    }
}

/// Runs `with` on the take's sound mixed into one track: an M4A beside `out`, removed after.
///
/// The join at stop gives a take one audio track per sound format its segments had, and a
/// take that switched a source on or off mid-take has two: mic alone and mic with computer
/// audio are encoded differently. Players and browsers play only the first audio track of an
/// MP4, so the export mixes them, the way the editor's `audio.m4a` is made.
fn mixed_sound(
    take: &Path,
    out: &Path,
    with: impl FnOnce(&Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mix = out.with_extension("mix.m4a");
    let result = audio_m4a(take, &mix)
        .map_err(|e| e.context("mixing the recording's sound"))
        .and_then(|()| with(&mix));
    let _ = std::fs::remove_file(&mix);
    result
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

/// Small media made in the test's own folder: a tone (`afconvert`), a picture-only movie
/// (AVAssetWriter) and a take with both.
#[cfg(test)]
pub(super) mod fixtures {
    use std::path::{Path, PathBuf};

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::AllocAnyThread;
    use objc2_av_foundation::{
        AVAssetWriter, AVAssetWriterInput, AVAssetWriterInputPixelBufferAdaptor,
        AVFileTypeQuickTimeMovie, AVMediaTypeAudio, AVMediaTypeVideo,
    };
    use objc2_core_media::{kCMTimeZero, CMTime};
    use objc2_core_video::{kCVPixelFormatType_32BGRA, CVPixelBuffer, CVPixelBufferCreate};
    use objc2_foundation::{NSDictionary, NSNumber, NSString};

    use super::{asset, file_url, finish_writer};

    /// A 440 Hz tone of `ms` as 16-bit WAV at `rate` with `channels`.
    pub fn tone_wav(path: &Path, ms: u32, rate: u32, channels: u16) {
        let frames = rate * ms / 1000;
        let bytes = frames * channels as u32 * 2;
        let mut b = Vec::with_capacity(44 + bytes as usize);
        b.extend(b"RIFF");
        b.extend((36 + bytes).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * channels as u32 * 2).to_le_bytes());
        b.extend((channels * 2).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(bytes.to_le_bytes());
        for i in 0..frames {
            let v = (i as f64 * 440.0 * std::f64::consts::TAU / rate as f64).sin() * 12_000.0;
            for _ in 0..channels {
                b.extend((v as i16).to_le_bytes());
            }
        }
        std::fs::write(path, b).unwrap();
    }

    /// The tone as AAC in an M4A, made by `afconvert`.
    pub fn tone_m4a(dir: &Path, name: &str, ms: u32, rate: u32, channels: u16) -> PathBuf {
        let wav = dir.join(format!("{name}.wav"));
        tone_wav(&wav, ms, rate, channels);
        let out = dir.join(format!("{name}.m4a"));
        let ok = std::process::Command::new("afconvert")
            .args(["-f", "m4af", "-d", "aac"])
            .arg(&wav)
            .arg(&out)
            .status()
            .expect("afconvert")
            .success();
        assert!(ok, "afconvert failed");
        let _ = std::fs::remove_file(wav);
        out
    }

    fn settings(pairs: &[(&str, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
        let keys: Vec<Retained<NSString>> =
            pairs.iter().map(|(k, _)| NSString::from_str(k)).collect();
        let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
        let values: Vec<&AnyObject> = pairs.iter().map(|(_, v)| *v).collect();
        NSDictionary::from_slices(&keys, &values)
    }

    /// A 64x64 H.264 movie of `ms` at 10 fps, no sound.
    pub fn picture_mov(path: &Path, ms: u32) {
        unsafe {
            let mov = AVFileTypeQuickTimeMovie.unwrap();
            let writer = AVAssetWriter::initWithURL_fileType_error(
                AVAssetWriter::alloc(),
                &file_url(path),
                mov,
            )
            .expect("a writer");
            let codec = NSString::from_str("avc1");
            let side = NSNumber::new_u32(64);
            let s = settings(&[
                ("AVVideoCodecKey", &codec),
                ("AVVideoWidthKey", &side),
                ("AVVideoHeightKey", &side),
            ]);
            let input = AVAssetWriterInput::initWithMediaType_outputSettings(
                AVAssetWriterInput::alloc(),
                AVMediaTypeVideo.unwrap(),
                Some(&s),
            );
            let adaptor = AVAssetWriterInputPixelBufferAdaptor::
                assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(
                    &input, None,
                );
            writer.addInput(&input);
            assert!(writer.startWriting());
            writer.startSessionAtSourceTime(kCMTimeZero);
            let frames = ms / 100;
            for i in 0..=frames {
                while !input.isReadyForMoreMediaData() {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                let mut buf: *mut CVPixelBuffer = std::ptr::null_mut();
                let r = CVPixelBufferCreate(
                    None,
                    64,
                    64,
                    kCVPixelFormatType_32BGRA,
                    None,
                    std::ptr::NonNull::from(&mut buf),
                );
                assert_eq!(r, 0);
                let buf = objc2_core_foundation::CFRetained::from_raw(
                    std::ptr::NonNull::new(buf).unwrap(),
                );
                // The last frame is held to `ms`.
                let t = CMTime::new((i * 100).min(ms) as i64, 1000);
                assert!(adaptor.appendPixelBuffer_withPresentationTime(&buf, t));
            }
            input.markAsFinished();
            writer.endSessionAtSourceTime(CMTime::new(ms as i64, 1000));
            finish_writer(&writer).expect("the movie");
        }
    }

    /// A take: a picture of `ms` with a stereo 48 kHz tone of the same length.
    pub fn take_mov(dir: &Path, ms: u32) -> PathBuf {
        let picture = dir.join("picture.mov");
        picture_mov(&picture, ms);
        let tone = tone_m4a(dir, "take_tone", ms, 48_000, 2);
        let take = dir.join("take.mov");
        super::compose(
            &picture,
            Some(&tone),
            None,
            &take,
            unsafe { AVFileTypeQuickTimeMovie.unwrap() },
            &|_| {},
        )
        .expect("the take");
        let _ = std::fs::remove_file(picture);
        let _ = std::fs::remove_file(tone);
        take
    }

    /// Whether the movie has a video track.
    pub fn has_video(path: &Path) -> bool {
        super::first_track(&asset(path), unsafe { AVMediaTypeVideo }).is_some()
    }

    /// The first video track's display transform (a, b, c, d).
    pub fn video_transform(path: &Path) -> (f64, f64, f64, f64) {
        let t =
            super::first_track(&asset(path), unsafe { AVMediaTypeVideo }).expect("a video track");
        let t = unsafe { t.preferredTransform() };
        (t.a, t.b, t.c, t.d)
    }

    /// The first audio track's length in s and its time scale (its sample rate).
    pub fn audio_track(path: &Path) -> Option<(f64, i32)> {
        unsafe {
            #[allow(deprecated)]
            let tracks = asset(path).tracksWithMediaType(AVMediaTypeAudio.unwrap());
            let t = tracks.firstObject()?;
            Some((t.timeRange().duration.seconds(), t.naturalTimeScale()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{audio_track, has_video, take_mov, tone_m4a, video_transform};
    use super::*;
    use crate::recording::macos_rules::JoinStep;
    use crate::recording::sidecar::ExportAudio;

    #[test]
    fn join_sidecar_lasts_the_take() {
        let d = tempfile::tempdir().unwrap();
        let a = tone_m4a(d.path(), "mic_1", 1000, 48_000, 2);
        let b = tone_m4a(d.path(), "mic_3", 1000, 48_000, 2);
        let out = d.path().join("mic.m4a");
        join_sidecar(
            &[
                JoinStep::Insert(a.clone(), 1000),
                JoinStep::Empty(500),
                JoinStep::Insert(b.clone(), 1000),
            ],
            FORMAT,
            &out,
        )
        .expect("joined");
        let ms = duration_ms(&out).expect("a sidecar");
        assert!((2470..=2530).contains(&ms), "joined {ms} ms");
        // Silence at the end (a mic lost before stop) still lasts.
        let tail = d.path().join("tail.m4a");
        join_sidecar(
            &[JoinStep::Insert(a.clone(), 1000), JoinStep::Empty(500)],
            FORMAT,
            &tail,
        )
        .expect("joined");
        let ms = duration_ms(&tail).expect("a sidecar");
        assert!(
            (1470..=1530).contains(&ms),
            "joined with a silent end {ms} ms"
        );
        // Silence at the start (muted from the start of the take), too.
        let head = d.path().join("head.m4a");
        join_sidecar(
            &[JoinStep::Empty(500), JoinStep::Insert(b, 1000)],
            FORMAT,
            &head,
        )
        .expect("joined");
        let ms = duration_ms(&head).expect("a sidecar");
        assert!(
            (1470..=1530).contains(&ms),
            "joined with a silent start {ms} ms"
        );
        // A part longer than its segment is cut to it.
        let cut = d.path().join("cut.m4a");
        join_sidecar(&[JoinStep::Insert(a, 600)], FORMAT, &cut).expect("joined");
        let ms = duration_ms(&cut).expect("a sidecar");
        assert!((570..=630).contains(&ms), "cut to {ms} ms");
        // A source never heard is silence as long as the take.
        let silent = d.path().join("silent.m4a");
        join_sidecar(
            &[JoinStep::Empty(7000), JoinStep::Empty(500)],
            FORMAT,
            &silent,
        )
        .expect("joined");
        let ms = duration_ms(&silent).expect("a sidecar");
        assert!((7470..=7530).contains(&ms), "silence of {ms} ms");
        assert_eq!(audio_track(&silent).map(|t| t.1), Some(48_000));
        // Nothing at all can't be written.
        assert!(join_sidecar(&[], FORMAT, &d.path().join("none.m4a")).is_err());
    }

    /// The silence in a sidecar is in the take's sound format, not a fixed 48 kHz stereo.
    #[test]
    fn join_sidecar_silence_follows_the_sound_format() {
        let d = tempfile::tempdir().unwrap();
        let format = SoundFormat {
            rate: 44_100.0,
            channels: 1,
        };
        let silent = d.path().join("silent.m4a");
        join_sidecar(&[JoinStep::Empty(1500)], format, &silent).expect("joined");
        assert_eq!(audio_track(&silent).map(|t| t.1), Some(44_100));
        // A part with a gap after it: the gap's silence matches the part.
        let a = tone_m4a(d.path(), "mic_1", 1000, 44_100, 1);
        let gap = d.path().join("gap.m4a");
        join_sidecar(
            &[JoinStep::Insert(a, 1000), JoinStep::Empty(500)],
            format,
            &gap,
        )
        .expect("joined");
        let (secs, rate) = audio_track(&gap).expect("a sidecar");
        assert_eq!(rate, 44_100);
        assert!((secs - 1.5).abs() < 0.05, "joined {secs} s");
    }

    const FORMAT: SoundFormat = SoundFormat {
        rate: 48_000.0,
        channels: 2,
    };

    fn trim(start_ms: u64, end_ms: u64) -> Trim {
        Trim { start_ms, end_ms }
    }

    #[test]
    fn export_only_takes_the_sidecar_sound() {
        let d = tempfile::tempdir().unwrap();
        let take = take_mov(d.path(), 2000);
        assert_eq!(audio_track(&take).map(|t| t.1), Some(48_000));
        // Told apart from the take's own sound by its rate.
        let side = tone_m4a(d.path(), "computer", 2000, 22_050, 1);
        let out = d.path().join("video.mp4");
        let seen = std::sync::Mutex::new(Vec::new());
        export_mp4(
            &take,
            trim(500, 1500),
            &ExportAudio::Only(side),
            &out,
            &|p| seen.lock().unwrap().push(p),
        )
        .expect("exported");
        let ms = duration_ms(&out).expect("an mp4");
        assert!((950..=1050).contains(&ms), "exported {ms} ms");
        let (secs, rate) = audio_track(&out).expect("a sound track");
        assert_eq!(rate, 22_050, "the sidecar's sound");
        // A passthrough cut keeps whole AAC packets (46 ms at this rate).
        assert!((secs - 1.0).abs() < 0.1, "sound of {secs} s");
        assert!(has_video(&out));
        assert_eq!(seen.lock().unwrap().last(), Some(&100));
        // Exactly one sound track.
        assert_eq!(audio_tracks(&out), 1);
    }

    /// A sidecar with no sound inside the kept range (it ends before): the video still exports,
    /// with no sound track.
    #[test]
    fn export_only_with_no_sound_in_range_has_no_audio_track() {
        let d = tempfile::tempdir().unwrap();
        let take = take_mov(d.path(), 2000);
        let side = tone_m4a(d.path(), "computer", 500, 48_000, 2);
        let out = d.path().join("video.mp4");
        export_mp4(
            &take,
            trim(1000, 1800),
            &ExportAudio::Only(side),
            &out,
            &|_| {},
        )
        .expect("exported");
        let ms = duration_ms(&out).expect("an mp4");
        assert!((750..=850).contains(&ms), "exported {ms} ms");
        assert!(has_video(&out));
        assert!(!has_audio(&out));
    }

    /// A phone's portrait video keeps its rotation when its sound is muted (composed) too.
    #[test]
    fn compose_keeps_the_pictures_rotation() {
        let d = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/portrait-90.mov");
        let rotation = video_transform(&fixture);
        assert!(
            rotation.1.abs() > 0.5,
            "the fixture is rotated: {rotation:?}"
        );
        let out = d.path().join("video.mp4");
        export_mp4(&fixture, trim(0, 1000), &ExportAudio::Silent, &out, &|_| {}).expect("exported");
        assert_eq!(video_transform(&out), rotation);
    }

    #[test]
    fn export_silent_has_no_audio_track() {
        let d = tempfile::tempdir().unwrap();
        let take = take_mov(d.path(), 2000);
        let out = d.path().join("video.mp4");
        export_mp4(&take, trim(0, 1200), &ExportAudio::Silent, &out, &|_| {}).expect("exported");
        let ms = duration_ms(&out).expect("an mp4");
        assert!((1150..=1250).contains(&ms), "exported {ms} ms");
        assert!(!has_audio(&out));
        assert!(has_video(&out));
        // Nothing muted is the take's own sound, as before.
        let same = d.path().join("same.mp4");
        export_mp4(&take, trim(0, 1200), &ExportAudio::Take, &same, &|_| {}).expect("exported");
        assert_eq!(audio_track(&same).map(|t| t.1), Some(48_000));
    }
}
