//! Debug-build-only hooks for the automated iPhone checks in `e2e/`. Compiled only with
//! `debug_assertions`; served on the loopback MCP listener, never on the phone port.
//!
//! - `POST /debug/sse-pause?secs=N`: every phone SSE stream (and any new one) stops writing,
//!   pings included, for N seconds (max 120), as a network outage would look to the phone.
//! - `POST /debug/capture-stall?secs=N`: capture uploads stop reading their body for N seconds
//!   (max 120; 0 ends a stall), as a slow network would look to the phone (e2e cancel check).
//! - `POST /debug/revoke`: unpair, through the same code path as the settings window's command.
//! - `GET /debug/status`: `{"phone_connected": bool}`, as the settings window's status reports it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tokio::time::Instant;

use crate::commands::SettingsState;

const MAX_PAUSE_SECS: u64 = 120;

static SSE_PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Stop SSE writes until `d` from now.
pub fn pause_sse(d: Duration) {
    *SSE_PAUSED_UNTIL.lock().unwrap() = Some(Instant::now() + d);
}

/// Returns once no SSE pause is in effect.
pub async fn sse_gate() {
    loop {
        let until = *SSE_PAUSED_UNTIL.lock().unwrap();
        match until {
            Some(u) if Instant::now() < u => tokio::time::sleep_until(u).await,
            _ => return,
        }
    }
}

static CAPTURE_STALLED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Stop reading capture bodies until `d` from now (`Duration::ZERO` ends a stall).
pub fn stall_capture(d: Duration) {
    *CAPTURE_STALLED_UNTIL.lock().unwrap() = (!d.is_zero()).then(|| Instant::now() + d);
}

/// Returns once no capture stall is in effect; a stall ended early lets it return within 100 ms.
pub async fn capture_gate() {
    loop {
        let until = *CAPTURE_STALLED_UNTIL.lock().unwrap();
        match until {
            Some(u) if Instant::now() < u => {
                tokio::time::sleep(Duration::from_millis(100).min(u - Instant::now())).await
            }
            _ => return,
        }
    }
}

#[derive(serde::Deserialize)]
struct PauseQuery {
    secs: u64,
}

async fn sse_pause(Query(q): Query<PauseQuery>) -> StatusCode {
    pause_sse(Duration::from_secs(q.secs.min(MAX_PAUSE_SECS)));
    StatusCode::NO_CONTENT
}

async fn capture_stall(Query(q): Query<PauseQuery>) -> StatusCode {
    stall_capture(Duration::from_secs(q.secs.min(MAX_PAUSE_SECS)));
    StatusCode::NO_CONTENT
}

async fn revoke(State(s): State<Arc<SettingsState>>) -> Response {
    // The settings window's `revoke_pairing` path; the new URLs are not returned (they hold the token).
    match crate::commands::revoke_with_lan_urls(&s) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn status(State(s): State<Arc<SettingsState>>) -> Json<serde_json::Value> {
    let st = crate::commands::build_status(&s, None, None, false, "");
    Json(serde_json::json!({ "phone_connected": st.phone_connected }))
}

/// No browser page may call these: any `Origin` header is refused.
async fn no_origin(req: Request, next: Next) -> Response {
    if req.headers().contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    next.run(req).await
}

pub fn router(settings: Arc<SettingsState>) -> Router {
    Router::new()
        .route("/debug/sse-pause", post(sse_pause))
        .route("/debug/capture-stall", post(capture_stall))
        .route("/debug/revoke", post(revoke))
        .route("/debug/status", get(status))
        .layer(middleware::from_fn(no_origin))
        .with_state(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn gate_waits_out_the_pause() {
        sse_gate().await; // no pause: returns at once
        pause_sse(Duration::from_secs(30));
        let start = Instant::now();
        sse_gate().await;
        assert!(start.elapsed() >= Duration::from_secs(30));
        *SSE_PAUSED_UNTIL.lock().unwrap() = None;
    }

    #[tokio::test(start_paused = true)]
    async fn capture_gate_waits_until_the_stall_ends() {
        capture_gate().await; // no stall: returns at once
        stall_capture(Duration::from_secs(30));
        let start = Instant::now();
        let gate = tokio::spawn(capture_gate());
        tokio::time::sleep(Duration::from_secs(5)).await;
        stall_capture(Duration::ZERO); // ended early
        gate.await.unwrap();
        let waited = start.elapsed();
        assert!(
            waited >= Duration::from_secs(5) && waited < Duration::from_secs(6),
            "{waited:?}"
        );
    }
}
