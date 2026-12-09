//! For the performance measurements (`scripts/perf/`): with `SNAPTOCURSOR_PERF_PIDS` set, logs
//! which WebKit page process (pid) serves each window, to stderr, whenever that changes. macOS
//! only; does nothing otherwise.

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
            let mut lines: Vec<String> = app
                .webview_windows()
                .into_iter()
                .map(|(label, w)| format!("{label}={}", web_pid(&w)))
                .collect();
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

#[cfg(not(target_os = "macos"))]
fn web_pid(_: &tauri::WebviewWindow) -> i32 {
    -1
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
