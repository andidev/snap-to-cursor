//! Debug-build-only hooks for the automated iPhone checks in `e2e/`. Compiled only with
//! `debug_assertions`; served on the loopback MCP listener, never on the phone port.
//!
//! - `POST /debug/sse-pause?secs=N`: every phone SSE stream (and any new one) stops writing,
//!   pings included, for N seconds (max 120), as a network outage would look to the phone.
//! - `POST /debug/capture-stall?secs=N`: capture uploads stop reading their body for N seconds
//!   (max 120; 0 ends a stall), as a slow network would look to the phone (e2e cancel check).
//! - `POST /debug/revoke`: unpair, through the same code path as the settings window's command.
//! - `POST /debug/phone-start`: start the phone server, as Settings does before showing the QR code
//!   (200, or 500 with the message).
//! - `GET /debug/status`: `{"phone_connected": bool, "pair_code": string|null}`, as the
//!   settings window's status reports them.
//! - `POST /debug/pair-answer` `{"code", "allow"}`: Settings' Allow/Deny on a phone's pair request.
//! - `POST /debug/delivery-folder` `{"path": string|null}`: set or clear the custom delivery
//!   folder, as the settings window's folder picker would (e2e folder mode).
//! - `POST /debug/delivery-dry-run` `{"on": bool}`: paste delivery writes the clipboard but never
//!   posts a keystroke, so e2e never pastes into the owner's apps.
//! - `GET /debug/delivery`, `PUT /debug/delivery` `{"mode": "paste"|"folder"}`: the "Goes to"
//!   setting as the phone sees it, `{"mode", "folder_name"}` (what `GET/PUT /api/delivery`
//!   answers a paired phone; 400 for a bad mode).
//! - `GET /debug/state`: `{"pending": [...]}`, the agents' open requests (what `GET /api/state`
//!   answers a paired phone).
//! - `POST /debug/decline/{id}` `{"reason"?}`: decline an agent's request, as the phone's Decline
//!   does (204; 404 for an unknown request, 409 for one already answered).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tokio::time::Instant;

use crate::commands::SettingsState;
use crate::delivery::PlatformDelivery as MacDelivery;
use crate::delivery::{DeliveryMode, DeliverySettings, DeliveryView};
use crate::queue::{Outcome, Queue};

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
    // The settings window's `revoke_pairing` path (Unpair all); the new URLs are not returned (they
    // hold the pairing secret).
    match crate::commands::revoke_with_lan_urls(&s) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn phone_start(State(s): State<Arc<SettingsState>>) -> Response {
    match crate::commands::start_phone(&s) {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn status(State(s): State<Arc<SettingsState>>) -> Json<serde_json::Value> {
    let st = crate::commands::build_status(&s, None, None, false, "");
    Json(serde_json::json!({
        "phone_connected": st.phone_connected,
        "pair_code": st.pair_request.map(|r| r.code),
    }))
}

#[derive(serde::Deserialize)]
struct PairAnswerBody {
    code: String,
    allow: bool,
}

/// What Settings' Allow/Deny does (`answer_pair_request`); 409 when no request has that code.
async fn pair_answer(
    State(s): State<Arc<SettingsState>>,
    Json(b): Json<PairAnswerBody>,
) -> StatusCode {
    if s.pair_requests.answer(&b.code, b.allow) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CONFLICT
    }
}

/// No browser page may call these: any `Origin` header is refused, and so is a `Host` other than
/// loopback, which a DNS-rebinding page's same-origin GET (sent with no `Origin`) still carries.
async fn no_origin(req: Request, next: Next) -> Response {
    if req.headers().contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    if !req
        .headers()
        .get(header::HOST)
        .is_some_and(|h| loopback_host(h.as_bytes()))
    {
        return (StatusCode::FORBIDDEN, "Host not allowed").into_response();
    }
    next.run(req).await
}

/// `127.0.0.1`, `localhost` or `[::1]`, with or without a port.
fn loopback_host(host: &[u8]) -> bool {
    let name = match host.strip_prefix(b"[") {
        Some(v6) => v6.split(|&b| b == b']').next().unwrap_or_default(),
        None => host.split(|&b| b == b':').next().unwrap_or_default(),
    };
    name == b"127.0.0.1" || name.eq_ignore_ascii_case(b"localhost") || name == b"::1"
}

#[derive(Clone)]
struct DeliveryHooks {
    settings: Arc<DeliverySettings>,
    mac: Arc<MacDelivery>,
}

#[derive(serde::Deserialize)]
struct FolderBody {
    path: Option<PathBuf>,
}

async fn delivery_folder(State(h): State<DeliveryHooks>, Json(b): Json<FolderBody>) -> Response {
    match h.settings.set_folder(b.path) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct DryRunBody {
    on: bool,
}

async fn delivery_dry_run(State(h): State<DeliveryHooks>, Json(b): Json<DryRunBody>) -> StatusCode {
    h.mac.set_dry_run(b.on);
    StatusCode::NO_CONTENT
}

async fn get_delivery(State(h): State<DeliveryHooks>) -> Json<DeliveryView> {
    Json(DeliveryView::from(&h.settings.get()))
}

#[derive(serde::Deserialize)]
struct ModeBody {
    mode: DeliveryMode,
}

/// `PUT /api/delivery`'s body and answers, through the same `set_mode`.
async fn put_delivery(State(h): State<DeliveryHooks>, body: Bytes) -> Response {
    let Ok(ModeBody { mode }) = serde_json::from_slice(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            "Mode must be \"paste\" or \"folder\"",
        )
            .into_response();
    };
    match h.settings.set_mode(mode) {
        Ok(cfg) => Json(DeliveryView::from(&cfg)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn delivery_router(settings: Arc<DeliverySettings>, mac: Arc<MacDelivery>) -> Router {
    Router::new()
        .route("/debug/delivery", get(get_delivery).put(put_delivery))
        .route("/debug/delivery-folder", post(delivery_folder))
        .route("/debug/delivery-dry-run", post(delivery_dry_run))
        .with_state(DeliveryHooks { settings, mac })
}

/// `GET /api/state`'s answer.
async fn state(State(q): State<Arc<Queue>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "pending": q.pending() }))
}

#[derive(serde::Deserialize, Default)]
struct DeclineBody {
    reason: Option<String>,
}

/// The phone's Decline (`POST /api/requests/{id}/decline`), with the same answers.
async fn decline(
    State(q): State<Arc<Queue>>,
    Path(id): Path<String>,
    body: Option<Json<DeclineBody>>,
) -> Response {
    let reason = body
        .and_then(|Json(b)| b.reason)
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    match q.resolve(&id, Outcome::Declined { reason }) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crate::phone_server::queue_error(e),
    }
}

