//! The Windows recorder's tests. The `win_` ones need a desktop session, so they are
//! `#[ignore]`: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml -- --ignored win_`.
//! They take one lock, so they record one at a time even when cargo runs them in parallel.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use scap_direct3d::{Capturer, PixelFormat, Settings};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetCursorPos, TranslateMessage, MSG, WINDOW_EX_STYLE,
    WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

use super::*;
use crate::media::{MediaBackend, PlatformMedia};
use crate::recording::model::{Audio, Source};
use crate::recording::recorder::RECORDING_CONTROLS_TITLE;
use crate::recording::sidecar::{path as sidecar_path, ExportAudio, Track};
use crate::recording::test_tone::{rms_by_second, tone_wav};
use crate::recording::windows_encode::file_names;
use crate::recording::windows_encode::tests::{audio_streams, decoded_audio};
use crate::screenshot::{windows_grab, Rect};

static HARDWARE: Mutex<()> = Mutex::new(());

/// One recording at a time, in physical pixels as the app is (tao makes it per-monitor aware).
pub(crate) fn hardware() -> MutexGuard<'static, ()> {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    HARDWARE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The primary display: (id, frame in points, scale, physical top-left).
pub(crate) fn primary() -> (u32, Rect, f64, (i32, i32)) {
    let m = windows_grab::monitors()
        .into_iter()
        .find(|m| m.phys.x == 0 && m.phys.y == 0)
        .expect("a primary display");
    (m.id, m.frame(), m.scale, (m.phys.x, m.phys.y))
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

fn main_display() -> StartOptions {
    options(Source::Display { id: primary().0 })
}

#[derive(Default)]
struct Seen {
    frames: Vec<u64>,
    tap: Vec<(u32, u32, usize, Vec<u8>)>,
    bounds: Vec<(Rect, f64)>,
    clicks: Vec<(crate::screenshot::Point, u64)>,
    other: Vec<String>,
}

fn drain(rx: &Receiver<RecorderEvent>) -> Seen {
    let mut s = Seen::default();
    for ev in rx.try_iter() {
        match ev {
            RecorderEvent::Frame(f) => {
                assert!(f.width.max(f.height) <= 960, "{}x{}", f.width, f.height);
                assert!(f.stride >= f.width as usize * 4);
                assert!(f.bgra.len() >= f.stride * (f.height as usize - 1) + f.width as usize * 4);
                s.frames.push(f.t_ms);
                s.tap.push((f.width, f.height, f.stride, f.bgra));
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
    s
}

fn file_ms(path: &Path) -> u64 {
    (PlatformMedia.video_duration_secs(path).expect("a readable mp4") * 1000.0).round() as u64
}

/// Records `opts` for the spans (ms, paused) and stops.
fn record(r: &WinRecorder, dir: &Path, opts: StartOptions, spans: &[(u64, bool)]) -> (TakeInfo, Seen) {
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

/// A window of this test on its own thread (with a message loop), filled with one colour.
struct TestWindow {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "system" fn test_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

impl TestWindow {
    /// `popup`: a topmost tool window that never takes the focus; else an ordinary window.
    /// `rect` is physical px; `colour` is 0x00BBGGRR.
    fn open(title: &str, rect: (i32, i32, i32, i32), colour: u32, popup: bool) -> TestWindow {
        let (tx, rx) = mpsc::channel();
        let title = HSTRING::from(title);
        let thread = std::thread::spawn(move || unsafe {
            let class = HSTRING::from(format!("SnapToCursorTest{colour:06x}"));
            let wc = WNDCLASSW {
                lpfnWndProc: Some(test_proc),
                lpszClassName: PCWSTR(class.as_ptr()),
                hbrBackground: CreateSolidBrush(COLORREF(colour)),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let (ex, style) = if popup {
                (
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    WS_POPUP | WS_VISIBLE,
                )
            } else {
                (WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW | WS_VISIBLE)
            };
            let (x, y, w, h) = rect;
            let hwnd = CreateWindowExW(ex, &class, &title, style, x, y, w, h, None, None, None, None)
                .expect("a test window");
            tx.send(hwnd.0 as isize).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
        let hwnd = rx.recv().unwrap();
        // Shown and painted before anything records it.
        std::thread::sleep(Duration::from_millis(400));
        TestWindow {
            hwnd,
            thread: Some(thread),
        }
    }

    fn close(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = unsafe {
                PostMessageW(Some(HWND(self.hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0))
            };
            let _ = t.join();
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.close();
    }
}

#[test]
#[ignore]
fn win_capturer_gets_frames_of_the_primary_monitor() {
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let item = monitor_item(monitor).expect("capture item for the primary monitor");
    let settings = Settings {
        is_border_required: Some(false),
        is_cursor_capture_enabled: Some(true),
        crop: Some(D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: 200,
            bottom: 100,
            back: 1,
        }),
        pixel_format: PixelFormat::B8G8R8A8Unorm,
        ..Default::default()
    };
    let (tx, rx) = mpsc::channel();
    let mut capturer = Capturer::new(
        item,
        settings,
        move |frame| {
            let buffer = frame.as_buffer()?;
            let _ = tx.send((buffer.width(), buffer.height(), buffer.data().len()));
            Ok(())
        },
        || Ok(()),
        None,
    )
    .expect("capturer");
    capturer.start().expect("start");
    let got = rx.recv_timeout(Duration::from_secs(2));
    capturer.stop().expect("stop");
    let (w, h, len) = got.expect("a frame within 2 s");
    assert_eq!((w, h), (200, 100));
    assert!(len >= 200 * 4 * 100, "{len} bytes");
}

#[test]
#[ignore]
fn win_records_two_seconds_of_main_display() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    assert!(r.supported());
    // Resume on a running take does nothing: this is just 2 s of recording.
    let (info, seen) = record(&r, dir.path(), main_display(), &[(2000, false)]);
    assert_eq!(info.path, dir.path().join("take.mp4"));
    assert!(info.path.is_file());
    assert!((1700..=2600).contains(&info.duration_ms), "duration {} ms", info.duration_ms);
    let ms = file_ms(&info.path);
    assert!((1700..=2600).contains(&ms), "the file holds {ms} ms");
    assert!(seen.frames.len() >= 20, "only {} frames", seen.frames.len());
    assert!(seen.frames.windows(2).all(|w| w[1] > w[0]), "frame times go back");
    assert!(*seen.frames.last().unwrap() <= info.duration_ms + 100);
    assert_eq!(seen.bounds.len(), 1);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.fps, 30);
    assert_eq!(info.audio, Audio::None);
    let (_, frame, scale, _) = primary();
    let even = |v: f64| ((v * scale).round() as u32) & !1;
    assert_eq!((info.width, info.height), (even(frame.w), even(frame.h)));
    assert_eq!(file_names(dir.path()), ["take.mp4"]);
}

#[test]
#[ignore]
fn win_pause_leaves_out_the_pause() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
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

/// Whatever is on the primary display (often nothing moves): the take still lasts as long as
/// it was recorded, and the tap gets frames all along.
#[test]
#[ignore]
fn win_still_screen_keeps_its_length() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (info, seen) = record(&r, dir.path(), main_display(), &[(2000, false)]);
    assert!(info.duration_ms >= 1700, "duration {} ms", info.duration_ms);
    assert!(file_ms(&info.path) >= 1700);
    let last = *seen.frames.last().expect("tap frames");
    assert!(last >= 1500, "the last tap frame is at {last} ms");
}

#[test]
#[ignore]
fn win_area_records_at_physical_size() {
    let _hw = hardware();
    let (id, frame, scale, _) = primary();
    let rect = Rect {
        x: frame.x + 100.0,
        y: frame.y + 100.0,
        w: 400.0,
        h: 300.0,
    };
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let opts = options(Source::Area { display: id, rect });
    let (info, seen) = record(&r, dir.path(), opts, &[(1000, false)]);
    let even = |v: f64| ((v * scale).round() as u32) & !1;
    assert_eq!((info.width, info.height), (even(400.0), even(300.0)));
    let (b, s) = seen.bounds[0];
    assert!((s - scale).abs() < 1e-9, "scale {s}");
    assert!((b.x - rect.x).abs() <= 1.0 && (b.y - rect.y).abs() <= 1.0, "{b:?}");
    assert!(seen.frames.len() >= 8, "only {} frames", seen.frames.len());
}

fn magenta_pixels(seen: &Seen) -> usize {
    seen.tap
        .iter()
        .map(|(w, h, stride, px)| {
            (0..*h as usize)
                .flat_map(|y| (0..*w as usize).map(move |x| y * stride + x * 4))
                // Magenta, however bright the screen shows it (this one dims it to 141).
                .filter(|&i| px[i] > 100 && px[i + 1] < 30 && px[i + 2] > 100 && px[i].abs_diff(px[i + 2]) < 20)
                .count()
        })
        .sum()
}

/// A magenta window titled as our controls, over the recorded area: in the video without
/// the exclusion, never with it, and back once the take is over.
#[test]
#[ignore]
fn win_excluded_window_is_not_in_frames() {
    let _hw = hardware();
    let (id, frame, scale, origin) = primary();
    let rect = Rect {
        x: frame.x + 100.0,
        y: frame.y + 100.0,
        w: 400.0,
        h: 300.0,
    };
    let phys = |v: f64| (v * scale).round() as i32;
    let _window = TestWindow::open(
        RECORDING_CONTROLS_TITLE,
        (origin.0 + phys(150.0), origin.1 + phys(150.0), phys(200.0), phys(150.0)),
        0x00ff00ff,
        true,
    );
    let r = WinRecorder::new();
    let area = Source::Area { display: id, rect };
    let mut without = options(area.clone());
    without.exclude_window_titles.clear();

    let dir = tempfile::tempdir().unwrap();
    let (_, seen) = record(&r, dir.path(), without.clone(), &[(800, false)]);
    let shown = magenta_pixels(&seen);
    assert!(shown > 1000, "the test window isn't in the video ({shown} magenta px)");

    let dir = tempfile::tempdir().unwrap();
    let (_, seen) = record(&r, dir.path(), options(area), &[(800, false)]);
    assert!(!seen.tap.is_empty());
    assert_eq!(magenta_pixels(&seen), 0, "the controls are in the video");

    // Stop gave the window back to other captures.
    let dir = tempfile::tempdir().unwrap();
    let (_, seen) = record(&r, dir.path(), without, &[(800, false)]);
    assert!(magenta_pixels(&seen) > 1000, "the window stayed excluded");
}

#[test]
#[ignore]
fn win_closed_window_is_source_lost() {
    let _hw = hardware();
    let (_, _, scale, origin) = primary();
    let phys = |v: f64| (v * scale).round() as i32;
    let mut window = TestWindow::open(
        "SnapToCursor test window",
        (origin.0 + phys(120.0), origin.1 + phys(120.0), phys(420.0), phys(300.0)),
        0x0000a000,
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (tx, rx) = mpsc::channel();
    let opts = options(Source::Window {
        id: window.hwnd as usize as u32,
        title: "SnapToCursor test window".into(),
    });
    r.start(dir.path(), opts, tx).expect("start");
    std::thread::sleep(Duration::from_millis(1000));
    window.close();
    let started = Instant::now();
    let mut seen = Seen::default();
    while started.elapsed() < Duration::from_secs(3) && !seen.other.iter().any(|e| e == "source lost") {
        std::thread::sleep(Duration::from_millis(50));
        let more = drain(&rx);
        seen.frames.extend(more.frames);
        seen.bounds.extend(more.bounds);
        seen.other.extend(more.other);
    }
    assert_eq!(seen.other, vec!["source lost".to_string()]);
    let lost_after = started.elapsed();
    let stopping = Instant::now();
    let info = r.stop().expect("stop after the window closed");
    let stop_took = stopping.elapsed();
    eprintln!("lost after {lost_after:?}, stop took {stop_took:?}");
    assert!(lost_after < Duration::from_millis(600), "lost after {lost_after:?}");
    assert!(stop_took < Duration::from_secs(1), "stop took {stop_took:?}");
    // The take ends when the window closed, not when the stop came.
    assert!(info.duration_ms <= 1700, "duration {} ms", info.duration_ms);
    eprintln!(
        "window take: {} ms, {}x{}, {} tap frames, bounds {:?}",
        info.duration_ms,
        info.width,
        info.height,
        seen.frames.len(),
        seen.bounds
    );
    assert!(info.path.is_file());
    assert!(info.duration_ms >= 800, "duration {} ms", info.duration_ms);
    assert!(file_ms(&info.path) >= 800);
    assert!(seen.frames.len() >= 5);
    let (b, s) = seen.bounds[0];
    assert!((b.w * s - info.width as f64).abs() < 24.0, "{b:?} at {s} vs {}", info.width);
}

#[test]
#[ignore]
fn win_click_is_reported_in_take_time() {
    let _hw = hardware();
    let (_, frame, scale, origin) = primary();
    let phys = |v: f64| (v * scale).round() as i32;
    let target = TestWindow::open(
        "SnapToCursor click target",
        (origin.0 + phys(200.0), origin.1 + phys(200.0), phys(100.0), phys(100.0)),
        0x00a0a0a0,
        true,
    );
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    std::thread::sleep(Duration::from_millis(1000));
    let mut was = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut was);
        let _ = SetCursorPos(origin.0 + phys(250.0), origin.1 + phys(250.0));
        let click = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let inputs = [click(MOUSEEVENTF_LEFTDOWN), click(MOUSEEVENTF_LEFTUP)];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(Duration::from_millis(500));
    let info = r.stop().expect("stop");
    unsafe {
        let _ = SetCursorPos(was.x, was.y);
    }
    drop(target);
    let seen = drain(&rx);
    eprintln!("clicks {:?}; take {} ms", seen.clicks, info.duration_ms);
    assert_eq!(seen.clicks.len(), 1, "{:?}", seen.clicks);
    let (at, t_ms) = seen.clicks[0];
    assert!((800..=1400).contains(&t_ms), "the click is at {t_ms} ms");
    assert!((at.x - (frame.x + 250.0)).abs() <= 1.0, "{at:?}");
    assert!((at.y - (frame.y + 250.0)).abs() <= 1.0, "{at:?}");
}

/// A click on a window that doesn't change: Windows.Graphics.Capture sends no frame for it,
/// and the ring must still be in the take at once, and gone after 400 ms.
#[test]
#[ignore]
fn win_click_ring_shows_on_a_still_window() {
    let _hw = hardware();
    let (_, _, scale, origin) = primary();
    let phys = |v: f64| (v * scale).round() as i32;
    let target = TestWindow::open(
        "SnapToCursor still target",
        (origin.0 + phys(200.0), origin.1 + phys(200.0), phys(200.0), phys(200.0)),
        0x00a0a0a0,
        true,
    );
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (tx, rx) = mpsc::channel();
    let opts = options(Source::Window {
        id: target.hwnd as usize as u32,
        title: "SnapToCursor still target".into(),
    });
    let mut was = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut was);
        let _ = SetCursorPos(origin.0 + phys(300.0), origin.1 + phys(300.0));
    }
    r.start(dir.path(), opts, tx).expect("start");
    std::thread::sleep(Duration::from_millis(1000));
    unsafe {
        let click = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let inputs = [click(MOUSEEVENTF_LEFTDOWN), click(MOUSEEVENTF_LEFTUP)];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(Duration::from_millis(800));
    r.stop().expect("stop");
    unsafe {
        let _ = SetCursorPos(was.x, was.y);
    }
    drop(target);
    let seen = drain(&rx);
    assert_eq!(seen.clicks.len(), 1, "{:?}", seen.clicks);
    let t_ms = seen.clicks[0].1;
    let take = crate::recording::take_path(dir.path());
    let times = [(t_ms + 60) as f64 / 1000.0, (t_ms + 500) as f64 / 1000.0];
    let frames = crate::media::windows::WinMedia.frames_between(&take, &times).unwrap();
    let ring = |f: &image::DynamicImage| {
        // The ring's left edge, clear of the cursor arrow (which points down-right).
        let p = f.to_rgb8().get_pixel((phys(100.0) - phys(18.0)) as u32, phys(100.0) as u32).0;
        eprintln!("ring pixel {p:?}");
        p[0] as i32 - p[1] as i32 > 60
    };
    let mut frames = frames.into_iter().map(|f| f.unwrap());
    assert!(ring(&frames.next().unwrap()), "no ring 60 ms after the click");
    assert!(!ring(&frames.next().unwrap()), "the ring is still there after 500 ms");
}

/// Only meaningful with Settings → Privacy → Microphone off for desktop apps: the take records
/// with its (silent) audio track, and no `MicLost` (the session reads `opened()`).
#[test]
#[ignore]
fn win_mic_denied_records_without_audio() {
    let _hw = hardware();
    if crate::recording::windows_audio::mic_permission() != Permission::Denied {
        eprintln!(
            "SKIPPED win_mic_denied_records_without_audio: the microphone isn't blocked in \
             Settings → Privacy → Microphone; turn it off for desktop apps to run this test."
        );
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let mut opts = main_display();
    opts.mic_device = Some("default".into());
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), opts, tx).expect("start with the mic blocked");
    assert_eq!(r.opened(), Some(Opened { mic: false, computer: false }));
    std::thread::sleep(Duration::from_millis(1500));
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert!(info.path.is_file());
    assert!(info.duration_ms >= 1200, "duration {} ms", info.duration_ms);
    assert_eq!(audio_streams(&info.path), 1, "the take has its audio track");
    assert_eq!(info.audio, Audio::None);
}

/// A mic that can't open (here a missing one; the privacy switch acts the same) leaves the
/// take recording with the computer audio: no `MicLost` (the session reads `opened()`), and
/// the audio says so.
#[test]
#[ignore]
fn win_missing_mic_records_computer_audio() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let mut opts = main_display();
    opts.mic_device = Some("no such endpoint".into());
    opts.computer_audio = true;
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), opts, tx).expect("start without the mic");
    assert_eq!(r.opened(), Some(Opened { mic: false, computer: true }));
    std::thread::sleep(Duration::from_millis(1500));
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::Computer);
    let ms = file_ms(&info.path);
    assert!((1200..=2000).contains(&ms), "the file holds {ms} ms");
}

