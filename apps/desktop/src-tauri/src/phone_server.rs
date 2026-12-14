//! HTTP server for the phone page: embedded static assets, request routes, SSE and presence.

use std::collections::HashMap;
use std::convert::Infallible;
use std::path::{Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use bytes::Bytes;
use rust_embed::RustEmbed;

use crate::card::ui::{CardActions, NoReporter, Reporter};
use crate::card::{Card, CardAction, CardKind, CardStatus};
use crate::config::MAX_UPLOAD_BYTES;
use crate::delivery::{
    deliver_with_path, Delivery, DeliveryConfig, DeliveryMode, DeliveryOutcome, DeliveryResult,
    DeliverySettings, DeliveryView, LatestCapture, PasteInput,
};
use crate::media::{to_agent_jpeg, MediaBackend};
use crate::pair_requests::{Device, PairRequests, Poll};
use crate::phone_auth::{
    self, time_ms, verify_events, verify_piece_headers, verify_request, Replay, Verified,
    SEALED_BODY_LIMIT,
};
use crate::phone_crypto::{derive_phone_key, KeyPair};
use crate::phone_name::PhoneName;
use crate::phone_uploads::{self, Uploads, PIECE_BODY_LIMIT};
use crate::phones::Phones;
use crate::queue::{Outcome, Queue, QueueError};
use crate::store::{owner_extension, CaptureKind, CaptureRecord, Store};

#[derive(RustEmbed)]
#[folder = "../../phone/dist"]
struct PhoneAssets;

/// How often the SSE stream sends a `ping` event, so the phone can tell a dead stream from a quiet one.
pub const PING_INTERVAL: Duration = Duration::from_secs(5);
/// A stream counts as connected only while its most recent write is younger than this.
pub const STALE_AFTER: Duration = Duration::from_secs(12);

/// Open SSE streams and when each last wrote: the phone page is "connected" while at least one
/// stream wrote within `stale_after`. A stream whose writes stop (the body is no longer polled,
/// e.g. it can't flush) goes stale even before it is dropped.
pub struct Presence {
    stale_after: Duration,
    next_id: AtomicU64,
    last_write: Mutex<HashMap<u64, Instant>>,
    /// Whether a paired phone has ever connected, so the Mac can say "open it from your Home
    /// Screen" rather than only "scan to pair". Kept in `seen_file` when there is one.
    seen: AtomicBool,
    seen_file: Option<PathBuf>,
}

impl Default for Presence {
    fn default() -> Presence {
        Presence::with_stale_after(STALE_AFTER)
    }
}

impl Presence {
    pub fn with_stale_after(stale_after: Duration) -> Presence {
        Presence {
            stale_after,
            next_id: AtomicU64::new(0),
            last_write: Mutex::new(HashMap::new()),
            seen: AtomicBool::new(false),
            seen_file: None,
        }
    }

    /// Presence that remembers across launches whether a phone has connected, in `file`.
    pub fn remembering(file: PathBuf) -> Presence {
        Presence {
            seen: AtomicBool::new(file.exists()),
            seen_file: Some(file),
            ..Presence::default()
        }
    }

    pub fn connected(&self) -> bool {
        let now = Instant::now();
        self.last_write
            .lock()
            .unwrap()
            .values()
            .any(|t| now.duration_since(*t) < self.stale_after)
    }

    /// A paired phone has connected at some point (and the pairing was not revoked since).
    pub fn seen_before(&self) -> bool {
        self.seen.load(Ordering::SeqCst)
    }

    /// Forget that a phone connected: after unpairing, no phone can open the page any more.
    pub fn forget(&self) {
        self.seen.store(false, Ordering::SeqCst);
        if let Some(f) = &self.seen_file {
            let _ = std::fs::remove_file(f);
        }
    }

    fn mark_seen(&self) {
        if self.seen.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(f) = &self.seen_file {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(f, b"") {
                eprintln!("could not remember the paired phone: {e}");
            }
        }
    }

    fn open(self: &Arc<Self>) -> PresenceGuard {
        self.mark_seen();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.last_write.lock().unwrap().insert(id, Instant::now());
        PresenceGuard {
            presence: self.clone(),
            id,
        }
    }
}

/// One open SSE stream: records its writes, and leaves presence when dropped, however it ends.
struct PresenceGuard {
    presence: Arc<Presence>,
    id: u64,
}

impl PresenceGuard {
    fn wrote(&self) {
        self.presence
            .last_write
            .lock()
            .unwrap()
            .insert(self.id, Instant::now());
    }
}

impl Drop for PresenceGuard {
    fn drop(&mut self) {
        self.presence.last_write.lock().unwrap().remove(&self.id);
    }
}

/// What the phone server needs to deliver captures the owner sends on their own.
pub struct DeliveryDeps {
    pub delivery: Arc<DeliverySettings>,
    pub deliverer: Arc<dyn Delivery>,
    pub latest: Arc<LatestCapture>,
    /// Renders a photo's agent JPEG, the image paste puts on the clipboard.
    pub media: Arc<dyn MediaBackend>,
    /// `~/Downloads` in the app (`None` when the home folder is unknown); tests pass a temp dir.
    pub downloads_dir: Option<PathBuf>,
}

#[derive(Clone)]
pub struct PhoneState {
    pub store: Arc<Store>,
    pub max_upload_bytes: u64,
    pub phones: Arc<Phones>,
    pub queue: Arc<Queue>,
    pub presence: Arc<Presence>,
    /// `PING_INTERVAL` in the app; tests shorten it.
    pub ping_every: Duration,
    pub delivery: Arc<DeliverySettings>,
    pub deliverer: Arc<dyn Delivery>,
    /// Set only by owner captures; agent captures never touch it.
    pub latest: Arc<LatestCapture>,
    pub media: Arc<dyn MediaBackend>,
    pub downloads_dir: Option<PathBuf>,
    /// "Pair this phone" requests; Settings answers them.
    pub pair_requests: Arc<PairRequests>,
    /// Called when a phone opens a pair request and none was open: the app brings Settings forward.
    pub on_pair_request: Arc<dyn Fn() + Send + Sync>,
    /// How long `GET /pair/{id}` waits for an answer; tests shorten it.
    pub pair_wait: Duration,
    /// Called with the new phone's label after every pairing (QR, Ask to pair, moving over): the
    /// app notifies the owner, so a pairing they didn't make shows at once.
    pub on_phone_paired: Arc<dyn Fn(&str) + Send + Sync>,
    /// This Mac's name on the phone: the Home Screen label and the page header.
    pub phone_name: Arc<PhoneName>,
    /// Where an owner capture's card goes.
    pub reporter: Arc<dyn Reporter>,
    /// A recording is in Ready, Countdown, Recording or Paused: captures are copied and saved
    /// then, not pasted.
    pub recording_busy: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Before a card's Paste: hands the keyboard back to the app that was in front (a click on
    /// the card made SnapToCursor active).
    pub before_paste: Arc<dyn Fn() + Send + Sync>,
    /// Captures copied but not pasted while recording, for their card's Paste.
    held: Arc<Held>,
    /// Recent `/pair/key` answers, so a retried (or replayed) request gets the same phone.
    recent_pairings: Arc<RecentPairings>,
    /// Request nonces already used, so a captured request can't be sent again.
    pub(crate) replay: Arc<Replay>,
    /// Uploads under way; `.part` files in the store's folder.
    pub uploads: Arc<Uploads>,
}

/// `PAIR_WAIT` in the app: under typical proxy and browser idle limits.
pub const PAIR_WAIT: Duration = Duration::from_secs(25);

impl PhoneState {
    pub fn new(
        store: Arc<Store>,
        phones: Arc<Phones>,
        queue: Arc<Queue>,
        presence: Arc<Presence>,
        deps: DeliveryDeps,
    ) -> PhoneState {
        PhoneState {
            uploads: Arc::new(Uploads::new(store.captures_dir().to_path_buf())),
            store,
            max_upload_bytes: MAX_UPLOAD_BYTES,
            phones,
            queue,
            presence,
            ping_every: PING_INTERVAL,
            delivery: deps.delivery,
            deliverer: deps.deliverer,
            latest: deps.latest,
            media: deps.media,
            downloads_dir: deps.downloads_dir,
            pair_requests: Arc::new(PairRequests::default()),
            on_pair_request: Arc::new(|| {}),
            pair_wait: PAIR_WAIT,
            on_phone_paired: Arc::new(|_| {}),
            phone_name: Arc::new(PhoneName::in_memory(crate::phone_name::FALLBACK_NAME)),
            reporter: Arc::new(NoReporter),
            recording_busy: Arc::new(|| false),
            before_paste: Arc::new(|| {}),
            held: Arc::default(),
            recent_pairings: Arc::default(),
            replay: Arc::default(),
        }
    }

    /// The Paste button on a held capture's card. Takes the state's `reporter` and
    /// `deliverer` as they are now: set them first.
    pub fn card_actions(&self) -> Arc<dyn CardActions> {
        Arc::new(PhoneActions {
            deliverer: self.deliverer.clone(),
            reporter: self.reporter.clone(),
            held: self.held.clone(),
            before_paste: self.before_paste.clone(),
        })
    }
}

/// The most held captures remembered for Paste; the oldest is forgotten beyond.
const MAX_HELD: usize = 8;

/// A capture copied but not pasted while recording: what pasting it needs, and its card.
struct HeldCapture {
    capture: PathBuf,
    kind: CaptureKind,
    agent_jpeg: Option<PathBuf>,
    file_name: Option<String>,
    card: String,
}

/// The held captures, oldest first.
#[derive(Default)]
struct Held(Mutex<Vec<HeldCapture>>);

impl Held {
    fn add(&self, held: HeldCapture) {
        let mut all = self.0.lock().unwrap();
        all.retain(|h| h.capture != held.capture);
        all.push(held);
        if all.len() > MAX_HELD {
            all.remove(0);
        }
    }

    fn take(&self, capture: &FsPath) -> Option<HeldCapture> {
        let mut all = self.0.lock().unwrap();
        let i = all.iter().position(|h| h.capture == capture)?;
        Some(all.remove(i))
    }
}

/// Pastes a capture held while recording, from its card.
struct PhoneActions {
    deliverer: Arc<dyn Delivery>,
    reporter: Arc<dyn Reporter>,
    held: Arc<Held>,
    before_paste: Arc<dyn Fn() + Send + Sync>,
}

impl CardActions for PhoneActions {
    fn act(&self, action: &CardAction) -> Option<Result<(), String>> {
        let CardAction::Paste { capture } = action else {
            return None;
        };
        Some(self.paste(capture))
    }
}

impl PhoneActions {
    /// Pastes the held `capture`. Only a paste that went in counts: otherwise it stays held,
    /// and the reason comes back for the card.
    fn paste(&self, capture: &FsPath) -> Result<(), String> {
        let gone = || crate::i18n::t("card-capture-gone", &[]);
        let held = self.held.take(capture).ok_or_else(gone)?;
        if !held.capture.exists() {
            return Err(gone());
        }
        let input = PasteInput {
            kind: held.kind,
            original: held.capture.clone(),
            agent_jpeg: held.agent_jpeg.clone(),
            file_name: held.file_name.clone(),
        };
        (self.before_paste)();
        let r = self.deliverer.paste(&input);
        if r.result != DeliveryOutcome::Pasted {
            // Still on the clipboard: Paste can be tried again.
            self.held.add(held);
            return Err(not_pasted(&r));
        }
        self.reporter.expire(&held.card);
        Ok(())
    }
}

/// Why a card's Paste didn't paste, in a few words.
fn not_pasted(r: &DeliveryResult) -> String {
    use crate::delivery::CopyReason;
    if let Some(m) = &r.message {
        return m.clone();
    }
    let id = match r.reason {
        Some(CopyReason::NotTrusted) => "card-paste-not-trusted",
        Some(CopyReason::NoTarget) => "card-paste-no-target",
        Some(CopyReason::Locked) => "card-paste-locked",
        Some(CopyReason::Elevated) => "card-paste-elevated",
        Some(CopyReason::NoKeyboard) => "card-paste-no-keyboard",
        None => "card-paste-not-pasted",
    };
    crate::i18n::t(id, &[])
}

/// What a phone capture's card says, and whether it shows at all.
struct PhoneCard {
    kind: CaptureKind,
    /// The capture in the store, for Paste.
    capture: PathBuf,
    agent_jpeg: Option<PathBuf>,
    /// Copied and saved, not pasted: a recording was on.
    held: bool,
    /// The setting: with it off, a capture that went as asked sends no notification.
    card_on: bool,
    /// The saved file is a photo or video this computer can open in an editor: the card offers Edit.
    editable: bool,
    /// The phone's own name ("iPhone") when known; the editor's title uses it (the cards say
    /// `card-device-fallback`, lower case in a sentence).
    device: Option<String>,
}

/// The video export keeps the phone's rotation: macOS passes the track through, Windows writes
/// the rotation into the re-encoded file. Linux re-encodes the frames unrotated, so a turned
/// video would come out sideways.
const EXPORT_KEEPS_ROTATION: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Whether the card for `phone`, saved as `saved`, offers Edit. A video is probed only when a
/// card can show: it plays when a frame comes out, and where the export drops the rotation
/// (`keeps_rotation` false) it must be known to be upright.
fn can_edit(
    phone: &PhoneCard,
    saved: &FsPath,
    media: &dyn MediaBackend,
    keeps_rotation: bool,
) -> bool {
    match phone.kind {
        CaptureKind::Photo => crate::screenshot::open::is_editable_image(saved),
        CaptureKind::Video => {
            (phone.held || phone.card_on)
                && crate::recording::is_video_file(saved)
                && (keeps_rotation || media.video_rotation(saved) == Some(0))
                && media.video_frames(saved, 1).is_ok_and(|f| !f.is_empty())
        }
        _ => false,
    }
}

/// The card for a phone capture delivered as `r`, saved as `saved` (or why it wasn't). `None`:
/// nothing to say. A file other than a photo or video has a card only when held.
fn phone_card(c: &PhoneCard, r: &DeliveryResult, saved: Result<PathBuf, String>) -> Option<Card> {
    use crate::i18n::t;
    // Saved only: the copy failed, so nothing is on the clipboard.
    let copy_failed = matches!(r.result, DeliveryOutcome::Failed | DeliveryOutcome::Saved);
    // On the clipboard and not pasted: the card offers Paste.
    let can_paste = c.held && !copy_failed;
    let kind = match c.kind {
        CaptureKind::Photo => CardKind::Photo,
        CaptureKind::Video => CardKind::Video,
        _ if can_paste => CardKind::File,
        _ => return None,
    };
    let device = t("card-device-fallback", &[]);
    let device = [("device", device.as_str().into())];
    let title = |photo: &str, video: &str, file: &str| {
        let id = match kind {
            CardKind::Video => video,
            CardKind::File => file,
            _ => photo,
        };
        t(id, &device)
    };
    let copied = || title("card-photo-copied", "card-video-copied", "card-file-copied");
    let (status, title, detail) = match &saved {
        _ if copy_failed => (
            CardStatus::Failed,
            title("card-photo-failed", "card-video-failed", "card-file-copied"),
            r.message.clone().unwrap_or_default(),
        ),
        Err(why) => (
            CardStatus::Failed,
            title(
                "card-photo-copied-not-saved",
                "card-video-copied-not-saved",
                "card-file-copied",
            ),
            why.clone(),
        ),
        Ok(_) if c.held => (CardStatus::Held, copied(), t("card-held", &[])),
        Ok(file) => {
            if !c.card_on {
                return None;
            }
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let folder = r.folder.clone().unwrap_or_default();
            (
                CardStatus::Done,
                copied(),
                crate::card::place(&folder, &name),
            )
        }
    };
    let file = saved.ok();
    let id = match file.as_deref().and_then(FsPath::file_stem) {
        Some(stem) => format!("phone-{}", stem.to_string_lossy()),
        None => format!("phone-{}", chrono::Local::now().format("%Y%m%d-%H%M%S%.3f")),
    };
    let mut actions = Vec::new();
    if can_paste {
        actions.push(CardAction::Paste {
            capture: c.capture.clone(),
        });
    }
    // Edit opens the file in the folder, the one the owner sees.
    if c.editable && status != CardStatus::Failed {
        if let Some(file) = &file {
            if kind == CardKind::Photo {
                crate::screenshot::open::note_phone_photo(file, c.device.as_deref());
            }
            actions.push(CardAction::Edit { file: file.clone() });
        }
    }
    Some(Card {
        id,
        kind,
        status,
        title,
        detail,
        thumb: c
            .agent_jpeg
            .as_deref()
            .and_then(crate::card::thumb_data_url),
        file,
        actions,
        hint: None,
        display: None,
    })
}

/// Whether `host` (a request's `Host` header) is a name a phone reaches this computer by: an IP
/// address, `localhost`, or a `.local` name, with or without a port. Refusing every other name
/// stops DNS rebinding: a web page at `evil.example` whose name is re-pointed at this computer
/// still sends `Host: evil.example`, and real domain names are the only way to do that. Nothing
/// here depends on this computer's current names or addresses, so a VPN address, a renamed
/// computer or a second network card never locks a phone out.
pub fn host_allowed(host: Option<&str>) -> bool {
    let Some(host) = host.map(str::trim) else {
        return false;
    };
    // `[v6]` or `[v6]:port`.
    if let Some(rest) = host.strip_prefix('[') {
        let Some((ip, after)) = rest.split_once(']') else {
            return false;
        };
        let port_ok = after.is_empty() || after.strip_prefix(':').is_some_and(valid_port);
        let ip = ip.split('%').next().unwrap_or(ip);
        return port_ok && ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let name = match host.rsplit_once(':') {
        Some((name, port)) if valid_port(port) => name,
        Some(_) => return false,
        None => host,
    };
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    if name.parse::<std::net::Ipv4Addr>().is_ok() || name == "localhost" {
        return true;
    }
    name.strip_suffix(".local").is_some_and(|label| {
        // Letters, digits, `-` and `_`; non-ASCII too, as a Windows computer name may have it.
        !label.is_empty()
            && label.split('.').all(|l| {
                !l.is_empty()
                    && l.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || !b.is_ascii()
                    })
            })
    })
}

