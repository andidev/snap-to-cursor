mod support;

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde_json::json;
use snaptocursor::phone_server::{router, PhoneState, Presence};
use snaptocursor::phones::Phones;
use snaptocursor::queue::{Outcome, PendingRequest, Queue, WaitResult};
use snaptocursor::store::{CaptureKind, Store};
use support::phone_client::{Answer, Events, PhoneClient};

struct Env {
    base: String,
    phone: PhoneClient,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    dir: tempfile::TempDir,
}

async fn serve_with_cap(cap: u64) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let secret = phones.secret();
    let queue = Queue::new();
    let presence = Arc::new(Presence::default());
    let mut state = PhoneState::new(
        store,
        phones,
        queue.clone(),
        presence.clone(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    state.max_upload_bytes = cap;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    let base = format!("http://{addr}");
    let phone = PhoneClient::pair(&base, &secret).await;
    Env {
        base,
        phone,
        queue,
        presence,
        dir,
    }
}

async fn serve() -> Env {
    serve_with_cap(1024).await
}

/// Answers request `id` with a file, in pieces.
async fn upload(e: &Env, id: &str, bytes: &[u8], mime: &str, name: &str) -> Answer {
    e.phone.upload(name, mime, bytes, Some(id)).await
}

async fn capture(e: &Env, id: &str, mime: &str) -> Answer {
    upload(e, id, b"sample bytes", mime, "IMG_0001.JPG").await
}

async fn decline(e: &Env, id: &str, body: serde_json::Value) -> Answer {
    let path = format!("/api/requests/{id}/decline");
    e.phone.send(Method::POST, &path, Some(body)).await
}

#[tokio::test]
async fn capture_resolves_request_and_saves_file() {
    let e = serve().await;
    let req = e
        .queue
        .create(CaptureKind::Photo, "the whiteboard".into(), None, 1);
    let res = capture(&e, &req.id, "image/jpeg").await;
    assert_eq!(res.status, 201);
    assert!(res.sealed);
    assert_eq!(res.json()["ok"], true);
    match e.queue.wait(&req.id, Duration::from_secs(1)).await.unwrap() {
        WaitResult::Resolved(Outcome::Captured(rec)) => {
            assert_eq!(rec.request_id.as_deref(), Some(req.id.as_str()));
            assert_eq!(rec.prompt.as_deref(), Some("the whiteboard"));
            assert_eq!(std::fs::read(&rec.path).unwrap(), b"sample bytes");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn unknown_is_404() {
    let e = serve().await;
    assert_eq!(capture(&e, "nope", "image/jpeg").await.status, 404);
    let res = decline(&e, "nope", json!({})).await;
    assert_eq!(res.status, 404);
    assert!(res.sealed, "a handler's 4xx is sealed too");
}

#[tokio::test]
async fn capture_for_declined_is_409() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    assert_eq!(capture(&e, &req.id, "image/jpeg").await.status, 409);
    assert_eq!(decline(&e, &req.id, json!({})).await.status, 409);
}

/// The kind that actually arrived, from the resolved request's capture.
async fn answered_kind(e: &Env, id: &str) -> (CaptureKind, std::path::PathBuf) {
    match e.queue.wait(id, Duration::from_secs(1)).await.unwrap() {
        WaitResult::Resolved(Outcome::Captured(rec)) => (rec.kind, rec.path),
        other => panic!("expected a capture, got {other:?}"),
    }
}

#[tokio::test]
async fn any_kind_answers_a_request_and_keeps_its_own_kind() {
    let e = serve().await;
    let photo = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    assert_eq!(capture(&e, &photo.id, "video/quicktime").await.status, 201);
    let (kind, path) = answered_kind(&e, &photo.id).await;
    assert_eq!(kind, CaptureKind::Video);
    assert!(
        path.to_string_lossy().ends_with(".mov"),
        "{}",
        path.display()
    );

    let video = e.queue.create(CaptureKind::Video, "x".into(), Some(10), 1);
    assert_eq!(capture(&e, &video.id, "image/jpeg").await.status, 201);
    assert_eq!(answered_kind(&e, &video.id).await.0, CaptureKind::Photo);

    // A file keeps its own (sanitized) name, as a free capture's does.
    let file = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = upload(&e, &file.id, b"%PDF-1.7", "application/pdf", "notes.pdf").await;
    assert_eq!(res.status, 201);
    let (kind, path) = answered_kind(&e, &file.id).await;
    assert_eq!(kind, CaptureKind::File);
    assert!(
        path.to_string_lossy().ends_with("_notes.pdf"),
        "{}",
        path.display()
    );
}

#[tokio::test]
async fn capture_over_cap_is_413_and_request_stays_pending() {
    let e = serve_with_cap(10).await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = upload(&e, &req.id, &[7u8; 11], "image/jpeg", "big.jpg").await;
    assert_eq!(res.status, 413);
    assert_eq!(e.queue.pending().len(), 1);
    let captures = e.dir.path().join("captures");
    assert!(std::fs::read_dir(captures).map(|d| d.count()).unwrap_or(0) == 0);
}

#[tokio::test]
async fn declared_piece_length_over_limit_is_413_without_body() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let e = serve_with_cap(10).await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let created = e
        .phone
        .create_upload("a.jpg", "image/jpeg", 10, Some(&req.id))
        .await;
    assert_eq!(created.status, 200);
    let id = created.json()["upload_id"].as_str().unwrap().to_string();
    let addr = e.base.trim_start_matches("http://");
    let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let path = format!("/api/uploads/{id}/0");
    let auth = e
        .phone
        .build_piece(
            &id,
            0,
            true,
            b"",
            e.phone.time_ms(),
            &support::phone_client::fresh_nonce(),
        )
        .build()
        .unwrap();
    let auth: String = ["X-Phone", "X-Time", "X-Nonce"]
        .iter()
        .map(|h| format!("{h}: {}\r\n", auth.headers()[*h].to_str().unwrap()))
        .collect();
    // One piece and its seal are a little over 4 MiB: 5 MB is refused before it is read.
    let head = format!(
        "PUT {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Content-Type: application/octet-stream\r\nContent-Length: 5000000\r\nConnection: close\r\n\r\n",
    );
    conn.write_all(head.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 256];
    let n = tokio::time::timeout(Duration::from_secs(5), conn.read(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let got = String::from_utf8_lossy(&buf[..n]);
    assert!(got.starts_with("HTTP/1.1 413"), "got: {got}");
}

#[tokio::test]
async fn decline_resolves_with_reason() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = decline(&e, &req.id, json!({ "reason": "not now" })).await;
    assert_eq!(res.status, 204);
    assert_eq!(
        e.queue.wait(&req.id, Duration::from_secs(1)).await.unwrap(),
        WaitResult::Resolved(Outcome::Declined {
            reason: Some("not now".into())
        })
    );
}

#[tokio::test]
async fn decline_body_over_4_kib_is_413_and_request_stays_pending() {
    // The upload cap is for files; a decline reason is a few words and must not be buffered
    // up to it. Sealed, 5 KiB stays under the 16 KiB a sealed body may have, so the server
    // reads it all before refusing: a bigger body is refused part-way, and a client still
    // sending then can be reset before it reads the answer (Windows does).
    let e = serve_with_cap(1 << 20).await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = decline(&e, &req.id, json!({ "reason": "a".repeat(5 * 1024) })).await;
    assert_eq!(res.status, 413);
    assert_eq!(e.queue.pending().len(), 1);
}

#[tokio::test]
async fn state_lists_pending() {
    let e = serve().await;
    let req = e
        .queue
        .create(CaptureKind::Video, "a clip".into(), Some(10), 1);
    let res = e.phone.get("/api/state").await;
    assert_eq!(res.status, 200);
    let v = res.json();
    assert_eq!(v["pending"][0]["id"], req.id.as_str());
    assert_eq!(v["pending"][0]["max_seconds"], 10);
}

fn pending_list(v: &serde_json::Value) -> Vec<PendingRequest> {
    serde_json::from_value(v.clone()).unwrap()
}

async fn open_events(e: &Env) -> Events {
    let res = e.phone.open_events().await;
    assert_eq!(res.status(), 200);
    Events::new(res)
}

#[tokio::test]
async fn sse_sends_pending_on_connect_and_change() {
    let e = serve().await;
    let first = e.queue.create(CaptureKind::Photo, "first".into(), None, 1);
    let mut events = open_events(&e).await;
    let v = events
        .until(&e.phone, "pending", Duration::from_secs(5), |_| true)
        .await;
    assert_eq!(pending_list(&v).len(), 1);

    let second = e.queue.create(CaptureKind::Photo, "second".into(), None, 1);
    let v = events
        .until(&e.phone, "pending", Duration::from_secs(5), |v| {
            v.to_string().contains("second")
        })
        .await;
    let list = pending_list(&v);
    assert_eq!(
        list.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec![second.id.as_str(), first.id.as_str()]
    );
}

#[tokio::test]
async fn presence_true_while_sse_open_false_after() {
    let e = serve().await;
    assert!(!e.presence.connected());
    let mut events = open_events(&e).await;
    events
        .until(&e.phone, "pending", Duration::from_secs(5), |_| true)
        .await;
    assert!(e.presence.connected());
    drop(events);
    tokio::time::timeout(Duration::from_secs(5), async {
        while e.presence.connected() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("presence should drop after the stream closes");
}

/// The page carries the build it was served from, and the event stream opens with the build the
/// Mac serves now (right after the time): a phone left open across an app update sees the two
/// differ and reloads.
#[tokio::test]
async fn sse_opens_with_the_build_the_page_carries() {
    let e = serve().await;
    let html = reqwest::get(format!("{}/", e.base))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let marker = r#"<meta name="snaptocursor-build" content=""#;
    let start = html
        .find(marker)
        .unwrap_or_else(|| panic!("no build tag in {html:?}"))
        + marker.len();
    let page_build = &html[start..start + html[start..].find('"').unwrap()];
    assert!(!page_build.is_empty());

    let mut events = open_events(&e).await;
    let (name, _) = events.next_raw(Duration::from_secs(5)).await.unwrap();
    assert_eq!(name, "time");
    let (name, data) = events.next_raw(Duration::from_secs(5)).await.unwrap();
    assert_eq!(name, "build");
    assert_eq!(e.phone.open_event("build", &data), page_build);
}
