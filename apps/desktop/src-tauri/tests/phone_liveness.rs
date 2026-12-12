//! The phone's SSE stream stays observably alive: pings, revoke ends it, presence goes stale.

mod support;

use std::sync::Arc;
use std::time::Duration;

use snaptocursor::phone_server::{serve as serve_phone, PhoneState, Presence};
use snaptocursor::phones::Phones;
use snaptocursor::queue::Queue;
use snaptocursor::store::{CaptureKind, Store};
use support::phone_client::{Events, PhoneClient};

struct Env {
    phone: PhoneClient,
    phones: Arc<Phones>,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    _dir: tempfile::TempDir,
}

async fn serve(ping_every: Duration, stale_after: Duration) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let queue = Queue::new();
    let presence = Arc::new(Presence::with_stale_after(stale_after));
    let mut state = PhoneState::new(
        store,
        phones.clone(),
        queue.clone(),
        presence.clone(),
        support::delivery_deps(dir.path(), Default::default()),
    );
    state.ping_every = ping_every;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { serve_phone(listener, state).await.unwrap() });
    let phone = PhoneClient::pair(&format!("http://{addr}"), &phones.secret()).await;
    Env {
        phone,
        phones,
        queue,
        presence,
        _dir: dir,
    }
}

async fn open_events(e: &Env) -> Events {
    let res = e.phone.open_events().await;
    assert_eq!(res.status(), 200);
    Events::new(res)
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
    let mut events = open_events(&e).await;
    events
        .until(&e.phone, "delivery", Duration::from_secs(5), |_| true)
        .await;
    // Two pings, each well within a few intervals: the stream keeps talking with no queue change.
    for _ in 0..2 {
        let (name, data) = events.next_raw(Duration::from_secs(2)).await.unwrap();
        assert_eq!(name, "ping");
        assert!(
            !data.is_empty(),
            "a ping must carry data so EventSource dispatches it"
        );
        e.phone.open_event("ping", &data);
    }
}

#[tokio::test]
async fn unpair_all_ends_open_streams() {
    let e = serve(Duration::from_secs(3600), Duration::from_secs(12)).await;
    let mut events = open_events(&e).await;
    events
        .until(&e.phone, "pending", Duration::from_secs(5), |_| true)
        .await;
    assert!(e.presence.connected());

    e.phones.unpair_all().unwrap();
    assert!(
        events.ends_within(Duration::from_secs(2)).await,
        "the open stream should end right after Unpair all"
    );
    wait_until("presence to drop after Unpair all", || {
        !e.presence.connected()
    })
    .await;

    // A queue change after it reaches no one, and the phone is refused.
    e.queue.create(CaptureKind::Photo, "secret".into(), None, 1);
    assert_eq!(e.phone.open_events().await.status(), 401);
    assert_eq!(e.phone.get("/api/state").await.status, 401);
}

#[tokio::test]
async fn presence_drops_for_stale_stream() {
    // No pings, so the only writes are the snapshot on connect and after queue changes.
    let e = serve(Duration::from_secs(3600), Duration::from_millis(300)).await;
    let mut events = open_events(&e).await;
    events
        .until(&e.phone, "pending", Duration::from_secs(5), |_| true)
        .await;
    assert!(e.presence.connected(), "fresh write: connected");

    // The stream is still open, but nothing has been written for longer than stale_after.
    wait_until("presence to go stale", || !e.presence.connected()).await;

    // A new write makes it count again.
    e.queue.create(CaptureKind::Photo, "again".into(), None, 1);
    events
        .until(&e.phone, "pending", Duration::from_secs(5), |v| {
            v.to_string().contains("again")
        })
        .await;
    assert!(
        e.presence.connected(),
        "a write within stale_after: connected"
    );
}
