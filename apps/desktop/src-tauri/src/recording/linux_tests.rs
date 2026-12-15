//! The Linux recorder's tests. The `lx_` ones need the desktop session, the ScreenCast portal
//! (with a restore token, or someone to answer its dialog) and GStreamer, so they are
//! `#[ignore]`: `lxvm cargo test -- --ignored lx_`. They take one lock, so they record one at a
//! time even when cargo runs them in parallel.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::*;
use crate::media::{MediaBackend, PlatformMedia};
use crate::delivery::linux_rules::SessionKind;
use crate::recording::model::{Audio, Source};
use crate::recording::recorder::RECORDING_CONTROLS_TITLE;
use crate::screenshot::Rect;

static HARDWARE: Mutex<()> = Mutex::new(());

/// One recording at a time.
pub(crate) fn hardware() -> MutexGuard<'static, ()> {
    HARDWARE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The displays as GDK has them, as (display, scale). The app asks GTK through tao; a test
/// has no app, so GTK is started once on a thread of its own and asked there.
fn gdk_displays() -> &'static [(Display, f64)] {
    static DISPLAYS: OnceLock<Vec<(Display, f64)>> = OnceLock::new();
    DISPLAYS.get_or_init(|| {
        std::thread::spawn(|| {
            use gtk::prelude::*;
            gtk::init().expect("GTK starts in the desktop session");
            let display = gtk::gdk::Display::default().expect("a GDK display");
            (0..display.n_monitors())
                .filter_map(|i| display.monitor(i))
                .enumerate()
                .map(|(i, m)| {
                    let g = m.geometry();
                    let frame = Rect {
                        x: g.x() as f64,
                        y: g.y() as f64,
                        w: g.width() as f64,
                        h: g.height() as f64,
                    };
                    let d = Display {
                        id: i as u32 + 1,
                        frame,
                        place: frame,
                    };
                    (d, m.scale_factor() as f64)
                })
                .collect()
        })
        .join()
        .expect("the GDK display list")
    })
}

/// The display at (0, 0): (id, frame in points, scale).
pub(crate) fn primary() -> (u32, Rect, f64) {
    let (d, scale) = gdk_displays()
        .iter()
        .find(|(d, _)| d.frame.x == 0.0 && d.frame.y == 0.0)
        .copied()
        .expect("a display at 0,0");
    (d.id, d.frame, scale)
}

/// A recorder with this launch context's token file and GDK's displays.
pub(crate) fn recorder() -> LinuxRecorder {
    let paths = crate::config::Paths::default_root().unwrap();
    let token = crate::recording::linux_capture::launch_token_file(&paths.screencast_token_file);
    LinuxRecorder::with_displays(token, gdk_displays().iter().map(|(d, _)| *d).collect())
}

fn options(source: Source) -> StartOptions {
    StartOptions {
        source,
        fps: 30,
        mic_device: None,
        computer_audio: false,
        show_clicks: true,
        exclude_window_titles: vec![RECORDING_CONTROLS_TITLE.into()],
    }
}

pub(crate) fn main_display() -> StartOptions {
    options(Source::Display { id: primary().0 })
}

#[derive(Default)]
struct Seen {
    frames: Vec<u64>,
    bounds: Vec<(Rect, f64)>,
    clicks: Vec<(crate::screenshot::Point, u64)>,
    other: Vec<String>,
}

fn drain(rx: &Receiver<RecorderEvent>) -> Seen {
    let mut s = Seen::default();
    drain_into(rx, &mut s);
    s
}

fn drain_into(rx: &Receiver<RecorderEvent>, s: &mut Seen) {
    for ev in rx.try_iter() {
        match ev {
            RecorderEvent::Frame(f) => {
                assert!(f.width.max(f.height) <= 960, "{}x{}", f.width, f.height);
                assert!(f.stride >= f.width as usize * 4);
                assert!(f.bgra.len() >= f.stride * (f.height as usize - 1) + f.width as usize * 4);
                assert!(s.bounds.len() == 1, "a tap frame before the bounds");
                s.frames.push(f.t_ms);
            }
            RecorderEvent::Bounds { rect, scale } => {
                eprintln!("bounds {rect:?} at {scale} px/pt");
                s.bounds.push((rect, scale));
            }
            RecorderEvent::Click { at, t_ms } => s.clicks.push((at, t_ms)),
            RecorderEvent::SourceLost => s.other.push("source lost".into()),
            RecorderEvent::MicLost => s.other.push("mic lost".into()),
            RecorderEvent::MicTurnOnUndone => s.other.push("mic turn-on undone".into()),
            RecorderEvent::ComputerAudioLost => s.other.push("computer audio lost".into()),
            RecorderEvent::Failed(why) => s.other.push(format!("failed: {why}")),
        }
    }
}

