//! For the performance measurements (`scripts/perf/`): with `SNAPTOCURSOR_PERF_PIDS` set, logs
//! which page process (pid) serves each window, to stderr, whenever that changes: the WebKit
//! page process on macOS. Windows and Linux have no getter: see their `pids` below.

use tauri::{AppHandle, Manager};

pub fn start(app: &AppHandle) {
    if std::env::var_os("SNAPTOCURSOR_PERF_PIDS").is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = String::new();
        loop {
            // Off the main thread: `with_webview` runs its closure there and we wait for it.
            let mut lines = pids(&app);
            lines.sort();
            let now = lines.join(" ");
            if now != last {
                eprintln!("perf-pids {} {now}", chrono::Utc::now().format("%H:%M:%S"));
                last = now;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

#[cfg(target_os = "macos")]
fn pids(app: &AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_iter()
        .map(|(label, w)| format!("{label}={}", web_pid(&w)))
        .collect()
}

#[cfg(target_os = "macos")]
fn web_pid(w: &tauri::WebviewWindow) -> i32 {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = w.with_webview(move |pw| {
        let wk = pw.inner() as *mut objc2::runtime::AnyObject;
        // SAFETY: the live WKWebView, on the main thread; a private but long-standing getter.
        let pid: i32 = unsafe { objc2::msg_send![&*wk, _webProcessIdentifier] };
        let _ = tx.send(pid);
    });
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .unwrap_or(-1)
}

#[cfg(target_os = "linux")]
fn pids(app: &AppHandle) -> Vec<String> {
    use std::collections::HashSet;
    use std::sync::Mutex;

    // WebKitGTK has no pid getter: like Windows, `perf-pids failed <label>` when the window's web
    // process ends, so ending them one at a time (scripts/perf/linux-map-web-processes.sh) maps them.
    static WATCHED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let mut lines = Vec::new();
    for (label, w) in app.webview_windows() {
        let fresh = WATCHED
            .lock()
            .unwrap()
            .get_or_insert_with(HashSet::new)
            .insert(label.clone());
        if fresh {
            let l = label.clone();
            let _ = w.with_webview(move |pw| {
                use webkit2gtk::WebViewExt;
                pw.inner().connect_web_process_terminated(move |_, reason| {
                    eprintln!(
                        "perf-pids failed {l} {reason:?} {}",
                        chrono::Utc::now().format("%H:%M:%S%.3f")
                    );
                });
            });
        }
        lines.push(label);
    }
    lines
}

static BUILT_AT: std::sync::Mutex<Option<(String, std::time::Instant)>> =
    std::sync::Mutex::new(None);

/// A window is being built to be shown now: [`page_loaded`] logs how long its page took.
pub fn building(label: &str) {
    if std::env::var_os("SNAPTOCURSOR_PERF_PIDS").is_some() {
        *BUILT_AT.lock().unwrap() = Some((label.to_owned(), std::time::Instant::now()));
    }
}

/// The page of `label` finished loading: logs the time since [`building`], if it was that one.
pub fn page_loaded(label: &str) {
    let mut built = BUILT_AT.lock().unwrap();
    if built.as_ref().is_some_and(|(l, _)| l == label) {
        let (_, at) = built.take().unwrap();
        eprintln!(
            "perf-open {label}: page loaded {} ms after the open",
            at.elapsed().as_millis()
        );
    }
}

/// Windows: WebView2 has no per-webview renderer getter that works here (asking
/// `GetProcessExtendedInfos` for a renderer's frames crashed WebView2 158 in our process). So this
/// logs each window's browser pid, and `perf-pids failed <label>` when the window's renderer
/// ends: ending the renderers one at a time (scripts/perf/win-map-renderers.ps1) maps them.
#[cfg(target_os = "windows")]
fn pids(app: &AppHandle) -> Vec<String> {
    use std::collections::HashSet;
    use std::sync::{mpsc, Mutex};
    use webview2_com::ProcessFailedEventHandler;

    static WATCHED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let mut lines = Vec::new();
    for (label, w) in app.webview_windows() {
        let fresh = WATCHED
            .lock()
            .unwrap()
            .get_or_insert_with(HashSet::new)
            .insert(label.clone());
        let (tx, rx) = mpsc::channel();
        let l = label.clone();
        let _ = w.with_webview(move |pw| {
            // SAFETY: the live controller, on the main thread.
            let browser = unsafe {
                pw.controller().CoreWebView2().ok().map(|v| {
                    if fresh {
                        let handler = ProcessFailedEventHandler::create(Box::new(move |_, _| {
                            eprintln!(
                                "perf-pids failed {l} {}",
                                chrono::Utc::now().format("%H:%M:%S%.3f")
                            );
                            Ok(())
                        }));
                        let mut token = Default::default();
                        let _ = v.add_ProcessFailed(&handler, &mut token);
                    }
                    let mut b = 0u32;
                    let _ = v.BrowserProcessId(&mut b);
                    b
                })
            };
            let _ = tx.send(browser);
        });
        let browser = rx.recv_timeout(std::time::Duration::from_secs(2)).ok().flatten();
        lines.push(format!("{label}=browser:{}", browser.unwrap_or(0)));
    }
    lines
}
