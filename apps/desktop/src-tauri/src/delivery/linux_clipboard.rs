//! The Linux clipboard owner: puts a capture on the clipboard and keeps serving it, so a paste
//! key sent afterwards (Tasks 5 and 6) finds it. Which route is used is decided once, in
//! `ClipboardOwner::start`:
//!
//! - Wayland with a compositor that offers `ext-data-control` or `wlr-data-control`: the
//!   data-control protocol, through `wl-clipboard-rs`.
//! - Otherwise (an X11 session, or GNOME on Wayland, which has no data-control): this process
//!   owns the X11 `CLIPBOARD` selection. On GNOME Wayland that goes through XWayland, and
//!   Mutter bridges it to Wayland apps.
//!
//! Never GTK: on Wayland it can't take the clipboard without a focused window.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, PropMode, Property, PropertyNotifyEvent, SelectionClearEvent,
    SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass, SELECTION_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::COPY_DEPTH_FROM_PARENT;

use super::linux_rules::SessionKind;

/// How long `set` waits for the selection to be owned.
const SET_TIMEOUT: Duration = Duration::from_secs(2);
/// Data larger than this goes out in INCR chunks (the cap, further lowered to fit the server's
/// maximum request size).
const INCR_THRESHOLD: usize = 256 * 1024;
const INCR_CHUNK: usize = 64 * 1024;
/// An INCR transfer whose requestor has not read for this long is dropped.
const INCR_IDLE: Duration = Duration::from_secs(30);
/// Kept free in a request for its header when sizing property writes.
const REQUEST_MARGIN: usize = 1024;