fn queue_router(queue: Arc<Queue>) -> Router {
    Router::new()
        .route("/debug/state", get(state))
        .route("/debug/decline/{id}", post(decline))
        .with_state(queue)
}

pub fn router(
    settings: Arc<SettingsState>,
    delivery: Arc<DeliverySettings>,
    mac: Arc<MacDelivery>,
) -> Router {
    let queue = settings.queue.clone();
    Router::new()
        .route("/debug/sse-pause", post(sse_pause))
        .route("/debug/capture-stall", post(capture_stall))
        .route("/debug/revoke", post(revoke))
        .route("/debug/phone-start", post(phone_start))
        .route("/debug/status", get(status))
        .route("/debug/pair-answer", post(pair_answer))
        .with_state(settings)
        .merge(delivery_router(delivery, mac))
        .merge(queue_router(queue))
        .layer(middleware::from_fn(no_origin))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn serve_delivery_hooks() -> (String, Arc<DeliverySettings>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let settings = DeliverySettings::load(&dir.path().join("delivery.json"));
        let mac = Arc::new(MacDelivery::new(dir.path().join("paste-keys.json")));
        let app = delivery_router(settings.clone(), mac).layer(middleware::from_fn(no_origin));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), settings, dir)
    }

    #[tokio::test]
    async fn delivery_folder_hook_sets_and_clears() {
        let (base, settings, dir) = serve_delivery_hooks().await;
        let post = |body: serde_json::Value| {
            let url = format!("{base}/debug/delivery-folder");
            async move {
                tokio::time::timeout(
                    Duration::from_secs(5),
                    reqwest::Client::new().post(url).json(&body).send(),
                )
                .await
                .unwrap()
                .unwrap()
            }
        };
        let res = post(serde_json::json!({ "path": dir.path() })).await;
        assert_eq!(res.status(), 204);
        assert_eq!(settings.get().folder.as_deref(), Some(dir.path()));
        let res = post(serde_json::json!({ "path": null })).await;
        assert_eq!(res.status(), 204);
        assert_eq!(settings.get().folder, None);
    }

    #[tokio::test]
    async fn dry_run_hook_works_and_refuses_origin() {
        let (base, _settings, _dir) = serve_delivery_hooks().await;
        let res = tokio::time::timeout(
            Duration::from_secs(5),
            reqwest::Client::new()
                .post(format!("{base}/debug/delivery-dry-run"))
                .header("Origin", "http://evil.example")
                .json(&serde_json::json!({ "on": true }))
                .send(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(res.status(), 403);
        let res = tokio::time::timeout(
            Duration::from_secs(5),
            reqwest::Client::new()
                .post(format!("{base}/debug/delivery-dry-run"))
                .json(&serde_json::json!({ "on": true }))
                .send(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(res.status(), 204);
    }

    #[tokio::test]
    async fn hooks_refuse_a_rebound_host() {
        // A page on evil.example whose name re-resolves to 127.0.0.1 sends a same-origin GET with
        // no Origin header, but its Host is still evil.example.
        let (base, _settings, _dir) = serve_delivery_hooks().await;
        let send = |host: &'static str| {
            reqwest::Client::new()
                .post(format!("{base}/debug/delivery-dry-run"))
                .header("Host", host)
                .json(&serde_json::json!({ "on": true }))
                .send()
        };
        let res = tokio::time::timeout(Duration::from_secs(5), send("evil.example:47801"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(res.status(), 403);
        for host in [
            "127.0.0.1:47801",
            "localhost:47801",
            "localhost",
            "[::1]:47801",
        ] {
            let res = tokio::time::timeout(Duration::from_secs(5), send(host))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(res.status(), 204, "{host}");
        }
    }

    async fn send(req: reqwest::RequestBuilder) -> reqwest::Response {
        tokio::time::timeout(Duration::from_secs(5), req.send())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn delivery_hook_reads_and_sets_the_mode() {
        let (base, settings, dir) = serve_delivery_hooks().await;
        let url = format!("{base}/debug/delivery");
        let c = reqwest::Client::new();
        settings.set_folder(Some(dir.path().to_path_buf())).unwrap();
        let folder_name = dir.path().file_name().unwrap().to_string_lossy();

        let res = send(c.put(&url).json(&serde_json::json!({ "mode": "folder" }))).await;
        assert_eq!(res.status(), 200);
        let body: serde_json::Value = res.json().await.unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "mode": "folder", "folder_name": folder_name })
        );
        assert_eq!(settings.get().mode, DeliveryMode::Folder);

        let res = send(c.get(&url)).await;
        assert_eq!(res.status(), 200);
        let body: serde_json::Value = res.json().await.unwrap();
        assert_eq!(body["mode"], "folder");

        let res = send(c.put(&url).json(&serde_json::json!({ "mode": "paste" }))).await;
        assert_eq!(
            res.json::<serde_json::Value>().await.unwrap()["mode"],
            "paste"
        );
        assert_eq!(settings.get().mode, DeliveryMode::Paste);

        let res = send(
            c.put(&url)
                .json(&serde_json::json!({ "mode": "elsewhere" })),
        )
        .await;
        assert_eq!(res.status(), 400);
        assert_eq!(settings.get().mode, DeliveryMode::Paste);
    }

    async fn serve_queue_hooks() -> (String, Arc<Queue>) {
        let queue = Queue::new();
        let app = queue_router(queue.clone()).layer(middleware::from_fn(no_origin));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), queue)
    }

    #[tokio::test]
    async fn state_hook_lists_pending_and_decline_hook_declines() {
        let (base, queue) = serve_queue_hooks().await;
        let c = reqwest::Client::new();
        let req = queue.create(
            crate::store::CaptureKind::Photo,
            "show the label".into(),
            None,
            1,
        );

        let res = send(c.get(format!("{base}/debug/state"))).await;
        assert_eq!(res.status(), 200);
        let body: serde_json::Value = res.json().await.unwrap();
        let pending = body["pending"].as_array().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["id"], req.id.as_str());
        assert_eq!(pending[0]["prompt"], "show the label");

        let decline = format!("{base}/debug/decline/{}", req.id);
        let res = send(
            c.post(&decline)
                .json(&serde_json::json!({ "reason": " e2e cleanup " })),
        )
        .await;
        assert_eq!(res.status(), 204);
        assert!(queue.pending().is_empty());
        let outcome = queue.wait(&req.id, Duration::from_secs(1)).await.unwrap();
        assert_eq!(
            outcome,
            crate::queue::WaitResult::Resolved(Outcome::Declined {
                reason: Some("e2e cleanup".into())
            })
        );

        // An unknown id is 404, and nothing is left pending.
        let res = send(c.post(format!("{base}/debug/decline/nope"))).await;
        assert_eq!(res.status(), 404);
        let res = send(c.get(format!("{base}/debug/state"))).await;
        assert_eq!(
            res.json::<serde_json::Value>().await.unwrap(),
            serde_json::json!({ "pending": [] })
        );
    }

    #[tokio::test]
    async fn decline_hook_refuses_a_second_answer_and_a_browser() {
        let (base, queue) = serve_queue_hooks().await;
        let c = reqwest::Client::new();
        let req = queue.create(crate::store::CaptureKind::Photo, "p".into(), None, 1);
        let url = format!("{base}/debug/decline/{}", req.id);

        let res = send(c.post(&url).header("Origin", "http://evil.example")).await;
        assert_eq!(res.status(), 403);
        assert_eq!(queue.pending().len(), 1);
        let res = send(
            c.get(format!("{base}/debug/state"))
                .header("Host", "evil.example:47801"),
        )
        .await;
        assert_eq!(res.status(), 403);

        assert_eq!(send(c.post(&url)).await.status(), 204); // no body: declined with no reason
        assert_eq!(send(c.post(&url)).await.status(), 409);
    }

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
