//! The Linux grabber: the xdg Screenshot portal takes one image of the whole desktop, cut here
//! into one image per display. It works on GNOME and KDE, on Wayland and X11, for an app
//! outside a sandbox too. GNOME asks the owner once ("Allow Applications to Take
//! Screenshots?") on the first grab and keeps the answer in the permission store; a grab
//! takes about 250 ms after that.
//!
//! Wayland tells no app where other apps' windows are, so the window list is empty: a click
//! takes the display under it and a drag takes an area. The picker overlays are only shown
//! once the image is taken (see `ui::start`), so they are never in it.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use tauri::AppHandle;

use super::linux_rules::{self as rules, Display, Layout, Monitor};
use super::{CapturePermission, DisplayShot, Frozen, Point, Rect, ScreenGrabber};
use crate::delivery::linux_rules::{session_kind, SessionKind};

/// The app, for its display list (GTK's, asked on the main thread).
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Lets the grabber ask for the displays. Call from setup.
pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// How long the portal may take, a first-time dialog included.
const PORTAL_TIMEOUT: Duration = Duration::from_secs(90);
/// How long the permission store may take to answer.
const STORE_TIMEOUT: Duration = Duration::from_secs(2);

pub struct PortalGrabber;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn session() -> SessionKind {
    session_kind(
        env("XDG_SESSION_TYPE").as_deref(),
        env("WAYLAND_DISPLAY").as_deref(),
        env("DISPLAY").as_deref(),
    )
}

/// Screenshots need a desktop session; the portal itself is checked by the grab.
pub fn os_supported() -> bool {
    session() != SessionKind::None
}

impl ScreenGrabber for PortalGrabber {
    fn permission(&self) -> CapturePermission {
        rules::stored_permission(stored_permission().as_deref())
    }

    /// The owner said no once: forget that answer, so the next shortcut asks again.
    fn request_permission(&self) {
        if let Err(e) = forget_permission() {
            eprintln!("screenshot: could not reset the screenshot permission: {e:#}");
        }
    }

    fn grab(&self) -> anyhow::Result<Frozen> {
        let started = Instant::now();
        let displays = displays();
        anyhow::ensure!(!displays.is_empty(), "no display to capture");
        for d in &displays {
            let (f, p) = (d.frame, d.place);
            eprintln!(
                "grab: display {} {}x{} points at {},{} ({}x{} in the {:?} layout)",
                d.id, f.w, f.h, f.x, f.y, p.w, p.h, layout()
            );
        }
        let path = portal_screenshot()?;
        let portal_ms = started.elapsed().as_millis();
        // The portal saves the image (GNOME: in Pictures); it is only ours to read.
        let bytes = std::fs::read(&path);
        if let Err(e) = std::fs::remove_file(&path) {
            eprintln!("screenshot: could not delete {}: {e}", path.display());
        }
        let desktop = image::load_from_memory(&bytes.context("could not read the screenshot")?)
            .context("could not decode the screenshot")?
            .to_rgba8();
        let cuts = rules::cut_desktop(&displays, desktop.width(), desktop.height());
        anyhow::ensure!(!cuts.is_empty(), "the screenshot matched no display");
        let shots = cuts
            .into_iter()
            .map(|c| {
                let (x, y, w, h) = c.px;
                DisplayShot {
                    id: c.id,
                    frame: c.frame,
                    scale: c.scale,
                    image: image::imageops::crop_imm(&desktop, x, y, w, h).to_image(),
                }
            })
            .collect::<Vec<_>>();
        eprintln!(
            "grab: {} displays in {} ms (portal {} ms, image {}x{})",
            shots.len(),
            started.elapsed().as_millis(),
            portal_ms,
            desktop.width(),
            desktop.height(),
        );
        Ok(Frozen {
            displays: shots,
            windows: Vec::new(),
        })
    }
}

/// Runs a future to its end from a plain thread (grabs are called from one), on the app's
/// runtime. Never a runtime of its own: ashpd keeps its D-Bus connection for the whole run, and
/// its tasks run on the runtime that made it, so once a private runtime was dropped every later
/// portal call hung.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