fn file_ms(path: &Path) -> u64 {
    (PlatformMedia.video_duration_secs(path).expect("a readable webm") * 1000.0).round() as u64
}

/// Records `opts` for the spans (ms, paused) and stops.
fn record(r: &LinuxRecorder, dir: &Path, opts: StartOptions, spans: &[(u64, bool)]) -> (TakeInfo, Seen) {
    let (tx, rx) = mpsc::channel();
    r.start(dir, opts, tx).expect("start");
    for &(ms, paused) in spans {
        if paused {
            r.pause().expect("pause");
        } else {
            r.resume().expect("resume");
        }
        std::thread::sleep(Duration::from_millis(ms));
    }
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    eprintln!(
        "take {:?}: {} ms ({} ms in the file), {}x{}, {} tap frames ({:?}..{:?}), audio {:?}",
        info.path,
        info.duration_ms,
        file_ms(&info.path),
        info.width,
        info.height,
        seen.frames.len(),
        seen.frames.first(),
        seen.frames.last(),
        info.audio
    );
    (info, seen)
}

#[test]
#[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
fn lx_records_two_seconds_of_main_display() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    // A new process: the portal hasn't answered yet, and the start waits for it.
    let (info, seen) = record(&r, dir.path(), main_display(), &[(2000, false)]);
    assert!(r.supported());
    assert_eq!(info.path, dir.path().join("take.webm"));
    assert!(info.path.is_file());
    assert!((1700..=2600).contains(&info.duration_ms), "duration {} ms", info.duration_ms);
    let ms = file_ms(&info.path);
    assert!((1700..=2600).contains(&ms), "the file holds {ms} ms");
    assert!(seen.frames.len() >= 10, "only {} frames", seen.frames.len());
    assert!(seen.frames.windows(2).all(|w| w[1] > w[0]), "frame times go back");
    assert!(*seen.frames.last().unwrap() <= info.duration_ms + 100);
    assert_eq!(seen.bounds.len(), 1);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.fps, 30);
    assert_eq!(info.audio, Audio::None);
    let (_, frame, scale) = primary();
    let even = |v: f64| ((v * scale).round() as u32) & !1;
    assert_eq!((info.width, info.height), (even(frame.w), even(frame.h)));
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from("take.webm")]);
}

#[test]
#[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
fn lx_pause_leaves_out_the_pause() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let spans = [(1000, false), (1000, true), (1000, false)];
    let (info, seen) = record(&r, dir.path(), main_display(), &spans);
    assert!((1700..=2600).contains(&info.duration_ms), "duration {} ms", info.duration_ms);
    let ms = file_ms(&info.path);
    assert!((1700..=2600).contains(&ms), "the file holds {ms} ms");
    // Take time skips the pause: no gap of a second between tap frames.
    assert!(seen.frames.windows(2).all(|w| w[1] > w[0]), "frame times go back");
    let gap = seen.frames.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
    assert!(gap < 600, "a {gap} ms gap in take time");
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
}

/// Whatever is on the display (on the VM nothing moves, and Mutter sends frames only on
/// damage): the take still lasts as long as it was recorded, and the tap gets frames all along.
#[test]
#[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
fn lx_still_screen_keeps_its_length() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    // A new process: the portal hasn't answered yet, and the start waits for it.
    let (info, seen) = record(&r, dir.path(), main_display(), &[(2000, false)]);
    assert!(r.supported());
    assert!(info.duration_ms >= 1700, "duration {} ms", info.duration_ms);
    let ms = file_ms(&info.path);
    assert!(ms >= 1700, "the file holds {ms} ms");
    let last = *seen.frames.last().expect("tap frames");
    assert!(last >= 1500, "the last tap frame is at {last} ms");
}