fn valid_port(p: &str) -> bool {
    !p.is_empty() && p.parse::<u16>().is_ok()
}

/// Every request must name this computer the way a phone does ([`host_allowed`]). Every
/// `/api/*` request but the event stream (which checks its own URL) must also come from a paired
/// phone, sealed with its key ([`crate::phone_auth`] has the format): its body is opened for the
/// route, and the route's answer sealed. An upload piece (`PUT /api/uploads/{id}/{n}`) only has
/// its headers checked here: its route opens the body, which is its proof, and its answers are
/// plain. The page and its assets need nothing.
async fn require_phone(State(state): State<PhoneState>, req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()));
    if !host_allowed(host) {
        return (
            StatusCode::FORBIDDEN,
            "Open this page by the address in SnapToCursor's QR code",
        )
            .into_response();
    }
    let path = req.uri().path();
    if !(path == "/api" || path.starts_with("/api/")) || path == "/api/events" {
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let method = parts.method.as_str().to_string();
    let path = parts.uri.path().to_string();
    if parts.method == Method::PUT && is_piece_path(&path) {
        // A piece's own seal proves the key; the route opens it once it knows the upload.
        let auth = match verify_piece_headers(&state.phones, &parts.headers) {
            Ok(auth) => auth,
            Err(refusal) => return refusal.into_response(),
        };
        if declared_length(&parts.headers).is_some_and(|n| n > PIECE_BODY_LIMIT as u64) {
            return (StatusCode::PAYLOAD_TOO_LARGE, "Too large").into_response();
        }
        parts.extensions.insert(auth);
        return next.run(Request::from_parts(parts, body)).await;
    }
    let (sealed, body) = if parts.headers.contains_key("x-seal") {
        // `X-Seal` seals an empty body: one that carries a body is refused.
        if has_body(&parts.headers) {
            return phone_auth::Refusal::BadSeal.into_response();
        }
        (None, body)
    } else {
        match axum::body::to_bytes(body, SEALED_BODY_LIMIT).await {
            Ok(b) => (Some(b), Body::empty()),
            Err(_) => return (StatusCode::PAYLOAD_TOO_LARGE, "Too large").into_response(),
        }
    };
    let (verified, plain) = match verify_request(
        &state.phones,
        &state.replay,
        &method,
        &path,
        &parts.headers,
        sealed.as_deref(),
    ) {
        Ok(v) => v,
        Err(refusal) => return refusal.into_response(),
    };
    state.phones.touch(&verified.phone);
    parts.extensions.insert(PhoneId(verified.phone.clone()));
    let body = if sealed.is_some() {
        parts.headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        parts
            .headers
            .insert(header::CONTENT_LENGTH, plain.len().into());
        Body::from(plain)
    } else {
        body
    };
    let res = next.run(Request::from_parts(parts, body)).await;
    seal_answer(&verified, res).await
}

