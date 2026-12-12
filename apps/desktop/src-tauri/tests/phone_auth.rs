//! Who may use `/api/*`: only a paired phone, each request sealed with its own key, fresh and
//! never replayed. The page and its files need nothing; an old page gets only the build.

mod support;

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde_json::json;
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::phones::Phones;
use snaptocursor::queue::Queue;
use snaptocursor::store::{CaptureKind, Store};
use support::phone_client::{fresh_nonce, now_ms, Body, Events, PhoneClient};

const OLD_TOKEN: &str = "old-token";

struct Env {
    base: String,
    phones: Arc<Phones>,
    queue: Arc<Queue>,
    phone: PhoneClient,
    _dir: tempfile::TempDir,
}

async fn serve() -> Env {
    serve_in(tempfile::tempdir().unwrap()).await
}

async fn serve_in(dir: tempfile::TempDir) -> Env {
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let queue = Queue::new();
    let mut state = PhoneState::new(
        store,
        phones.clone(),
        queue.clone(),
        Default::default(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    state.ping_every = Duration::from_millis(100);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    let base = format!("http://{addr}");
    let phone = PhoneClient::pair(&base, &phones.secret()).await;
    Env {
        base,
        phones,
        queue,
        phone,
        _dir: dir,
    }
}

/// A dir whose old `pairing-token` moves over when the phones load.
fn dir_with_old_token() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pairing-token"), OLD_TOKEN).unwrap();
    dir
}

fn assert_time_is_now(v: &serde_json::Value) {
    let t = v["time_ms"]
        .as_u64()
        .unwrap_or_else(|| panic!("no time_ms in {v}"));
    assert!(t.abs_diff(now_ms()) < 5_000, "{t}");
}

#[tokio::test]
async fn sealed_get_state_round_trips() {
    let e = serve().await;
    let req = e
        .queue
        .create(CaptureKind::Photo, "the whiteboard".into(), None, 1);
    let a = e.phone.get("/api/state").await;
    assert_eq!(a.status, 200);
    assert!(a.sealed, "the answer is an envelope");
    assert_eq!(a.json()["pending"][0]["id"], req.id.as_str());
    let last_seen = e.phones.get(&e.phone.id).unwrap().last_seen;
    assert!(
        last_seen.is_some(),
        "a verified request marks the phone seen"
    );
}

#[tokio::test]
async fn the_answer_is_bound_to_its_request() {
    // The envelope opens only under the request's own nonce: another request's answer can't
    // be swapped in.
    let e = serve().await;
    let nonce = fresh_nonce();
    let req = e.phone.build(
        Method::GET,
        "/api/state",
        Body::None,
        e.phone.time_ms(),
        &nonce,
    );
    let raw = req.send().await.unwrap().bytes().await.unwrap();
    let env: snaptocursor::phone_crypto::Envelope = serde_json::from_slice(&raw).unwrap();
    let a = |n: &str| snaptocursor::phone_crypto::aad(&["resp", "GET", "/api/state", n]);
    assert!(snaptocursor::phone_crypto::open(&e.phone.key, &a(&nonce), &env).is_some());
    assert!(snaptocursor::phone_crypto::open(&e.phone.key, &a(&fresh_nonce()), &env).is_none());
}

#[tokio::test]
async fn unknown_phone_is_401() {
    let e = serve().await;
    let mut stranger = PhoneClient::pair(&e.base, &e.phones.secret()).await;
    stranger.id = "not-a-phone".into();
    let a = stranger.get("/api/state").await;
    assert_eq!(a.status, 401);
    assert_eq!(a.reason(), "unknown_phone");
    assert_time_is_now(&a.json());

    // No phone at all.
    let res = reqwest::get(format!("{}/api/state", e.base)).await.unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn a_seal_under_another_key_is_401() {
    let e = serve().await;
    let mut wrong = PhoneClient::pair(&e.base, &e.phones.secret()).await;
    wrong.id = e.phone.id.clone();
    let a = wrong.get("/api/state").await;
    assert_eq!(a.status, 401);
    assert_eq!(a.reason(), "bad_seal");
    assert_time_is_now(&a.json());
}

#[tokio::test]
async fn removed_phone_is_401_and_its_stream_ends() {
    let e = serve().await;
    let other = PhoneClient::pair(&e.base, &e.phones.secret()).await;
    let res = e.phone.open_events().await;
    assert_eq!(res.status(), 200);
    let mut events = Events::new(res);
    events
        .until(&e.phone, "pending", Duration::from_secs(5), |_| true)
        .await;

    // Removing another phone leaves this stream open.
    e.phones.remove(&other.id).unwrap();
    events
        .until(&e.phone, "ping", Duration::from_secs(5), |_| true)
        .await;

    e.phones.remove(&e.phone.id).unwrap();
    assert!(
        events.ends_within(Duration::from_secs(2)).await,
        "the removed phone's stream ends"
    );
    let a = e.phone.get("/api/state").await;
    assert_eq!(a.status, 401);
    assert_eq!(a.reason(), "unknown_phone");
    assert_eq!(e.phone.open_events().await.status(), 401);
}

#[tokio::test]
async fn stale_time_is_400_with_the_computer_time() {
    let e = serve().await;
    for off in [-121_000i64, 121_000] {
        e.phone.set_clock_off(off);
        let a = e
            .phone
            .send_once(Method::GET, "/api/state", Body::None)
            .await;
        assert_eq!(a.status, 400, "{off}");
        assert_eq!(a.reason(), "stale_time");
        assert_time_is_now(&a.json());
    }
    // Inside the window is fine.
    e.phone.set_clock_off(-100_000);
    assert_eq!(
        e.phone
            .send_once(Method::GET, "/api/state", Body::None)
            .await
            .status,
        200
    );

    // The event stream's time is checked the same way.
    let url = e
        .phone
        .events_url_with(&e.phone.key, now_ms() - 3_600_000, &fresh_nonce());
    let res = reqwest::get(url).await.unwrap();
    assert_eq!(res.status(), 400);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "stale_time");
    assert_time_is_now(&v);
}

#[tokio::test]
async fn phone_clock_hours_off_still_connects() {
    // Review Focus 4: a phone set hours off (or to another time zone) takes the computer's
    // time from the refusal and its retry goes through.
    let e = serve().await;
    e.phone.set_clock_off(-5 * 3_600_000);
    let a = e.phone.get("/api/state").await;
    assert_eq!(a.status, 200);
    assert!(a.sealed);

    // And the stream's first event tells it the computer's time.
    e.phone.set_clock_off(0);
    let mut events = Events::new(e.phone.open_events().await);
    let (name, data) = events.next_raw(Duration::from_secs(5)).await.unwrap();
    assert_eq!(name, "time");
    assert_time_is_now(&e.phone.open_event("time", &data));
}

#[tokio::test]
async fn replayed_nonce_is_409() {
    let e = serve().await;
    let nonce = fresh_nonce();
    let t = e.phone.time_ms();
    let first = e
        .phone
        .build(Method::GET, "/api/state", Body::None, t, &nonce);
    assert_eq!(first.send().await.unwrap().status(), 200);
    let again = e
        .phone
        .build(Method::GET, "/api/state", Body::None, t, &nonce);
    let res = again.send().await.unwrap();
    assert_eq!(res.status(), 409);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "replayed");

    // A replayed event-stream URL too.
    let url = e.phone.events_url();
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 200);
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 409);
}