#[test]
#[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
fn lx_area_records_at_physical_size() {
    let _hw = hardware();
    let (id, frame, scale) = primary();
    let rect = Rect {
        x: frame.x + 100.0,
        y: frame.y + 100.0,
        w: 400.0,
        h: 300.0,
    };
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let opts = options(Source::Area { display: id, rect });
    let (info, seen) = record(&r, dir.path(), opts, &[(1000, false)]);
    let even = |v: f64| ((v * scale).round() as u32) & !1;
    assert_eq!((info.width, info.height), (even(400.0), even(300.0)));
    assert_eq!(seen.bounds.len(), 1);
    let (b, s) = seen.bounds[0];
    assert!((s - scale).abs() < 0.01, "scale {s}");
    assert!((b.x - rect.x).abs() <= 1.0 && (b.y - rect.y).abs() <= 1.0, "{b:?}");
    assert!(seen.frames.len() >= 8, "only {} frames", seen.frames.len());
}

#[test]
#[ignore = "needs the desktop session, the ScreenCast portal and GStreamer"]
fn lx_window_source_is_refused() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let (tx, _rx) = mpsc::channel();
    let opts = options(Source::Window {
        id: 42,
        title: "Some window".into(),
    });
    let e = r.start(dir.path(), opts, tx).expect_err("a window can't be recorded");
    assert_eq!(e.to_string(), "Window recording isn't available on Linux");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // Nothing is left recording.
    assert!(r.stop().is_err());
}

/// A left click through XTEST at about 1 s.
fn xtest_click(x: i16, y: i16) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt as _, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT};
    use x11rb::protocol::xtest::ConnectionExt as _;
    let (conn, screen) = x11rb::rust_connection::RustConnection::connect(None).expect("X");
    let root = conn.setup().roots[screen].root;
    conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, x, y).unwrap();
    conn.xtest_fake_input(BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0).unwrap();
    conn.xtest_fake_input(BUTTON_RELEASE_EVENT, 1, 0, root, 0, 0, 0).unwrap();
    conn.get_input_focus().unwrap().reply().unwrap();
}

#[test]
#[ignore = "needs an X11 desktop session, the ScreenCast portal and GStreamer"]
fn lx_click_is_reported_in_take_time() {
    let _hw = hardware();
    if linux_grab::session() != SessionKind::X11 {
        eprintln!("SKIPPED lx_click_is_reported_in_take_time: not an X11 session (Wayland has no clicks)");
        return;
    }
    let (_, frame, scale) = primary();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    assert!(r.sees_clicks());
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    std::thread::sleep(Duration::from_millis(1000));
    let phys = |v: f64| (v * scale).round() as i16;
    xtest_click(phys(frame.x + 250.0), phys(frame.y + 250.0));
    std::thread::sleep(Duration::from_millis(500));
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    eprintln!("clicks {:?}; take {} ms", seen.clicks, info.duration_ms);
    assert_eq!(seen.clicks.len(), 1, "{:?}", seen.clicks);
    let (at, t_ms) = seen.clicks[0];
    assert!((800..=1400).contains(&t_ms), "the click is at {t_ms} ms");
    assert!((at.x - (frame.x + 250.0)).abs() <= 1.0, "{at:?}");
    assert!((at.y - (frame.y + 250.0)).abs() <= 1.0, "{at:?}");
}

/// A pointer grab held by another X client (as a menu, a popup or a drag holds one): its
/// clicks still reach the recorder, which needs XInput 2.1's raw events for that.
#[test]
#[ignore = "needs an X11 desktop session, the ScreenCast portal and GStreamer"]
fn lx_click_during_a_grab_is_reported() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt as _, EventMask, GrabMode, GrabStatus};
    let _hw = hardware();
    if linux_grab::session() != SessionKind::X11 {
        eprintln!("SKIPPED lx_click_during_a_grab_is_reported: not an X11 session (Wayland has no clicks)");
        return;
    }
    let (_, frame, scale) = primary();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    std::thread::sleep(Duration::from_millis(800));
    // Another client grabs the pointer, as a menu does.
    let (grabber, screen) = x11rb::rust_connection::RustConnection::connect(None).expect("X");
    let root = grabber.setup().roots[screen].root;
    let grab = grabber
        .grab_pointer(
            false,
            root,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        )
        .unwrap()
        .reply()
        .unwrap();
    assert_eq!(grab.status, GrabStatus::SUCCESS, "the test couldn't grab the pointer");
    let phys = |v: f64| (v * scale).round() as i16;
    xtest_click(phys(frame.x + 300.0), phys(frame.y + 200.0));
    std::thread::sleep(Duration::from_millis(400));
    grabber.ungrab_pointer(x11rb::CURRENT_TIME).unwrap();
    grabber.flush().unwrap();
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    eprintln!("clicks during the grab {:?}; take {} ms", seen.clicks, info.duration_ms);
    assert_eq!(seen.clicks.len(), 1, "{:?}", seen.clicks);
    let (at, _) = seen.clicks[0];
    assert!((at.x - (frame.x + 300.0)).abs() <= 1.0 && (at.y - (frame.y + 200.0)).abs() <= 1.0, "{at:?}");
}

