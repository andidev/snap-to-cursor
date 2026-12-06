//! The Linux recorder's video: a ScreenCast portal session (Monitor sources, the cursor
//! embedded, persisted with a restore token in `screencast-token`, mode 0600) whose PipeWire
//! stream a GStreamer `pipewiresrc ! videoconvert ! appsink` (BGRx) pipeline reads. The area is
//! cut out of each frame where it arrives (a slice of the mapped frame, no copy): the frame size
//! is only known once the stream has negotiated, and may change mid-take.

use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use gst::prelude::*;
use gst_video::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;

use super::linux_gst::{bus_error, init, make, reach};
use super::linux_rules::{crop_box, pick_stream, StreamInfo};
use crate::delivery::linux_wayland::{delete_token, dismiss_requests, read_token, write_token};
use crate::platform::dbus_block_on;
use crate::screenshot::linux_rules::Display;
use crate::screenshot::Rect;

/// How long one portal call (other than Start) may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Start may take: with no token (or one the portal no longer knows) it waits for the
/// person to answer the dialog.
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long closing the session may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the stream may take to agree on a frame format once the pipeline plays.
const CAPS_TIMEOUT: Duration = Duration::from_secs(5);
/// A Start that took longer than this showed the portal's dialog (a restored grant answers in
/// about 300 ms).
const ASKED_AFTER: Duration = Duration::from_millis(900);
/// How long the portal's dialog takes to fade out after Share: the take waits it out, or its
/// first frames held the fading dialog (seen on GNOME 46).
const DIALOG_FADE: Duration = Duration::from_millis(500);

/// Whether a Start showed the dialog: there was no token, or it took as long as a person does.
fn asked_for_share(had_token: bool, took: Duration) -> bool {
    !had_token || took > ASKED_AFTER
}

/// What to say when the portal refuses even a session, from `XDG_SESSION_TYPE` and
/// `XDG_CURRENT_DESKTOP`: KDE's portal shares the screen only under KWin on Wayland, and on
/// Plasma X11 it refuses with "Portal request didn't succeed", which says nothing.
fn refused_session_hint(session_type: &str, desktop: &str) -> Option<&'static str> {
    let kde = desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE"));
    (kde && session_type.eq_ignore_ascii_case("x11"))
        .then_some("KDE Plasma shares the screen only in a Wayland session: log in to Plasma (Wayland)")
}

/// Why this session can't share the screen, known up front (`refused_session_hint` for this
/// session): recording is off, and Settings says why.
pub fn refused_here() -> Option<&'static str> {
    let env = |k| std::env::var(k).unwrap_or_default();
    refused_session_hint(&env("XDG_SESSION_TYPE"), &env("XDG_CURRENT_DESKTOP"))
}

/// What the portal hands back for one Start.
struct Shared {
    conn: zbus::Connection,
    session: Session<Screencast>,
    streams: Vec<StreamInfo>,
    token: Option<String>,
}

impl Shared {
    async fn close(&self) {
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, self.session.close()).await;
    }
}

/// Why a Start gave no streams: the portal refused (cancelled, or a token it rejected without
/// asking) or something else (no portal, a timeout, D-Bus).
enum ShareFailure {
    Refused(anyhow::Error),
    Other(anyhow::Error),
}

impl ShareFailure {
    fn error(self) -> anyhow::Error {
        match self {
            ShareFailure::Refused(e) | ShareFailure::Other(e) => e,
        }
    }
}

