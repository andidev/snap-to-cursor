//! X11 paste: the window in front (EWMH `_NET_ACTIVE_WINDOW`) and the paste keys through the
//! XTest extension. The key choice and the key order are in `linux_rules.rs`.
//!
//! All calls block the current thread, for a few round trips to the X server at most.

use anyhow::{anyhow, bail, Context};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, GetPropertyReply, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use super::linux_rules::{is_modifier_keysym, x11_key_sequence, Keysym, X11Target};
use super::paste_keys::PasteKey;

fn connect() -> anyhow::Result<(RustConnection, usize)> {
    RustConnection::connect(None).context("could not connect to the X server")
}

fn property(
    conn: &RustConnection,
    window: u32,
    name: Atom,
    ty: impl Into<Atom>,
) -> Option<GetPropertyReply> {
    conn.get_property(false, window, name, ty, 0, 256)
        .ok()?
        .reply()
        .ok()
}

fn atom(conn: &RustConnection, name: &str) -> Option<Atom> {
    let reply = conn.intern_atom(true, name.as_bytes()).ok()?.reply().ok()?;
    Some(reply.atom).filter(|a| *a != x11rb::NONE)
}

/// The window in front: its `WM_CLASS` class (the second string) and the name to show.
/// `None` when no window is active or it is SnapToCursor's own.
pub fn active_target() -> Option<X11Target> {
    let (conn, screen_num) = connect().ok()?;
    let root = conn.setup().roots.get(screen_num)?.root;
    let active = property(
        &conn,
        root,
        atom(&conn, "_NET_ACTIVE_WINDOW")?,
        AtomEnum::WINDOW,
    )?
    .value32()?
    .next()
    .filter(|w| *w != 0)?;
    if let Some(pid_atom) = atom(&conn, "_NET_WM_PID") {
        let pid = property(&conn, active, pid_atom, AtomEnum::CARDINAL)
            .and_then(|r| r.value32().and_then(|mut v| v.next()));
        if pid == Some(std::process::id()) {
            return None;
        }
    }
    let class = property(&conn, active, AtomEnum::WM_CLASS.into(), AtomEnum::STRING)?.value;
    // "instance\0class\0": the class is the second string.
    let wm_class = class
        .split(|b| *b == 0)
        .nth(1)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .filter(|c| !c.is_empty())?;
    let name = super::linux::app_display_name(&wm_class);
    Some(X11Target { wm_class, name })
}

/// Press the paste keys in the window that has the focus.
pub fn press(key: PasteKey) -> anyhow::Result<()> {
    let (conn, screen_num) = connect()?;
    let root = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or_else(|| anyhow!("the X server has no screen {screen_num}"))?
        .root;
    conn.xtest_get_version(2, 2)
        .ok()
        .and_then(|c| c.reply().ok())
        .ok_or_else(|| anyhow!("the X server has no XTest extension"))?;

    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn
        .get_keyboard_mapping(min, max - min + 1)?
        .reply()
        .context("could not read the keyboard mapping")?;
    let width = usize::from(mapping.keysyms_per_keycode);
    if width == 0 {
        bail!("the keyboard mapping is empty");
    }
    let row = |code: u8| {
        let start = usize::from(code - min) * width;
        &mapping.keysyms[start..start + width]
    };

    // Modifiers the owner still holds: keys down in the keymap whose keysyms include a modifier.
    let keymap = conn.query_keymap()?.reply()?.keys;
    let mut held: Vec<(Keysym, u8)> = Vec::new();
    for code in min..=max {
        let down = keymap[usize::from(code / 8)] & (1 << (code % 8)) != 0;
        if !down {
            continue;
        }
        if let Some(k) = row(code).iter().copied().find(|k| is_modifier_keysym(*k)) {
            held.push((k, code));
        }
    }
    let held_syms: Vec<Keysym> = held.iter().map(|(k, _)| *k).collect();

    let keycode = |sym: Keysym| -> anyhow::Result<u8> {
        if let Some((_, code)) = held.iter().find(|(k, _)| *k == sym) {
            return Ok(*code);
        }
        (min..=max)
            .find(|code| row(*code).contains(&sym))
            .ok_or_else(|| anyhow!("no key produces keysym {sym:#x} in this keyboard layout"))
    };

    let sequence = x11_key_sequence(&held_syms, key);
    let events = sequence
        .iter()
        .enumerate()
        .map(|(i, (sym, down))| {
            // The sequence starts with one release per held key, in order: release that very
            // keycode, even when two keys share a keysym.
            let code = match held.get(i) {
                Some((_, code)) => *code,
                None => keycode(*sym)?,
            };
            Ok((code, *down))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    for (code, down) in events {
        let kind = if down {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        conn.xtest_fake_input(kind, code, 0, root, 0, 0, 0)?;
    }
    conn.flush()?;
    // A round trip, so the server has handled every event before we hang up.
    conn.get_input_focus()?
        .reply()
        .context("the X server did not answer after the keys")?;
    Ok(())
}