#[tokio::test]
async fn body_moved_to_another_route_fails() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let nonce = fresh_nonce();
    let t = e.phone.time_ms();
    // Sealed for PUT /api/delivery, sent to the decline route instead.
    let a =
        snaptocursor::phone_crypto::aad(&["req", "PUT", "/api/delivery", &t.to_string(), &nonce]);
    let body = snaptocursor::phone_crypto::seal_raw(&e.phone.key, &a, br#"{"reason":"x"}"#);
    let res = reqwest::Client::new()
        .post(format!("{}/api/requests/{}/decline", e.base, req.id))
        .header("X-Phone", &e.phone.id)
        .header("X-Time", t.to_string())
        .header("X-Nonce", &nonce)
        .header("Content-Type", "application/octet-stream")
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "bad_seal");
    assert_eq!(e.queue.pending().len(), 1, "the request is still open");
}

#[tokio::test]
async fn a_plain_body_is_refused() {
    let e = serve().await;
    let res = reqwest::Client::new()
        .put(format!("{}/api/delivery", e.base))
        .header("X-Phone", &e.phone.id)
        .header("X-Time", e.phone.time_ms().to_string())
        .header("X-Nonce", fresh_nonce())
        .json(&json!({ "mode": "folder" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

/// A valid `X-Seal` (over the empty body) for `method path` at `time` and `nonce`.
fn x_seal(e: &Env, method: &str, path: &str, time: u64, nonce: &str) -> String {
    let a = snaptocursor::phone_crypto::aad(&["req", method, path, &time.to_string(), nonce]);
    support::phone_client::b64(&snaptocursor::phone_crypto::seal_raw(&e.phone.key, &a, b""))
}

#[tokio::test]
async fn x_seal_with_a_body_is_refused_where_a_sealed_body_is_expected() {
    // Both proofs at once, each valid on its own: refused, and the route never runs.
    let e = serve().await;
    let nonce = fresh_nonce();
    let t = e.phone.time_ms();
    let req = e.phone.build(
        Method::PUT,
        "/api/delivery",
        Body::Json(json!({ "mode": "folder" })),
        t,
        &nonce,
    );
    let res = req
        .header("X-Seal", x_seal(&e, "PUT", "/api/delivery", t, &nonce))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "bad_seal");
    assert_time_is_now(&v);
    let now = e.phone.get("/api/delivery").await;
    assert_eq!(now.status, 200);
    assert_ne!(now.json()["mode"], "folder", "the route never ran");
}

#[tokio::test]
async fn a_body_with_x_seal_is_refused_where_no_body_is_expected() {
    // A route that takes `X-Seal` alone, sent a body as well (sealed, so it would open).
    let e = serve().await;
    let nonce = fresh_nonce();
    let t = e.phone.time_ms();
    let a = snaptocursor::phone_crypto::aad(&["req", "GET", "/api/state", &t.to_string(), &nonce]);
    let body = snaptocursor::phone_crypto::seal_raw(&e.phone.key, &a, b"{}");
    let res = e
        .phone
        .build(Method::GET, "/api/state", Body::None, t, &nonce)
        .header("Content-Type", "application/octet-stream")
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "bad_seal");
    assert_time_is_now(&v);
}

#[tokio::test]
async fn events_url_with_a_bad_mac_is_401() {
    let e = serve().await;
    let url = e
        .phone
        .events_url_with(&[9u8; 32], e.phone.time_ms(), &fresh_nonce());
    let res = reqwest::get(url).await.unwrap();
    assert_eq!(res.status(), 401);
    let v: serde_json::Value = res.json().await.unwrap();
    assert_eq!(v["reason"], "bad_seal");
    assert_time_is_now(&v);
}

#[tokio::test]
async fn event_data_is_sealed() {
    let e = serve().await;
    e.queue
        .create(CaptureKind::Photo, "the whiteboard".into(), None, 1);
    let mut events = Events::new(e.phone.open_events().await);
    let mut names = Vec::new();
    while names.len() < 5 {
        let (name, data) = events.next_raw(Duration::from_secs(5)).await.unwrap();
        assert!(!data.contains("whiteboard"), "{name} is in clear: {data}");
        let v = e.phone.open_event(&name, &data);
        if name == "pending" {
            assert_eq!(v[0]["prompt"], "the whiteboard");
        }
        names.push(name);
    }
    assert_eq!(names, ["time", "build", "pending", "delivery", "ping"]);
}

#[tokio::test]
async fn old_token_stream_carries_only_the_build_event() {
    // Review Focus 1: a page open since before the update still holds the old token; its
    // stream tells it the build (so it reloads into the new page) and nothing else.
    let e = serve_in(dir_with_old_token()).await;
    e.queue
        .create(CaptureKind::Photo, "secret prompt".into(), None, 1);
    let res = reqwest::get(format!("{}/api/events?t={OLD_TOKEN}", e.base))
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let mut events = Events::new(res);
    let (name, data) = events.next_raw(Duration::from_secs(5)).await.unwrap();
    assert_eq!(name, "build");
    let build: String =
        serde_json::from_str(&data).expect("the build in clear, as old pages read it");
    assert_eq!(build, snaptocursor::phone_server::page_build());
    for _ in 0..3 {
        let (name, data) = events.next_raw(Duration::from_secs(5)).await.unwrap();
        assert_eq!(name, "ping", "{data}");
    }
    e.queue
        .create(CaptureKind::Photo, "another".into(), None, 1);
    let (name, _) = events.next_raw(Duration::from_secs(5)).await.unwrap();
    assert_eq!(name, "ping", "no pending list for an old page");

    // Unpair all forgets the old token: the stream ends.
    e.phones.unpair_all().unwrap();
    assert!(events.ends_within(Duration::from_secs(2)).await);
    let res = reqwest::get(format!("{}/api/events?t={OLD_TOKEN}", e.base))
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn the_shared_token_no_longer_opens_the_api() {
    let e = serve_in(dir_with_old_token()).await;
    let secret = e.phones.secret();
    let c = reqwest::Client::new();
    for token in [secret.as_str(), OLD_TOKEN] {
        for path in ["/api/state", "/api/delivery", "/api/anything"] {
            let res = c
                .get(format!("{}{path}", e.base))
                .bearer_auth(token)
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), 401, "{path}");
            let res = c
                .get(format!("{}{path}?t={token}", e.base))
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), 401, "{path}?t=");
        }
    }
    // The pairing secret gets no event stream, not even the old page's.
    let res = c
        .get(format!("{}/api/events?t={secret}", e.base))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn a_paired_phone_reaches_the_router() {
    let e = serve().await;
    // A verified request for an unknown route is the router's 404, not 401.
    let a = e.phone.get("/api/anything").await;
    assert_eq!(a.status, 404);
}

