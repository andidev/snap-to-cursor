use std::sync::Arc;

use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, PhoneState};
use snaptocursor::store::{CaptureKind, CaptureRecord, Store};

async fn serve(max_upload_bytes: u64) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(dir.path().join("captures")));
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let mut state = PhoneState::new(store, pairing);
    state.max_upload_bytes = max_upload_bytes;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    (format!("http://{addr}"), dir)
}

fn token(dir: &tempfile::TempDir) -> String {
    std::fs::read_to_string(dir.path().join("pairing-token")).unwrap()
}

fn form(bytes: Vec<u8>, mime: &str, name: &str) -> reqwest::multipart::Form {
    let part = reqwest::multipart::Part::bytes(bytes).file_name(name.to_string()).mime_str(mime).unwrap();
    reqwest::multipart::Form::new().part("file", part)
}

fn captures(dir: &tempfile::TempDir) -> Vec<String> {
    std::fs::read_dir(dir.path().join("captures"))
        .map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn multipart_upload_saves_file() {
    let (base, dir) = serve(1024).await;
    let res = reqwest::Client::new()
        .post(format!("{base}/api/upload"))
        .bearer_auth(token(&dir))
        .multipart(form(b"sample bytes".to_vec(), "image/jpeg", "IMG_0001.JPG"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let rec: CaptureRecord = res.json().await.unwrap();
    assert_eq!(rec.kind, CaptureKind::Photo);
    assert_eq!(rec.bytes, 12);
    assert_eq!(std::fs::read(&rec.path).unwrap(), b"sample bytes");
    assert!(rec.path.starts_with(dir.path()));
}

#[tokio::test]
async fn video_upload_is_mov_video() {
    let (base, dir) = serve(1024).await;
    let res = reqwest::Client::new()
        .post(format!("{base}/api/upload"))
        .bearer_auth(token(&dir))
        .multipart(form(b"movie".to_vec(), "video/quicktime", "IMG_0002.MOV"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let rec: CaptureRecord = res.json().await.unwrap();
    assert_eq!(rec.kind, CaptureKind::Video);
    assert_eq!(rec.path.extension().unwrap(), "mov");
}

#[tokio::test]
async fn upload_over_cap_is_413() {
    let (base, dir) = serve(10).await;
    let res = reqwest::Client::new()
        .post(format!("{base}/api/upload"))
        .bearer_auth(token(&dir))
        .multipart(form(vec![7u8; 11], "image/jpeg", "big.jpg"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 413);
    assert!(captures(&dir).is_empty());
}

#[tokio::test]
async fn missing_file_field_is_400() {
    let (base, dir) = serve(1024).await;
    let form = reqwest::multipart::Form::new().text("other", "x");
    let res = reqwest::Client::new().post(format!("{base}/api/upload")).bearer_auth(token(&dir)).multipart(form).send().await.unwrap();
    assert_eq!(res.status(), 400);
}

#[tokio::test]
async fn root_serves_html() {
    let (base, _dir) = serve(10).await;
    let res = reqwest::get(format!("{base}/")).await.unwrap();
    assert_eq!(res.status(), 200);
    assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
}

#[tokio::test]
async fn declared_content_length_over_limit_is_413_without_body() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (base, dir) = serve(10).await;
    let addr = base.trim_start_matches("http://");
    let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST /api/upload HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {}\r\nContent-Type: multipart/form-data; boundary=x\r\nContent-Length: 5000000\r\nConnection: close\r\n\r\n",
        token(&dir)
    );
    conn.write_all(req.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 256];
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), conn.read(&mut buf)).await.unwrap().unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.starts_with("HTTP/1.1 413"), "got: {head}");
    assert!(captures(&dir).is_empty());
}