/// The phone a sealed request proved, for the routes that need to know which (uploads).
#[derive(Clone)]
pub(crate) struct PhoneId(pub String);

/// Whether the request declares a body.
fn has_body(headers: &HeaderMap) -> bool {
    headers.contains_key(header::TRANSFER_ENCODING)
        || headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim() != "0")
}

/// The body length the request declares, if it does.
fn declared_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
}

/// `/api/uploads/{id}/{n}`: with `PUT`, a piece, whose body is sealed on its own.
fn is_piece_path(path: &str) -> bool {
    path.strip_prefix("/api/uploads/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(id, n)| !id.is_empty() && !n.is_empty() && !n.contains('/'))
}

/// Seals a route's 2xx or 4xx answer that has a body; others go as they are.
async fn seal_answer(verified: &Verified, res: Response) -> Response {
    let status = res.status();
    if !(status.is_success() || status.is_client_error()) {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if bytes.is_empty() {
        return Response::from_parts(parts, Body::empty());
    }
    let sealed = verified.seal_answer(&bytes);
    parts.headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    parts
        .headers
        .insert(header::CONTENT_LENGTH, sealed.len().into());
    Response::from_parts(parts, Body::from(sealed))
}

/// Seconds of unacknowledged retransmission after which macOS drops a phone connection. The
/// 5 s pings keep data in flight, so a phone that vanishes makes the stream's write fail
/// within about this long; the stream ends and presence drops.
pub const DROP_UNACKED_AFTER_SECS: i32 = 15;

/// Applied to every accepted phone connection: `TCP_RXT_CONNDROPTIME` on macOS, `TCP_MAXRT` on
/// Windows, `TCP_USER_TIMEOUT` on Linux.
pub fn drop_dead_connections(stream: &mut tokio::net::TcpStream) {
    crate::platform::drop_unacked_after(stream, DROP_UNACKED_AFTER_SECS);
}

/// The phone server's sockets: `0.0.0.0:port` and, where the Mac has IPv6, `[::]:port` (IPv6
/// only). Android resolves `<name>.local` to the Mac's IPv6 link-local address first, so an
/// IPv4-only server refuses it. Two sockets rather than one dual-stack `[::]`: macOS lets a
/// dual-stack bind succeed while another program holds the IPv4 port, which would hide the
/// conflict. The IPv4 bind's error is returned as is, and so is an IPv6 port that another
/// program holds: starting on IPv4 alone would leave `.local` silently refused on Android. Only
/// a Mac without IPv6 (any other IPv6 error) is logged and skipped, leaving the server IPv4 only.
pub fn bind_phone_listeners(port: u16) -> std::io::Result<Vec<std::net::TcpListener>> {
    let v4 = std::net::TcpListener::bind(("0.0.0.0", port))?;
    let port = v4.local_addr()?.port();
    let mut listeners = vec![v4];
    match bind_ipv6_only(port) {
        Ok(v6) => listeners.push(v6),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => return Err(e),
        Err(e) => eprintln!("phone server: no IPv6 listener on port {port}: {e}"),
    }
    Ok(listeners)
}

fn bind_ipv6_only(port: u16) -> std::io::Result<std::net::TcpListener> {
    use socket2::{Domain, Socket, Type};
    let socket = Socket::new(Domain::IPV6, Type::STREAM, None)?;
    socket.set_only_v6(true)?;
    // On Windows, SO_REUSEADDR lets a socket take a port another one already holds, which would
    // hide the conflict (and let another program share the phone port); Windows needs no
    // TIME_WAIT workaround for a listener, so it is set elsewhere only.
    #[cfg(not(windows))]
    socket.set_reuse_address(true)?;
    let addr = std::net::SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port));
    socket.bind(&addr.into())?;
    socket.listen(1024)?;
    Ok(socket.into())
}

/// Whether an IPv6 peer is on the Mac's own network: loopback, link-local (`fe80::/10`), a
/// unique local address (`fc00::/7`), or inside one of the Mac's own on-link prefixes (`own`:
/// address and prefix length). Global IPv6 addresses often sit behind no NAT, so without this
/// the `[::]` listener would answer the whole internet, where IPv4 only ever reached the LAN.
pub fn ipv6_peer_is_local(peer: std::net::Ipv6Addr, own: &[(std::net::Ipv6Addr, u8)]) -> bool {
    if peer.is_loopback() || peer.is_unicast_link_local() || peer.is_unique_local() {
        return true;
    }
    let peer = u128::from(peer);
    own.iter().any(|&(addr, len)| {
        // A zero-length prefix would match everyone; interfaces never have one.
        (1..=128).contains(&len) && {
            let mask = u128::MAX << (128 - u32::from(len));
            peer & mask == u128::from(addr) & mask
        }
    })
}

/// The computer's IPv6 addresses with their prefix lengths, read now (networks change while the
/// app runs). Empty if the interface list can't be read.
pub fn own_ipv6_prefixes() -> Vec<(std::net::Ipv6Addr, u8)> {
    crate::platform::own_ipv6_prefixes()
}

/// A listener that closes IPv6 connections from outside the Mac's network on accept (see
/// [`ipv6_peer_is_local`]). IPv4 peers pass as before.
struct LocalPeers(tokio::net::TcpListener);