/// One offered type: its MIME (or X11 target) name and its bytes.
pub type Target = (Cow<'static, str>, Vec<u8>);

/// Owns the clipboard and serves the latest `set` until another client takes it.
pub struct ClipboardOwner {
    inner: Inner,
}

enum Inner {
    X11(X11Owner),
    DataControl(DataControlOwner),
}

impl ClipboardOwner {
    /// Picks the route for `session` (see the module docs). `SessionKind::None` is an error.
    pub fn start(session: SessionKind) -> anyhow::Result<ClipboardOwner> {
        let inner = match session {
            SessionKind::None => bail!("no graphical session"),
            SessionKind::X11 => Inner::X11(X11Owner::start()?),
            SessionKind::Wayland if data_control_available() => {
                Inner::DataControl(DataControlOwner::default())
            }
            SessionKind::Wayland => Inner::X11(X11Owner::start()?),
        };
        Ok(ClipboardOwner { inner })
    }

    /// Replaces the clipboard with `targets` (MIME type, data) and returns once this process
    /// owns it; fails after 2 s.
    pub fn set(&self, targets: Vec<(&'static str, Vec<u8>)>) -> anyhow::Result<()> {
        if targets.is_empty() {
            bail!("nothing to put on the clipboard");
        }
        self.set_targets(
            targets
                .into_iter()
                .map(|(name, data)| (Cow::Borrowed(name), data))
                .collect(),
        )
    }

    /// [`set`](Self::set) with names known only at run time (a clipboard put back). No targets
    /// empties the clipboard: it is owned, offering nothing.
    pub fn set_targets(&self, targets: Vec<Target>) -> anyhow::Result<()> {
        match &self.inner {
            Inner::X11(x) => x.set(targets),
            Inner::DataControl(d) => d.set(targets),
        }
    }

    /// Goes up whenever this owner takes the clipboard and whenever it loses it to another
    /// app, so an unchanged value means the clipboard still holds what was set last.
    pub fn generation(&self) -> i64 {
        match &self.inner {
            Inner::X11(x) => x.generation.load(Ordering::SeqCst),
            Inner::DataControl(d) => d.generation(),
        }
    }

    /// Whether the clipboard is read over data-control (else from the X11 `CLIPBOARD`).
    pub fn uses_data_control(&self) -> bool {
        matches!(self.inner, Inner::DataControl(_))
    }
}

// ---------------------------------------------------------------- Wayland data-control

/// Whether the compositor has a data-control protocol. Reading the clipboard binds it, so a
/// missing protocol (or no connection) is the only "no": an empty clipboard still means "yes".
fn data_control_available() -> bool {
    use wl_clipboard_rs::paste::{get_mime_types, ClipboardType, Error, Seat};
    matches!(
        get_mime_types(ClipboardType::Regular, Seat::Unspecified),
        Ok(_) | Err(Error::ClipboardEmpty | Error::NoMimeType)
    )
}

/// One serving thread per `set`; a new `set` replaces the selection, which ends the old serve.
#[derive(Default)]
struct DataControlOwner {
    last: Mutex<Option<JoinHandle<()>>>,
    sets: AtomicI64,
}

/// The MIME types offered over data-control: `targets` plus the old X11 text names the X11 owner
/// adds (`STRING` and `TEXT`, plain ASCII only). wl-clipboard-rs would add its own text names,
/// but from the first text-like target, which here is `text/uri-list`, so that is turned off.
fn data_control_targets(mut targets: Vec<Target>) -> Vec<Target> {
    let text = targets
        .iter()
        .find(|(name, _)| name.starts_with("text/plain") || *name == "UTF8_STRING")
        .map(|(_, data)| data.clone());
    if let Some(text) = text.filter(|t| t.is_ascii()) {
        for name in ["STRING", "TEXT"] {
            if !targets.iter().any(|(n, _)| n == name) {
                targets.push((Cow::Borrowed(name), text.clone()));
            }
        }
    }
    targets
}

impl DataControlOwner {
    /// Two per set: odd once the latest set's serve has ended (another app took the clipboard).
    fn generation(&self) -> i64 {
        let lost = self
            .last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|h| h.is_finished());
        self.sets.load(Ordering::SeqCst) * 2 + i64::from(lost)
    }

    fn set(&self, targets: Vec<Target>) -> anyhow::Result<()> {
        use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
        if targets.is_empty() {
            use wl_clipboard_rs::copy::{clear, ClipboardType, Seat};
            clear(ClipboardType::Regular, Seat::All)
                .map_err(|e| anyhow!("could not empty the clipboard: {e}"))?;
            self.sets.fetch_add(1, Ordering::SeqCst);
            return Ok(());
        }
        let sources: Vec<MimeSource> = data_control_targets(targets)
            .into_iter()
            .map(|(mime, data)| MimeSource {
                source: Source::Bytes(data.into_boxed_slice()),
                mime_type: MimeType::Specific(mime.to_string()),
            })
            .collect();
        // `prepare_copy_multi` requires foreground mode (it asserts it): we already run it on our
        // own thread, and "foreground" only means the crate spawns none of its own.
        let mut options = Options::new();
        options
            .foreground(true)
            .omit_additional_text_mime_types(true);
        let (tx, rx) = sync_channel::<Result<(), String>>(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let skip = cancelled.clone();
        // Prepared on the serving thread: the prepared copy is not `Send`. A `set` the caller
        // gave up on is skipped if the thread has not started yet.
        let handle = std::thread::spawn(move || {
            if skip.load(Ordering::SeqCst) {
                return;
            }
            match options.prepare_copy_multi(sources) {
                Ok(copy) => {
                    if tx.send(Ok(())).is_ok() {
                        let _ = copy.serve();
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                }
            }
        });
        match rx.recv_timeout(SET_TIMEOUT) {
            Ok(Ok(())) => {
                *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                self.sets.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
            Ok(Err(e)) => Err(anyhow!("the clipboard refused the data: {e}")),
            Err(RecvTimeoutError::Disconnected) => Err(anyhow!(
                "the clipboard thread stopped before taking the clipboard"
            )),
            Err(RecvTimeoutError::Timeout) => {
                cancelled.store(true, Ordering::SeqCst);
                Err(anyhow!("the clipboard did not accept the data in time"))
            }
        }
    }
}

impl Drop for DataControlOwner {
    fn drop(&mut self) {
        let last = self.last.get_mut().unwrap_or_else(|e| e.into_inner());
        if last.as_ref().is_some_and(|h| !h.is_finished()) {
            // Still serving: replace our selection with nothing so the thread returns.
            use wl_clipboard_rs::copy::{clear, ClipboardType, Seat};
            let _ = clear(ClipboardType::Regular, Seat::All);
        }
    }
}

// ---------------------------------------------------------------- X11 selection owner

struct X11Owner {
    generation: Arc<AtomicI64>,
    conn: Arc<RustConnection>,
    win: Window,
    wake: Atom,
    tx: Sender<Cmd>,
    thread: Option<JoinHandle<()>>,
}

enum Cmd {
    Set {
        targets: Vec<Target>,
        reply: SyncSender<Result<(), String>>,
        /// Set by the caller when it stopped waiting; the thread then skips the command.
        cancelled: Arc<AtomicBool>,
    },
    Shutdown,
}

#[derive(Clone, Copy)]
struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    incr: Atom,
    utf8_string: Atom,
    text: Atom,
    integer: Atom,
    /// The client message that wakes the thread.
    wake: Atom,
    /// The property used to read a server timestamp.
    time_prop: Atom,
}

impl Atoms {
    fn intern(conn: &RustConnection) -> anyhow::Result<Atoms> {
        let names: [&[u8]; 8] = [
            b"CLIPBOARD",
            b"TARGETS",
            b"TIMESTAMP",
            b"INCR",
            b"UTF8_STRING",
            b"TEXT",
            b"_SNAPTOCURSOR_WAKE",
            b"_SNAPTOCURSOR_TIME",
        ];
        let cookies: Vec<_> = names
            .iter()
            .map(|n| conn.intern_atom(false, n))
            .collect::<Result<_, _>>()?;
        let mut v = Vec::new();
        for c in cookies {
            v.push(c.reply()?.atom);
        }
        Ok(Atoms {
            clipboard: v[0],
            targets: v[1],
            timestamp: v[2],
            incr: v[3],
            utf8_string: v[4],
            text: v[5],
            integer: AtomEnum::INTEGER.into(),
            wake: v[6],
            time_prop: v[7],
        })
    }
}

impl X11Owner {
    fn start() -> anyhow::Result<X11Owner> {
        let (conn, screen_num) =
            RustConnection::connect(None).context("could not connect to the X server")?;
        let conn = Arc::new(conn);
        let root = conn
            .setup()
            .roots
            .get(screen_num)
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
        let atoms = Atoms::intern(&conn)?;
        conn.flush()?;
        let (tx, rx) = channel();
        let generation = Arc::new(AtomicI64::new(0));
        let server = Server {
            generation: generation.clone(),
            conn: conn.clone(),
            win,
            atoms,
            rx,
            owned: false,
            timestamp: 0,
            offers: Vec::new(),
            incr: Vec::new(),
        };
        let thread = std::thread::Builder::new()
            .name("clipboard-x11".into())
            .spawn(move || server.run())?;
        Ok(X11Owner {
            generation,
            conn,
            win,
            wake: atoms.wake,
            tx,
            thread: Some(thread),
        })
    }

    /// Makes the thread's blocking event wait return, so it looks at its commands.
    fn wake(&self) {
        let ev = ClientMessageEvent::new(32, self.win, self.wake, [0u32; 5]);
        let _ = self
            .conn
            .send_event(false, self.win, EventMask::NO_EVENT, ev);
        let _ = self.conn.flush();
    }

    fn set(&self, targets: Vec<Target>) -> anyhow::Result<()> {
        let (reply, rx) = sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.tx
            .send(Cmd::Set {
                targets,
                reply,
                cancelled: cancelled.clone(),
            })
            .map_err(|_| anyhow!("the clipboard thread has stopped"))?;
        self.wake();
        match rx.recv_timeout(SET_TIMEOUT) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(RecvTimeoutError::Timeout) => {
                cancelled.store(true, Ordering::SeqCst);
                Err(anyhow!(
                    "the X server did not give us the clipboard in time"
                ))
            }
            Err(RecvTimeoutError::Disconnected) => Err(anyhow!("the clipboard thread has stopped")),
        }
    }
}

impl Drop for X11Owner {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        self.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// One offered target.
struct Offer {
    name: Cow<'static, str>,
    atom: Atom,
    data: Arc<Vec<u8>>,
}

/// An INCR transfer in flight to one requestor.
struct Incr {
    requestor: Window,
    property: Atom,
    type_: Atom,
    data: Arc<Vec<u8>>,
    offset: usize,
    last_progress: Instant,
}

/// What a request for one target is answered with.
enum Answer {
    Atoms(Vec<u32>),
    Time(u32),
    Bytes(Atom, Arc<Vec<u8>>),
}

/// The state of the thread that owns the connection.
struct Server {
    /// See [`ClipboardOwner::generation`].
    generation: Arc<AtomicI64>,
    conn: Arc<RustConnection>,
    win: Window,
    atoms: Atoms,
    rx: Receiver<Cmd>,
    owned: bool,
    timestamp: u32,
    offers: Vec<Offer>,
    incr: Vec<Incr>,
}

/// Whether a request or clear stamped `time` is not older than our ownership (0 is
/// `CurrentTime`).
fn not_older(time: u32, owned_since: u32) -> bool {
    time == 0 || (time.wrapping_sub(owned_since) as i32) >= 0
}

impl Server {
    fn run(mut self) {
        loop {
            while let Ok(cmd) = self.rx.try_recv() {
                match cmd {
                    Cmd::Shutdown => return,
                    Cmd::Set {
                        targets,
                        reply,
                        cancelled,
                    } => {
                        if cancelled.load(Ordering::SeqCst) {
                            continue;
                        }
                        let r = self.take_ownership(targets).map_err(|e| format!("{e:#}"));
                        let _ = reply.send(r);
                    }
                }
            }
            self.prune_idle();
            match self.conn.wait_for_event() {
                Ok(ev) => self.dispatch(ev),
                Err(e) => {
                    eprintln!("clipboard: lost the X connection: {e}");
                    return;
                }
            }
        }
    }

    /// Drops INCR transfers whose requestor stopped reading.
    fn prune_idle(&mut self) {
        let now = Instant::now();
        self.incr
            .retain(|t| now.duration_since(t.last_progress) < INCR_IDLE);
    }

    fn take_ownership(&mut self, targets: Vec<Target>) -> anyhow::Result<()> {
        let cookies: Vec<_> = targets
            .iter()
            .map(|(name, _)| self.conn.intern_atom(false, name.as_bytes()))
            .collect::<Result<_, _>>()?;
        let mut offers = Vec::new();
        for (cookie, (name, data)) in cookies.into_iter().zip(targets) {
            offers.push(Offer {
                name,
                atom: cookie.reply()?.atom,
                data: Arc::new(data),
            });
        }
        let time = self.server_time()?;
        self.conn
            .set_selection_owner(self.win, self.atoms.clipboard, time)?;
        self.conn.flush()?;
        let owner = self
            .conn
            .get_selection_owner(self.atoms.clipboard)?
            .reply()?;
        if owner.owner != self.win {
            bail!("another client kept the clipboard");
        }
        self.offers = offers;
        self.timestamp = time;
        self.owned = true;
        self.generation.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// A real server timestamp: append nothing to a property of our own window and read the
    /// time of the `PropertyNotify`. Other events that arrive meanwhile are served as usual.
    fn server_time(&mut self) -> anyhow::Result<u32> {
        let prop = self.atoms.time_prop;
        self.conn
            .change_property8(PropMode::APPEND, self.win, prop, AtomEnum::STRING, &[])?;
        self.conn.flush()?;
        loop {
            match self.conn.wait_for_event()? {
                Event::PropertyNotify(e) if e.window == self.win && e.atom == prop => {
                    return Ok(e.time);
                }
                other => self.dispatch(other),
            }
        }
    }

    fn dispatch(&mut self, ev: Event) {
        match ev {
            Event::SelectionRequest(e) => self.on_request(e),
            Event::SelectionClear(e) => self.on_clear(e),
            Event::PropertyNotify(e) => self.on_property(e),
            _ => {}
        }
    }

    fn on_clear(&mut self, e: SelectionClearEvent) {
        if e.owner == self.win
            && e.selection == self.atoms.clipboard
            && not_older(e.time, self.timestamp)
        {
            // Someone else has it now. Keep the thread for the next `set`; transfers already
            // under way hold their own data.
            self.owned = false;
            self.offers.clear();
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The offered text, for the text targets a plain `text/plain` offer implies.
    fn text(&self) -> Option<Arc<Vec<u8>>> {
        self.offers
            .iter()
            .find(|o| o.name.starts_with("text/plain") || o.name == "UTF8_STRING")
            .map(|o| o.data.clone())
    }

    fn answer_for(&self, target: Atom) -> Option<Answer> {
        let a = &self.atoms;
        if target == a.targets {
            let mut list = vec![a.targets, a.timestamp];
            list.extend(self.offers.iter().map(|o| o.atom));
            if let Some(text) = self.text() {
                if text.is_ascii() {
                    list.extend([AtomEnum::STRING.into(), a.text]);
                }
                list.push(a.utf8_string);
            }
            let mut seen = HashSet::new();
            list.retain(|x| seen.insert(*x));
            return Some(Answer::Atoms(list));
        }
        if target == a.timestamp {
            return Some(Answer::Time(self.timestamp));
        }
        if let Some(o) = self.offers.iter().find(|o| o.atom == target) {
            return Some(Answer::Bytes(target, o.data.clone()));
        }
        let text = self.text()?;
        // STRING and TEXT are Latin-1 for old clients: only offered for plain ASCII.
        if target == Atom::from(AtomEnum::STRING) && text.is_ascii() {
            Some(Answer::Bytes(target, text))
        } else if target == a.text && text.is_ascii() || target == a.utf8_string {
            Some(Answer::Bytes(a.utf8_string, text))
        } else {
            None
        }
    }

    /// The most a property write may carry: INCR cut-off and chunk size both derive from it.
    fn write_limit(&self) -> usize {
        INCR_THRESHOLD.min(
            self.conn
                .maximum_request_bytes()
                .saturating_sub(REQUEST_MARGIN),
        )
    }

    fn on_request(&mut self, e: SelectionRequestEvent) {
        // ICCCM: an obsolete client may send no property; the target names it then.
        let property = if e.property == 0 {
            e.target
        } else {
            e.property
        };
        let answer = if self.owned
            && e.selection == self.atoms.clipboard
            && not_older(e.time, self.timestamp)
        {
            self.answer_for(e.target)
        } else {
            None
        };
        let granted = match answer {
            Some(a) => self.write_answer(e.requestor, property, a),
            None => false,
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if granted { property } else { 0 },
        };
        let _ = self
            .conn
            .send_event(false, e.requestor, EventMask::NO_EVENT, notify);
        let _ = self.conn.flush();
    }

    /// Writes the answer into the requestor's property, or starts an INCR transfer for big
    /// data. Returns whether the request is granted.
    fn write_answer(&mut self, requestor: Window, property: Atom, answer: Answer) -> bool {
        let limit = self.write_limit();
        let sent = match answer {
            Answer::Atoms(list) => self
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    AtomEnum::ATOM,
                    &list,
                )
                .is_ok(),
            Answer::Time(t) => self
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    self.atoms.integer,
                    &[t],
                )
                .is_ok(),
            Answer::Bytes(type_, data) if data.len() <= limit => self
                .conn
                .change_property8(PropMode::REPLACE, requestor, property, type_, &data)
                .is_ok(),
            Answer::Bytes(type_, data) => self.start_incr(requestor, property, type_, data),
        };
        let _ = self.conn.flush();
        sent
    }

    fn start_incr(
        &mut self,
        requestor: Window,
        property: Atom,
        type_: Atom,
        data: Arc<Vec<u8>>,
    ) -> bool {
        let now = Instant::now();
        self.prune_idle();
        self.incr
            .retain(|t| !(t.requestor == requestor && t.property == property));
        // A lower bound for huge data; INCR readers only use the size as a hint.
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let ok = self
            .conn
            .change_window_attributes(
                requestor,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .is_ok()
            && self
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    requestor,
                    property,
                    self.atoms.incr,
                    &[size],
                )
                .is_ok();
        if ok {
            self.incr.push(Incr {
                requestor,
                property,
                type_,
                data,
                offset: 0,
                last_progress: now,
            });
        }
        ok
    }

    /// The requestor deleted the property: it has read the last piece, send the next. After the
    /// data is out, one empty write ends the transfer.
    fn on_property(&mut self, e: PropertyNotifyEvent) {
        if e.state != Property::DELETE {
            return;
        }
        let Some(i) = self
            .incr
            .iter()
            .position(|t| t.requestor == e.window && t.property == e.atom)
        else {
            return;
        };
        let chunk_max = INCR_CHUNK.min(self.write_limit());
        let t = &mut self.incr[i];
        let end = (t.offset + chunk_max).min(t.data.len());
        let ok = self
            .conn
            .change_property8(
                PropMode::REPLACE,
                t.requestor,
                t.property,
                t.type_,
                &t.data[t.offset..end],
            )
            .is_ok();
        let finished = t.offset == t.data.len();
        t.offset = end;
        t.last_progress = Instant::now();
        if finished || !ok {
            let t = self.incr.swap_remove(i);
            // Keep watching the window while another transfer to it is running.
            if !self.incr.iter().any(|o| o.requestor == t.requestor) {
                let _ = self.conn.change_window_attributes(
                    t.requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                );
            }
        }
        let _ = self.conn.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delivery::linux_rules::{clipboard_targets, session_kind};
    use crate::store::CaptureKind;
    use std::path::Path;
    use std::process::Command;

    /// The tests share one real clipboard, so they run one at a time.
    static CLIPBOARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn session() -> SessionKind {
        let get = |k: &str| std::env::var(k).ok();
        session_kind(
            get("XDG_SESSION_TYPE").as_deref(),
            get("WAYLAND_DISPLAY").as_deref(),
            get("DISPLAY").as_deref(),
        )
    }

    /// Read one MIME type back the way another app would: `wl-paste` on Wayland, `xclip` on X11.
    fn read(mime: &str) -> Vec<u8> {
        let out = if session() == SessionKind::Wayland {
            Command::new("wl-paste")
                .args(["--no-newline", "--type", mime])
                .output()
        } else {
            Command::new("xclip")
                .args(["-selection", "clipboard", "-t", mime, "-o"])
                .output()
        }
        .expect("wl-paste or xclip is installed");
        assert!(out.status.success(), "reading {mime} failed: {out:?}");
        out.stdout
    }

    fn png(extra: usize) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend((0..extra).map(|i| (i % 251) as u8));
        v
    }

    fn photo(path: &Path, extra: usize) -> Vec<(&'static str, Vec<u8>)> {
        clipboard_targets(
            CaptureKind::Photo,
            path,
            Some(png(extra)),
            Some(vec![0xff, 0xd8, 1]),
        )
    }

    #[test]
    fn none_session_is_an_error() {
        assert!(ClipboardOwner::start(SessionKind::None).is_err());
    }

    fn names(targets: &[Target]) -> Vec<&str> {
        targets.iter().map(|(n, _)| n.as_ref()).collect()
    }

    fn owned(targets: Vec<(&'static str, Vec<u8>)>) -> Vec<Target> {
        targets.into_iter().map(|(n, d)| (Cow::Borrowed(n), d)).collect()
    }

    #[test]
    fn data_control_adds_old_text_names_from_the_path() {
        let path = Path::new("/home/u/Pictures/a.jpg");
        let out = data_control_targets(owned(photo(path, 10)));
        assert_eq!(
            names(&out),
            [
                "image/png",
                "image/jpeg",
                "text/uri-list",
                "x-special/gnome-copied-files",
                "text/plain;charset=utf-8",
                "UTF8_STRING",
                "text/plain",
                "STRING",
                "TEXT",
            ]
        );
        let string = &out.iter().find(|(n, _)| *n == "STRING").unwrap().1;
        assert_eq!(string.as_slice(), path.to_string_lossy().as_bytes());
    }

    #[test]
    fn data_control_offers_no_latin1_names_for_non_ascii_text() {
        let path = Path::new("/home/u/Bilder/größe.jpg");
        let out = data_control_targets(owned(photo(path, 10)));
        assert!(!names(&out).contains(&"STRING"));
        assert!(!names(&out).contains(&"TEXT"));
        assert!(names(&out).contains(&"UTF8_STRING"));
    }

    /// Over data-control the clipboard lists the same names the X11 owner answers `TARGETS` with.
    #[test]
    #[ignore = "needs a desktop session"]
    fn data_control_offers_the_x11_targets() {
        let _guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        if session() != SessionKind::Wayland || !data_control_available() {
            eprintln!("no data-control here; skipped");
            return;
        }
        let owner = ClipboardOwner::start(session()).unwrap();
        let path = std::env::temp_dir().join("snap-clip-targets.jpg");
        owner.set(photo(&path, 100)).unwrap();
        let out = Command::new("wl-paste")
            .arg("--list-types")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let mut got: Vec<String> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        got.sort();
        let mut want: Vec<String> = names(&data_control_targets(owned(photo(&path, 100))))
            .into_iter()
            .map(str::to_string)
            .collect();
        want.sort();
        assert_eq!(got, want);
        assert_eq!(read("STRING"), path.to_string_lossy().as_bytes());
    }

    #[test]
    #[ignore = "needs a desktop session"]
    fn clipboard_survives_second_read() {
        let _guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let owner = ClipboardOwner::start(session()).unwrap();
        let path = std::env::temp_dir().join("snap-clip-survives.jpg");
        owner.set(photo(&path, 2000)).unwrap();
        let want = path.to_string_lossy().into_owned().into_bytes();
        assert_eq!(read("text/plain"), want);
        assert_eq!(read("text/plain"), want);
        assert!(read("image/png").starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(read("text/uri-list").starts_with(b"file://"));
    }

    #[test]
    #[ignore = "needs a desktop session"]
    fn set_twice_replaces() {
        let _guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let owner = ClipboardOwner::start(session()).unwrap();
        let a = std::env::temp_dir().join("snap-clip-first.jpg");
        let b = std::env::temp_dir().join("snap-clip-second.jpg");
        owner.set(photo(&a, 100)).unwrap();
        owner.set(photo(&b, 100)).unwrap();
        assert_eq!(read("text/plain"), b.to_string_lossy().as_bytes());
    }

    #[test]
    #[ignore = "needs a desktop session"]
    fn serves_again_after_another_app_takes_it() {
        use std::io::Write;
        use std::process::Stdio;
        let _guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let owner = ClipboardOwner::start(session()).unwrap();
        let a = std::env::temp_dir().join("snap-clip-a.jpg");
        let b = std::env::temp_dir().join("snap-clip-b.jpg");
        owner.set(photo(&a, 100)).unwrap();
        assert_eq!(read("text/plain"), a.to_string_lossy().as_bytes());
        // Another app copies.
        let mut other = if session() == SessionKind::Wayland {
            // In the foreground, so `kill` below ends the process that serves the copy. The type
            // is given: wl-copy 2.2.1 on KDE offers a garbled MIME name when it guesses.
            Command::new("wl-copy")
                .args(["--foreground", "--type", "text/plain"])
                .stdin(Stdio::piped())
                .spawn()
        } else {
            Command::new("xclip")
                .args(["-selection", "clipboard", "-i"])
                .stdin(Stdio::piped())
                .spawn()
        }
        .expect("wl-copy or xclip is installed");
        other
            .stdin
            .take()
            .unwrap()
            .write_all(b"from another app")
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(read("text/plain"), b"from another app");
        owner.set(photo(&b, 100)).unwrap();
        assert_eq!(read("text/plain"), b.to_string_lossy().as_bytes());
        let _ = other.kill();
        let _ = other.wait();
    }

    #[test]
    #[ignore = "needs a desktop session"]
    fn large_png_uses_incr() {
        let _guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let owner = ClipboardOwner::start(session()).unwrap();
        let path = std::env::temp_dir().join("snap-clip-large.jpg");
        let big = png(3 * 1024 * 1024);
        owner
            .set(clipboard_targets(
                CaptureKind::Photo,
                &path,
                Some(big.clone()),
                None,
            ))
            .unwrap();
        assert!(read("image/png") == big, "large PNG came back different");
    }
}
