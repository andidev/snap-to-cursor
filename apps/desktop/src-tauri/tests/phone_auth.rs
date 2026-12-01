use std::sync::Arc;

use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::store::Store;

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

async fn serve() -> (String, String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let token = pairing.token();
    let state = PhoneState::new(
        store,
        pairing,
        snaptocursor::queue::Queue::new(),
        Default::default(),
        delivery_deps(dir.path()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    (format!("http://{addr}"), token, dir)
}

#[tokio::test]
async fn api_without_token_is_401() {
    let (base, _t, _d) = serve().await;
    let res = reqwest::Client::new()
        .post(format!("{base}/api/state"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let res = reqwest::get(format!("{base}/api/anything")).await.unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn api_with_wrong_token_is_401() {
    let (base, _t, _d) = serve().await;
    let c = reqwest::Client::new();
    let res = c
        .get(format!("{base}/api/anything"))
        .bearer_auth("nope")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let res = c
        .get(format!("{base}/api/anything?t=nope"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn api_with_bearer_or_query_token_ok() {
    let (base, token, _d) = serve().await;
    let c = reqwest::Client::new();
    // Authorized requests reach the router (404 for an unknown api route, not 401).
    let res = c
        .get(format!("{base}/api/anything"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    let res = c
        .get(format!("{base}/api/anything?t={token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn index_needs_no_token() {
    let (base, _t, _d) = serve().await;
    let res = reqwest::get(format!("{base}/")).await.unwrap();
    assert_eq!(res.status(), 200);
}