impl axum::serve::Listener for LocalPeers {
    type Io = tokio::net::TcpStream;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (io, peer) = axum::serve::Listener::accept(&mut self.0).await;
            match peer.ip() {
                std::net::IpAddr::V6(ip) if !ipv6_peer_is_local(ip, &own_ipv6_prefixes()) => {
                    drop(io);
                }
                _ => return (io, peer),
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

/// Serve the phone router on `listener`, tuning each accepted connection.
pub async fn serve(listener: tokio::net::TcpListener, state: PhoneState) -> std::io::Result<()> {
    use axum::serve::ListenerExt;
    axum::serve(
        LocalPeers(listener).tap_io(drop_dead_connections),
        router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
}

pub fn router(state: PhoneState) -> Router {
    state.uploads.start_sweeper();
    Router::new()
        .route("/api/state", get(state_route))
        .route("/api/events", get(events))
        .route("/api/uploads", post(phone_uploads::create))
        .route(
            "/api/uploads/{id}",
            get(phone_uploads::status).delete(phone_uploads::cancel),
        )
        .route("/api/uploads/{id}/{n}", put(phone_uploads::put_piece))
        .route("/api/uploads/{id}/finish", post(phone_uploads::finish))
        .route(
            "/api/delivery",
            get(get_delivery)
                .put(put_delivery)
                .layer(DefaultBodyLimit::max(DELIVERY_BODY_LIMIT)),
        )
        .route(
            "/api/requests/{id}/decline",
            post(decline).layer(DefaultBodyLimit::max(DECLINE_BODY_LIMIT)),
        )
        // Outside /api, needing no token: how a phone gets its key. The Host check still applies.
        .route(
            "/pair/key",
            post(pair_key).layer(DefaultBodyLimit::max(PAIR_BODY_LIMIT)),
        )
        .route("/pair", post(open_pair_request))
        .route("/pair/{id}", get(poll_pair_request))
        .route("/", get(static_asset))
        .fallback(get(static_asset))
        .layer(middleware::from_fn_with_state(state.clone(), require_phone))
        .with_state(state)
}

async fn static_asset(State(state): State<PhoneState>, req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(file) = PhoneAssets::get(path) else {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut mime = mime.as_ref().to_string();
    // The page and manifest carry this Mac's name, so each Mac installs under its own label.
    let body = match path {
        "index.html" => {
            let html = String::from_utf8_lossy(&file.data);
            let html = named_index(&html, &state.phone_name.get());
            Bytes::from(with_build(&html, &page_build()))
        }
        "manifest.webmanifest" => {
            mime = "application/manifest+json".into();
            match named_manifest(&file.data, &state.phone_name.get()) {
                Some(json) => Bytes::from(json),
                None => Bytes::from(file.data.into_owned()),
            }
        }
        _ => Bytes::from(file.data.into_owned()),
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(body))
        .unwrap()
}

/// The built page with `name` as its Home Screen title, its tab title, a
/// `snaptocursor-mac` meta tag the header reads, and a `snaptocursor-platform` meta tag
/// (`mac`, `windows` or `linux`) for the page's wording.
pub fn named_index(html: &str, name: &str) -> String {
    let name = escape_html(name);
    let platform = match crate::platform::Platform::current() {
        crate::platform::Platform::Mac => "mac",
        crate::platform::Platform::Windows => "windows",
        crate::platform::Platform::Linux => "linux",
    };
    html.replacen(
        r#"<meta name="apple-mobile-web-app-title" content="SnapToCursor" />"#,
        &format!(
            r#"<meta name="apple-mobile-web-app-title" content="{name}" /><meta name="snaptocursor-mac" content="{name}" /><meta name="snaptocursor-platform" content="{platform}" />"#
        ),
        1,
    )
    .replacen(
        "<title>SnapToCursor</title>",
        &format!("<title>SnapToCursor \u{00b7} {name}</title>"),
        1,
    )
}

/// Which phone page this app serves: a hash of the built index.html, whose script and style
/// names carry their own content hashes, so any change to the page changes it. Debug builds read
/// the page from disk, so a rebuilt page counts as new there too.
pub fn page_build() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    PhoneAssets::get("index.html")
        .map(|f| f.data.into_owned())
        .unwrap_or_default()
        .hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The page with a `snaptocursor-build` meta tag naming `build`, which the page compares with the
/// build the event stream announces.
pub fn with_build(html: &str, build: &str) -> String {
    let tag = format!(
        r#"<meta name="snaptocursor-build" content="{}" />"#,
        escape_html(build)
    );
    match html.find("</head>") {
        Some(at) => format!("{}{tag}{}", &html[..at], &html[at..]),
        None => format!("{tag}{html}"),
    }
}

/// The manifest with `name` as its short name (the Home Screen label on Android).
pub fn named_manifest(json: &[u8], name: &str) -> Option<String> {
    let mut m: serde_json::Value = serde_json::from_slice(json).ok()?;
    let obj = m.as_object_mut()?;
    obj.insert("short_name".into(), name.into());
    obj.insert(
        "name".into(),
        format!("SnapToCursor \u{00b7} {name}").into(),
    );
    serde_json::to_string(&m).ok()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `PUT /api/delivery` carries a few bytes of JSON.
const DELIVERY_BODY_LIMIT: usize = 4096;
/// A decline carries at most a short reason; never buffer it up to the upload cap.
const DECLINE_BODY_LIMIT: usize = 4096;
/// `POST /pair` and `POST /pair/key`: a public key, a proof and a label are well under this.
const PAIR_BODY_LIMIT: usize = 4096;

const TOO_LARGE_MSG: &str = "File is larger than the upload limit";

fn build_json() -> Vec<u8> {
    serde_json::to_vec(&page_build()).expect("a string serializes")
}

fn pending_json(queue: &Queue) -> Vec<u8> {
    serde_json::to_vec(&queue.pending()).unwrap_or_else(|_| b"[]".to_vec())
}

fn delivery_json(cfg: &DeliveryConfig) -> Vec<u8> {
    serde_json::to_vec(&DeliveryView::from(cfg)).expect("DeliveryView serializes")
}

/// What `POST /pair/key` and `POST /pair` carry: the phone's X25519 public key, a proof that it
/// knows the pairing secret or old token (`/pair/key` only), and optionally [`HOME_SCREEN`].
///
/// [`HOME_SCREEN`]: crate::pair_requests::HOME_SCREEN
#[derive(serde::Deserialize)]
struct PairBody {
    phone_pub: String,
    #[serde(default)]
    proof: String,
    #[serde(default)]
    label: Option<String>,
}

impl PairBody {
    /// The body, with its public key decoded; None when either is malformed.
    fn parse(bytes: &[u8]) -> Option<(PairBody, [u8; 32])> {
        let body: PairBody = serde_json::from_slice(bytes).ok()?;
        let phone_pub = URL_SAFE_NO_PAD
            .decode(&body.phone_pub)
            .ok()?
            .try_into()
            .ok()?;
        Some((body, phone_pub))
    }
}

/// A pairing that didn't happen (400, 401, or 500 when the phone couldn't be saved): only the
/// time.
fn pair_refused(status: StatusCode) -> Response {
    no_store((status, Json(serde_json::json!({ "time_ms": time_ms() }))).into_response())
}

/// A fresh computer key pair for one phone, and the key agreed with it under `salt`. None when
/// `phone_pub` is a low-order point.
fn agree(phone_pub: &[u8; 32], salt: &[u8]) -> Option<([u8; 32], [u8; 32])> {
    let mac = KeyPair::generate();
    let key = derive_phone_key(&mac.secret, phone_pub, salt, phone_pub, &mac.public)?;
    Some((key, mac.public))
}

/// Stores a phone with its agreed key and notifies the owner; returns the answer's
/// `phone_id`, `mac_pub` and `time_ms`.
fn add_phone(
    state: &PhoneState,
    key: [u8; 32],
    mac_pub: &[u8; 32],
    device: Device,
    moved_over: bool,
) -> Result<serde_json::Value, Response> {
    let entry = state
        .phones
        .add_device(key, device, moved_over)
        .map_err(|e| {
            eprintln!("could not save a paired phone: {e}");
            pair_refused(StatusCode::INTERNAL_SERVER_ERROR)
        })?;
    (state.on_phone_paired)(&entry.label_now());
    Ok(serde_json::json!({
        "phone_id": entry.id,
        "mac_pub": URL_SAFE_NO_PAD.encode(mac_pub),
        "time_ms": time_ms(),
    }))
}

fn user_agent(headers: &HeaderMap) -> &str {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

/// A `/pair/key` retry within this long gets the first answer again.
const RECENT_PAIRING_FOR: Duration = Duration::from_secs(10 * 60);
/// Recent pairings remembered at most; the oldest is forgotten first.
const RECENT_PAIRINGS_MAX: usize = 64;

struct RecentPairing {
    phone_id: String,
    mac_pub: [u8; 32],
    moved_over: bool,
    at: Instant,
}

/// `/pair/key` answers of the last [`RECENT_PAIRING_FOR`], by phone public key. A phone whose
/// answer was lost asks again with the same key and proof; so may anyone who captured the
/// request. Either way it gets the same phone id and computer key (so the same agreed key), and
/// no second entry or notification.
#[derive(Default)]
struct RecentPairings(Mutex<HashMap<[u8; 32], RecentPairing>>);

/// `POST /pair/key`: a phone holding the QR code's secret (or, for a year, the old token) agrees
/// its key. The proof is `HMAC(secret, phone_pub)`; the secret that matched is the key's salt.
/// 401 with the time when it matches neither.
async fn pair_key(State(state): State<PhoneState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some((body, phone_pub)) = PairBody::parse(&body) else {
        return pair_refused(StatusCode::BAD_REQUEST);
    };
    let Ok(proof) = URL_SAFE_NO_PAD.decode(&body.proof) else {
        return pair_refused(StatusCode::BAD_REQUEST);
    };
    if agree(&phone_pub, &[]).is_none() {
        return pair_refused(StatusCode::BAD_REQUEST);
    }
    let mac = KeyPair::generate();
    let Some((key, moved_over)) = state.phones.key_by_proof(&phone_pub, &proof, &mac) else {
        return pair_refused(StatusCode::UNAUTHORIZED);
    };
    // Held across the check and the add, so two copies of one request make one phone.
    let mut recent = state.recent_pairings.0.lock().unwrap();
    recent.retain(|_, r| r.at.elapsed() < RECENT_PAIRING_FOR);
    if let Some(r) = recent.get(&phone_pub) {
        if r.moved_over == moved_over && state.phones.get(&r.phone_id).is_some() {
            return no_store(
                Json(serde_json::json!({
                    "phone_id": r.phone_id,
                    "mac_pub": URL_SAFE_NO_PAD.encode(r.mac_pub),
                    "time_ms": time_ms(),
                }))
                .into_response(),
            );
        }
    }
    let device = Device::from_request(user_agent(&headers), body.label.as_deref());
    let answer = match add_phone(&state, key, &mac.public, device, moved_over) {
        Ok(answer) => answer,
        Err(res) => return res,
    };
    if recent.len() >= RECENT_PAIRINGS_MAX {
        if let Some(oldest) = recent.iter().min_by_key(|(_, r)| r.at).map(|(k, _)| *k) {
            recent.remove(&oldest);
        }
    }
    recent.insert(
        phone_pub,
        RecentPairing {
            phone_id: answer["phone_id"].as_str().unwrap_or_default().to_string(),
            mac_pub: mac.public,
            moved_over,
            at: Instant::now(),
        },
    );
    no_store(Json(answer).into_response())
}

/// `POST /pair`: open a request for the owner to allow in Settings, holding the phone's public
/// key; returns its secret id and the code both screens show.
async fn open_pair_request(State(state): State<PhoneState>, req: Request) -> Response {
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(std::net::Ipv4Addr::UNSPECIFIED.into());
    let ua = user_agent(req.headers()).to_string();
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), PAIR_BODY_LIMIT).await else {
        return pair_refused(StatusCode::BAD_REQUEST);
    };
    let Some((body, phone_pub)) = PairBody::parse(&bytes) else {
        return pair_refused(StatusCode::BAD_REQUEST);
    };
    // Refused now rather than after the owner allows it.
    if agree(&phone_pub, &[]).is_none() {
        return pair_refused(StatusCode::BAD_REQUEST);
    }
    match state.pair_requests.create(
        Device::from_request(&ua, body.label.as_deref()),
        peer,
        phone_pub,
    ) {
        Ok(req) => {
            if req.first {
                (state.on_pair_request)();
            }
            no_store(Json(serde_json::json!({ "id": req.id, "code": req.code })).into_response())
        }
        Err(busy) => {
            let secs = busy.retry_after.as_secs().max(1);
            let mut res = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({ "status": "busy", "retry_after": secs })),
            )
                .into_response();
            res.headers_mut()
                .insert(header::RETRY_AFTER, header::HeaderValue::from(secs));
            no_store(res)
        }
    }
}

/// `GET /pair/{id}`: waits up to `pair_wait` for the owner, then says where the request stands.
/// Once allowed, the phone is paired (salt empty) and the answer carries its id and the
/// computer's public key, once.
async fn poll_pair_request(State(state): State<PhoneState>, Path(id): Path<String>) -> Response {
    let body = match state.pair_requests.wait(&id, state.pair_wait).await {
        Poll::Pending => serde_json::json!({ "status": "pending" }),
        Poll::Allowed { phone_pub, device } => {
            let Some((key, mac_pub)) = agree(&phone_pub, &[]) else {
                return pair_refused(StatusCode::BAD_REQUEST);
            };
            match add_phone(&state, key, &mac_pub, device, false) {
                Ok(mut answer) => {
                    answer["status"] = "allowed".into();
                    answer
                }
                Err(res) => return res,
            }
        }
        Poll::Denied => serde_json::json!({ "status": "denied" }),
        Poll::Gone => {
            return no_store(
                (
                    StatusCode::NOT_FOUND,
                    Json(serde_json::json!({ "status": "gone" })),
                )
                    .into_response(),
            )
        }
    };
    no_store(Json(body).into_response())
}

fn no_store(mut res: Response) -> Response {
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    res
}

async fn state_route(State(state): State<PhoneState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "pending": state.queue.pending() }))
}

