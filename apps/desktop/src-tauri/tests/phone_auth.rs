mod support;

use std::sync::Arc;

use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::store::Store;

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
        support::delivery_deps(dir.path(), Default::default()),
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

#[tokio::test]
async fn home_screen_files_are_served_without_a_token() {
    let (base, _t, _d) = serve().await;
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