/// Stopping at once still gives a playable take (a black frame when none came yet), and a
/// discarded take leaves nothing behind.
#[test]
#[ignore]
fn win_instant_stop_and_discard() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (tx, _rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    let info = r.stop().expect("an instant stop");
    assert!(info.path.is_file());
    file_ms(&info.path);
    assert!(r.stop().is_err(), "nothing is recording");

    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    std::thread::sleep(Duration::from_millis(500));
    r.pause().expect("pause");
    r.discard();
    assert!(file_names(dir.path()).is_empty(), "{:?}", file_names(dir.path()));
    // The recorder takes the next one.
    let (tx, _rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start again");
    r.discard();
}

/// A take with the mic and computer audio writes each alone beside it (paused time left out,
/// as in the take), and an export with one muted uses the other's; a discarded one leaves
/// neither. Needs a mic and a render endpoint.
#[test]
#[ignore]
fn win_both_sources_write_sidecars() {
    use crate::recording::sidecar::{both, path};
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let mut opts = main_display();
    opts.mic_device = Some("default".into());
    opts.computer_audio = true;
    let (info, _) = record(&r, dir.path(), opts.clone(), &[(800, false), (500, true), (800, false)]);
    if info.audio != Audio::Both {
        eprintln!("SKIPPED win_both_sources_write_sidecars: no mic or no computer audio here");
        return;
    }
    assert!(both(dir.path()), "{:?}", file_names(dir.path()));
    for t in [".mic.m4a.part.mp4", ".computer.m4a.part.mp4"] {
        assert!(!dir.path().join(t).exists(), "{t} is left");
    }
    let computer = path(dir.path(), Track::Computer).unwrap();
    let out = dir.path().join("out.mp4");
    let trim = Trim {
        start_ms: 200,
        end_ms: info.duration_ms - 200,
    };
    r.export_mp4(&info.path, trim, &ExportAudio::Only(computer), &out, &|_| {})
        .expect("an export with the mic muted");
    let ms = file_ms(&out);
    let want = info.duration_ms - 400;
    assert!(ms.abs_diff(want) <= 100, "the export holds {ms} ms, not {want}");

    // Discarded: nothing is left, sidecars included.
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel();
    r.start(dir.path(), opts, tx).expect("start");
    std::thread::sleep(Duration::from_millis(600));
    r.discard();
    assert!(file_names(dir.path()).is_empty(), "{:?}", file_names(dir.path()));
}

/// Plays `wav` from a process outside this one's tree (process loopback leaves this process
/// tree's sound out): a PowerShell `SoundPlayer` that WMI starts.
fn play_apart(wav: &Path) {
    let inner = format!(
        "powershell -NoProfile -Command (New-Object Media.SoundPlayer '{}').PlaySync()",
        wav.display()
    );
    let outer = format!(
        "Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{CommandLine=\"{inner}\"}} | Out-Null"
    );
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &outer])
        .status()
        .expect("powershell");
    assert!(status.success(), "the tone didn't start");
}