/// Where an SSE stream is: the computer's time, the page build, its two opening snapshots,
/// then live updates.
#[derive(Clone, Copy)]
enum Stage {
    Time,
    Build,
    Pending,
    Delivery,
    Live,
}

/// What one phone's SSE stream holds between events.
struct EventStream {
    phones: Arc<Phones>,
    phone: Arc<Verified>,
    queue: Arc<Queue>,
    changes: tokio::sync::broadcast::Receiver<()>,
    revocations: tokio::sync::watch::Receiver<u64>,
    delivery: tokio::sync::watch::Receiver<DeliveryConfig>,
    pings: tokio::time::Interval,
    guard: PresenceGuard,
    stage: Stage,
}

fn pings_every(every: Duration) -> tokio::time::Interval {
    let mut pings = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    pings.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    pings
}

/// `GET /api/events`. For a phone (`?phone=…&time=…&nonce=…&mac=…`, see
/// [`crate::phone_auth`]): the computer's time, the build of the page this app serves
/// (`page_build`) so a page left open across an update can reload, the full pending list on
/// connect and after every queue change, the delivery settings right after that and on every
/// change, a `ping` every `ping_every`, every one sealed; the stream ends as soon as the phone
/// is removed. For a page from before the update (`?t=<old token>`): only the build and pings,
/// in clear.
async fn events(
    State(state): State<PhoneState>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    // Subscribe to removals first, then look the phone up. `Phones` drops a phone before it
    // notifies, so a removal that lands after the check either notifies after this
    // subscription (the stream ends) or came before the check (401).
    let revocations = state.phones.revocations();
    let get = |k: &str| q.get(k).map(String::as_str);
    if get("phone").is_none() {
        return match get("t") {
            Some(t) if state.phones.legacy_ok(t) => {
                old_page_events(state, t.to_string(), revocations)
            }
            _ => phone_auth::Refusal::UnknownPhone.into_response(),
        };
    }
    let phone = match verify_events(
        &state.phones,
        &state.replay,
        get("phone"),
        get("time"),
        get("nonce"),
        get("mac"),
    ) {
        Ok(v) => Arc::new(v),
        Err(refusal) => return refusal.into_response(),
    };
    state.phones.touch(&phone.phone);
    // Debug builds only: an injected outage holds back new streams too (e2e liveness check).
    #[cfg(debug_assertions)]
    crate::debug_hooks::sse_gate().await;
    let guard = state.presence.open();
    // Subscribe before the first snapshot so a change in between is not lost.
    let changes = state.queue.subscribe();
    let delivery = state.delivery.subscribe();
    let start = EventStream {
        phones: state.phones.clone(),
        phone,
        queue: state.queue.clone(),
        changes,
        revocations,
        delivery,
        pings: pings_every(state.ping_every),
        guard,
        stage: Stage::Time,
    };
    let stream = futures_util::stream::unfold(start, |mut s| async move {
        use tokio::sync::broadcast::error::RecvError;
        let (name, data) = match s.stage {
            Stage::Time => {
                s.stage = Stage::Build;
                (
                    "time",
                    serde_json::to_vec(&serde_json::json!({ "time_ms": time_ms() })).expect("JSON"),
                )
            }
            Stage::Build => {
                s.stage = Stage::Pending;
                ("build", build_json())
            }
            Stage::Pending => {
                s.stage = Stage::Delivery;
                ("pending", pending_json(&s.queue))
            }
            Stage::Delivery => {
                s.stage = Stage::Live;
                ("delivery", delivery_json(&s.delivery.borrow_and_update()))
            }
            Stage::Live => loop {
                tokio::select! {
                    // Checked first: once the phone is removed, nothing more goes to it.
                    biased;
                    changed = s.revocations.changed() => {
                        if changed.is_err() || s.phones.get(&s.phone.phone).is_none() {
                            return None;
                        }
                        // Another phone was removed: keep going.
                    }
                    change = s.changes.recv() => match change {
                        // Lagged: we missed some changes, but the snapshot is the full state.
                        Ok(()) | Err(RecvError::Lagged(_)) => {
                            break ("pending", pending_json(&s.queue));
                        }
                        Err(RecvError::Closed) => return None,
                    },
                    changed = s.delivery.changed() => match changed {
                        Ok(()) => {
                            break ("delivery", delivery_json(&s.delivery.borrow_and_update()));
                        }
                        Err(_) => return None,
                    },
                    _ = s.pings.tick() => break ("ping", b"{}".to_vec()),
                }
            },
        };
        #[cfg(debug_assertions)]
        crate::debug_hooks::sse_gate().await;
        s.guard.wrote();
        let event = Event::default()
            .event(name)
            .data(s.phone.seal_event(name, &data));
        Some((Ok::<_, Infallible>(event), s))
    });
    Sse::new(stream).into_response()
}

