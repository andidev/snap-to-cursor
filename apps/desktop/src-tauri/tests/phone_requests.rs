mod support;

use std::sync::Arc;
use std::time::Duration;

use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, PhoneState, Presence};
use snaptocursor::queue::{Outcome, PendingRequest, Queue, WaitResult};
use snaptocursor::store::{CaptureKind, Store};

struct Env {
    base: String,
    token: String,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    dir: tempfile::TempDir,
}

async fn serve_with_cap(cap: u64) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let token = pairing.token();
    let queue = Queue::new();
    let presence = Arc::new(Presence::default());
    let mut state = PhoneState::new(
        store,
        pairing,
        queue.clone(),
        presence.clone(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    state.max_upload_bytes = cap;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    Env {
        base: format!("http://{addr}"),
        token,
        queue,
        presence,
        dir,
    }
}

async fn serve() -> Env {
    serve_with_cap(1024).await
}

fn form(bytes: Vec<u8>, mime: &str, name: &str) -> reqwest::multipart::Form {
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name(name.to_string())
        .mime_str(mime)
        .unwrap();
    reqwest::multipart::Form::new().part("file", part)
}

fn capture_url(e: &Env, id: &str) -> String {
    format!("{}/api/requests/{id}/capture", e.base)
}

async fn capture(e: &Env, id: &str, mime: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(capture_url(e, id))
        .bearer_auth(&e.token)
        .multipart(form(b"sample bytes".to_vec(), mime, "IMG_0001.JPG"))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn capture_resolves_request_and_saves_file() {
    let e = serve().await;
    let req = e
        .queue
        .create(CaptureKind::Photo, "the whiteboard".into(), None, 1);
    let res = capture(&e, &req.id, "image/jpeg").await;
    assert_eq!(res.status(), 201);
    let body: serde_json::Value = res.json().await.unwrap();
    assert_eq!(body["ok"], true);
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
    assert_eq!(capture(&e, "nope", "image/jpeg").await.status(), 404);
    let res = reqwest::Client::new()
        .post(format!("{}/api/requests/nope/decline", e.base))
        .bearer_auth(&e.token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn capture_for_declined_is_409() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    assert_eq!(capture(&e, &req.id, "image/jpeg").await.status(), 409);
    let res = reqwest::Client::new()
        .post(format!("{}/api/requests/{}/decline", e.base, req.id))
        .bearer_auth(&e.token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 409);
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
    assert_eq!(
        capture(&e, &photo.id, "video/quicktime").await.status(),
        201
    );
    let (kind, path) = answered_kind(&e, &photo.id).await;
    assert_eq!(kind, CaptureKind::Video);
    assert!(
        path.to_string_lossy().ends_with(".mov"),
        "{}",
        path.display()
    );

    let video = e.queue.create(CaptureKind::Video, "x".into(), Some(10), 1);
    assert_eq!(capture(&e, &video.id, "image/jpeg").await.status(), 201);
    assert_eq!(answered_kind(&e, &video.id).await.0, CaptureKind::Photo);

    // A file keeps its own (sanitized) name, as a free capture's does.
    let file = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = reqwest::Client::new()
        .post(capture_url(&e, &file.id))
        .bearer_auth(&e.token)
        .multipart(form(b"%PDF-1.7".to_vec(), "application/pdf", "notes.pdf"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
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
    let res = reqwest::Client::new()
        .post(capture_url(&e, &req.id))
        .bearer_auth(&e.token)
        .multipart(form(vec![7u8; 11], "image/jpeg", "big.jpg"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 413);
    assert_eq!(e.queue.pending().len(), 1);
    let captures = e.dir.path().join("captures");
    assert!(std::fs::read_dir(captures).map(|d| d.count()).unwrap_or(0) == 0);
}

#[tokio::test]
async fn declared_content_length_over_limit_is_413_without_body() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let e = serve_with_cap(10).await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let addr = e.base.trim_start_matches("http://");
    let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST /api/requests/{}/capture HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {}\r\nContent-Type: multipart/form-data; boundary=x\r\nContent-Length: 5000000\r\nConnection: close\r\n\r\n",
        req.id, e.token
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
    let res = reqwest::Client::new()
        .post(format!("{}/api/requests/{}/decline", e.base, req.id))
        .bearer_auth(&e.token)
        .json(&serde_json::json!({ "reason": "not now" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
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
    // up to it.
    let e = serve_with_cap(1 << 20).await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = reqwest::Client::new()
        .post(format!("{}/api/requests/{}/decline", e.base, req.id))
        .bearer_auth(&e.token)
        .json(&serde_json::json!({ "reason": "a".repeat(64 * 1024) }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 413);
    assert_eq!(e.queue.pending().len(), 1);
}

#[tokio::test]
async fn state_lists_pending() {
    let e = serve().await;
    let req = e
        .queue
        .create(CaptureKind::Video, "a clip".into(), Some(10), 1);
    let res = reqwest::Client::new()
        .get(format!("{}/api/state", e.base))
        .bearer_auth(&e.token)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["pending"][0]["id"], req.id.as_str());
    assert_eq!(v["pending"][0]["max_seconds"], 10);
}

/// Reads SSE chunks until one containing `needle` arrives; returns the accumulated text.
async fn read_until(res: &mut reqwest::Response, needle: &str) -> String {
    let mut acc = String::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !acc.contains(needle) {
            let chunk = res.chunk().await.unwrap().expect("stream ended");
            acc.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {needle:?}; got {acc:?}"));
    acc
}

fn pending_from(sse: &str) -> Vec<PendingRequest> {
    let line = sse.lines().rev().find(|l| l.starts_with("data:")).unwrap();
    serde_json::from_str(line.trim_start_matches("data:").trim()).unwrap()
}

#[tokio::test]
async fn sse_sends_pending_on_connect_and_change() {
    let e = serve().await;
    let first = e.queue.create(CaptureKind::Photo, "first".into(), None, 1);
    let mut res = reqwest::Client::new()
        .get(format!("{}/api/events?t={}", e.base, e.token))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let text = read_until(&mut res, "first").await;
    assert!(text.contains("event: pending"), "got {text:?}");
    assert_eq!(pending_from(&text).len(), 1);

    let second = e.queue.create(CaptureKind::Photo, "second".into(), None, 1);
    let text = read_until(&mut res, "second").await;
    let list = pending_from(&text);
    assert_eq!(
        list.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec![second.id.as_str(), first.id.as_str()]
    );
}

#[tokio::test]
async fn presence_true_while_sse_open_false_after() {
    let e = serve().await;
    assert!(!e.presence.connected());
    let mut res = reqwest::Client::new()
        .get(format!("{}/api/events?t={}", e.base, e.token))
        .send()
        .await
        .unwrap();
    read_until(&mut res, "event: pending").await;
    assert!(e.presence.connected());
    drop(res);
    tokio::time::timeout(Duration::from_secs(5), async {
        while e.presence.connected() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("presence should drop after the stream closes");
}

/// The page carries the build it was served from, and the event stream opens with the build the
/// Mac serves now: a phone left open across an app update sees the two differ and reloads.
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

    let mut res = reqwest::Client::new()
        .get(format!("{}/api/events?t={}", e.base, e.token))
        .send()
        .await
        .unwrap();
    let text = read_until(&mut res, "event: pending").await;
    let first = text.split("\n\n").next().unwrap();
    assert!(first.contains("event: build"), "got {text:?}");
    let data = first.lines().find(|l| l.starts_with("data:")).unwrap();
    let sent: String = serde_json::from_str(data.trim_start_matches("data:").trim()).unwrap();
    assert_eq!(sent, page_build);
}
