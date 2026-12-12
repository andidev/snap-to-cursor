//! Pairing a phone: by the QR code's secret or the old token (`POST /pair/key`), or by "Ask to
//! pair" (`POST /pair`, the owner answers in Settings, the phone collects the answer). Each one
//! agrees a key with the phone and notifies the owner.

mod support;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use snaptocursor::pair_requests::PairRequests;
use snaptocursor::phone_crypto::{derive_phone_key, proof, KeyPair};
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::phones::Phones;
use snaptocursor::store::Store;

struct Served {
    base: String,
    phones: Arc<Phones>,
    requests: Arc<PairRequests>,
    hook_calls: Arc<AtomicUsize>,
    /// Labels `on_phone_paired` was called with, in order.
    paired: Arc<Mutex<Vec<String>>>,
    _dir: tempfile::TempDir,
}

async fn serve() -> Served {
    serve_in(tempfile::tempdir().unwrap()).await
}

/// Serves the phones kept in `dir` (tests put an old token there first).
async fn serve_in(dir: tempfile::TempDir) -> Served {
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let mut state = PhoneState::new(
        Arc::new(Store::new(dir.path().join("captures"))),
        phones.clone(),
        snaptocursor::queue::Queue::new(),
        Default::default(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    let hook_calls = Arc::new(AtomicUsize::new(0));
    let calls = hook_calls.clone();
    state.on_pair_request = Arc::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
    });
    let paired = Arc::new(Mutex::new(Vec::new()));
    let labels = paired.clone();
    state.on_phone_paired = Arc::new(move |label: &str| {
        labels.lock().unwrap().push(label.to_string());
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
        phones,
        requests,
        hook_calls,
        paired,
        _dir: dir,
    }
}

const SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const OLD_TOKEN: &str = "the-old-shared-token";

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn key32(s: &str) -> [u8; 32] {
    URL_SAFE_NO_PAD.decode(s).unwrap().try_into().unwrap()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn assert_time_is_now(v: &Value) {
    let t = v["time_ms"]
        .as_u64()
        .unwrap_or_else(|| panic!("no time_ms in {v}"));
    assert!(t.abs_diff(now_ms()) < 5_000, "{t}");
}

/// A dir whose old `pairing-token` moves over when the phones load.
fn dir_with_old_token() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pairing-token"), OLD_TOKEN).unwrap();
    dir
}

/// A dir whose old token stops moving phones over `ms` from now.
fn dir_with_old_token_until(ms: u64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_legacy(dir.path(), now_ms() + ms);
    dir
}

fn write_legacy(dir: &Path, until: u64) {
    let json = json!({ "token": OLD_TOKEN, "until": until });
    std::fs::write(dir.join("legacy.json"), json.to_string()).unwrap();
}

/// `POST /pair/key` with a proof over `secret`.
async fn pair_key(s: &Served, phone: &KeyPair, secret: &str, label: Option<&str>) -> (u16, Value) {
    let mut body = json!({
        "phone_pub": b64(&phone.public),
        "proof": b64(&proof(secret.as_bytes(), &phone.public)),
    });
    if let Some(label) = label {
        body["label"] = label.into();
    }
    let res = reqwest::Client::new()
        .post(format!("{}/pair/key", s.base))
        .header("User-Agent", SAFARI)
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    assert_eq!(res.headers()["cache-control"], "no-store");
    (status, res.json().await.unwrap())
}

/// Checks a 200 answer to a pairing: the key the phone derives with `salt` is the stored one.
fn assert_agreed(s: &Served, phone: &KeyPair, salt: &[u8], v: &Value) -> String {
    assert_time_is_now(v);
    assert!(v.get("token").is_none(), "no shared token in {v}");
    let id = v["phone_id"].as_str().unwrap().to_string();
    let mac_pub = key32(v["mac_pub"].as_str().unwrap());
    let key = derive_phone_key(&phone.secret, &mac_pub, salt, &phone.public, &mac_pub).unwrap();
    assert_eq!(
        s.phones.get(&id).unwrap().key,
        key,
        "both sides hold the same key"
    );
    id
}

async fn open(s: &Served, phone: &KeyPair) -> (String, String) {
    let res = reqwest::Client::new()
        .post(format!("{}/pair", s.base))
        .header("User-Agent", SAFARI)
        .json(&json!({ "phone_pub": b64(&phone.public) }))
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
async fn qr_pairing_gives_a_key_both_sides_agree_on() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let secret = s.phones.secret();
    let (st, v) = pair_key(&s, &phone, &secret, None).await;
    assert_eq!(st, 200, "{v}");
    let id = assert_agreed(&s, &phone, secret.as_bytes(), &v);
    let entry = s.phones.get(&id).unwrap();
    assert_eq!(entry.label, "iPhone \u{b7} Safari");
    assert!(entry.moved_over.is_none());

    // A second phone gets its own key under a fresh computer key.
    let other = KeyPair::generate();
    let (_, w) = pair_key(&s, &other, &secret, None).await;
    let other_id = assert_agreed(&s, &other, secret.as_bytes(), &w);
    assert_ne!(other_id, id);
    assert_ne!(w["mac_pub"], v["mac_pub"]);
}

#[tokio::test]
async fn wrong_proof_is_401_with_the_time() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let (st, v) = pair_key(&s, &phone, "not-the-secret", None).await;
    assert_eq!(st, 401);
    assert_time_is_now(&v);
    assert!(v.get("phone_id").is_none());
    assert!(s.phones.list().is_empty());
    assert!(s.paired.lock().unwrap().is_empty());
}

