//! "Pair this phone": an unpaired phone asks, the owner answers in Settings, the phone collects the token.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use snaptocursor::pair_requests::PairRequests;
use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::store::Store;

struct Served {
    base: String,
    pairing: Arc<Pairing>,
    requests: Arc<PairRequests>,
    hook_calls: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

async fn serve() -> Served {
    let dir = tempfile::tempdir().unwrap();
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let mut state = PhoneState::new(
        Arc::new(Store::new(dir.path().join("captures"))),
        pairing.clone(),
        snaptocursor::queue::Queue::new(),
        Default::default(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    let hook_calls = Arc::new(AtomicUsize::new(0));
    let calls = hook_calls.clone();
    state.on_pair_request = Arc::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
    });
    state.pair_wait = Duration::from_millis(200);
    let requests = state.pair_requests.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap()
    });
    Served {
        base: format!("http://{addr}"),
        pairing,
        requests,
        hook_calls,
        _dir: dir,
    }
}

const SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

async fn open(s: &Served) -> (String, String) {
    let res = reqwest::Client::new()
        .post(format!("{}/pair", s.base))
        .header("User-Agent", SAFARI)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let v: Value = res.json().await.unwrap();
    (
        v["id"].as_str().unwrap().to_string(),
        v["code"].as_str().unwrap().to_string(),
    )
}

async fn poll(s: &Served, id: &str) -> (u16, Value) {
    let res = reqwest::get(format!("{}/pair/{id}", s.base)).await.unwrap();
    let status = res.status().as_u16();
    (status, res.json().await.unwrap())
}

#[tokio::test]
async fn allowed_phone_gets_the_token_once() {
    let s = serve().await;
    let (id, code) = open(&s).await;
    assert_eq!(
        s.hook_calls.load(Ordering::SeqCst),
        1,
        "Settings is brought forward"
    );
    let shown = s.requests.pending().unwrap();
    assert_eq!(shown.code, code);
    assert_eq!(shown.device, "iPhone \u{b7} Safari");

    // While the owner hasn't answered, the poll waits and then says pending.
    let (st, v) = poll(&s, &id).await;
    assert_eq!((st, v["status"].as_str()), (200, Some("pending")));

    // An answer during the wait ends it early.
    let requests = s.requests.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(requests.answer(&code, true));
    });
    let (st, v) = poll(&s, &id).await;
    assert_eq!(st, 200);
    assert_eq!(v["status"], "allowed");
    assert_eq!(v["token"].as_str().unwrap(), s.pairing.token());

    // The token works, and it is handed out only once.
    let res = reqwest::Client::new()
        .get(format!("{}/api/state", s.base))
        .bearer_auth(v["token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let (st, v) = poll(&s, &id).await;
    assert_eq!((st, v["status"].as_str()), (404, Some("gone")));
}

#[tokio::test]
async fn denied_phone_gets_no_token() {
    let s = serve().await;
    let (id, code) = open(&s).await;
    assert!(s.requests.answer(&code, false));
    let (st, v) = poll(&s, &id).await;
    assert_eq!(st, 200);
    assert_eq!(v["status"], "denied");
    assert!(v.get("token").is_none());
}

#[tokio::test]
async fn unknown_request_is_gone() {
    let s = serve().await;
    let (st, v) = poll(&s, "not-a-request").await;
    assert_eq!((st, v["status"].as_str()), (404, Some("gone")));
}

#[tokio::test]
async fn a_second_request_does_not_raise_settings_again() {
    let s = serve().await;
    let (first, _) = open(&s).await;
    open(&s).await;
    assert_eq!(s.hook_calls.load(Ordering::SeqCst), 1);
    let (st, _) = poll(&s, &first).await;
    assert_eq!(st, 404, "the replaced request is gone");
}

#[tokio::test]
async fn denied_phone_is_told_to_wait_before_asking_again() {
    let s = serve().await;
    let (_, code) = open(&s).await;
    assert!(s.requests.answer(&code, false));
    let res = reqwest::Client::new()
        .post(format!("{}/pair", s.base))
        .header("User-Agent", SAFARI)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 429);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let wait: u64 = res.headers()["retry-after"].to_str().unwrap().parse().unwrap();
    assert!((1..=120).contains(&wait), "{wait}");
    let v: Value = res.json().await.unwrap();
    assert_eq!(v["status"], "busy");
}