/// The length of a sound file (a sidecar) in ms, as the Discoverer reads it.
fn sound_ms(path: &Path) -> u64 {
    use gstreamer_pbutils as pbutils;
    crate::recording::linux_gst::init().unwrap();
    let uri = gstreamer::glib::filename_to_uri(path, None).unwrap();
    let info = pbutils::Discoverer::new(gstreamer::ClockTime::from_seconds(10))
        .unwrap()
        .discover_uri(&uri)
        .expect("a readable sound");
    info.duration().expect("a sound with a length").nseconds() / 1_000_000
}

/// Whether a file has an audio stream, by GStreamer's Discoverer.
fn has_audio_stream(path: &Path) -> bool {
    audio_streams(path) > 0
}

/// How many audio streams a file has.
fn audio_streams(path: &Path) -> usize {
    use gstreamer_pbutils as pbutils;
    crate::recording::linux_gst::init().unwrap();
    let uri = gstreamer::glib::filename_to_uri(path, None).unwrap();
    let info = pbutils::Discoverer::new(gstreamer::ClockTime::from_seconds(10))
        .unwrap()
        .discover_uri(&uri)
        .expect("a readable take");
    info.audio_streams().len()
}

#[test]
#[ignore = "needs the desktop session, the ScreenCast portal, GStreamer and a Pulse server"]
fn lx_records_computer_audio() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let mut opts = main_display();
    opts.computer_audio = true;
    let (info, seen) = record(&r, dir.path(), opts, &[(1000, false)]);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::Computer);
    assert!(has_audio_stream(&info.path), "the take has no audio stream");
}

/// The mic twin, with the PipeWire virtual source `vmic` (VirtualMic) the VM has.
#[test]
#[ignore = "needs the desktop session, the ScreenCast portal, GStreamer and a virtual source named VirtualMic"]
fn lx_records_the_mic() {
    let _hw = hardware();
    let Some(mic) = mic_devices()
        .into_iter()
        .find(|(id, name)| id.contains("vmic") || name.contains("VirtualMic"))
    else {
        panic!("no virtual mic listed: {:?}", mic_devices());
    };
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let mut opts = main_display();
    opts.mic_device = Some(mic.0);
    let (info, seen) = record(&r, dir.path(), opts, &[(1000, false)]);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::Mic);
    assert!(has_audio_stream(&info.path), "the take has no audio stream");
}

