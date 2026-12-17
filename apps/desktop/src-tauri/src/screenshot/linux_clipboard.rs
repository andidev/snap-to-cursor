//! The Linux clipboard for screenshots: `image/png`, and snapshot/restore of whatever the
//! clipboard held before. Writing goes through the delivery's [`ClipboardOwner`] (its own
//! instance), which keeps serving the image after the editor closes. Reading uses the same
//! route: data-control where the compositor has it, else the X11 `CLIPBOARD` selection, which
//! GNOME on Wayland bridges to Wayland apps through XWayland. The change count is the owner's
//! generation: it moves when we take the clipboard and when another app takes it from us.

use std::borrow::Cow;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

use super::{ClipboardSnapshot, History, ScreenshotClipboard};
use crate::delivery::linux_rules::{desktop_is_gnome, no_history_target, NO_HISTORY_MIME};
use crate::delivery::linux_clipboard::ClipboardOwner;

/// How long one type may take to arrive from the app that owns the clipboard.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
/// A snapshot keeps at most this much; types past it are left out.
const SNAPSHOT_LIMIT: usize = 64 * 1024 * 1024;

/// Types that describe the selection instead of holding its content.
fn is_meta_target(name: &str) -> bool {
    matches!(
        name,
        "TARGETS"
            | "TIMESTAMP"
            | "MULTIPLE"
            | "SAVE_TARGETS"
            | "DELETE"
            | "INSERT_SELECTION"
            | "INSERT_PROPERTY"
            | "LENGTH"
    ) || name.starts_with("_")
}

#[derive(Default)]
pub struct LinuxClipboard {
    owner: Mutex<Option<ClipboardOwner>>,
}

impl LinuxClipboard {
    /// Runs `f` with the owner, starting it on first use.
    fn with_owner<T>(&self, f: impl FnOnce(&ClipboardOwner) -> T) -> anyhow::Result<T> {
        let mut owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if owner.is_none() {
            *owner = Some(
                ClipboardOwner::start(super::linux_grab::session())
                    .context("could not open the clipboard")?,
            );
        }
        Ok(f(owner.as_ref().expect("started above")))
    }

    fn read_all(&self) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
        if self.with_owner(ClipboardOwner::uses_data_control)? {
            read_data_control()
        } else {
            read_x11()
        }
    }
}

impl ScreenshotClipboard for LinuxClipboard {
    fn snapshot(&self) -> ClipboardSnapshot {
        let change_count = self.change_count();
        let types = self.read_all().unwrap_or_else(|e| {
            eprintln!("screenshot: could not read the clipboard; it can't be put back later: {e:#}");
            Vec::new()
        });
        ClipboardSnapshot {
            // One item, as on X11 and Wayland.
            items: if types.is_empty() {
                Vec::new()
            } else {
                vec![types]
            },
            change_count,
        }
    }

    fn write_png(&self, png: &[u8], history: History) -> anyhow::Result<i64> {
        let mut targets = vec![("image/png", png.to_vec())];
        if history == History::Skip {
            targets.push(no_history_target());
        }
        self.with_owner(|o| {
            o.set(targets)
                .context("could not write the screenshot to the clipboard")?;
            Ok(o.generation())
        })?
    }

    fn change_count(&self) -> i64 {
        self.with_owner(ClipboardOwner::generation).unwrap_or(0)
    }

    fn honors_no_history(&self) -> bool {
        !desktop_is_gnome(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
    }

    fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()> {
        let mut targets: Vec<_> = snap
            .items
            .iter()
            .flatten()
            .filter(|(name, _)| name != NO_HISTORY_MIME)
            .map(|(name, data)| (Cow::Owned(name.clone()), data.clone()))
            .collect();
        // What is put back is in clipboard history already.
        if !targets.is_empty() {
            let (name, data) = no_history_target();
            targets.push((Cow::Borrowed(name), data));
        }
        self.with_owner(|o| o.set_targets(targets))?
    }
}

/// Every type of the clipboard over data-control.
fn read_data_control() -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    use std::io::Read;
    use wl_clipboard_rs::paste::{get_contents, get_mime_types, ClipboardType, Error, MimeType, Seat};
    let types = match get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
        Ok(t) => t,
        Err(Error::ClipboardEmpty | Error::NoMimeType) => return Ok(Vec::new()),
        Err(e) => return Err(anyhow!("could not list the clipboard: {e}")),
    };
    let mut out = Vec::new();
    let mut total = 0;
    for t in types {
        if is_meta_target(&t) {
            continue;
        }
        let Ok((mut pipe, _)) =
            get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Specific(&t))
        else {
            continue;
        };
        let mut data = Vec::new();
        if pipe.read_to_end(&mut data).is_ok() && total + data.len() <= SNAPSHOT_LIMIT {
            total += data.len();
            out.push((t, data));
        }
    }
    Ok(out)
}

