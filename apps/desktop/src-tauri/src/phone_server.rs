//! HTTP server for the phone page: embedded static assets plus the upload route.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Request, State};
use axum::middleware::{self, Next};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;

use crate::config::MAX_UPLOAD_BYTES;
use crate::pairing::Pairing;
use crate::store::{CaptureKind, SaveMeta, Store, StoreError};

/// Multipart framing overhead allowed on top of the file cap.
const BODY_SLACK: u64 = 1 << 20;

#[derive(RustEmbed)]
#[folder = "../../phone/dist"]
struct PhoneAssets;

#[derive(Clone)]
pub struct PhoneState {
    pub store: Arc<Store>,
    pub max_upload_bytes: u64,
    pub pairing: Arc<Pairing>,
}

impl PhoneState {
    pub fn new(store: Arc<Store>, pairing: Arc<Pairing>) -> PhoneState {
        PhoneState { store, max_upload_bytes: MAX_UPLOAD_BYTES, pairing }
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
        .route("/api/upload", post(upload))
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

fn kind_for(mime: &str) -> CaptureKind {
    if mime.starts_with("video/") {
        CaptureKind::Video
    } else {
        CaptureKind::Photo
    }
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, msg.to_string()).into_response()
}

const TOO_LARGE_MSG: &str = "File is larger than the upload limit";

async fn upload(State(state): State<PhoneState>, headers: HeaderMap, mut multipart: Multipart) -> Response {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > state.max_upload_bytes.saturating_add(BODY_SLACK)) {
        return (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response();
    }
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
        let meta = SaveMeta {
            request_id: None,
            kind: kind_for(&mime),
            mime,
            original_name,
            prompt: None,
        };
        let stream = Box::pin(futures_util::stream::unfold(field, |mut f| async move {
            match f.chunk().await {
                Ok(Some(bytes)) => Some((Ok(bytes), f)),
                Ok(None) => None,
                Err(e) => Some((Err(e), f)),
            }
        }));
        return match state.store.save_stream(meta, stream, state.max_upload_bytes).await {
            Ok(record) => (StatusCode::CREATED, Json(record)).into_response(),
            Err(StoreError::TooLarge) => {
                (StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE_MSG).into_response()
            }
            Err(StoreError::Aborted) => bad_request("Upload was interrupted"),
            Err(StoreError::Io(e)) => {
                (StatusCode::INTERNAL_SERVER_ERROR, format!("Could not save file: {e}")).into_response()
            }
        };
    }
}