/// Run by hand: remove the token file (`~/.local/share/SnapToCursor-dev/screencast-token*`)
/// and press Esc in the portal's dialog. `start` fails, and nothing is left recording or
/// written. With a token there is no dialog to cancel, so it skips.
#[test]
#[ignore = "needs the portal's dialog cancelled by hand"]
fn lx_cancelled_portal_leaves_nothing() {
    let _hw = hardware();
    let r = recorder();
    if r.token_file.exists() {
        eprintln!(
            "SKIPPED lx_cancelled_portal_leaves_nothing: {} exists, so the portal asks nothing; \
             remove it and cancel the dialog to run this test.",
            r.token_file.display()
        );
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    let e = r.start(dir.path(), main_display(), tx).expect_err("the share was cancelled");
    eprintln!("start failed after {:?}: {e:#}", started.elapsed());
    assert!(!dir.path().join("take.webm").exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(r.stop().is_err(), "nothing is recording");
    let seen = drain(&rx);
    assert!(seen.frames.is_empty() && seen.other.is_empty(), "{:?}", seen.other);
}

/// Run by hand with `SNAPTOCURSOR_STOP_SHARE_TEST=1`: within 60 s of the start, stop the share
/// in GNOME's top bar (the screen-sharing indicator). The take gets one `SourceLost`, and stop
/// still gives a playable take.
#[test]
#[ignore = "needs the screen share stopped by hand"]
fn lx_stopped_share_is_source_lost() {
    let _hw = hardware();
    if std::env::var_os("SNAPTOCURSOR_STOP_SHARE_TEST").is_none() {
        eprintln!("SKIPPED lx_stopped_share_is_source_lost: set SNAPTOCURSOR_STOP_SHARE_TEST=1 and stop the share by hand");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    let started = Instant::now();
    eprintln!("recording: stop the share in the top bar now");
    let mut seen = Seen::default();
    while started.elapsed() < Duration::from_secs(60) && seen.other.is_empty() {
        std::thread::sleep(Duration::from_millis(50));
        drain_into(&rx, &mut seen);
    }
    eprintln!("lost after {:?}", started.elapsed());
    assert_eq!(seen.other, vec!["source lost".to_string()]);
    let stopping = Instant::now();
    let info = r.stop().expect("stop after the share ended");
    eprintln!("stop took {:?}; take {} ms", stopping.elapsed(), info.duration_ms);
    assert!(stopping.elapsed() < Duration::from_secs(3));
    assert!(file_ms(&info.path) > 0);
}

/// A take with the mic and computer audio writes each alone beside it (paused time left out,
/// as in the take), and an export with one muted uses the other's; a discarded one leaves
/// neither. Needs the VM's virtual mic and a Pulse server.
#[test]
#[ignore = "needs the desktop session, the ScreenCast portal, GStreamer, a Pulse server and a virtual source named VirtualMic"]
fn lx_both_sources_write_sidecars() {
    use crate::recording::sidecar::{both, path, ExportAudio, Track};
    let _hw = hardware();
    let Some(mic) = mic_devices()
        .into_iter()
        .find(|(id, name)| id.contains("vmic") || name.contains("VirtualMic"))
    else {
        panic!("no virtual mic listed: {:?}", mic_devices());
    };
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let mut opts = main_display();
    opts.mic_device = Some(mic.0);
    opts.computer_audio = true;
    let (info, _) = record(&r, dir.path(), opts.clone(), &[(800, false), (500, true), (800, false)]);
    assert_eq!(info.audio, Audio::Both);
    assert!(both(dir.path()), "{:?}", std::fs::read_dir(dir.path()).unwrap().collect::<Vec<_>>());
    for t in [".mic.webm.part", ".computer.webm.part"] {
        assert!(!dir.path().join(t).exists(), "{t} is left");
    }
    // Each lasts as the take, paused time left out.
    for t in [Track::Mic, Track::Computer] {
        let ms = sound_ms(&path(dir.path(), t).unwrap());
        let want = info.duration_ms;
        assert!(ms.abs_diff(want) <= 100, "the {t:?} sidecar holds {ms} ms, not {want}");
    }
    let computer = path(dir.path(), Track::Computer).unwrap();
    let out = dir.path().join(format!("out.{}", r.video_ext()));
    let trim = Trim {
        start_ms: 200,
        end_ms: info.duration_ms - 200,
    };
    r.export_mp4(&info.path, trim, &ExportAudio::Only(computer), &out, &|_| {})
        .expect("an export with the mic muted");
    let ms = file_ms(&out);
    let want = info.duration_ms - 400;
    assert!(ms.abs_diff(want) <= 100, "the export holds {ms} ms, not {want}");
    assert!(has_audio_stream(&out), "the export has no sound");

    // Computer audio without the mic: no sidecars.
    let dir = tempfile::tempdir().unwrap();
    let mut alone = opts.clone();
    alone.mic_device = None;
    let (info, _) = record(&r, dir.path(), alone, &[(800, false)]);
    assert_eq!(info.audio, Audio::Computer);
    for t in [Track::Mic, Track::Computer] {
        assert!(path(dir.path(), t).is_none(), "a {t:?} sidecar without the mic");
    }

    // Discarded: nothing is left, sidecars included.
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel();
    r.start(dir.path(), opts, tx).expect("start");
    std::thread::sleep(Duration::from_millis(600));
    r.discard();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// The virtual source `vmic` (VirtualMic) the VM has.
fn vmic() -> String {
    mic_devices()
        .into_iter()
        .find(|(id, name)| id.contains("vmic") || name.contains("VirtualMic"))
        .unwrap_or_else(|| panic!("no virtual mic listed: {:?}", mic_devices()))
        .0
}

/// A tone playing into the default sink (what computer audio records) until dropped.
struct Playing(std::process::Child);

impl Playing {
    fn start(wav: &Path) -> Playing {
        Playing(
            std::process::Command::new("pw-play")
                .arg(wav)
                .spawn()
                .expect("pw-play plays the tone"),
        )
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The take's audio decoded to 48 kHz stereo 16-bit.
fn decode_sound(path: &Path) -> Vec<i16> {
    use gstreamer::prelude::*;
    use gstreamer_app as gst_app;
    crate::recording::linux_gst::init().unwrap();
    let launch = format!(
        "filesrc location=\"{}\" ! matroskademux name=d d.audio_0 ! decodebin ! audioconvert ! audioresample \
         ! audio/x-raw,format=S16LE,rate=48000,channels=2 ! appsink name=out sync=false",
        path.display()
    );
    let pipeline = gstreamer::parse::launch(&launch).expect("a decoding pipeline");
    let pipeline = pipeline.downcast::<gstreamer::Pipeline>().unwrap();
    let sink = pipeline.by_name("out").unwrap().downcast::<gst_app::AppSink>().unwrap();
    pipeline.set_state(gstreamer::State::Playing).expect("decoding starts");
    let mut pcm = Vec::new();
    while let Ok(sample) = sink.pull_sample() {
        let map = sample.buffer().unwrap().map_readable().unwrap();
        let bytes = map.as_slice();
        pcm.extend((0..bytes.len() / 2).map(|i| i16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])));
    }
    let _ = pipeline.set_state(gstreamer::State::Null);
    pcm
}

/// Sources turned on during the take are in it from then on: silence before, the tone after.
/// A mic that came on at 2 s and computer audio at 4 s both end up in the one audio track, and
/// the sources apart last as the take.
#[test]
#[ignore = "needs the desktop session, the ScreenCast portal, GStreamer, a Pulse server and a virtual source named VirtualMic"]
fn lx_sources_turned_on_mid_take_are_in_the_take() {
    use crate::recording::sidecar::{both, path, ExportAudio, Track};
    use crate::recording::test_tone::{rms_by_second, tone_wav};
    let _hw = hardware();
    let mic = vmic();
    let tones = tempfile::tempdir().unwrap();
    let wav = tones.path().join("tone.wav");
    tone_wav(&wav, 9);
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    assert_eq!(r.opened(), Some(Opened::default()));
    let _tone = Playing::start(&wav);
    std::thread::sleep(Duration::from_millis(2000));
    r.add_mic(&mic).expect("the mic turns on");
    std::thread::sleep(Duration::from_millis(2000));
    r.add_computer_audio().expect("computer audio turns on");
    std::thread::sleep(Duration::from_millis(3000));
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    eprintln!("take {} ms, audio {:?}", info.duration_ms, info.audio);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::Both);
    assert!(has_audio_stream(&info.path));

    let levels = rms_by_second(&decode_sound(&info.path), 48_000, 2);
    eprintln!("levels by second: {levels:?}");
    assert!(levels.len() >= 7, "{levels:?}");
    for s in [0, 1] {
        assert!(levels[s] < 0.001, "second {s} isn't silent: {levels:?}");
    }
    for s in [5, 6] {
        assert!(levels[s] > 0.01, "second {s} has no sound: {levels:?}");
    }

    assert!(both(dir.path()), "{:?}", std::fs::read_dir(dir.path()).unwrap().collect::<Vec<_>>());
    for t in [Track::Mic, Track::Computer] {
        let ms = sound_ms(&path(dir.path(), t).unwrap());
        assert!(ms.abs_diff(info.duration_ms) <= 100, "the {t:?} sidecar holds {ms} ms, not {}", info.duration_ms);
    }
    let out = dir.path().join(format!("out.{}", r.video_ext()));
    let trim = Trim { start_ms: 0, end_ms: info.duration_ms };
    r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|_| {}).expect("an export");
    assert_eq!(audio_streams(&out), 1, "one audio track in the export");
}

/// Every take has its audio track, silent when nothing was on; the export without sound has
/// none.
#[test]
#[ignore = "needs the desktop session, the ScreenCast portal, GStreamer and a Pulse server"]
fn lx_take_without_sound_exports_silent() {
    use crate::recording::sidecar::ExportAudio;
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = recorder();
    let (info, seen) = record(&r, dir.path(), main_display(), &[(1500, false)]);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::None);
    assert!(has_audio_stream(&info.path), "the take has no audio track");
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, vec![std::ffi::OsString::from("take.webm")]);
    let out = dir.path().join(format!("out.{}", r.video_ext()));
    let trim = Trim { start_ms: 0, end_ms: info.duration_ms };
    r.export_mp4(&info.path, trim, &ExportAudio::Silent, &out, &|_| {}).expect("a silent export");
    assert!(!has_audio_stream(&out), "the silent export has sound");
}