#[tokio::test]
async fn malformed_pair_key_is_400_with_the_time() {
    let s = serve().await;
    for body in [
        json!({}),
        json!({ "phone_pub": "short", "proof": "x" }),
        // A low-order point: the shared secret would be all zeros.
        json!({ "phone_pub": b64(&[0u8; 32]), "proof": b64(&proof(s.phones.secret().as_bytes(), &[0u8; 32])) }),
    ] {
        let res = reqwest::Client::new()
            .post(format!("{}/pair/key", s.base))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 400, "{body}");
        assert_time_is_now(&res.json().await.unwrap());
    }
    assert!(s.phones.list().is_empty());
}

#[tokio::test]
async fn old_token_pairs_and_is_marked_moved_over() {
    let s = serve_in(dir_with_old_token()).await;
    let phone = KeyPair::generate();
    let (st, v) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 200, "{v}");
    let id = assert_agreed(&s, &phone, OLD_TOKEN.as_bytes(), &v);
    assert!(s.phones.get(&id).unwrap().moved_over.is_some());
}

#[tokio::test]
async fn old_token_after_a_year_is_401() {
    let s = serve_in(dir_with_old_token_until(300)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let phone = KeyPair::generate();
    let (st, v) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 401);
    assert_time_is_now(&v);
    assert!(s.phones.list().is_empty());
}

#[tokio::test]
async fn ask_to_pair_answer_carries_mac_pub_not_a_token() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let (id, code) = open(&s, &phone).await;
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
    assert!(s.phones.list().is_empty());

    // An answer during the wait ends it early.
    let requests = s.requests.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(requests.answer(&code, true));
    });
    let (st, v) = poll(&s, &id).await;
    assert_eq!(st, 200);
    assert_eq!(v["status"], "allowed");
    let phone_id = assert_agreed(&s, &phone, b"", &v);
    let entry = s.phones.get(&phone_id).unwrap();
    assert_eq!(entry.label, "iPhone \u{b7} Safari");
    assert!(entry.moved_over.is_none());

    // The answer is handed out only once.
    let (st, v) = poll(&s, &id).await;
    assert_eq!((st, v["status"].as_str()), (404, Some("gone")));
    assert_eq!(s.phones.list().len(), 1);
}

