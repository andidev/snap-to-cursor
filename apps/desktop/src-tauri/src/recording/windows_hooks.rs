//! The Windows recorder's helpers around the capture: the global click hook (`WH_MOUSE_LL`
//! on its own thread), keeping our own controls out of the capture (display affinity), and
//! the 250 ms poll that re-applies that and follows a recorded window's bounds.
//!
//! Everything here only sends on the session's channel; nothing calls back into the session.

use std::cell::RefCell;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{anyhow, Context};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EnumWindows, GetMessageW, GetWindowDisplayAffinity,
    GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindow, PeekMessageW,
    PostThreadMessageW, SetWindowDisplayAffinity, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN,
};
use windows::Win32::System::Threading::GetCurrentThreadId;

use super::capture_rules::windows_to_exclude;
use super::windows_capture::{lock, phys_to_points, qpc_seconds, window_bounds, Shared};
use crate::recording::recorder::RecorderEvent;

/// How often our controls are kept out again and a recorded window's bounds are read.
const POLL: Duration = Duration::from_millis(250);

thread_local! {
    /// The take the hook on this thread reports to.
    static HOOKED: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            wparam.0 as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        )
    {
        // When the click happened, on the clock frames are stamped with.
        let ts = qpc_seconds();
        // SAFETY: for HC_ACTION, `lparam` points at the event's MSLLHOOKSTRUCT.
        let pt = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
        HOOKED.with(|h| {
            if let Some(shared) = h.borrow().as_ref() {
                shared.click(pt.x, pt.y, ts);
            }
        });
    }
    // SAFETY: passes the event on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// A low-level mouse hook on its own thread (it needs a message loop), sending `Click`.
pub(super) struct ClickHook {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl ClickHook {
    pub fn start(shared: Arc<Shared>) -> anyhow::Result<ClickHook> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("recording-clicks".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: plain calls on this thread; the hook is removed before it ends.
                unsafe {
                    // Makes this thread's message queue, so WM_QUIT can be posted to it.
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    HOOKED.with(|h| *h.borrow_mut() = Some(shared));
                    let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) {
                        Ok(hook) => hook,
                        Err(e) => {
                            let _ = tx.send(Err(anyhow!("the click hook: {e}")));
                            return;
                        }
                    };
                    let _ = tx.send(Ok(GetCurrentThreadId()));
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(hook);
                    HOOKED.with(|h| *h.borrow_mut() = None);
                }
            })
            .context("starting the click hook")?;
        match rx.recv() {
            Ok(Ok(thread_id)) => Ok(ClickHook {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(anyhow!("the click hook thread ended"))
            }
        }
    }

    /// Removes the hook and ends its thread.
    pub fn stop(&mut self) {
        if let Some(t) = self.thread.take() {
            // SAFETY: posts to the hook's own thread, whose queue exists.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = t.join();
        }
    }
}

impl Drop for ClickHook {
    fn drop(&mut self) {
        self.stop();
    }
}

/// This process's top-level windows (hidden ones too) as (handle, title).
fn own_windows() -> Vec<(isize, String)> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<isize>) };
        let mut pid = 0u32;
        // SAFETY: a plain query with an out-parameter.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == std::process::id() {
            found.push(hwnd.0 as isize);
        }
        true.into()
    }
    let mut hwnds: Vec<isize> = Vec::new();
    // SAFETY: the callback only pushes into `hwnds`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut hwnds as *mut Vec<isize> as isize)) };
    hwnds
        .into_iter()
        .map(|h| {
            let mut buf = [0u16; 256];
            // SAFETY: the buffer's length is passed with it. InternalGetWindowText reads the
            // title without sending WM_GETTEXT, so a busy UI thread (WebView2) can't block us.
            let n = unsafe { InternalGetWindowText(HWND(h as _), &mut buf) };
            (h, String::from_utf16_lossy(&buf[..n.max(0) as usize]))
        })
        .collect()
}

/// Keeps our own windows with the given titles (the recording controls, the picker) out of
/// every capture, and gives the ones it changed back on `reset`.
pub(super) struct Exclusion {
    titles: Vec<String>,
    /// Windows we set to WDA_EXCLUDEFROMCAPTURE that were WDA_NONE before.
    changed: Vec<isize>,
}