/// One ScreenCast session through Start, with `token` to restore a grant without the dialog.
async fn share(token: Option<&str>) -> Result<Shared, ShareFailure> {
    let other = |e: anyhow::Error| ShareFailure::Other(e);
    // Our own connection (not ashpd's shared one), so a Start nobody answers can be closed on it.
    let opened = tokio::time::timeout(CALL_TIMEOUT, async {
        let conn = zbus::Connection::session().await?;
        let portal = Screencast::with_connection(conn.clone()).await?;
        anyhow::Ok((conn, portal))
    })
    .await;
    let (conn, portal) = match opened {
        Ok(Ok(opened)) => opened,
        Ok(Err(e)) => return Err(other(e.context("no ScreenCast portal"))),
        Err(_) => return Err(other(anyhow!("the ScreenCast portal didn't answer"))),
    };
    let session = match tokio::time::timeout(CALL_TIMEOUT, portal.create_session(Default::default())).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            return Err(other(match refused_here() {
                Some(hint) => anyhow!("{hint} ({e})"),
                None => anyhow!("the ScreenCast portal refused a session: {e}"),
            }));
        }
        Err(_) => return Err(other(anyhow!("the ScreenCast portal didn't answer"))),
    };
    let mut shared = Shared {
        conn,
        session,
        streams: Vec::new(),
        token: None,
    };
    let options = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(true)
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token);
    match tokio::time::timeout(CALL_TIMEOUT, portal.select_sources(&shared.session, options)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            shared.close().await;
            return Err(other(anyhow!("the ScreenCast portal refused the sources: {e}")));
        }
        Err(_) => {
            shared.close().await;
            return Err(other(anyhow!("the ScreenCast portal didn't answer")));
        }
    }
    let started = tokio::time::timeout(START_TIMEOUT, async {
        portal
            .start(&shared.session, None, Default::default())
            .await?
            .response()
    })
    .await;
    let streams = match started {
        Ok(Ok(streams)) => streams,
        Ok(Err(ashpd::Error::Response(e))) => {
            shared.close().await;
            return Err(ShareFailure::Refused(anyhow!("the screen share was refused ({e})")));
        }
        Ok(Err(e)) => {
            shared.close().await;
            return Err(other(anyhow!("the screen share failed: {e}")));
        }
        Err(_) => {
            // Closing the session alone leaves the dialog on screen; closing its request doesn't.
            dismiss_requests(&shared.conn).await;
            shared.close().await;
            return Err(other(anyhow!("nobody answered the screen share dialog")));
        }
    };
    shared.token = streams.restore_token().map(str::to_owned);
    shared.streams = streams
        .streams()
        .iter()
        .map(|s| StreamInfo {
            node: s.pipe_wire_node_id(),
            place: s.position(),
            size: s.size(),
        })
        .collect();
    Ok(shared)
}

/// The PipeWire remote of a started session.
async fn open_remote(shared: &Shared) -> anyhow::Result<OwnedFd> {
    let portal = tokio::time::timeout(CALL_TIMEOUT, Screencast::with_connection(shared.conn.clone()))
        .await
        .map_err(|_| anyhow!("the ScreenCast portal didn't answer"))??;
    tokio::time::timeout(
        CALL_TIMEOUT,
        portal.open_pipe_wire_remote(&shared.session, Default::default()),
    )
    .await
    .map_err(|_| anyhow!("the ScreenCast portal didn't answer"))?
    .context("could not open the screen's PipeWire stream")
}

fn describe(streams: &[StreamInfo]) -> String {
    let list: Vec<String> = streams
        .iter()
        .map(|s| format!("node {} at {:?} size {:?}", s.node, s.place, s.size))
        .collect();
    format!("[{}]", list.join(", "))
}

/// The ScreenCast token file for this launch context: one per context, as for the
/// RemoteDesktop token (`delivery::linux_rules::portal_launch_key`), so a run from a terminal
/// doesn't cost the autostart its grant.
pub fn launch_token_file(base: &Path) -> PathBuf {
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    crate::delivery::linux_rules::portal_token_file(
        base,
        crate::delivery::linux_rules::portal_launch_key(&cgroup).as_deref(),
    )
}

/// Where an ask of the portal is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Probe {
    /// Not asked, or the last ask got no answer (an error, or a timeout).
    Unasked,
    Asking,
    Answered(bool),
}