/// Every type of the X11 `CLIPBOARD` selection, read as another app would read it.
fn read_x11() -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let (conn, screen) = RustConnection::connect(None).context("could not connect to the X server")?;
    let root = conn
        .setup()
        .roots
        .get(screen)
        .context("the X server reported no such screen")?
        .root;
    let win = conn.generate_id()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?;
    let intern = |n: &[u8]| -> anyhow::Result<Atom> { Ok(conn.intern_atom(false, n)?.reply()?.atom) };
    let reader = Reader {
        conn: &conn,
        win,
        clipboard: intern(b"CLIPBOARD")?,
        incr: intern(b"INCR")?,
        prop: intern(b"_SNAPTOCURSOR_READ")?,
    };
    let result = reader.read_all(intern(b"TARGETS")?);
    let _ = conn.destroy_window(win);
    let _ = conn.flush();
    result
}

struct Reader<'a> {
    conn: &'a RustConnection,
    win: Window,
    clipboard: Atom,
    incr: Atom,
    prop: Atom,
}

impl Reader<'_> {
    fn read_all(&self, targets: Atom) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
        let owner = self.conn.get_selection_owner(self.clipboard)?.reply()?.owner;
        if owner == NONE {
            return Ok(Vec::new());
        }
        let Some(list) = self.convert(targets)? else {
            return Ok(Vec::new());
        };
        let atoms: Vec<Atom> = list.as_chunks::<4>().0.iter().map(|c| u32::from_ne_bytes(*c)).collect();
        let mut out = Vec::new();
        let mut total = 0;
        for atom in atoms {
            let name = match self.conn.get_atom_name(atom)?.reply() {
                Ok(r) => String::from_utf8_lossy(&r.name).into_owned(),
                Err(_) => continue,
            };
            if is_meta_target(&name) || out.iter().any(|(n, _)| *n == name) {
                continue;
            }
            match self.convert(atom) {
                Ok(Some(data)) if total + data.len() <= SNAPSHOT_LIMIT => {
                    total += data.len();
                    out.push((name, data));
                }
                Ok(_) => {}
                Err(e) => eprintln!("screenshot: could not read clipboard type {name}: {e:#}"),
            }
        }
        Ok(out)
    }

    /// Waits for an event `want` picks, up to the read timeout. X11 has no wait with a
    /// timeout, so it polls.
    fn wait_for(&self, mut want: impl FnMut(&Event) -> bool) -> anyhow::Result<Event> {
        let deadline = Instant::now() + READ_TIMEOUT;
        loop {
            while let Some(ev) = self.conn.poll_for_event()? {
                if want(&ev) {
                    return Ok(ev);
                }
            }
            if Instant::now() >= deadline {
                return Err(anyhow!("the app that owns the clipboard did not answer"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// One target's bytes; `None` when the owner refused it.
    fn convert(&self, target: Atom) -> anyhow::Result<Option<Vec<u8>>> {
        self.conn
            .convert_selection(self.win, self.clipboard, target, self.prop, CURRENT_TIME)?;
        self.conn.flush()?;
        let ev = self.wait_for(|e| matches!(e, Event::SelectionNotify(n) if n.requestor == self.win))?;
        let Event::SelectionNotify(n) = ev else {
            unreachable!()
        };
        if n.property == NONE {
            return Ok(None);
        }
        let reply = self
            .conn
            .get_property(true, self.win, self.prop, AtomEnum::ANY, 0, u32::MAX / 4)?
            .reply()?;
        self.conn.flush()?;
        if reply.type_ != self.incr {
            return Ok(Some(reply.value));
        }
        // INCR: the owner writes the data in pieces, each after we delete the last; an empty
        // piece ends it. Deleting the INCR property above asked for the first piece.
        let mut data = Vec::new();
        loop {
            self.wait_for(|e| {
                matches!(e, Event::PropertyNotify(p)
                    if p.window == self.win && p.atom == self.prop && p.state == Property::NEW_VALUE)
            })?;
            let piece = self
                .conn
                .get_property(true, self.win, self.prop, AtomEnum::ANY, 0, u32::MAX / 4)?
                .reply()?;
            self.conn.flush()?;
            if piece.value.is_empty() {
                return Ok(Some(data));
            }
            data.extend_from_slice(&piece.value);
            if data.len() > SNAPSHOT_LIMIT {
                return Err(anyhow!("too large to keep"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn meta_targets_are_left_out() {
        assert!(is_meta_target("TARGETS"));
        assert!(is_meta_target("SAVE_TARGETS"));
        assert!(is_meta_target("_GTK_TEXT_BUFFER_CONTENTS"));
        assert!(!is_meta_target("image/png"));
        assert!(!is_meta_target("UTF8_STRING"));
        assert!(!is_meta_target("text/plain;charset=utf-8"));
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([229, 72, 77, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// One type as another app reads it (`wl-paste` on Wayland, `xclip` on X11).
    fn paste(mime: &str) -> Vec<u8> {
        let wayland = super::super::linux_grab::session()
            == crate::delivery::linux_rules::SessionKind::Wayland;
        let out = if wayland {
            Command::new("wl-paste").args(["--no-newline", "--type", mime]).output()
        } else {
            Command::new("xclip").args(["-selection", "clipboard", "-t", mime, "-o"]).output()
        }
        .expect("wl-paste or xclip is installed");
        out.stdout
    }

    /// Uses the real clipboard, so it runs by hand in a desktop session:
    /// `cargo test linux_clipboard -- --ignored --nocapture`. It puts the clipboard back after.
    #[test]
    #[ignore = "needs a desktop session"]
    fn png_round_trip_and_restore() {
        let clip = LinuxClipboard::default();
        let original = clip.snapshot();
        clip.restore(&ClipboardSnapshot {
            items: vec![vec![
                ("text/plain;charset=utf-8".into(), b"before the screenshot".to_vec()),
                ("UTF8_STRING".into(), b"before the screenshot".to_vec()),
            ]],
            change_count: 0,
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let snap = clip.snapshot();
        eprintln!(
            "snapshot types: {:?}",
            snap.items.iter().flatten().map(|(t, d)| (t, d.len())).collect::<Vec<_>>()
        );
        assert!(snap
            .items
            .iter()
            .flatten()
            .any(|(_, d)| d == b"before the screenshot"));
        assert_eq!(snap.change_count, clip.change_count());

        let png = tiny_png();
        let after = clip.write_png(&png, History::Skip).unwrap();
        assert_eq!(after, clip.change_count());
        assert_ne!(after, snap.change_count);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(paste("image/png"), png);

        clip.restore(&snap).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        // A type the snapshot holds: over data-control (KDE) the types come back exactly as they
        // were, and `text/plain` alone isn't one of them; X11 converts.
        assert_eq!(paste("UTF8_STRING"), b"before the screenshot");

        // Another app copying moves the change count.
        let before = clip.change_count();
        // In the foreground (`-quiet`), so `kill` below ends the process that serves the copy.
        let mut other = Command::new("xclip")
            .args(["-selection", "clipboard", "-i", "-quiet"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("xclip is installed");
        {
            use std::io::Write;
            let mut stdin = other.stdin.take().unwrap();
            stdin.write_all(b"other").unwrap();
        }
        std::thread::sleep(Duration::from_millis(500));
        let moved = clip.change_count() != before;
        let _ = other.kill();
        let _ = other.wait();
        assert!(moved, "another app's copy did not move the change count");

        clip.restore(&original).unwrap();
    }
}