impl Exclusion {
    pub fn new(titles: Vec<String>) -> Exclusion {
        Exclusion {
            titles,
            changed: Vec::new(),
        }
    }

    /// Excludes the matching windows, new ones too (the controls may open after the start).
    pub fn apply(&mut self) {
        if self.titles.is_empty() {
            return;
        }
        let windows = own_windows();
        let own = std::process::id() as i32;
        let listed: Vec<(i32, String)> = windows.iter().map(|(_, t)| (own, t.clone())).collect();
        for i in windows_to_exclude(&listed, own, &self.titles) {
            let hwnd = windows[i].0;
            let mut was = 0u32;
            // SAFETY: plain calls on a window of this process.
            unsafe {
                let _ = GetWindowDisplayAffinity(HWND(hwnd as _), &mut was);
                if was == WDA_EXCLUDEFROMCAPTURE.0 {
                    continue;
                }
                match SetWindowDisplayAffinity(HWND(hwnd as _), WDA_EXCLUDEFROMCAPTURE) {
                    Ok(()) if was == WDA_NONE.0 => self.changed.push(hwnd),
                    Ok(()) => {}
                    Err(e) => eprintln!("recording: can't keep {:?} out: {e}", windows[i].1),
                }
            }
        }
    }

    /// Gives the windows we excluded back to other captures (a screen share, say).
    pub fn reset(&mut self) {
        for hwnd in self.changed.drain(..) {
            // SAFETY: plain calls; a window closed meanwhile only fails them.
            unsafe {
                if IsWindow(Some(HWND(hwnd as _))).as_bool() {
                    let _ = SetWindowDisplayAffinity(HWND(hwnd as _), WDA_NONE);
                }
            }
        }
    }
}

impl Drop for Exclusion {
    /// Our windows never stay excluded, even when the poll thread never ran.
    fn drop(&mut self) {
        self.reset();
    }
}

/// Every 250 ms: our controls kept out, and a recorded window's bounds followed (`Bounds`
/// when they change). Ending it resets the exclusion.
pub(super) struct Poll {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Poll {
    pub fn start(shared: Arc<Shared>, mut exclusion: Exclusion, window: Option<isize>) -> Poll {
        let (stop, rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("recording-poll".into())
            .spawn(move || {
                loop {
                    exclusion.apply();
                    if let Some(hwnd) = window {
                        follow(&shared, hwnd);
                    }
                    match rx.recv_timeout(POLL) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => break,
                    }
                }
                exclusion.reset();
            });
        let thread = match thread {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("recording: no poll thread: {e}");
                None
            }
        };
        Poll {
            stop: Some(stop),
            thread,
        }
    }

    pub fn stop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Poll {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Sends `Bounds` when the recorded window moved, resized or changed display.
fn follow(shared: &Shared, hwnd: isize) {
    // SAFETY: plain queries on a handle that may be stale.
    if !unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool() {
        // WGC doesn't always raise Closed for a destroyed window.
        shared.source_lost();
        return;
    }
    // SAFETY: as above. A minimised window keeps its last bounds.
    if unsafe { IsIconic(HWND(hwnd as _)) }.as_bool() {
        return;
    }
    let Some(b) = window_bounds(hwnd) else {
        return;
    };
    let Some((rect, scale)) = phys_to_points(b, &shared.monitors) else {
        return;
    };
    if rect.w < 1.0 || rect.h < 1.0 {
        return;
    }
    let mut g = lock(&shared.geometry);
    // Recording px per point: less than the display's for a window past H.264's limits.
    let scale = scale * g.px_per_phys;
    let moved =(rect.x - g.rect.x).abs() > 0.5
        || (rect.y - g.rect.y).abs() > 0.5
        || (rect.w - g.rect.w).abs() > 0.5
        || (rect.h - g.rect.h).abs() > 0.5
        || (scale - g.scale).abs() > 1e-3;
    if moved {
        g.rect = rect;
        g.scale = scale;
        g.origin = (b.left, b.top);
        drop(g);
        shared.send(RecorderEvent::Bounds { rect, scale });
    }
}
