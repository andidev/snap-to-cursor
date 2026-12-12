mod support;

use std::sync::Arc;

use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::phones::Phones;
use snaptocursor::store::Store;

async fn serve() -> (String, String, tempfile::TempDir) {
    serve_in(tempfile::tempdir().unwrap()).await
}

async fn serve_in(dir: tempfile::TempDir) -> (String, String, tempfile::TempDir) {
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let token = phones.secret();
    let state = PhoneState::new(
        store,
        phones,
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
async fn the_old_shared_token_does_not_open_the_api() {
    // Kept aside only to move phones over; never accepted on /api/*.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pairing-token"), "old-token").unwrap();
    let (base, _secret, _d) = serve_in(dir).await;
    let c = reqwest::Client::new();
    let res = c
        .get(format!("{base}/api/anything"))
        .bearer_auth("old-token")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let res = c
        .get(format!("{base}/api/events?t=old-token"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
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
async fn a_rebound_host_is_refused_even_with_the_token() {
    let (base, token, _d) = serve().await;
    let c = reqwest::Client::new();
    for path in ["/", "/pair", "/api/state"] {
        let res = c
            .get(format!("{base}{path}"))
            .header("Host", "evil.example:47800")
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "{path}");
    }
    let res = c
        .post(format!("{base}/pair"))
        .header("Host", "evil.example:47800")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 403);
}

#[tokio::test]
async fn local_names_and_addresses_are_let_in() {
    let (base, token, _d) = serve().await;
    let c = reqwest::Client::new();
    for host in ["MacBook-Pro.local:47800", "192.168.1.5:47800", "localhost"] {
        let res = c
            .get(format!("{base}/api/anything"))
            .header("Host", host)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 404, "{host} reaches the router");
    }
}