/// The ScreenCast portal's answer, asked on a thread of its own and kept once the portal gave
/// one. At login the portal may still be starting: a timeout or an error kept for the run left
/// recording off until a restart, and asking on the main thread held up the app's start.
struct PortalProbe {
    state: Mutex<Probe>,
    changed: Condvar,
}

impl PortalProbe {
    const fn new() -> Self {
        PortalProbe {
            state: Mutex::new(Probe::Unasked),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Probe> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The portal's answer, if it gave one; never waits. Otherwise `ask` runs on a new thread
    /// (unless an ask already runs) and its answer is kept when there is one.
    fn get<F>(&'static self, ask: F) -> Option<bool>
    where
        F: FnOnce() -> Option<bool> + Send + 'static,
    {
        {
            let mut st = self.state();
            match *st {
                Probe::Answered(a) => return Some(a),
                Probe::Asking => return None,
                Probe::Unasked => *st = Probe::Asking,
            }
        }
        let spawned = std::thread::Builder::new()
            .name("portal-probe".into())
            .spawn(move || self.settle(ask()));
        if let Err(e) = spawned {
            eprintln!("recording: can't ask the ScreenCast portal: {e}");
            self.settle(None);
        }
        None
    }

    fn settle(&self, answer: Option<bool>) {
        *self.state() = answer.map_or(Probe::Unasked, Probe::Answered);
        self.changed.notify_all();
    }

    /// As `get`, then waits up to `limit` for the ask to end.
    fn wait<F>(&'static self, ask: F, limit: Duration) -> Option<bool>
    where
        F: FnOnce() -> Option<bool> + Send + 'static,
    {
        if let Some(a) = self.get(ask) {
            return Some(a);
        }
        let st = self.state();
        let (st, _) = self
            .changed
            .wait_timeout_while(st, limit, |s| *s == Probe::Asking)
            .unwrap_or_else(|e| e.into_inner());
        match *st {
            Probe::Answered(a) => Some(a),
            _ => None,
        }
    }
}

static PORTAL: PortalProbe = PortalProbe::new();

/// One ask: whether AvailableSourceTypes has Monitor; None when the portal didn't answer.
fn ask_portal() -> Option<bool> {
    let types = dbus_block_on(async {
        tokio::time::timeout(CALL_TIMEOUT, async {
            Screencast::new().await.ok()?.available_source_types().await.ok()
        })
        .await
        .ok()
        .flatten()
    });
    if types.is_none() {
        eprintln!("recording: the ScreenCast portal didn't answer; asking again later");
    }
    types.map(|t| t.contains(SourceType::MONITOR))
}

/// Whether the ScreenCast portal is there (AvailableSourceTypes has Monitor). Never waits:
/// false until the portal has answered, asked in the background (again on a later call if it
/// gave no answer).
pub fn portal_available() -> bool {
    PORTAL.get(ask_portal).unwrap_or(false)
}

/// Asks the portal if it hasn't answered yet, waiting up to `limit`; its answer, if any.
pub fn wait_for_portal(limit: Duration) -> Option<bool> {
    PORTAL.wait(ask_portal, limit)
}

type LostFn = Box<dyn FnOnce() + Send>;

/// Where `on_lost` is: not armed yet (start still runs), armed, or done with (fired, or
/// disarmed by a stop).
enum Lost {
    Unarmed,
    Armed(LostFn),
    Done,
}

fn lost_state(lost: &Mutex<Lost>) -> std::sync::MutexGuard<'_, Lost> {
    lost.lock().unwrap_or_else(|e| e.into_inner())
}

/// Calls `on_lost` if it is armed (once); otherwise does nothing.
fn fire(lost: &Mutex<Lost>) {
    let f = {
        let mut state = lost_state(lost);
        match std::mem::replace(&mut *state, Lost::Done) {
            Lost::Armed(f) => Some(f),
            other => {
                *state = other;
                None
            }
        }
    };
    if let Some(f) = f {
        f();
    }
}

/// An error on the bus: fires `on_lost` when armed. True when the error must stay on the bus
/// for start to see (not armed yet); once fired or disarmed every later error is dropped.
fn error_stays(lost: &Mutex<Lost>) -> bool {
    let f = {
        let mut state = lost_state(lost);
        match std::mem::replace(&mut *state, Lost::Done) {
            Lost::Unarmed => {
                *state = Lost::Unarmed;
                return true;
            }
            Lost::Armed(f) => Some(f),
            Lost::Done => None,
        }
    };
    if let Some(f) = f {
        f();
    }
    false
}

/// The crop size for the caps a pad has now, if it has any.
fn crop_size(caps: Option<gst::Caps>, area: Rect, display: Rect) -> Option<(u32, u32)> {
    let caps = caps?;
    let info = gst_video::VideoInfo::from_caps(&caps).ok()?;
    crop_box(area, display, info.width(), info.height()).map(|(_, _, w, h)| (w, h))
}

/// A running screen capture: owns the portal session and the pipeline. Dropping it (or `stop`)
/// stops both.
pub struct Capture {
    pipeline: gst::Pipeline,
    /// The crop size, from the stream's caps; renegotiation updates it.
    size: Arc<(Mutex<Option<(u32, u32)>>, Condvar)>,
    lost: Arc<Mutex<Lost>>,
    shared: Shared,
    /// The PipeWire remote; pipewiresrc uses a duplicate, kept open until the pipeline is Null.
    _remote: OwnedFd,
}

impl Capture {
    /// ScreenCast: Monitor sources, multiple = true, cursor Embedded, persist mode
    /// ExplicitlyRevoked, restore token from/to `token_file`. Picks the display's stream
    /// (`pick_stream` with the display's `place`); no match → forget the token, ask once more;
    /// still none → Err("The screen you picked wasn't shared"). Then `pipewiresrc` of that node
    /// `! videoconvert ! video/x-raw,format=BGRx ! appsink` (max-buffers 2, drop), each frame
    /// cut to `area` (the whole display when None).
    ///
    /// `on_frame(bgra, w, h, stride, arrival)` runs on the appsink's streaming thread: `bgra`
    /// holds `h` rows of `stride` bytes (the last one only `w * 4`). `on_lost()` runs once, on
    /// EOS or a stream error, on a GStreamer thread: it must not stop the capture itself (that
    /// would wait for the very thread it runs on). Must not be called on the async runtime.
    pub fn start(
        token_file: &Path,
        display: Display,
        area: Option<Rect>,
        on_frame: impl FnMut(&[u8], u32, u32, u32, Instant) + Send + 'static,
        on_lost: impl FnOnce() + Send + 'static,
    ) -> anyhow::Result<Capture> {
        init()?;
        let area = area.unwrap_or(display.frame);
        let place = (display.place.x.round() as i32, display.place.y.round() as i32);
        let displays = crate::screenshot::linux_grab::displays().len().max(1);

        let saved = read_token(token_file);
        let asked_at = Instant::now();
        let first = dbus_block_on(share(saved.as_deref()));
        let mut asked = asked_for_share(saved.is_some(), asked_at.elapsed());
        let shared = match first {
            Ok(s) => s,
            Err(failure) => {
                // A refusal with a token: the token is no good (or the person said no); the next
                // try asks.
                if saved.is_some() && matches!(failure, ShareFailure::Refused(_)) {
                    delete_token(token_file);
                }
                return Err(failure.error());
            }
        };
        let (shared, node) = match pick_stream(&shared.streams, place, displays) {
            Some(node) => (shared, node),
            None => {
                eprintln!(
                    "snaptocursor: no shared stream at {place:?} in {}",
                    describe(&shared.streams)
                );
                dbus_block_on(shared.close());
                if saved.is_none() {
                    return Err(anyhow!("The screen you picked wasn't shared"));
                }
                // The token restored another screen: forget it and ask.
                delete_token(token_file);
                let again = dbus_block_on(share(None)).map_err(ShareFailure::error)?;
                asked = true;
                match pick_stream(&again.streams, place, displays) {
                    Some(node) => (again, node),
                    None => {
                        eprintln!(
                            "snaptocursor: no shared stream at {place:?} in {}",
                            describe(&again.streams)
                        );
                        dbus_block_on(again.close());
                        return Err(anyhow!("The screen you picked wasn't shared"));
                    }
                }
            }
        };
        if let Some(token) = &shared.token {
            if let Err(e) = write_token(token_file, token) {
                eprintln!("snaptocursor: could not save the screen share token: {e}");
            }
        }
        let remote = match dbus_block_on(open_remote(&shared)) {
            Ok(fd) => fd,
            Err(e) => {
                dbus_block_on(shared.close());
                return Err(e);
            }
        };
        if asked {
            std::thread::sleep(DIALOG_FADE);
        }
        Self::play(shared, remote, node, display, area, on_frame, on_lost)
    }

    /// Builds and plays the pipeline for `node`; on failure everything is closed.
    fn play(
        shared: Shared,
        remote: OwnedFd,
        node: u32,
        display: Display,
        area: Rect,
        mut on_frame: impl FnMut(&[u8], u32, u32, u32, Instant) + Send + 'static,
        on_lost: impl FnOnce() + Send + 'static,
    ) -> anyhow::Result<Capture> {
        let pipeline = gst::Pipeline::new();
        let size: Arc<(Mutex<Option<(u32, u32)>>, Condvar)> = Arc::new((Mutex::new(None), Condvar::new()));
        let lost: Arc<Mutex<Lost>> = Arc::new(Mutex::new(Lost::Unarmed));
        // From here Drop closes the session and stops the pipeline, whatever fails.
        let capture = Capture {
            pipeline,
            size,
            lost,
            shared,
            _remote: remote,
        };
        let src = gst::ElementFactory::make("pipewiresrc")
            .property("fd", capture._remote.as_raw_fd())
            .property("path", node.to_string())
            .build()
            .context("GStreamer has no pipewiresrc (gstreamer1.0-pipewire)")?;
        let convert = make("videoconvert")?;
        let caps = gst_video::VideoCapsBuilder::new()
            .format(gst_video::VideoFormat::Bgrx)
            .build();
        let frame_rect = display.frame;
        let lost_at_eos = capture.lost.clone();
        let sink = gst_app::AppSink::builder()
            .caps(&caps)
            .max_buffers(2)
            .drop(true)
            .sync(false)
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let arrival = Instant::now();
                        let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        let Ok(info) = gst_video::VideoInfo::from_caps(caps) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        let Ok(frame) = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        let Some((x, y, w, h)) = crop_box(area, frame_rect, frame.width(), frame.height()) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        let stride = frame.plane_stride()[0].max(0) as usize;
                        let Ok(data) = frame.plane_data(0) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        let start = y as usize * stride + x as usize * 4;
                        let end = start + (h as usize - 1) * stride + w as usize * 4;
                        if end <= data.len() {
                            on_frame(&data[start..end], w, h, stride as u32, arrival);
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .eos(move |_| {
                        fire(&lost_at_eos);
                    })
                    .build(),
            )
            .build();
        let sized = capture.size.clone();
        if let Some(pad) = sink.static_pad("sink") {
            pad.connect_notify(Some("caps"), move |pad, _| {
                if let Some(s) = crop_size(pad.current_caps(), area, frame_rect) {
                    let (lock, ready) = &*sized;
                    *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
                    ready.notify_all();
                }
            });
        }
        capture.pipeline.add_many([&src, &convert, sink.upcast_ref()])?;
        gst::Element::link_many([&src, &convert, sink.upcast_ref()])
            .context("cannot link the screen capture")?;
        reach(&capture.pipeline, gst::State::Playing, "cannot capture the screen")?;
        capture.wait_for_caps()?;
        // Nothing drains the bus during a take, so only an error that start must still see
        // stays on it: once `on_lost` is armed an error fires it and is dropped (as is every later
        // one, once it has fired or a stop disarmed it); before that it
        // waits for the check below and is start's error. Everything else is dropped.
        let lost_on_error = capture.lost.clone();
        if let Some(bus) = capture.pipeline.bus() {
            bus.set_sync_handler(move |_, msg| match msg.view() {
                gst::MessageView::Error(_) if error_stays(&lost_on_error) => gst::BusSyncReply::Pass,
                _ => gst::BusSyncReply::Drop,
            });
        }
        // Armed only now: a failure before this is start's error, not a lost stream.
        {
            let mut state = lost_state(&capture.lost);
            if matches!(*state, Lost::Unarmed) {
                *state = Lost::Armed(Box::new(on_lost));
            }
        }
        if let Some(e) = bus_error(&capture.pipeline) {
            // Dropping the capture disarms `on_lost`, so the error is start's alone.
            return Err(anyhow!("cannot capture the screen: {e}"));
        }
        if sink.is_eos() {
            fire(&capture.lost);
        }
        Ok(capture)
    }

    /// Waits until the stream has agreed on a frame format.
    fn wait_for_caps(&self) -> anyhow::Result<()> {
        let deadline = Instant::now() + CAPS_TIMEOUT;
        let (lock, ready) = &*self.size;
        let mut size = lock.lock().unwrap_or_else(|e| e.into_inner());
        while size.is_none() {
            let now = Instant::now();
            if now >= deadline {
                let why = bus_error(&self.pipeline)
                    .unwrap_or_else(|| "the screen sent no picture".to_string());
                return Err(anyhow!("cannot capture the screen: {why}"));
            }
            size = ready
                .wait_timeout(size, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        Ok(())
    }

    /// The recorded size in px (the crop, even), from the stream's caps.
    pub fn size(&self) -> (u32, u32) {
        self.size.0.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or((0, 0))
    }

    /// Stops the pipeline (to Null) and closes the portal session.
    pub fn stop(self) {}
}

impl Drop for Capture {
    fn drop(&mut self) {
        // A stop is not a lost stream.
        *lost_state(&self.lost) = Lost::Done;
        if let Some(bus) = self.pipeline.bus() {
            bus.unset_sync_handler();
        }
        let _ = self.pipeline.set_state(gst::State::Null);
        dbus_block_on(self.shared.close());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn probe() -> &'static PortalProbe {
        Box::leak(Box::new(PortalProbe::new()))
    }

    /// At login the portal may still be starting: its first ask timed out, and "unsupported"
    /// was kept for the run. An ask with no answer is asked again; an answer is kept.
    #[test]
    fn a_portal_that_did_not_answer_is_asked_again() {
        let p = probe();
        let asks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ask = |answer: Option<bool>| {
            let asks = asks.clone();
            move || {
                asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                answer
            }
        };
        let limit = Duration::from_secs(5);
        assert_eq!(p.wait(ask(None), limit), None);
        assert_eq!(p.wait(ask(Some(true)), limit), Some(true));
        assert_eq!(asks.load(std::sync::atomic::Ordering::SeqCst), 2);
        // Kept: no more asks.
        assert_eq!(p.get(ask(Some(false))), Some(true));
        assert_eq!(p.wait(ask(Some(false)), limit), Some(true));
        assert_eq!(asks.load(std::sync::atomic::Ordering::SeqCst), 2);
        // A definite no is kept too.
        let p = probe();
        assert_eq!(p.wait(|| Some(false), limit), Some(false));
        assert_eq!(p.get(|| Some(true)), Some(false));
    }

    /// The first ask ran on the main thread at startup, for up to 10 s. `get` never waits, and
    /// one ask runs at a time.
    #[test]
    fn asking_the_portal_never_waits() {
        let p = probe();
        let (go, wait) = mpsc::channel::<()>();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let a = asked.clone();
        let t = Instant::now();
        assert_eq!(
            p.get(move || {
                a.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = wait.recv();
                Some(true)
            }),
            None
        );
        assert_eq!(p.get(|| panic!("a second ask while one runs")), None);
        assert_eq!(p.wait(|| panic!("a second ask while one runs"), Duration::from_millis(50)), None);
        assert!(t.elapsed() < Duration::from_secs(2));
        go.send(()).unwrap();
        assert_eq!(p.wait(|| panic!("asked again"), Duration::from_secs(5)), Some(true));
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_start_that_asked_waits_for_the_dialog_to_fade() {
        assert!(asked_for_share(false, Duration::from_millis(100)));
        assert!(!asked_for_share(true, Duration::from_millis(300)));
        assert!(asked_for_share(true, Duration::from_secs(3)));
    }

    #[test]
    fn plasma_x11_says_to_use_wayland_when_the_portal_refuses() {
        assert!(refused_session_hint("x11", "KDE").is_some_and(|h| h.contains("Wayland")));
        assert!(refused_session_hint("x11", "foo:KDE").is_some());
        assert_eq!(refused_session_hint("wayland", "KDE"), None);
        assert_eq!(refused_session_hint("x11", "ubuntu:GNOME"), None);
    }

    /// An error before `on_lost` is armed stays for start; once armed it fires `on_lost` once, and
    /// every later error is dropped.
    #[test]
    fn errors_fire_on_lost_once_then_drop() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let lost = Mutex::new(Lost::Unarmed);
        assert!(error_stays(&lost));
        let calls = Arc::new(AtomicU32::new(0));
        let c = calls.clone();
        *lost_state(&lost) = Lost::Armed(Box::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!error_stays(&lost));
        assert!(!error_stays(&lost));
        fire(&lost);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    #[ignore = "needs the desktop session, the ScreenCast portal and GStreamer's pipewiresrc"]
    fn lx_capture_gets_frames_of_the_display() {
        let paths = crate::config::Paths::default_root().unwrap();
        let token_file = launch_token_file(&paths.screencast_token_file);
        // The display list is GTK's, through the app; without one (this test) it's the VM's
        // one display, 1280x800 at scale 1.
        let vm = Rect {
            x: 0.0,
            y: 0.0,
            w: 1280.0,
            h: 800.0,
        };
        let display = crate::screenshot::linux_grab::displays()
            .first()
            .copied()
            .unwrap_or(Display { id: 1, frame: vm, place: vm });
        let scale = crate::screenshot::linux_grab::display_scale(display.id);
        let area = Rect {
            x: display.frame.x,
            y: display.frame.y,
            w: 200.0,
            h: 100.0,
        };
        let (tx, rx) = mpsc::channel();
        let capture = Capture::start(
            &token_file,
            display,
            Some(area),
            move |bgra, w, h, stride, _| {
                let _ = tx.send((bgra.len(), w, h, stride));
            },
            || eprintln!("capture lost"),
        )
        .unwrap();
        let even = |v: f64| (v.round() as u32) & !1;
        let want = (even(200.0 * scale), even(100.0 * scale));
        assert_eq!(capture.size(), want);
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut frames = 0;
        while let Ok((len, w, h, stride)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            frames += 1;
            assert_eq!((w, h), want);
            assert!(w % 2 == 0 && h % 2 == 0);
            assert!(stride >= w * 4);
            assert_eq!(len, (h as usize - 1) * stride as usize + w as usize * 4);
        }
        eprintln!("{frames} frames of {want:?} in 3 s; token at {}", token_file.display());
        assert!(frames > 0, "no frames within 3 s");
        assert!(read_token(&token_file).is_some(), "no restore token saved");
        capture.stop();
    }
}
