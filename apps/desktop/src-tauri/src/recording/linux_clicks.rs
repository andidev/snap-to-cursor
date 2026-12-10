//! Mouse clicks for the Linux recorder, on X11 only: XInput2 raw button presses (buttons 1 to
//! 3) selected on the root window, which X sends whichever window is clicked, with the pointer
//! position from `QueryPointer`. Wayland tells no app about other apps' clicks, so there are
//! none there.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::delivery::linux_rules::SessionKind;
use crate::screenshot::linux_grab::{physical_to_points, session};
use crate::screenshot::Point;

/// How long the thread sleeps when X has no event for it.
const IDLE: Duration = Duration::from_millis(5);

/// Watches clicks until dropped.
pub struct ClickHook {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ClickHook {
    /// Calls `on_click(at, when)` for each press of buttons 1 to 3 anywhere: `at` in points,
    /// `when` as the press reached us. `None` on Wayland, or when X has no XInput 2.1.
    pub fn start(on_click: impl Fn(Point, Instant) + Send + 'static) -> Option<ClickHook> {
        if session() != SessionKind::X11 {
            return None;
        }
        match Self::open() {
            Ok((conn, root)) => {
                let stop = Arc::new(AtomicBool::new(false));
                let stopped = stop.clone();
                let thread = std::thread::Builder::new()
                    .name("recording-clicks".into())
                    .spawn(move || watch(conn, root, &stopped, on_click))
                    .map_err(|e| eprintln!("recording: no click thread: {e}"))
                    .ok()?;
                Some(ClickHook {
                    stop,
                    thread: Some(thread),
                })
            }
            Err(e) => {
                eprintln!("recording: no clicks on X11: {e:#}");
                None
            }
        }
    }

    /// Whether clicks can be watched here: an X11 session whose server has XInput 2.1; probed
    /// once.
    pub fn available() -> bool {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(|| session() == SessionKind::X11 && Self::open().is_ok())
    }

    /// A connection with raw button presses selected on the root window.
    fn open() -> anyhow::Result<(RustConnection, u32)> {
        let (conn, screen) = RustConnection::connect(None)?;
        let root = conn
            .setup()
            .roots
            .get(screen)
            .ok_or_else(|| anyhow::anyhow!("the X server has no screen {screen}"))?
            .root;
        // 2.2 announced, 2.1 needed: from 2.1 on, raw events reach root listeners while another
        // client holds a grab (menus, popups, drags); under 2.0 those clicks never arrive.
        let version = conn.xinput_xi_query_version(2, 2)?.reply()?;
        anyhow::ensure!(
            (version.major_version, version.minor_version) >= (2, 1),
            "the X server has XInput {}.{}, not 2.1",
            version.major_version,
            version.minor_version
        );
        conn.xinput_xi_select_events(
            root,
            &[xinput::EventMask {
                deviceid: xinput::Device::ALL_MASTER.into(),
                mask: vec![xinput::XIEventMask::RAW_BUTTON_PRESS],
            }],
        )?
        .check()?;
        Ok((conn, root))
    }
}

fn watch(conn: RustConnection, root: u32, stop: &AtomicBool, on_click: impl Fn(Point, Instant)) {
    while !stop.load(Ordering::SeqCst) {
        match conn.poll_for_event() {
            Ok(Some(Event::XinputRawButtonPress(ev))) if (1..=3).contains(&ev.detail) => {
                let when = Instant::now();
                let Some(p) = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()) else {
                    continue;
                };
                if let Some(at) = physical_to_points(p.root_x as f64, p.root_y as f64) {
                    on_click(at, when);
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(IDLE),
            Err(e) => {
                eprintln!("recording: the X connection for clicks closed: {e}");
                return;
            }
        }
    }
}

impl Drop for ClickHook {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