/// Asks the portal for a screenshot without its dialog; returns the file it saved.
fn portal_screenshot() -> anyhow::Result<std::path::PathBuf> {
    use ashpd::desktop::screenshot::Screenshot;
    block_on(async {
        let request = async {
            Screenshot::request()
                .interactive(false)
                .modal(false)
                .send()
                .await?
                .response()
        };
        let shot = tokio::time::timeout(PORTAL_TIMEOUT, request)
            .await
            .map_err(|_| anyhow!("the screenshot portal did not answer"))?
            // Deny answers "other", like a question GNOME refused to show; the store tells them apart.
            .map_err(|e| match e {
                ashpd::Error::Response(_) if denied() => anyhow!("screenshots were not allowed"),
                ashpd::Error::Response(_) => {
                    anyhow!("GNOME didn't let SnapToCursor ask to take screenshots")
                }
                e => anyhow!("the screenshot portal failed: {e}"),
            })?;
        let uri = shot.uri();
        let url = url::Url::parse(uri.as_str()).context("the portal gave no file")?;
        url.to_file_path()
            .map_err(|_| anyhow!("the portal gave no local file: {uri}"))
    })
}

/// Moves the app out of the unit GNOME started it in (`app-gnome-SnapToCursor-<pid>.scope`)
/// into one of its own, `snaptocursor-<pid>.scope`, as a terminal does for each shell. The
/// portals then know it by no app id, like an app started from a terminal: GNOME asks to allow
/// screenshots once, whichever way the app was started, and from the shortcut too. With an app
/// id GNOME shows that question only while the focused window belongs to `<id>.desktop`, which
/// an AppImage started at login never does, so the app could never be allowed. Call first
/// thing, before any thread or child process.
pub fn leave_app_scope() {
    let id = app_id();
    if id.is_empty() {
        return;
    }
    let pid = std::process::id();
    let run = move || -> zbus::Result<()> {
        use zbus::Variant;
        block_on(async {
            let conn = zbus::Connection::session().await?;
            let props: Vec<(&str, Variant)> = vec![
                ("PIDs", Variant::from(vec![pid])),
                ("Description", Variant::from("SnapToCursor")),
            ];
            let aux: Vec<(&str, Vec<(&str, Variant)>)> = Vec::new();
            conn.call_method(
                Some("org.freedesktop.systemd1"),
                "/org/freedesktop/systemd1",
                Some("org.freedesktop.systemd1.Manager"),
                "StartTransientUnit",
                &(format!("snaptocursor-{pid}.scope"), "fail", props, aux),
            )
            .await?;
            Ok(())
        })
    };
    match within(STORE_TIMEOUT, run) {
        Some(Ok(())) => eprintln!("screenshot: left the scope of app id {id}"),
        // The app stays where it was: screenshots then need the README's manual command.
        Some(Err(e)) => eprintln!("screenshot: could not leave the scope of app id {id}: {e}"),
        None => eprintln!("screenshot: systemd did not answer; still in the scope of app id {id}"),
    }
}

/// The id the portals know this process by (see `rules::portal_app_id`).
fn app_id() -> String {
    rules::portal_app_id(&std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default())
}

const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
const STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";

/// What the store holds for this app; `None` when nothing (or no store).
fn stored_permission() -> Option<Vec<String>> {
    use std::collections::HashMap;
    let id = app_id();
    let run = move || -> zbus::Result<Option<Vec<String>>> {
        block_on(async {
            let conn = zbus::Connection::session().await?;
            let reply = conn
                .call_method(
                    Some(STORE),
                    STORE_PATH,
                    Some(STORE),
                    "Lookup",
                    &("screenshot", "screenshot"),
                )
                .await;
            match reply {
                Ok(m) => {
                    let (perms, _data): (HashMap<String, Vec<String>>, zbus::OwnedVariant) =
                        m.body().deserialize()?;
                    Ok(perms.get(&id).cloned())
                }
                // No table or entry yet: nothing stored.
                Err(_) => Ok(None),
            }
        })
    };
    within(STORE_TIMEOUT, run).and_then(Result::ok).flatten()
}

