//! HTTP server for the phone page: embedded static assets, request routes, SSE and presence.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;

use crate::config::MAX_UPLOAD_BYTES;
use crate::pairing::Pairing;
use crate::queue::{Outcome, PendingRequest, Queue, QueueError};
use crate::store::{CaptureKind, SaveMeta, Store, StoreError};

/// Multipart framing overhead allowed on top of the file cap.
const BODY_SLACK: u64 = 1 << 20;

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

    fn open(self: &Arc<Self>) -> PresenceGuard {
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

#[derive(Clone)]
pub struct PhoneState {
    pub store: Arc<Store>,
    pub max_upload_bytes: u64,
    pub pairing: Arc<Pairing>,
    pub queue: Arc<Queue>,
    pub presence: Arc<Presence>,
    /// `PING_INTERVAL` in the app; tests shorten it.
    pub ping_every: Duration,
}

impl PhoneState {
    pub fn new(
        store: Arc<Store>,
        pairing: Arc<Pairing>,
        queue: Arc<Queue>,
        presence: Arc<Presence>,
    ) -> PhoneState {
        PhoneState {
            store,
            max_upload_bytes: MAX_UPLOAD_BYTES,
            pairing,
            queue,
            presence,
            ping_every: PING_INTERVAL,
        }
    }
}

/// `Authorization: Bearer <token>` or `?t=<token>` (EventSource cannot set headers).
fn presented_token(req: &Request) -> Option<String> {
    if let Some(v) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(t) = v.strip_prefix("Bearer ") {
            return Some(t.trim().to_string());
        }
    }
    req.uri().query().and_then(|q| {
        q.split('&')
            .find_map(|pair| pair.strip_prefix("t=").map(str::to_string))
    })
}

/// Every `/api/*` request needs the current pairing token; everything else (page, assets) is open.
async fn require_token(State(state): State<PhoneState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        let ok = presented_token(&req).is_some_and(|t| state.pairing.matches(&t));
        if !ok {
            return (StatusCode::UNAUTHORIZED, "This phone isn't paired").into_response();
        }
    }
    next.run(req).await
}

/// Seconds of unacknowledged retransmission after which macOS drops a phone connection. The
/// 5 s pings keep data in flight, so a phone that vanishes makes the stream's write fail
/// within about this long; the stream ends and presence drops.
pub const DROP_UNACKED_AFTER_SECS: i32 = 15;

/// Darwin `TCP_RXT_CONNDROPTIME` (netinet/tcp.h); the libc crate does not export it.
#[cfg(target_os = "macos")]
const TCP_RXT_CONNDROPTIME: libc::c_int = 0x80;

/// Applied to every accepted phone connection. Windows would use `TCP_MAXRT` here later.
pub fn drop_dead_connections(stream: &mut tokio::net::TcpStream) {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let secs: libc::c_int = DROP_UNACKED_AFTER_SECS;
        // SAFETY: valid socket fd for the lifetime of `stream`; value is a c_int of the given size.
        let rc = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                TCP_RXT_CONNDROPTIME,
                (&secs as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if rc != 0 {
            eprintln!(
                "could not set TCP_RXT_CONNDROPTIME: {}",
                std::io::Error::last_os_error()
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = stream;
}

/// Serve the phone router on `listener`, tuning each accepted connection.
pub async fn serve(listener: tokio::net::TcpListener, state: PhoneState) -> std::io::Result<()> {
    use axum::serve::ListenerExt;
    axum::serve(listener.tap_io(drop_dead_connections), router(state)).await
}

pub fn router(state: PhoneState) -> Router {
    // Multipart framing adds a little on top of the file itself; the store enforces the exact cap.
    let body_limit =
        usize::try_from(state.max_upload_bytes.saturating_add(BODY_SLACK)).unwrap_or(usize::MAX);
    Router::new()
        .route("/api/state", get(state_route))
        .route("/api/events", get(events))
        .route("/api/requests/{id}/capture", post(capture))
        .route("/api/requests/{id}/decline", post(decline))
        .route("/", get(static_asset))
        .fallback(get(static_asset))
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state)
}

async fn static_asset(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match PhoneAssets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            Response::builder()
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(file.data.into_owned()))
                .unwrap()
        }
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

const TOO_LARGE_MSG: &str = "File is larger than the upload limit";

fn pending_event(queue: &Queue) -> Event {
    Event::default()
        .event("pending")
        .json_data(queue.pending())
        .unwrap_or_else(|_| Event::default().event("pending").data("[]"))
}

async fn state_route(State(state): State<PhoneState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "pending": state.queue.pending() }))
}

/// What one SSE stream holds between events.
struct EventStream {
    queue: Arc<Queue>,
    changes: tokio::sync::broadcast::Receiver<()>,
    revocations: tokio::sync::watch::Receiver<u64>,
    pings: tokio::time::Interval,
    guard: PresenceGuard,
    first: bool,
}

