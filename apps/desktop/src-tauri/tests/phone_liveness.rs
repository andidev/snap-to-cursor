//! The phone's SSE stream stays observably alive: pings, revoke ends it, presence goes stale.

use std::sync::Arc;
use std::time::Duration;

use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{serve as serve_phone, PhoneState, Presence};
use snaptocursor::queue::Queue;
use snaptocursor::store::{CaptureKind, Store};

/// Delivery wiring the phone server needs; these tests never send owner captures.
fn delivery_deps(dir: &std::path::Path) -> snaptocursor::phone_server::DeliveryDeps {
    snaptocursor::phone_server::DeliveryDeps {
        delivery: snaptocursor::delivery::DeliverySettings::load(&dir.join("delivery.json")),
        deliverer: std::sync::Arc::new(snaptocursor::delivery::macos::MacDelivery::new(
            dir.join("paste-keys.json"),
        )),
        latest: Default::default(),
        media: std::sync::Arc::new(snaptocursor::media::macos::MacMedia),
        downloads_dir: Some(dir.join("Downloads")),
    }
}

struct Env {
    base: String,
    token: String,
    pairing: Arc<Pairing>,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    _dir: tempfile::TempDir,
}

async fn serve(ping_every: Duration, stale_after: Duration) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let token = pairing.token();
    let queue = Queue::new();
    let presence = Arc::new(Presence::with_stale_after(stale_after));
    let mut state = PhoneState::new(
        store,
        pairing.clone(),
        queue.clone(),
        presence.clone(),
        delivery_deps(dir.path()),
    );
    state.ping_every = ping_every;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { serve_phone(listener, state).await.unwrap() });
    Env {
        base: format!("http://{addr}"),
        token,
        pairing,
        queue,
        presence,
        _dir: dir,
    }
}

async fn open_events(e: &Env, token: &str) -> reqwest::Response {
    reqwest::Client::new()
        .get(format!("{}/api/events?t={token}", e.base))
        .send()
        .await
        .unwrap()
}

/// Reads SSE chunks until one containing `needle` arrives, within `within`.
async fn read_until(res: &mut reqwest::Response, needle: &str, within: Duration) -> String {
    let mut acc = String::new();
    tokio::time::timeout(within, async {
        while !acc.contains(needle) {
            let chunk = res.chunk().await.unwrap().expect("stream ended");
            acc.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {needle:?}; got {acc:?}"));
    acc
}

async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

#[tokio::test]
async fn events_stream_sends_ping() {
    let e = serve(Duration::from_millis(100), Duration::from_secs(12)).await;
    let mut res = open_events(&e, &e.token).await;
    assert_eq!(res.status(), 200);
    read_until(&mut res, "event: pending", Duration::from_secs(5)).await;
    // Two pings, each well within a few intervals: the stream keeps talking with no queue change.
    let text = read_until(&mut res, "event: ping", Duration::from_secs(2)).await;
    assert!(
        text.contains("event: ping\ndata:"),
        "a ping must carry data so EventSource dispatches it; got {text:?}"
    );
    read_until(&mut res, "event: ping", Duration::from_secs(2)).await;
}

#[tokio::test]
async fn revoke_ends_open_streams() {
    let e = serve(Duration::from_secs(3600), Duration::from_secs(12)).await;
    let old = e.token.clone();
    let mut res = open_events(&e, &old).await;
    read_until(&mut res, "event: pending", Duration::from_secs(5)).await;
    assert!(e.presence.connected());

    e.pairing.revoke().unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match res.chunk().await {
                Ok(Some(_)) => continue,
                Ok(None) | Err(_) => return,
            }
        }
    })
    .await;
    assert!(
        ended.is_ok(),
        "the open stream should end right after revoke"
    );
    wait_until("presence to drop after revoke", || !e.presence.connected()).await;

    // A queue change after revoke reaches no one, and the old token is refused.
    e.queue.create(CaptureKind::Photo, "secret".into(), None, 1);
    assert_eq!(open_events(&e, &old).await.status(), 401);
    let state = reqwest::Client::new()
        .get(format!("{}/api/state", e.base))
        .bearer_auth(&old)
        .send()
        .await
        .unwrap();
    assert_eq!(state.status(), 401);
}

#[tokio::test]
async fn presence_drops_for_stale_stream() {
    // No pings, so the only writes are the snapshot on connect and after queue changes.
    let e = serve(Duration::from_secs(3600), Duration::from_millis(300)).await;
    let mut res = open_events(&e, &e.token).await;
    read_until(&mut res, "event: pending", Duration::from_secs(5)).await;
    assert!(e.presence.connected(), "fresh write: connected");

    // The stream is still open, but nothing has been written for longer than stale_after.
    wait_until("presence to go stale", || !e.presence.connected()).await;

    // A new write makes it count again.
    e.queue.create(CaptureKind::Photo, "again".into(), None, 1);
    read_until(&mut res, "again", Duration::from_secs(5)).await;
    assert!(
        e.presence.connected(),
        "a write within stale_after: connected"
    );
}