/// Whether the owner answered Deny.
fn denied() -> bool {
    rules::stored_permission(stored_permission().as_deref()) == CapturePermission::Denied
}

/// Deletes the store's answer for this app.
fn forget_permission() -> anyhow::Result<()> {
    let id = app_id();
    let run = move || -> zbus::Result<()> {
        block_on(async {
            let conn = zbus::Connection::session().await?;
            conn.call_method(
                Some(STORE),
                STORE_PATH,
                Some(STORE),
                "DeletePermission",
                &("screenshot", "screenshot", id.as_str()),
            )
            .await?;
            Ok(())
        })
    };
    within(STORE_TIMEOUT, run)
        .ok_or_else(|| anyhow!("the permission store did not answer"))?
        .map_err(Into::into)
}

/// Runs `f` on its own thread and gives up after `limit`: D-Bus calls have no timeout here.
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).ok()
}

/// Every display, as GTK reports them. Ids count from 1 in GTK's order.
fn monitors() -> Vec<Monitor> {
    let Some(app) = APP.get() else {
        return Vec::new();
    };
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, m)| Monitor {
            id: i as u32 + 1,
            x: m.position().x,
            y: m.position().y,
            w: m.size().width,
            h: m.size().height,
            scale: m.scale_factor(),
        })
        .collect()
}

/// Every display's frame in points and its place in the layout.
pub(crate) fn displays() -> Vec<Display> {
    let layout = layout();
    monitors()
        .iter()
        .map(|m| Display {
            id: m.id,
            frame: m.frame(layout),
            place: m.place(),
        })
        .collect()
}

/// Every display's id and frame in points.
pub fn display_frames() -> Vec<(u32, Rect)> {
    displays().iter().map(|d| (d.id, d.frame)).collect()
}

/// Every display's work area in points, by id: without GNOME's top bar, Ubuntu's dock or KDE's
/// panel. GTK on Wayland gives only the whole display, but the compositor also runs Xwayland's
/// window manager and publishes the work areas there, as it does on X11. Empty without an X
/// server or an answer.
pub fn work_areas() -> std::collections::HashMap<u32, Rect> {
    let Ok(Some(cardinals)) = x_work_areas() else {
        return Default::default();
    };
    let x11 = session() == SessionKind::X11;
    let ms = monitors();
    displays()
        .iter()
        .filter_map(|d| {
            let scale = ms.iter().find(|m| m.id == d.id).map_or(1., |m| m.scale);
            let works = rules::work_rects(&cardinals, if x11 { scale } else { 1. });
            Some((d.id, rules::work_area(d, &works)?))
        })
        .collect()
}

/// The root window's `_GTK_WORKAREAS_D<desktop>` (Mutter: one per display), else the current
/// desktop's `_NET_WORKAREA`.
fn x_work_areas() -> anyhow::Result<Option<Vec<u32>>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let (conn, screen) = x11rb::rust_connection::RustConnection::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let atom = |name: &str| -> anyhow::Result<u32> {
        Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    let cardinals = |name: u32| -> anyhow::Result<Vec<u32>> {
        let reply = conn
            .get_property(false, root, name, AtomEnum::CARDINAL, 0, 1024)?
            .reply()?;
        Ok(reply.value32().map(|v| v.collect()).unwrap_or_default())
    };
    let desktop = cardinals(atom("_NET_CURRENT_DESKTOP")?)?
        .first()
        .copied()
        .unwrap_or(0);
    let gtk = cardinals(atom(&format!("_GTK_WORKAREAS_D{desktop}"))?)?;
    if gtk.len() >= 4 {
        return Ok(Some(gtk));
    }
    let net = cardinals(atom("_NET_WORKAREA")?)?;
    let start = desktop as usize * 4;
    Ok(net.get(start..start + 4).map(<[u32]>::to_vec))
}

/// How long an answer about the layout is kept: one shortcut press asks several times.
const LAYOUT_KEPT: Duration = Duration::from_secs(1);
static LAYOUT: Mutex<Option<(Instant, Layout)>> = Mutex::new(None);