#[tokio::test]
async fn index_needs_no_token() {
    let e = serve().await;
    let res = reqwest::get(format!("{}/", e.base)).await.unwrap();
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn home_screen_files_are_served_without_a_token() {
    let e = serve().await;
    let base = &e.base;
    for (path, mime) in [
        ("/manifest.webmanifest", "application/manifest+json"),
        ("/apple-touch-icon.png", "image/png"),
        ("/icon-192.png", "image/png"),
        ("/icon-512.png", "image/png"),
    ] {
        let res = reqwest::get(format!("{base}{path}")).await.unwrap();
        assert_eq!(res.status(), 200, "{path}");
        assert_eq!(res.headers()[reqwest::header::CONTENT_TYPE], mime, "{path}");
    }
}

/// The built page and manifest go out under this Mac's name, so each Mac installs on the
/// Home Screen as its own app with its own label.
#[tokio::test]
async fn page_and_manifest_carry_the_mac_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let mut state = PhoneState::new(
        store,
        phones,
        snaptocursor::queue::Queue::new(),
        Default::default(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    let name = Arc::new(snaptocursor::phone_name::PhoneName::in_memory(
        "MacBook Pro",
    ));
    state.phone_name = name.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    let base = format!("http://{addr}");

    let html = reqwest::get(format!("{base}/?t=x"))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        html.contains(r#"name="apple-mobile-web-app-title" content="MacBook Pro""#),
        "{html}"
    );
    assert!(html.contains(r#"name="snaptocursor-mac" content="MacBook Pro""#));

    name.set("Office").unwrap();
    let res = reqwest::get(format!("{base}/manifest.webmanifest"))
        .await
        .unwrap();
    assert_eq!(res.headers()["content-type"], "application/manifest+json");
    let m: serde_json::Value = res.json().await.unwrap();
    assert_eq!(m["short_name"], "Office");
}

#[tokio::test]
async fn a_rebound_host_is_refused_even_for_a_paired_phone() {
    let e = serve().await;
    for path in ["/", "/pair", "/api/state"] {
        let nonce = fresh_nonce();
        let res = e
            .phone
            .build(Method::GET, path, Body::None, e.phone.time_ms(), &nonce)
            .header("Host", "evil.example:47800")
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "{path}");
    }
    let res = reqwest::Client::new()
        .post(format!("{}/pair", e.base))
        .header("Host", "evil.example:47800")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 403);
}

#[tokio::test]
async fn local_names_and_addresses_are_let_in() {
    let e = serve().await;
    for host in ["MacBook-Pro.local:47800", "192.168.1.5:47800", "localhost"] {
        let nonce = fresh_nonce();
        let req = e
            .phone
            .build(
                Method::GET,
                "/api/anything",
                Body::None,
                e.phone.time_ms(),
                &nonce,
            )
            .header("Host", host);
        let a = e
            .phone
            .answer(req, &Method::GET, "/api/anything", &nonce)
            .await;
        assert_eq!(a.status, 404, "{host} reaches the router");
    }
}