#[tokio::test]
async fn ask_to_pair_needs_a_phone_key() {
    let s = serve().await;
    for body in [None, Some(json!({ "phone_pub": "short" }))] {
        let mut req = reqwest::Client::new().post(format!("{}/pair", s.base));
        if let Some(body) = &body {
            req = req.json(body);
        }
        let res = req.send().await.unwrap();
        assert_eq!(res.status(), 400, "{body:?}");
        assert_time_is_now(&res.json().await.unwrap());
    }
    assert_eq!(s.requests.pending(), None, "no request is opened");
    assert_eq!(s.hook_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn every_pairing_notifies_once() {
    let s = serve_in(dir_with_old_token()).await;
    let secret = s.phones.secret();
    let (st, _) = pair_key(&s, &KeyPair::generate(), &secret, None).await;
    assert_eq!(st, 200);
    let (st, _) = pair_key(&s, &KeyPair::generate(), OLD_TOKEN, None).await;
    assert_eq!(st, 200);
    let (st, _) = pair_key(&s, &KeyPair::generate(), "wrong", None).await;
    assert_eq!(st, 401, "a refused pairing notifies nothing");

    let (id, code) = open(&s, &KeyPair::generate()).await;
    let (_, v) = poll(&s, &id).await;
    assert_eq!(v["status"], "pending");
    assert!(s.requests.answer(&code, true));
    let (_, v) = poll(&s, &id).await;
    assert_eq!(v["status"], "allowed");
    poll(&s, &id).await;

    let (id, code) = open(&s, &KeyPair::generate()).await;
    assert!(s.requests.answer(&code, false));
    let (_, v) = poll(&s, &id).await;
    assert_eq!(v["status"], "denied", "a denied phone notifies nothing");

    assert_eq!(*s.paired.lock().unwrap(), vec!["iPhone \u{b7} Safari"; 3]);
    assert_eq!(s.phones.list().len(), 3);
}

#[tokio::test]
async fn home_screen_copy_is_labelled_and_other_labels_are_ignored() {
    let s = serve().await;
    let secret = s.phones.secret();
    let (_, v) = pair_key(&s, &KeyPair::generate(), &secret, Some("home-screen")).await;
    let home = s.phones.get(v["phone_id"].as_str().unwrap()).unwrap();
    assert_eq!(home.label, "iPhone \u{b7} Home Screen");
    let (_, v) = pair_key(&s, &KeyPair::generate(), &secret, Some("Evil <b>label</b>")).await;
    let other = s.phones.get(v["phone_id"].as_str().unwrap()).unwrap();
    assert_eq!(other.label, "iPhone \u{b7} Safari");

    // Ask to pair takes the same label.
    let res = reqwest::Client::new()
        .post(format!("{}/pair", s.base))
        .header("User-Agent", SAFARI)
        .json(&json!({ "phone_pub": b64(&KeyPair::generate().public), "label": "home-screen" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(
        s.requests.pending().unwrap().device,
        "iPhone \u{b7} Home Screen"
    );
}

/// Review Focus 5: a removed phone opening its old saved link (`#p=` of the old secret) gets
/// "Ask to pair", never a silent pairing.
#[tokio::test]
async fn a_removed_phone_cannot_pair_again_with_the_old_secret() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let old_secret = s.phones.secret();
    let (st, v) = pair_key(&s, &phone, &old_secret, None).await;
    assert_eq!(st, 200);
    let id = v["phone_id"].as_str().unwrap();
    assert!(s.phones.remove(id).unwrap());

    let (st, v) = pair_key(&s, &phone, &old_secret, None).await;
    assert_eq!(st, 401);
    assert_time_is_now(&v);
    let fresh = KeyPair::generate();
    let (st, _) = pair_key(&s, &fresh, &old_secret, None).await;
    assert_eq!(st, 401, "nor can any other device with that link");
    assert!(s.phones.list().is_empty());
    assert_eq!(s.paired.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn denied_phone_gets_no_key() {
    let s = serve().await;
    let (id, code) = open(&s, &KeyPair::generate()).await;
    assert!(s.requests.answer(&code, false));
    let (st, v) = poll(&s, &id).await;
    assert_eq!(st, 200);
    assert_eq!(v["status"], "denied");
    assert!(v.get("token").is_none());
    assert!(v.get("mac_pub").is_none());
    assert!(s.phones.list().is_empty());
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
    let phone = KeyPair::generate();
    let (first, _) = open(&s, &phone).await;
    open(&s, &phone).await;
    assert_eq!(s.hook_calls.load(Ordering::SeqCst), 1);
    let (st, _) = poll(&s, &first).await;
    assert_eq!(st, 404, "the replaced request is gone");
}

#[tokio::test]
async fn denied_phone_is_told_to_wait_before_asking_again() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let (_, code) = open(&s, &phone).await;
    assert!(s.requests.answer(&code, false));
    let res = reqwest::Client::new()
        .post(format!("{}/pair", s.base))
        .header("User-Agent", SAFARI)
        .json(&json!({ "phone_pub": b64(&phone.public) }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 429);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let wait: u64 = res.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=120).contains(&wait), "{wait}");
    let v: Value = res.json().await.unwrap();
    assert_eq!(v["status"], "busy");
}

#[tokio::test]
async fn unpair_all_forgets_the_old_token() {
    let s = serve_in(dir_with_old_token()).await;
    s.phones.unpair_all().unwrap();
    let (st, v) = pair_key(&s, &KeyPair::generate(), OLD_TOKEN, None).await;
    assert_eq!(st, 401);
    assert_time_is_now(&v);
    assert!(s.phones.list().is_empty());
}

#[tokio::test]
async fn removing_a_moved_over_phone_forgets_the_old_token() {
    let s = serve_in(dir_with_old_token()).await;
    let phone = KeyPair::generate();
    let (st, v) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 200);
    assert!(s.phones.remove(v["phone_id"].as_str().unwrap()).unwrap());
    // Its saved `?t=` link no longer pairs it, nor anything else.
    let (st, _) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 401);
    let (st, _) = pair_key(&s, &KeyPair::generate(), OLD_TOKEN, None).await;
    assert_eq!(st, 401);
    assert!(s.phones.list().is_empty());
}

#[tokio::test]
async fn removing_a_qr_paired_phone_keeps_the_old_token() {
    let s = serve_in(dir_with_old_token()).await;
    let (st, v) = pair_key(&s, &KeyPair::generate(), &s.phones.secret(), None).await;
    assert_eq!(st, 200);
    assert!(s.phones.remove(v["phone_id"].as_str().unwrap()).unwrap());
    let (st, _) = pair_key(&s, &KeyPair::generate(), OLD_TOKEN, None).await;
    assert_eq!(st, 200, "phones not yet moved over still can");
}

#[tokio::test]
async fn retrying_pair_key_returns_the_same_phone() {
    let s = serve().await;
    let phone = KeyPair::generate();
    let secret = s.phones.secret();
    let (st, first) = pair_key(&s, &phone, &secret, None).await;
    assert_eq!(st, 200);
    // The answer was lost; the phone (or someone replaying its request) asks again.
    let (st, again) = pair_key(&s, &phone, &secret, None).await;
    assert_eq!(st, 200);
    assert_eq!(again["phone_id"], first["phone_id"]);
    assert_eq!(again["mac_pub"], first["mac_pub"]);
    assert_time_is_now(&again);
    assert_agreed(&s, &phone, secret.as_bytes(), &again);
    assert_eq!(s.phones.list().len(), 1, "one entry");
    assert_eq!(s.paired.lock().unwrap().len(), 1, "one notification");
}

#[tokio::test]
async fn a_removed_phone_retry_does_not_resurrect_it() {
    let s = serve_in(dir_with_old_token()).await;
    let phone = KeyPair::generate();
    let (st, v) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 200);
    let id = v["phone_id"].as_str().unwrap().to_string();
    assert!(s.phones.remove(&id).unwrap());
    let (st, _) = pair_key(&s, &phone, OLD_TOKEN, None).await;
    assert_eq!(st, 401);

    // Paired by QR and removed: the retry with the old secret is refused too.
    let secret = s.phones.secret();
    let (st, v) = pair_key(&s, &phone, &secret, None).await;
    assert_eq!(st, 200);
    assert!(s.phones.remove(v["phone_id"].as_str().unwrap()).unwrap());
    let (st, _) = pair_key(&s, &phone, &secret, None).await;
    assert_eq!(st, 401);
    assert!(s.phones.list().is_empty());
    assert!(s.phones.get(&id).is_none());
}