/// SSE: the full pending list on connect and after every queue change, a `ping` every
/// `ping_every`, and the end of the stream as soon as the pairing is revoked.
async fn events(State(state): State<PhoneState>, req: Request) -> Response {
    // Subscribe to revokes first, then check the token again. `Pairing::revoke` swaps the token
    // before it notifies, so a revoke that lands after the middleware's check either notifies
    // after this subscription (the stream ends) or swapped the token before this re-check (401).
    let revocations = state.pairing.revocations();
    if !presented_token(&req).is_some_and(|t| state.pairing.matches(&t)) {
        return (StatusCode::UNAUTHORIZED, "This phone isn't paired").into_response();
    }
    // Debug builds only: an injected outage holds back new streams too (e2e liveness check).
    #[cfg(debug_assertions)]
    crate::debug_hooks::sse_gate().await;
    let guard = state.presence.open();
    // Subscribe before the first snapshot so a change in between is not lost.
    let changes = state.queue.subscribe();
    let every = state.ping_every;
    let mut pings = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    pings.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let start = EventStream {
        queue: state.queue.clone(),
        changes,
        revocations,
        pings,
        guard,
        first: true,
    };
    let stream = futures_util::stream::unfold(start, |mut s| async move {
        use tokio::sync::broadcast::error::RecvError;
        let event = if std::mem::take(&mut s.first) {
            pending_event(&s.queue)
        } else {
            tokio::select! {
                // Checked first: once revoked, nothing more goes to the old token's holder.
                biased;
                _ = s.revocations.changed() => return None,
                change = s.changes.recv() => match change {
                    // Lagged: we missed some changes, but the snapshot is the full state.
                    Ok(()) | Err(RecvError::Lagged(_)) => pending_event(&s.queue),
                    Err(RecvError::Closed) => return None,
                },
                _ = s.pings.tick() => Event::default().event("ping").data("{}"),
            }
        };
        #[cfg(debug_assertions)]
        crate::debug_hooks::sse_gate().await;
        s.guard.wrote();
        Some((Ok::<_, Infallible>(event), s))
    });
    Sse::new(stream).into_response()
}

fn queue_error(e: QueueError) -> Response {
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

fn mime_matches(kind: CaptureKind, mime: &str) -> bool {
    match kind {
        CaptureKind::Photo => mime.starts_with("image/"),
        CaptureKind::Video => mime.starts_with("video/"),
    }
}

async fn capture(
    State(state): State<PhoneState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > state.max_upload_bytes.saturating_add(BODY_SLACK)) {
        return (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response();
    }
    // Fail fast on a gone or answered request before accepting the body.
    let request: PendingRequest = match state.queue.lookup(&id) {
        Ok(r) => r,
        Err(e) => return queue_error(e),
    };
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => return bad_request("Missing multipart field \"file\""),
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                return (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response()
            }
            Err(e) => return bad_request(&format!("Malformed upload: {e}")),
        };
        if field.name() != Some("file") {
            continue;
        }
        let original_name = field.file_name().unwrap_or("").to_string();
        let mut mime = field.content_type().unwrap_or("").to_string();
        if mime.is_empty() || mime == "application/octet-stream" {
            if let Some(guess) = mime_guess::from_path(&original_name).first() {
                mime = guess.essence_str().to_string();
            }
        }
        if !mime_matches(request.kind, &mime) {
            return (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Wrong kind of file for this request",
            )
                .into_response();
        }
        let meta = SaveMeta {
            request_id: Some(request.id.clone()),
            kind: request.kind,
            mime,
            original_name,
            prompt: Some(request.prompt.clone()),
        };
        let stream = Box::pin(futures_util::stream::unfold(field, |mut f| async move {
            // Debug builds only: an injected slow network (e2e cancel check).
            #[cfg(debug_assertions)]
            crate::debug_hooks::capture_gate().await;
            match f.chunk().await {
                Ok(Some(bytes)) => Some((Ok(bytes), f)),
                Ok(None) => None,
                Err(e) => Some((Err(e), f)),
            }
        }));
        let record = match state
            .store
            .save_stream(meta, stream, state.max_upload_bytes)
            .await
        {
            Ok(record) => record,
            Err(StoreError::TooLarge) => {
                return (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response()
            }
            Err(StoreError::Aborted) => return bad_request("Upload was interrupted"),
            Err(StoreError::Io(e)) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Could not save file: {e}"),
                )
                    .into_response()
            }
        };
        let path = record.path.clone();
        return match state.queue.resolve(&id, Outcome::Captured(record)) {
            Ok(()) => {
                (StatusCode::CREATED, Json(serde_json::json!({ "ok": true }))).into_response()
            }
            Err(e) => {
                // The request was answered or expired while the file uploaded: drop the orphan.
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(path.with_extension(format!(
                    "{}.json",
                    path.extension().and_then(|x| x.to_str()).unwrap_or("")
                )));
                queue_error(e)
            }
        };
    }
}

#[cfg(all(test, target_os = "macos"))]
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
        let mut value: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: valid fd; out-params sized for a c_int.
        let rc = unsafe {
            libc::getsockopt(
                accepted.as_raw_fd(),
                libc::IPPROTO_TCP,
                TCP_RXT_CONNDROPTIME,
                (&mut value as *mut libc::c_int).cast(),
                &mut len,
            )
        };
        assert_eq!(rc, 0, "getsockopt: {}", std::io::Error::last_os_error());
        assert_eq!(value, DROP_UNACKED_AFTER_SECS);
    }
}