/// How the desktop lays out its displays. Only Mutter on Wayland can lay them out in pixels;
/// elsewhere, or without an answer, it is logical.
fn layout() -> Layout {
    if session() != SessionKind::Wayland {
        return Layout::Logical;
    }
    if let Some((at, layout)) = *LAYOUT.lock().unwrap() {
        if at.elapsed() < LAYOUT_KEPT {
            return layout;
        }
    }
    let mode = within(Duration::from_millis(500), mutter_layout_mode).flatten();
    let layout = rules::layout_from_mutter(mode);
    *LAYOUT.lock().unwrap() = Some((Instant::now(), layout));
    layout
}

/// Mutter's `layout-mode`, from DisplayConfig's `GetCurrentState`; `None` without Mutter.
fn mutter_layout_mode() -> Option<u32> {
    use std::collections::HashMap;
    use zbus::OwnedVariant;
    type Props = HashMap<String, OwnedVariant>;
    type Id = (String, String, String, String);
    type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
    type Physical = (Id, Vec<Mode>, Props);
    type Logical = (i32, i32, f64, u32, bool, Vec<Id>, Props);
    let reply = block_on(async {
        let conn = zbus::Connection::session().await?;
        conn.call_method(
            Some("org.gnome.Mutter.DisplayConfig"),
            "/org/gnome/Mutter/DisplayConfig",
            Some("org.gnome.Mutter.DisplayConfig"),
            "GetCurrentState",
            &(),
        )
        .await
    })
    .ok()?;
    let state: zbus::Result<(u32, Vec<Physical>, Vec<Logical>, Props)> = reply.body().deserialize();
    let (_, _, _, props) = state
        .map_err(|e| eprintln!("screenshot: Mutter's display state: {e}"))
        .ok()?;
    u32::try_from(props.get("layout-mode")?.clone()).ok()
}

/// A display's scale; 1 when unknown.
pub fn display_scale(id: u32) -> f64 {
    monitors()
        .iter()
        .find(|m| m.id == id)
        .map_or(1.0, |m| m.scale)
}

/// The display a frame in points is, by its frame (the overlay finds its monitor so).
pub fn monitor_index(frame: Rect) -> Option<usize> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    display_frames()
        .iter()
        .position(|(_, f)| near(f.x, frame.x) && near(f.y, frame.y) && near(f.w, frame.w))
}

/// The mouse pointer in points. Only X11 tells where it is outside our own windows.
pub fn mouse_location() -> Option<Point> {
    if session() != SessionKind::X11 {
        return None;
    }
    let app = APP.get()?;
    let p = app.cursor_position().ok()?;
    physical_to_points(p.x, p.y)
}

/// An X11 root-window position (physical px) in points, through the scale of the display
/// holding it; `None` off every display. Without the app's display list (tests), px are points.
pub fn physical_to_points(x: f64, y: f64) -> Option<Point> {
    let ms = monitors();
    if ms.is_empty() && APP.get().is_none() {
        return Some(Point { x, y });
    }
    let m = ms.iter().find(|m| {
        x >= m.x as f64 && y >= m.y as f64 && x < m.x as f64 + m.w as f64 && y < m.y as f64 + m.h as f64
    })?;
    Some(Point {
        x: x / m.scale,
        y: y / m.scale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run by hand in a desktop session: `cargo test linux_grab -- --ignored --nocapture`.
    /// Without the app there is no display list, so it checks the portal and the store only.
    #[test]
    #[ignore = "needs a desktop session and the screenshot permission"]
    fn the_portal_takes_a_screenshot() {
        eprintln!("stored permission: {:?}", stored_permission());
        let started = Instant::now();
        let path = portal_screenshot().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let img = image::load_from_memory(&bytes).unwrap().to_rgba8();
        eprintln!(
            "portal: {}x{} in {} ms",
            img.width(),
            img.height(),
            started.elapsed().as_millis()
        );
        let first = img.get_pixel(0, 0);
        assert!(img.pixels().any(|p| p != first), "the screenshot is one flat colour");
    }
}