/// A take started with no sound; the mic turned on at 2 s and computer audio at 4 s while a
/// tone plays: both are in the take from when they came on (silent before), the sources apart
/// last as the take, and the export has one audio track. Needs a mic and a render endpoint.
#[test]
#[ignore]
fn win_sources_turned_on_mid_take_are_in_the_take() {
    let _hw = hardware();
    let tone_dir = tempfile::tempdir().unwrap();
    let wav = tone_dir.path().join("tone.wav");
    tone_wav(&wav, 9);
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    play_apart(&wav);
    // The tone has begun before the take does.
    std::thread::sleep(Duration::from_millis(700));
    let (tx, rx) = mpsc::channel();
    r.start(dir.path(), main_display(), tx).expect("start");
    assert_eq!(r.opened(), Some(Opened::default()));
    // By take time, which starts at the first frame.
    let take_ms = || r.lock().as_ref().expect("recording").now_ms();
    let at = |ms: u64| {
        while take_ms() < ms {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    at(2000);
    let mic = r.add_mic("default");
    eprintln!("mic turned on: {mic:?}, at {} ms", take_ms());
    at(4000);
    r.add_computer_audio().expect("computer audio turns on");
    eprintln!("computer audio turned on at {} ms", take_ms());
    at(7000);
    let info = r.stop().expect("stop");
    let seen = drain(&rx);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    if mic.is_err() {
        eprintln!("SKIPPED win_sources_turned_on_mid_take_are_in_the_take: no mic here");
        assert_eq!(info.audio, Audio::Computer);
        return;
    }
    assert_eq!(info.audio, Audio::Both);
    let pcm = decoded_audio(&info.path);
    let levels = rms_by_second(&pcm, 48_000, 2);
    eprintln!("take {} ms; level by second {levels:?}", info.duration_ms);
    assert!(levels.len() >= 7, "{} s of sound", levels.len());
    for s in [0, 1] {
        assert!(levels[s] < 0.001, "second {s} has sound before any source was on: {}", levels[s]);
    }
    for s in [5, 6] {
        assert!(levels[s] > 0.01, "second {s} lacks the tone: {}", levels[s]);
    }
    for t in [Track::Mic, Track::Computer] {
        let p = sidecar_path(dir.path(), t).expect("both sidecars");
        let ms = decoded_audio(&p).len() as u64 / 96;
        assert!(ms.abs_diff(info.duration_ms) <= 100, "{t:?} holds {ms} ms, the take {}", info.duration_ms);
    }
    let out = dir.path().join("out.mp4");
    let trim = Trim { start_ms: 0, end_ms: info.duration_ms };
    r.export_mp4(&info.path, trim, &ExportAudio::Take, &out, &|_| {}).expect("export");
    assert_eq!(audio_streams(&out), 1);
}

/// A take with no sound on has a silent audio track; exported silent, it has none; no
/// sidecars are left.
#[test]
#[ignore]
fn win_take_without_sound_exports_silent() {
    let _hw = hardware();
    let dir = tempfile::tempdir().unwrap();
    let r = WinRecorder::new();
    let (info, seen) = record(&r, dir.path(), main_display(), &[(1500, false)]);
    assert!(seen.other.is_empty(), "unexpected events: {:?}", seen.other);
    assert_eq!(info.audio, Audio::None);
    assert_eq!(audio_streams(&info.path), 1, "the take has its audio track");
    assert_eq!(file_names(dir.path()), ["take.mp4"]);
    let out = dir.path().join("out.mp4");
    let trim = Trim { start_ms: 0, end_ms: info.duration_ms };
    r.export_mp4(&info.path, trim, &ExportAudio::Silent, &out, &|_| {}).expect("export");
    assert_eq!(audio_streams(&out), 0);
}