/// A page from before the update, still holding the old token: the build it should reload
/// into, then pings, nothing else. Ends when the old token stops moving phones over.
fn old_page_events(
    state: PhoneState,
    token: String,
    revocations: tokio::sync::watch::Receiver<u64>,
) -> Response {
    struct Old {
        phones: Arc<Phones>,
        token: String,
        revocations: tokio::sync::watch::Receiver<u64>,
        pings: tokio::time::Interval,
        built: bool,
    }
    let start = Old {
        phones: state.phones.clone(),
        token,
        revocations,
        pings: pings_every(state.ping_every),
        built: false,
    };
    let stream = futures_util::stream::unfold(start, |mut s| async move {
        if !s.built {
            s.built = true;
            let build = Event::default()
                .event("build")
                .json_data(page_build())
                .expect("a string serializes");
            return Some((Ok::<_, Infallible>(build), s));
        }
        loop {
            tokio::select! {
                biased;
                changed = s.revocations.changed() => {
                    if changed.is_err() || !s.phones.legacy_ok(&s.token) {
                        return None;
                    }
                }
                _ = s.pings.tick() => {
                    let ping = Event::default().event("ping").data("{}");
                    return Some((Ok(ping), s));
                }
            }
        }
    });
    Sse::new(stream).into_response()
}

pub(crate) fn queue_error(e: QueueError) -> Response {
    match e {
        QueueError::Unknown => (StatusCode::NOT_FOUND, "This request is gone").into_response(),
        QueueError::AlreadyResolved => {
            (StatusCode::CONFLICT, "This request was already answered").into_response()
        }
    }
}

#[derive(serde::Deserialize, Default)]
struct DeclineBody {
    reason: Option<String>,
}

async fn decline(
    State(state): State<PhoneState>,
    Path(id): Path<String>,
    body: Option<Json<DeclineBody>>,
) -> Response {
    let reason = body
        .and_then(|Json(b)| b.reason)
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    match state.queue.resolve(&id, Outcome::Declined { reason }) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => queue_error(e),
    }
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, msg.to_string()).into_response()
}

/// What an upload is, from its MIME type alone. Only MIME types with a known extension are
/// media; everything else is a file. The saved extension comes from that allow-list, never
/// the filename.
pub(crate) fn kind_of(mime: &str) -> CaptureKind {
    if mime.starts_with("image/") && owner_extension(mime).is_some() {
        CaptureKind::Photo
    } else if mime.starts_with("video/") && owner_extension(mime).is_some() {
        CaptureKind::Video
    } else {
        CaptureKind::File
    }
}

/// 413, for an upload over the cap.
pub(crate) fn too_large() -> (StatusCode, String) {
    (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG.to_string())
}

/// Answers request `id` with `record`, a capture just saved (`finish` of an upload).
pub(crate) fn answer_request(state: &PhoneState, id: &str, record: CaptureRecord) -> Response {
    let path = record.path.clone();
    match state.queue.resolve(id, Outcome::Captured(record)) {
        Ok(()) => (StatusCode::CREATED, Json(serde_json::json!({ "ok": true }))).into_response(),
        Err(e) => {
            // The request was answered or expired while the file uploaded: drop the orphan.
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension(format!(
                "{}.json",
                path.extension().and_then(|x| x.to_str()).unwrap_or("")
            )));
            queue_error(e)
        }
    }
}

/// `<capture-stem>.agent.jpg` next to the capture.
fn agent_jpeg_path(capture: &FsPath) -> PathBuf {
    let stem = capture
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    capture.with_file_name(format!("{stem}.agent.jpg"))
}

/// Why a photo's agent JPEG couldn't be made.
enum AgentJpegError {
    /// The OS can't decode this format (e.g. HEIC without Windows' extensions): the text says
    /// what to install.
    MissingCodec(String),
    /// Anything else; the text is for the owner.
    Failed(String),
}

/// Writes the photo's agent-ready JPEG (what paste puts on the clipboard), off the async
/// runtime: to a temp file next to it, then renamed into place.
async fn write_agent_jpeg(
    media: Arc<dyn MediaBackend>,
    capture: PathBuf,
) -> Result<PathBuf, AgentJpegError> {
    let made = tokio::task::spawn_blocking(move || {
        let out = agent_jpeg_path(&capture);
        let tmp = out.with_extension("jpg.part");
        let img = media.decode(&capture)?;
        let written =
            std::fs::write(&tmp, to_agent_jpeg(&img)).and_then(|()| std::fs::rename(&tmp, &out));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        anyhow::Ok(out)
    })
    .await;
    match made {
        Ok(Ok(path)) => Ok(path),
        Ok(Err(e)) => match e.downcast_ref::<crate::media::MissingCodec>() {
            Some(m) => Err(AgentJpegError::MissingCodec(m.0.clone())),
            None => Err(AgentJpegError::Failed(format!("{e:#}"))),
        },
        Err(e) => Err(AgentJpegError::Failed(format!("Delivery failed: {e}"))),
    }
}

/// A photo, video or file the owner sent on their own, just saved (`finish` of an upload, with
/// `origin: owner`): it becomes the latest capture, and is delivered by the mode in effect now.
pub(crate) async fn deliver_free(
    state: &PhoneState,
    record: CaptureRecord,
    phone: &str,
) -> Response {
    let device = state.phones.get(phone).and_then(|p| p.device_name_now());
    // The mode at the moment the capture is saved, even if the phone changed it mid-upload.
    let mut cfg = state.delivery.get();
    // While recording, a paste would land in the recording: copied and saved only.
    let held = cfg.mode == DeliveryMode::Paste && (state.recording_busy)();
    if held {
        cfg.mode = DeliveryMode::Folder;
    }
    let mode = cfg.mode;
    state.latest.set(record.clone());
    let id = record
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut agent_jpeg = None;
    let mut paste_kind = record.kind;
    let mut note = None;
    // Copied either way, so the clipboard gets the photo the computer can show.
    if record.kind == CaptureKind::Photo {
        match write_agent_jpeg(state.media.clone(), record.path.clone()).await {
            Ok(path) => agent_jpeg = Some(path),
            // The computer can't show this photo, but the file is fine: paste it as a file.
            Err(AgentJpegError::MissingCodec(msg)) => {
                paste_kind = CaptureKind::File;
                note = Some(format!("{msg}, so it went as a file."));
            }
            Err(AgentJpegError::Failed(msg)) => {
                let delivery = DeliveryResult::failed_os(DeliveryMode::Paste, msg);
                let c = PhoneCard {
                    kind: record.kind,
                    capture: record.path.clone(),
                    agent_jpeg: None,
                    held,
                    card_on: crate::card::ui::cards_on(cfg.card),
                    editable: false,
                    device,
                };
                let why = delivery.message.clone().unwrap_or_default();
                if let Some(card) = phone_card(&c, &delivery, Err(why)) {
                    state.reporter.report(card);
                }
                return Json(
                    serde_json::json!({ "id": id, "kind": record.kind, "delivery": delivery }),
                )
                .into_response();
            }
        }
    }
    let input = PasteInput {
        kind: paste_kind,
        original: record.path.clone(),
        agent_jpeg,
        file_name: record.name.clone(),
    };
    let deliverer = state.deliverer.clone();
    let downloads = state.downloads_dir.clone();
    let mut phone = PhoneCard {
        kind: record.kind,
        capture: record.path.clone(),
        agent_jpeg: input.agent_jpeg.clone(),
        held,
        card_on: crate::card::ui::cards_on(cfg.card),
        editable: false,
        device,
    };
    let media = state.media.clone();
    let reporter = state.reporter.clone();
    let held_store = state.held.clone();
    let delivery = tokio::task::spawn_blocking(move || {
        let (r, file) = deliver_with_path(
            &cfg,
            &input,
            &*deliverer,
            downloads.as_deref(),
            chrono::Local::now(),
        );
        if let Ok(saved) = &file {
            phone.editable = can_edit(&phone, saved, &*media, EXPORT_KEEPS_ROTATION);
        }
        if let Some(card) = phone_card(&phone, &r, file) {
            if card
                .actions
                .iter()
                .any(|a| matches!(a, CardAction::Paste { .. }))
            {
                held_store.add(HeldCapture {
                    capture: input.original,
                    kind: input.kind,
                    agent_jpeg: input.agent_jpeg,
                    file_name: input.file_name,
                    card: card.id.clone(),
                });
            }
            reporter.report(card);
        }
        r
    })
    .await
    .unwrap_or_else(|e| DeliveryResult::failed_os(mode, format!("Delivery failed: {e}")));
    let delivery = match note {
        Some(note) if delivery.message.is_none() => DeliveryResult {
            message: Some(note),
            ..delivery
        },
        _ => delivery,
    };
    Json(serde_json::json!({ "id": id, "kind": record.kind, "delivery": delivery })).into_response()
}

