//! HTTP server for the phone page: embedded static assets, request routes, SSE and presence.

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Request, State};
use axum::middleware::{self, Next};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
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

/// Counts open SSE streams: the phone page is "connected" while at least one is open.
#[derive(Default)]
pub struct Presence {
    streams: AtomicUsize,
}

impl Presence {
    pub fn connected(&self) -> bool {
        self.streams.load(Ordering::SeqCst) > 0
    }

    fn open(self: &Arc<Self>) -> PresenceGuard {
        self.streams.fetch_add(1, Ordering::SeqCst);
        PresenceGuard(self.clone())
    }
}

/// Decrements the stream count when the SSE stream is dropped, however it ends.
struct PresenceGuard(Arc<Presence>);

impl Drop for PresenceGuard {
    fn drop(&mut self) {
        self.0.streams.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct PhoneState {
    pub store: Arc<Store>,
    pub max_upload_bytes: u64,
    pub pairing: Arc<Pairing>,
    pub queue: Arc<Queue>,
    pub presence: Arc<Presence>,
}

impl PhoneState {
    pub fn new(store: Arc<Store>, pairing: Arc<Pairing>, queue: Arc<Queue>, presence: Arc<Presence>) -> PhoneState {
        PhoneState { store, max_upload_bytes: MAX_UPLOAD_BYTES, pairing, queue, presence }
    }
}

/// `Authorization: Bearer <token>` or `?t=<token>` (EventSource cannot set headers).
fn presented_token(req: &Request) -> Option<String> {
    if let Some(v) = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = v.strip_prefix("Bearer ") {
            return Some(t.trim().to_string());
        }
    }
    req.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| pair.strip_prefix("t=").map(str::to_string))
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

pub fn router(state: PhoneState) -> Router {
    // Multipart framing adds a little on top of the file itself; the store enforces the exact cap.
    let body_limit = usize::try_from(state.max_upload_bytes.saturating_add(BODY_SLACK)).unwrap_or(usize::MAX);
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
    Event::default().event("pending").json_data(queue.pending()).unwrap_or_else(|_| Event::default().event("pending").data("[]"))
}

async fn state_route(State(state): State<PhoneState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "pending": state.queue.pending() }))
}

/// SSE: the full pending list on connect and after every queue change.
async fn events(State(state): State<PhoneState>) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let guard = state.presence.open();
    // Subscribe before the first snapshot so a change in between is not lost.
    let rx = state.queue.subscribe();
    let stream = futures_util::stream::unfold(
        (state.queue.clone(), rx, guard, true),
        |(queue, mut rx, guard, first)| async move {
            if !first {
                match rx.recv().await {
                    // Lagged: we missed some changes, but the snapshot below is the full state.
                    Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                }
            }
            let event = pending_event(&queue);
            Some((Ok(event), (queue, rx, guard, false)))
        },
    );
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

fn queue_error(e: QueueError) -> Response {
    match e {
        QueueError::Unknown => (StatusCode::NOT_FOUND, "This request is gone").into_response(),
        QueueError::AlreadyResolved => (StatusCode::CONFLICT, "This request was already answered").into_response(),
    }
}

#[derive(serde::Deserialize, Default)]
struct DeclineBody {
    reason: Option<String>,
}

async fn decline(State(state): State<PhoneState>, Path(id): Path<String>, body: Option<Json<DeclineBody>>) -> Response {
    let reason = body.and_then(|Json(b)| b.reason).map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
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
            return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "Wrong kind of file for this request").into_response();
        }
        let meta = SaveMeta {
            request_id: Some(request.id.clone()),
            kind: request.kind,
            mime,
            original_name,
            prompt: Some(request.prompt.clone()),
        };
        let stream = Box::pin(futures_util::stream::unfold(field, |mut f| async move {
            match f.chunk().await {
                Ok(Some(bytes)) => Some((Ok(bytes), f)),
                Ok(None) => None,
                Err(e) => Some((Err(e), f)),
            }
        }));
        let record = match state.store.save_stream(meta, stream, state.max_upload_bytes).await {
            Ok(record) => record,
            Err(StoreError::TooLarge) => return (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response(),
            Err(StoreError::Aborted) => return bad_request("Upload was interrupted"),
            Err(StoreError::Io(e)) => {
                return (StatusCode::INTERNAL_SERVER_ERROR, format!("Could not save file: {e}")).into_response()
            }
        };
        let path = record.path.clone();
        return match state.queue.resolve(&id, Outcome::Captured(record)) {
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
        };
    }
}
