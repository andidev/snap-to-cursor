//! Token test (scripts/eval/recording-tokens): records one fixture with the app's real
//! recording pipeline, without the GUI. `MacRecorder` + `RecSession` record a window for a
//! fixed time while synthetic clicks land at fixed times, then the session exports the MP4,
//! contact sheet, events and tap into a `rec_<id>/` folder under `--captures`, exactly as the
//! app does. Delivery is a no-op (nothing touches the clipboard), notifications are dropped.
//!
//! ```text
//! cargo run --example record_fixture -- --captures DIR --window-id N --title T --pid P \
//!     --duration-ms 7000 [--prime X,Y] [--click X,Y@MS ...]
//! ```
//! Points are global screen points (top-left origin); `@MS` is when to click, from the
//! moment recording started. `--prime` clicks once before recording, to focus the window.
//! Prints the finished record as JSON on stdout. macOS 15 only.

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("record_fixture runs on macOS only");
    std::process::exit(2);
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
        NSRunningApplication,
    };
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventTapLocation, CGEventType, CGMouseButton,
    };

    use snaptocursor::delivery::LatestCapture;
    use snaptocursor::recording::deliver::Deliver;
    use snaptocursor::recording::macos::{os_supported, MacRecorder};
    use snaptocursor::recording::model::{Format, Source};
    use snaptocursor::recording::recorder::DiskSpace;
    use snaptocursor::recording::session::{RecSession, StopOutcome};
    use snaptocursor::recording::settings::RecordingSettings;
    use snaptocursor::store::Store;

    /// Delivery that does nothing: the eval only needs the store folder.
    struct NoDeliver;

    impl Deliver for NoDeliver {
        fn clipboard_file(
            &self,
            _path: &Path,
            _history: snaptocursor::delivery::History,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        fn clear_clipboard_file(&self, _path: &Path) -> anyhow::Result<()> {
            Ok(())
        }
        fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf> {
            Ok(path.to_path_buf())
        }
        fn to_folder_as(&self, path: &Path, _dir: &Path, _name: &str) -> anyhow::Result<PathBuf> {
            Ok(path.to_path_buf())
        }
    }

    struct Args {
        captures: PathBuf,
        window_id: u32,
        title: String,
        pid: i32,
        duration_ms: u64,
        prime: Option<(f64, f64)>,
        clicks: Vec<(f64, f64, u64)>,
    }

    fn point(s: &str) -> anyhow::Result<(f64, f64)> {
        let (x, y) = s
            .split_once(',')
            .ok_or_else(|| anyhow::anyhow!("a point is X,Y: {s}"))?;
        Ok((x.trim().parse()?, y.trim().parse()?))
    }

    fn parse() -> anyhow::Result<Args> {
        let mut it = std::env::args().skip(1);
        let (mut captures, mut window_id, mut title, mut pid) = (None, None, None, None);
        let (mut duration_ms, mut prime, mut clicks) = (7000, None, vec![]);
        while let Some(a) = it.next() {
            let mut v = || it.next().ok_or_else(|| anyhow::anyhow!("{a} needs a value"));
            match a.as_str() {
                "--captures" => captures = Some(PathBuf::from(v()?)),
                "--window-id" => window_id = Some(v()?.parse()?),
                "--title" => title = Some(v()?),
                "--pid" => pid = Some(v()?.parse()?),
                "--duration-ms" => duration_ms = v()?.parse()?,
                "--prime" => prime = Some(point(&v()?)?),
                "--click" => {
                    let s = v()?;
                    let (p, ms) = s
                        .split_once('@')
                        .ok_or_else(|| anyhow::anyhow!("a click is X,Y@MS: {s}"))?;
                    let (x, y) = point(p)?;
                    clicks.push((x, y, ms.trim().parse()?));
                }
                other => anyhow::bail!("unknown argument {other}"),
            }
        }
        Ok(Args {
            captures: captures.ok_or_else(|| anyhow::anyhow!("--captures is required"))?,
            window_id: window_id.ok_or_else(|| anyhow::anyhow!("--window-id is required"))?,
            title: title.unwrap_or_default(),
            pid: pid.ok_or_else(|| anyhow::anyhow!("--pid is required"))?,
            duration_ms,
            prime,
            clicks,
        })
    }

    /// A left click (down, up) at a global point; `n` is the click count (2 for the second
    /// click of a double click).
    fn click(x: f64, y: f64, n: i64) {
        let at = CGPoint::new(x, y);
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            let ev = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left);
            if let Some(ev) = ev.as_deref() {
                CGEvent::set_integer_value_field(Some(ev), CGEventField::MouseEventClickState, n);
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(ev));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn activate(pid: i32) -> bool {
        match NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            #[allow(deprecated)]
            Some(app) => app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows),
            None => false,
        }
    }

    fn record(args: Args) -> anyhow::Result<serde_json::Value> {
        std::fs::create_dir_all(&args.captures)?;
        let session = RecSession::new(
            Arc::new(Store::new(args.captures.clone())),
            // Not written: a missing file loads the defaults (MP4, show clicks, no audio).
            RecordingSettings::load(&args.captures.join("recording-settings.json")),
            Arc::new(MacRecorder::new()),
            Arc::new(DiskSpace),
            Arc::new(LatestCapture::default()),
            Arc::new(NoDeliver),
        );
        anyhow::ensure!(activate(args.pid), "could not activate pid {}", args.pid);
        std::thread::sleep(Duration::from_millis(400));
        if let Some((x, y)) = args.prime {
            click(x, y, 1);
            std::thread::sleep(Duration::from_millis(400));
        }
        session.ready(Source::Window {
            id: args.window_id,
            title: args.title.clone(),
        })?;
        session.record()?;
        let t0 = Instant::now();
        let mut last: Option<u64> = None;
        for &(x, y, ms) in &args.clicks {
            let at = t0 + Duration::from_millis(ms);
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            // A click within 400 ms of the last one counts as its second click.
            let n = if last.is_some_and(|l| ms.saturating_sub(l) < 400) { 2 } else { 1 };
            eprintln!("click {n} at {x},{y} (+{} ms)", t0.elapsed().as_millis());
            click(x, y, n);
            last = Some(ms);
        }
        let end = t0 + Duration::from_millis(args.duration_ms);
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        let StopOutcome::Editing(init) = session.stop()? else {
            anyhow::bail!("the take skipped the editor");
        };
        eprintln!("stopped: {} ms, exporting", init.duration_ms);
        session.done(Format::Mp4)?;
        session.wait_export();
        let rec = session
            .last_recording()
            .ok_or_else(|| anyhow::anyhow!("no record after the export"))?;
        Ok(serde_json::to_value(&rec)?)
    }

    pub fn main() {
        if !os_supported() {
            eprintln!("recording needs macOS 15");
            std::process::exit(2);
        }
        let args = match parse() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{e:#}");
                std::process::exit(2);
            }
        };
        // The click monitor is installed on the main queue and needs a running app event
        // loop, so the main thread runs NSApplication and the work happens on a worker.
        std::thread::spawn(move || {
            let code = match record(args) {
                Ok(v) => {
                    println!("{}", serde_json::to_string_pretty(&v).unwrap());
                    0
                }
                Err(e) => {
                    eprintln!("record_fixture failed: {e:#}");
                    1
                }
            };
            std::process::exit(code);
        });
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.run();
    }
}