async fn get_delivery(State(state): State<PhoneState>) -> Json<DeliveryView> {
    Json(DeliveryView::from(&state.delivery.get()))
}

#[derive(serde::Deserialize)]
struct ModeBody {
    mode: DeliveryMode,
}

/// `PUT /api/delivery {"mode"}`. The phone only picks the mode; folders are chosen on the Mac.
async fn put_delivery(State(state): State<PhoneState>, body: Bytes) -> Response {
    let Ok(ModeBody { mode }) = serde_json::from_slice(&body) else {
        return bad_request("Mode must be \"paste\" or \"folder\"");
    };
    match state.delivery.set_mode(mode) {
        Ok(cfg) => Json(DeliveryView::from(&cfg)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not save the delivery setting: {e}"),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod listener_tests {
    use super::*;

    #[test]
    fn phone_listener_accepts_ipv4_and_ipv6() {
        let listeners = bind_phone_listeners(0).unwrap();
        assert_eq!(listeners.len(), 2);
        let port = listeners[0].local_addr().unwrap().port();
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
        assert!(std::net::TcpStream::connect(("::1", port)).is_ok());
    }

    fn v6(s: &str) -> std::net::Ipv6Addr {
        s.parse().unwrap()
    }

    #[test]
    fn hosts_a_phone_can_use_are_let_in() {
        for host in [
            "192.168.1.5:47800",
            "192.168.1.5",
            "100.101.102.103:47800",
            "[fe80::1c2d:3e4f:5a6b:7c8d]:47800",
            "[::1]",
            "localhost:47800",
            "LOCALHOST",
            "MacBook-Pro.local:47800",
            "macbook-pro.LOCAL",
            "Anders-PC.local.:47800",
        ] {
            assert!(host_allowed(Some(host)), "{host}");
        }
    }

    #[test]
    fn other_hosts_are_refused() {
        for host in [
            "evil.example:47800",
            "evil.example",
            "local",
            ".local",
            "x.local.evil.example",
            "localhost.evil.example",
            "127.0.0.1.nip.io:47800",
            "[not-an-ip]:47800",
            "",
        ] {
            assert!(!host_allowed(Some(host)), "{host}");
        }
        assert!(!host_allowed(None), "a request without a Host");
    }

    #[test]
    fn ipv6_peer_on_the_local_network_is_let_in() {
        let own = [(v6("2a02:aa1:1001:1234::5"), 64)];
        assert!(ipv6_peer_is_local(v6("::1"), &own));
        assert!(ipv6_peer_is_local(v6("fe80::1c2d:3e4f:5a6b:7c8d"), &own));
        assert!(ipv6_peer_is_local(v6("fd12:3456:789a::42"), &own));
        // A global address in one of the Mac's own on-link prefixes: a phone on the same LAN.
        assert!(ipv6_peer_is_local(v6("2a02:aa1:1001:1234:abcd::9"), &own));
    }

    #[test]
    fn ipv6_peer_from_the_internet_is_turned_away() {
        let own = [(v6("2a02:aa1:1001:1234::5"), 64)];
        assert!(!ipv6_peer_is_local(v6("2a02:aa1:1001:1235::9"), &own));
        assert!(!ipv6_peer_is_local(v6("2001:db8::1"), &own));
        assert!(!ipv6_peer_is_local(v6("2001:db8::1"), &[]));
        // A /0 "prefix" would let everyone in; an interface never has one, but it must not count.
        assert!(!ipv6_peer_is_local(v6("2001:db8::1"), &[(v6("::"), 0)]));
    }

    #[test]
    fn own_ipv6_prefixes_include_loopback() {
        assert!(own_ipv6_prefixes()
            .iter()
            .any(|(a, len)| *a == v6("::1") && *len == 128));
    }

    #[test]
    fn phone_listener_reports_a_taken_port() {
        let held = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let err = bind_phone_listeners(port).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    }

    #[test]
    fn phone_listener_reports_a_port_taken_on_ipv6_only() {
        // Another program holds [::]:port but not 0.0.0.0:port. Starting on IPv4 alone would
        // leave Android's `.local` (IPv6) silently refused, so it is reported like IPv4.
        let held = bind_ipv6_only(0).unwrap();
        let port = held.local_addr().unwrap().port();
        let err = bind_phone_listeners(port).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use std::os::fd::AsRawFd;

    #[tokio::test]
    async fn accepted_socket_drops_after_unacked_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _client = tokio::net::TcpStream::connect(addr).await.unwrap();
        let (mut accepted, _) = listener.accept().await.unwrap();
        drop_dead_connections(&mut accepted);
        #[cfg(target_os = "macos")]
        let (option, want) = (
            crate::platform::TCP_RXT_CONNDROPTIME,
            DROP_UNACKED_AFTER_SECS,
        );
        // TCP_USER_TIMEOUT counts milliseconds.
        #[cfg(target_os = "linux")]
        let (option, want) = (libc::TCP_USER_TIMEOUT, DROP_UNACKED_AFTER_SECS * 1000);
        let mut value: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: valid fd; out-params sized for a c_int.
        let rc = unsafe {
            libc::getsockopt(
                accepted.as_raw_fd(),
                libc::IPPROTO_TCP,
                option,
                (&mut value as *mut libc::c_int).cast(),
                &mut len,
            )
        };
        assert_eq!(rc, 0, "getsockopt: {}", std::io::Error::last_os_error());
        assert_eq!(value, want);
    }
}

#[cfg(test)]
mod phone_card_tests {
    use super::*;
    use crate::delivery::DeliveryOutcome;

    fn card_for(
        held: bool,
        editable: bool,
        outcome: DeliveryOutcome,
        saved: Result<PathBuf, String>,
    ) -> Card {
        let c = PhoneCard {
            kind: CaptureKind::Photo,
            capture: PathBuf::from("/store/IMG.jpg"),
            agent_jpeg: None,
            held,
            card_on: true,
            editable,
            device: None,
        };
        let r = DeliveryResult {
            mode: DeliveryMode::Folder,
            result: outcome,
            app: None,
            folder: Some("/d".into()),
            message: None,
            reason: None,
            kind: None,
        };
        phone_card(&c, &r, saved).unwrap()
    }

    #[test]
    fn an_edit_remembers_the_phone_name_when_known() {
        let r = DeliveryResult {
            mode: DeliveryMode::Folder,
            result: DeliveryOutcome::Copied,
            app: None,
            folder: Some("/d".into()),
            message: None,
            reason: None,
            kind: None,
        };
        let mut c = PhoneCard {
            kind: CaptureKind::Photo,
            capture: PathBuf::from("/store/IMG.jpg"),
            agent_jpeg: None,
            held: false,
            card_on: true,
            editable: true,
            device: Some("iPhone".into()),
        };
        phone_card(&c, &r, Ok("/d/phone-named-test.jpg".into())).unwrap();
        assert_eq!(
            crate::screenshot::open::phone_photo(FsPath::new("/d/phone-named-test.jpg")),
            Some(Some("iPhone".to_string()))
        );
        c.device = None;
        phone_card(&c, &r, Ok("/d/phone-unnamed-test.jpg".into())).unwrap();
        assert_eq!(
            crate::screenshot::open::phone_photo(FsPath::new("/d/phone-unnamed-test.jpg")),
            Some(None)
        );
    }

    fn edit() -> CardAction {
        CardAction::Edit {
            file: PathBuf::from("/d/IMG.jpg"),
        }
    }

    #[test]
    fn a_pasted_photo_card_offers_edit() {
        let card = card_for(
            false,
            true,
            DeliveryOutcome::Copied,
            Ok("/d/IMG.jpg".into()),
        );
        assert_eq!(card.actions, vec![edit()]);
    }

    #[test]
    fn a_held_photo_card_offers_paste_then_edit() {
        let card = card_for(true, true, DeliveryOutcome::Copied, Ok("/d/IMG.jpg".into()));
        assert_eq!(
            card.actions,
            vec![
                CardAction::Paste {
                    capture: "/store/IMG.jpg".into()
                },
                edit()
            ]
        );
    }

    #[test]
    fn no_edit_when_not_editable_or_failed() {
        let c = card_for(
            false,
            false,
            DeliveryOutcome::Copied,
            Ok("/d/IMG.jpg".into()),
        );
        assert!(c.actions.is_empty());
        let c = card_for(
            false,
            true,
            DeliveryOutcome::Failed,
            Ok("/d/IMG.jpg".into()),
        );
        assert!(c.actions.is_empty());
        let c = card_for(
            false,
            true,
            DeliveryOutcome::Copied,
            Err("disk full".into()),
        );
        assert!(c.actions.is_empty());
    }

    /// A video that plays, turned by `rotation` (`None`: the backend can't tell); counts probes.
    struct Probe {
        rotation: Option<u32>,
        probes: std::sync::atomic::AtomicU32,
    }
    impl Probe {
        fn new(rotation: Option<u32>) -> Probe {
            Probe {
                rotation,
                probes: Default::default(),
            }
        }
        fn probes(&self) -> u32 {
            self.probes.load(Ordering::SeqCst)
        }
    }
    impl MediaBackend for Probe {
        fn decode(&self, _: &FsPath) -> anyhow::Result<image::DynamicImage> {
            anyhow::bail!("unused")
        }
        fn video_frames(&self, _: &FsPath, n: u32) -> anyhow::Result<Vec<image::DynamicImage>> {
            self.probes.fetch_add(1, Ordering::SeqCst);
            Ok((0..n)
                .map(|_| image::DynamicImage::new_rgb8(4, 4))
                .collect())
        }
        fn frames_between(
            &self,
            _: &FsPath,
            _: &[f64],
        ) -> anyhow::Result<Vec<anyhow::Result<image::DynamicImage>>> {
            anyhow::bail!("unused")
        }
        fn video_duration_secs(&self, _: &FsPath) -> anyhow::Result<f64> {
            Ok(1.0)
        }
        fn video_rotation(&self, _: &FsPath) -> Option<u32> {
            self.probes.fetch_add(1, Ordering::SeqCst);
            self.rotation
        }
    }

    fn video(held: bool, card_on: bool) -> PhoneCard {
        PhoneCard {
            kind: CaptureKind::Video,
            capture: PathBuf::from("/store/IMG.mov"),
            agent_jpeg: None,
            held,
            card_on,
            editable: false,
            device: None,
        }
    }

    #[test]
    fn a_portrait_video_is_editable_where_the_export_keeps_its_rotation() {
        let media = Probe::new(Some(90));
        let saved = FsPath::new("/d/IMG.mov");
        assert!(can_edit(&video(false, true), saved, &media, true));
        assert!(!can_edit(&video(false, true), saved, &media, false));
    }

    // macOS passes the track through and Windows writes the rotation into the export; Linux
    // still re-encodes the frames unrotated.
    #[test]
    fn the_export_keeps_rotation_on_macos_and_windows() {
        assert_eq!(
            EXPORT_KEEPS_ROTATION,
            cfg!(any(target_os = "macos", target_os = "windows"))
        );
    }

    #[test]
    fn an_upright_video_is_editable_everywhere() {
        let media = Probe::new(Some(0));
        let saved = FsPath::new("/d/IMG.mov");
        assert!(can_edit(&video(false, true), saved, &media, false));
        assert!(can_edit(&video(false, true), saved, &media, true));
    }

    #[test]
    fn a_video_of_unknown_rotation_is_not_editable_where_the_export_drops_it() {
        let media = Probe::new(None);
        let saved = FsPath::new("/d/IMG.mov");
        assert!(!can_edit(&video(false, true), saved, &media, false));
        assert!(can_edit(&video(false, true), saved, &media, true));
    }

    #[test]
    fn no_probe_when_no_card_shows() {
        let media = Probe::new(Some(0));
        let saved = FsPath::new("/d/IMG.mov");
        assert!(!can_edit(&video(false, false), saved, &media, true));
        assert!(!can_edit(&video(false, false), saved, &media, false));
        assert_eq!(media.probes(), 0);
        // Held, the card shows even with cards off.
        assert!(can_edit(&video(true, false), saved, &media, true));
    }

    /// An upright video whose first frame comes out as `frames` says.
    struct Frames(fn() -> anyhow::Result<Vec<image::DynamicImage>>);
    impl MediaBackend for Frames {
        fn decode(&self, _: &FsPath) -> anyhow::Result<image::DynamicImage> {
            anyhow::bail!("unused")
        }
        fn video_frames(&self, _: &FsPath, _: u32) -> anyhow::Result<Vec<image::DynamicImage>> {
            (self.0)()
        }
        fn frames_between(
            &self,
            _: &FsPath,
            _: &[f64],
        ) -> anyhow::Result<Vec<anyhow::Result<image::DynamicImage>>> {
            anyhow::bail!("unused")
        }
        fn video_duration_secs(&self, _: &FsPath) -> anyhow::Result<f64> {
            Ok(1.0)
        }
        fn video_rotation(&self, _: &FsPath) -> Option<u32> {
            Some(0)
        }
    }

    #[test]
    fn a_video_that_does_not_decode_is_not_editable() {
        let saved = FsPath::new("/d/IMG.mov");
        let broken = Frames(|| anyhow::bail!("no decoder"));
        let empty = Frames(|| Ok(vec![]));
        let plays = Frames(|| Ok(vec![image::DynamicImage::new_rgb8(2, 2)]));
        for keeps in [true, false] {
            assert!(!can_edit(&video(false, true), saved, &broken, keeps));
            assert!(!can_edit(&video(false, true), saved, &empty, keeps));
            assert!(can_edit(&video(false, true), saved, &plays, keeps));
        }
    }

    #[test]
    fn a_photo_needs_no_probe() {
        let media = Probe::new(None);
        let photo = PhoneCard {
            kind: CaptureKind::Photo,
            ..video(false, true)
        };
        assert!(can_edit(&photo, FsPath::new("/d/IMG.jpg"), &media, false));
        assert!(!can_edit(&photo, FsPath::new("/d/IMG.heic"), &media, false));
        assert_eq!(media.probes(), 0);
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    const INDEX: &str = include_str!("../../../phone/index.html");
    const MANIFEST: &str = include_str!("../../../phone/public/manifest.webmanifest");

    #[test]
    fn index_carries_the_mac_name() {
        let html = named_index(INDEX, "Office \"iMac\" <2>");
        assert!(html.contains(
            r#"<meta name="apple-mobile-web-app-title" content="Office &quot;iMac&quot; &lt;2&gt;" />"#
        ));
        assert!(html.contains(
            r#"<meta name="snaptocursor-mac" content="Office &quot;iMac&quot; &lt;2&gt;" />"#
        ));
        assert!(
            html.contains("<title>SnapToCursor \u{00b7} Office &quot;iMac&quot; &lt;2&gt;</title>")
        );
    }

    #[test]
    fn index_says_which_platform_serves_it() {
        let html = named_index(INDEX, "Laptop");
        let want = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "mac"
        };
        assert!(html.contains(&format!(
            r#"<meta name="snaptocursor-platform" content="{want}" />"#
        )));
    }

    #[test]
    fn build_tag_goes_in_the_head() {
        let html = with_build(INDEX, "0123abcd");
        let tag = r#"<meta name="snaptocursor-build" content="0123abcd" /></head>"#;
        assert!(html.contains(tag), "{html}");
        assert!(
            with_build("<p>placeholder</p>", "x").starts_with(r#"<meta name="snaptocursor-build""#)
        );
    }

    #[test]
    fn manifest_carries_the_mac_name() {
        let json = named_manifest(MANIFEST.as_bytes(), "Laptop").unwrap();
        let m: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(m["short_name"], "Laptop");
        assert_eq!(m["name"], "SnapToCursor \u{00b7} Laptop");
        assert_eq!(m["display"], "standalone");
        assert!(m.get("start_url").is_none());
    }
}

#[cfg(test)]
mod presence_tests {
    use super::*;

    #[test]
    fn remembers_a_connected_phone_across_launches_until_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone-seen");
        let p = Arc::new(Presence::remembering(file.clone()));
        assert!(!p.seen_before());
        let guard = p.open();
        assert!(p.seen_before());
        drop(guard);
        // Still remembered after the stream ends, and after a relaunch.
        assert!(p.seen_before());
        assert!(Presence::remembering(file.clone()).seen_before());
        p.forget();
        assert!(!p.seen_before());
        assert!(!Presence::remembering(file).seen_before());
    }
}
