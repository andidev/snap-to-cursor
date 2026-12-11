//! Captures the owner sends on their own (`POST /api/captures`) and the delivery API.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use image::DynamicImage;
use snaptocursor::card::ui::Reporter;
use snaptocursor::card::{Card, CardAction, CardKind, CardStatus};
use snaptocursor::delivery::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, DeliverySettings,
    LatestCapture, PasteInput,
};
use snaptocursor::media::MediaBackend;
use snaptocursor::pairing::Pairing;
use snaptocursor::phone_server::{router, DeliveryDeps, PhoneState, Presence};
use snaptocursor::queue::{Outcome, Queue, WaitResult};
use snaptocursor::store::{CaptureKind, Origin, Store};

const WAIT: Duration = Duration::from_secs(5);

struct FakeMedia;

impl MediaBackend for FakeMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Ok(DynamicImage::new_rgb8(64, 48))
    }
    fn video_frames(&self, _path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Ok((0..n).map(|_| DynamicImage::new_rgb8(16, 9)).collect())
    }
    fn frames_between(&self, _path: &Path, _times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        anyhow::bail!("no frames")
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        Ok(1.0)
    }
}

/// What the fake paste backend was handed.
#[derive(Debug, Clone)]
struct Pasted {
    kind: CaptureKind,
    original: PathBuf,
    agent_jpeg: Option<PathBuf>,
}

#[derive(Default)]
struct FakeDelivery {
    calls: Mutex<Vec<Pasted>>,
    copies: Mutex<Vec<std::path::PathBuf>>,
    /// Paste posts the keystroke (`Pasted`); otherwise it only copies (`Copied`, no target).
    pastes: AtomicBool,
}

impl Delivery for FakeDelivery {
    fn paste(&self, cap: &PasteInput) -> DeliveryResult {
        self.calls.lock().unwrap().push(Pasted {
            kind: cap.kind,
            original: cap.original.clone(),
            agent_jpeg: cap.agent_jpeg.clone(),
        });
        if self.pastes.load(Ordering::SeqCst) {
            return DeliveryResult {
                mode: DeliveryMode::Paste,
                result: DeliveryOutcome::Pasted,
                app: Some("Notes".into()),
                folder: None,
                message: None,
                reason: None,
                kind: None,
            };
        }
        DeliveryResult {
            mode: DeliveryMode::Paste,
            result: DeliveryOutcome::Copied,
            app: None,
            folder: None,
            message: None,
            reason: Some(CopyReason::NoTarget),
            kind: None,
        }
    }

    fn copy(&self, cap: &PasteInput) -> Result<(), String> {
        self.copies.lock().unwrap().push(cap.original.clone());
        Ok(())
    }
}

/// The cards the phone server reported, and the ids it expired.
#[derive(Default)]
struct FakeReporter {
    cards: Mutex<Vec<Card>>,
    expired: Mutex<Vec<String>>,
}

impl Reporter for FakeReporter {
    fn report(&self, card: Card) {
        self.cards.lock().unwrap().push(card);
    }

    fn expire(&self, id: &str) {
        self.expired.lock().unwrap().push(id.to_string());
    }
}

struct Env {
    base: String,
    reporter: Arc<FakeReporter>,
    recording: Arc<AtomicBool>,
    actions: Arc<dyn snaptocursor::card::ui::CardActions>,
    /// Times the keyboard was handed back before a card's Paste.
    handed_back: Arc<Mutex<u32>>,
    token: String,
    queue: Arc<Queue>,
    delivery: Arc<DeliverySettings>,
    deliverer: Arc<FakeDelivery>,
    latest: Arc<LatestCapture>,
    downloads: PathBuf,
    captures: PathBuf,
    _dir: tempfile::TempDir,
}

struct BrokenMedia;

impl MediaBackend for BrokenMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        anyhow::bail!("Cannot read this photo")
    }
    fn video_frames(&self, _path: &Path, _n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        anyhow::bail!("no frames")
    }
    fn frames_between(&self, _path: &Path, _times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        anyhow::bail!("no frames")
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        anyhow::bail!("no duration")
    }
}

/// Windows without the HEIF/HEVC extensions.
struct NoCodecMedia;

impl MediaBackend for NoCodecMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Err(snaptocursor::media::MissingCodec("Windows can't read HEIC photos".into()).into())
    }
    fn video_frames(&self, _path: &Path, _n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        anyhow::bail!("no frames")
    }
    fn frames_between(&self, _path: &Path, _times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        anyhow::bail!("no frames")
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        anyhow::bail!("no duration")
    }
}

async fn serve() -> Env {
    serve_with(Arc::new(FakeMedia), true).await
}

async fn serve_with(media: Arc<dyn MediaBackend>, has_downloads: bool) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let captures = dir.path().join("captures");
    let downloads = dir.path().join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let store = Arc::new(Store::new(captures.clone()));
    let pairing = Arc::new(Pairing::load_or_create(&dir.path().join("pairing-token")).unwrap());
    let token = pairing.token();
    let queue = Queue::new();
    let delivery = DeliverySettings::load(&dir.path().join("delivery.json"));
    let deliverer = Arc::new(FakeDelivery::default());
    let latest = Arc::new(LatestCapture::default());
    let deps = DeliveryDeps {
        delivery: delivery.clone(),
        deliverer: deliverer.clone(),
        latest: latest.clone(),
        media,
        downloads_dir: has_downloads.then(|| downloads.clone()),
    };
    let mut state = PhoneState::new(
        store,
        pairing,
        queue.clone(),
        Arc::new(Presence::default()),
        deps,
    );
    state.ping_every = Duration::from_secs(60);
    let reporter = Arc::new(FakeReporter::default());
    state.reporter = reporter.clone();
    let recording = Arc::new(AtomicBool::new(false));
    let busy = recording.clone();
    state.recording_busy = Arc::new(move || busy.load(Ordering::SeqCst));
    let handed_back = Arc::new(Mutex::new(0));
    let count = handed_back.clone();
    state.before_paste = Arc::new(move || *count.lock().unwrap() += 1);
    let actions = state.card_actions();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    Env {
        base: format!("http://{addr}"),
        reporter,
        recording,
        actions,
        handed_back,
        token,
        queue,
        delivery,
        deliverer,
        latest,
        downloads,
        captures,
        _dir: dir,
    }
}

fn form(bytes: Vec<u8>, mime: &str, name: &str) -> reqwest::multipart::Form {
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name(name.to_string())
        .mime_str(mime)
        .unwrap();
    reqwest::multipart::Form::new().part("file", part)
}

async fn send(e: &Env, mime: &str, name: &str) -> reqwest::Response {
    tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .post(format!("{}/api/captures", e.base))
            .bearer_auth(&e.token)
            .multipart(form(b"photo bytes".to_vec(), mime, name))
            .send(),
    )
    .await
    .expect("upload timed out")
    .unwrap()
}

async fn json(res: reqwest::Response) -> serde_json::Value {
    tokio::time::timeout(WAIT, res.json())
        .await
        .expect("body timed out")
        .unwrap()
}

async fn put_mode(e: &Env, body: serde_json::Value) -> reqwest::Response {
    tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .put(format!("{}/api/delivery", e.base))
            .bearer_auth(&e.token)
            .json(&body)
            .send(),
    )
    .await
    .expect("PUT timed out")
    .unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The captures folder holds captures only: no JSON sidecars.
fn assert_no_sidecars(e: &Env) {
    let jsons: Vec<String> = names(&e.captures)
        .into_iter()
        .filter(|n| n.ends_with(".json"))
        .collect();
    assert!(jsons.is_empty(), "{jsons:?}");
}

async fn open_events(e: &Env) -> reqwest::Response {
    tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .get(format!("{}/api/events?t={}", e.base, e.token))
            .send(),
    )
    .await
    .expect("SSE connect timed out")
    .unwrap()
}

/// Reads SSE chunks until the accumulated text contains `needle`, within `within`.
async fn read_until(res: &mut reqwest::Response, acc: &mut String, needle: &str, within: Duration) {
    tokio::time::timeout(within, async {
        while !acc.contains(needle) {
            let chunk = res.chunk().await.unwrap().expect("stream ended");
            acc.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {needle:?}; got {acc:?}"));
}

#[tokio::test]
async fn free_photo_saved_with_owner_origin() {
    let e = serve().await;
    let res = send(&e, "image/jpeg", "IMG_0001.JPG").await;
    assert_eq!(res.status(), 200);
    let body = json(res).await;
    assert_eq!(body["kind"], "photo");
    assert!(body["id"].as_str().is_some_and(|s| !s.is_empty()), "{body}");
    assert_no_sidecars(&e);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.origin, Origin::Owner);
    assert_eq!(latest.request_id, None);
    assert_eq!(std::fs::read(&latest.path).unwrap(), b"photo bytes");
}

#[tokio::test]
async fn agent_capture_keeps_agent_origin_and_skips_latest() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .post(format!("{}/api/requests/{}/capture", e.base, req.id))
            .bearer_auth(&e.token)
            .multipart(form(b"agent bytes".to_vec(), "image/jpeg", "a.jpg"))
            .send(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(res.status(), 201);
    match e.queue.wait(&req.id, Duration::from_secs(1)).await {
        Ok(WaitResult::Resolved(Outcome::Captured(rec))) => assert_eq!(rec.origin, Origin::Agent),
        _ => panic!("request was not resolved"),
    }
    assert_no_sidecars(&e);
    assert!(e.latest.get_since(chrono::Duration::seconds(60)).is_none());
    assert!(e.deliverer.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn free_text_file_is_file() {
    let e = serve().await;
    let res = send(&e, "text/plain", "notes.txt").await;
    assert_eq!(res.status(), 200);
    assert_eq!(json(res).await["kind"], "file");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.kind, CaptureKind::File);
    assert_eq!(latest.name.as_deref(), Some("notes.txt"));
    assert!(
        latest
            .path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .ends_with("_notes.txt"),
        "{:?}",
        latest.path
    );
    assert_eq!(std::fs::read(&latest.path).unwrap(), b"photo bytes");
}

#[tokio::test]
async fn free_unknown_type_is_file() {
    let e = serve().await;
    let res = send(&e, "application/octet-stream", "README").await;
    assert_eq!(res.status(), 200);
    assert_eq!(json(res).await["kind"], "file");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.kind, CaptureKind::File);
    assert_eq!(latest.name.as_deref(), Some("README"));
}

#[tokio::test]
async fn free_file_name_cannot_escape() {
    let e = serve().await;
    let res = send(&e, "application/pdf", "../../evil.pdf").await;
    assert_eq!(res.status(), 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.path.parent(), Some(e.captures.as_path()));
    assert_eq!(latest.name.as_deref(), Some("evil.pdf"));
}

#[tokio::test]
async fn owner_capture_extension_from_mime() {
    let e = serve().await;
    let res = send(&e, "image/jpeg", "Installer.pkg").await;
    assert_eq!(res.status(), 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(
        latest.path.extension().and_then(|x| x.to_str()),
        Some("jpg"),
        "{:?}",
        latest.path
    );
    // A MIME outside phase 1's table must not fall back to the filename either.
    assert_eq!(send(&e, "image/webp", "Installer.pkg").await.status(), 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(
        latest.path.extension().and_then(|x| x.to_str()),
        Some("webp"),
        "{:?}",
        latest.path
    );
    assert!(
        !names(&e.captures).iter().any(|n| n.ends_with(".pkg")),
        "{:?}",
        names(&e.captures)
    );
}

#[tokio::test]
async fn free_svg_is_file_not_photo() {
    let e = serve().await;
    let res = send(&e, "image/svg+xml", "drawing.svg").await;
    assert_eq!(res.status(), 200);
    assert_eq!(json(res).await["kind"], "file");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.kind, CaptureKind::File);
}

#[tokio::test]
async fn free_capture_requires_token() {
    let e = serve().await;
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .post(format!("{}/api/captures", e.base))
            .multipart(form(b"x".to_vec(), "image/jpeg", "a.jpg"))
            .send(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(res.status(), 401);
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .get(format!("{}/api/delivery", e.base))
            .send(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(res.status(), 401);
}

fn is_timestamped(name: &str, ext: &str) -> bool {
    // Phone Photo 2026-12-01 at 23.20.03.jpg, Phone Video … .mp4
    let kind = if ext == "jpg" || ext == "png" { "Phone Photo" } else { "Phone Video" };
    let pat = format!("{kind} dddd-dd-dd at dd.dd.dd.{ext}");
    name.len() == pat.len()
        && pat.bytes().zip(name.bytes()).all(|(p, c)| match p {
            b'd' => c.is_ascii_digit(),
            _ => p == c,
        })
}

#[tokio::test]
async fn free_photo_without_paste_is_saved_to_downloads_and_copied() {
    let e = serve().await;
    e.delivery.set_mode(DeliveryMode::Folder).unwrap();
    let body = json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(body["delivery"]["mode"], "folder");
    assert_eq!(body["delivery"]["result"], "copied");
    assert_eq!(body["delivery"]["folder"], "Downloads");
    let copies = names(&e.downloads);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(is_timestamped(&copies[0], "jpg"), "{copies:?}");
    assert_eq!(
        std::fs::read(e.downloads.join(&copies[0])).unwrap(),
        b"photo bytes"
    );
    // Copied, not pasted.
    assert!(e.deliverer.calls.lock().unwrap().is_empty());
    assert_eq!(e.deliverer.copies.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn paste_decode_failure_reports_failed_and_keeps_capture() {
    let e = serve_with(Arc::new(BrokenMedia), true).await;
    let body = json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(body["delivery"]["mode"], "paste", "{body}");
    assert_eq!(body["delivery"]["result"], "failed", "{body}");
    assert_eq!(
        body["delivery"]["message"], "Cannot read this photo.",
        "{body}"
    );
    assert_eq!(body["delivery"]["kind"], "os", "{body}");
    assert!(e.deliverer.calls.lock().unwrap().is_empty());
    let files = names(&e.captures);
    assert!(files.iter().any(|n| n.ends_with(".jpg")), "{files:?}");
    assert!(
        !files
            .iter()
            .any(|n| n.ends_with(".agent.jpg") || n.ends_with(".part")),
        "{files:?}"
    );
}

#[tokio::test]
async fn paste_without_the_codec_pastes_the_photo_as_a_file() {
    let e = serve_with(Arc::new(NoCodecMedia), true).await;
    let body = json(send(&e, "image/heic", "IMG_0001.HEIC").await).await;
    assert_eq!(body["kind"], "photo", "{body}");
    assert_eq!(body["delivery"]["result"], "copied", "{body}");
    assert_eq!(
        body["delivery"]["message"],
        "Windows can't read HEIC photos, so it went as a file.",
        "{body}"
    );
    let calls = e.deliverer.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].kind, CaptureKind::File);
    assert!(calls[0].agent_jpeg.is_none());
}

#[tokio::test]
async fn without_a_downloads_folder_it_is_still_copied_and_says_why_it_was_not_saved() {
    let e = serve_with(Arc::new(FakeMedia), false).await;
    e.delivery.set_mode(DeliveryMode::Folder).unwrap();
    let body = json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(body["delivery"]["result"], "copied", "{body}");
    assert_eq!(
        body["delivery"]["message"],
        "Not saved: No Downloads folder found. Choose a folder in SnapToCursor's Settings.",
        "{body}"
    );
}

#[tokio::test]
async fn put_delivery_rejects_the_old_downloads_mode() {
    let e = serve().await;
    let res = put_mode(&e, serde_json::json!({ "mode": "downloads" })).await;
    assert_eq!(res.status(), 400);
    assert_eq!(e.delivery.get().mode, DeliveryMode::Paste);
}

#[tokio::test]
async fn put_delivery_rejects_oversized_body() {
    let e = serve().await;
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .put(format!("{}/api/delivery", e.base))
            .bearer_auth(&e.token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(vec![b' '; 10 * 1024])
            .send(),
    )
    .await
    .expect("PUT timed out")
    .unwrap();
    assert_eq!(res.status(), 413);
}

#[tokio::test]
async fn free_photo_paste_mode_uses_backend() {
    let e = serve().await;
    let body = json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(body["delivery"]["mode"], "paste");
    assert_eq!(body["delivery"]["result"], "copied");
    assert_eq!(body["delivery"]["reason"], "no_target");
    let calls = e.deliverer.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.kind, CaptureKind::Photo);
    assert!(call.original.exists());
    let jpeg = call.agent_jpeg.as_ref().expect("photo needs an agent JPEG");
    assert!(jpeg.exists(), "{jpeg:?}");
    let stem = call.original.file_stem().unwrap().to_string_lossy();
    assert_eq!(
        jpeg.file_name().unwrap().to_string_lossy(),
        format!("{stem}.agent.jpg")
    );
    let img = image::open(jpeg).unwrap();
    assert_eq!((img.width(), img.height()), (64, 48));
}

#[tokio::test]
async fn free_video_paste_mode_has_no_agent_jpeg() {
    let e = serve().await;
    let body = json(send(&e, "video/quicktime", "IMG_0002.MOV").await).await;
    assert_eq!(body["kind"], "video");
    let calls = e.deliverer.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].kind, CaptureKind::Video);
    assert_eq!(calls[0].agent_jpeg, None);
}

#[tokio::test]
async fn delivery_uses_mode_at_save_time() {
    let e = serve().await;
    let boundary = "stcBoundary7MA4YWxkTrZu0gW";
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"IMG_0003.JPG\"\r\nContent-Type: image/jpeg\r\n\r\n"
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(rx, |mut rx| async {
        rx.recv().await.map(|item| (item, rx))
    }));
    let upload = tokio::spawn(
        reqwest::Client::new()
            .post(format!("{}/api/captures", e.base))
            .bearer_auth(&e.token)
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send(),
    );
    tx.send(Ok(Bytes::from(head))).await.unwrap();
    tx.send(Ok(Bytes::from_static(b"first half ")))
        .await
        .unwrap();
    // The upload is mid-stream once its .part file exists.
    tokio::time::timeout(WAIT, async {
        while !names(&e.captures).iter().any(|n| n.ends_with(".part")) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("upload never started writing");
    let res = put_mode(&e, serde_json::json!({ "mode": "folder" })).await;
    assert_eq!(res.status(), 200);
    tx.send(Ok(Bytes::from_static(b"second half")))
        .await
        .unwrap();
    tx.send(Ok(Bytes::from(tail))).await.unwrap();
    drop(tx);
    let res = tokio::time::timeout(WAIT, upload)
        .await
        .expect("upload timed out")
        .unwrap()
        .unwrap();
    assert_eq!(res.status(), 200);
    let body = json(res).await;
    assert_eq!(body["delivery"]["mode"], "folder", "{body}");
    assert_eq!(body["delivery"]["result"], "copied", "{body}");
    assert!(e.deliverer.calls.lock().unwrap().is_empty());
    let copies = names(&e.downloads);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(
        std::fs::read(e.downloads.join(&copies[0])).unwrap(),
        b"first half second half"
    );
}

#[tokio::test]
async fn get_delivery_reports_mode_and_folder_name() {
    let e = serve().await;
    e.delivery
        .set_folder(Some(PathBuf::from("/Users/someone/Screens")))
        .unwrap();
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .get(format!("{}/api/delivery", e.base))
            .bearer_auth(&e.token)
            .send(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "mode": "paste", "folder_name": "Screens" })
    );
}

#[tokio::test]
async fn put_delivery_changes_and_broadcasts() {
    let e = serve().await;
    let mut sse = open_events(&e).await;
    let mut acc = String::new();
    read_until(&mut sse, &mut acc, "event: delivery", WAIT).await;
    acc.clear();
    let res = put_mode(&e, serde_json::json!({ "mode": "folder" })).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "mode": "folder", "folder_name": null })
    );
    assert_eq!(e.delivery.get().mode, DeliveryMode::Folder);
    read_until(
        &mut sse,
        &mut acc,
        r#"{"mode":"folder","folder_name":null}"#,
        Duration::from_secs(2),
    )
    .await;
    assert!(acc.contains("event: delivery"), "{acc}");
}

#[tokio::test]
async fn sse_sends_delivery_on_connect() {
    let e = serve().await;
    let mut sse = open_events(&e).await;
    let mut acc = String::new();
    read_until(
        &mut sse,
        &mut acc,
        r#"{"mode":"paste","folder_name":null}"#,
        WAIT,
    )
    .await;
    let pending = acc.find("event: pending").expect("no pending event");
    let delivery = acc.find("event: delivery").expect("no delivery event");
    assert!(pending < delivery, "{acc}");
}

#[tokio::test]
async fn put_delivery_rejects_bad_mode() {
    let e = serve().await;
    assert_eq!(
        put_mode(&e, serde_json::json!({ "mode": "elsewhere" }))
            .await
            .status(),
        400
    );
    assert_eq!(put_mode(&e, serde_json::json!({})).await.status(), 400);
    assert_eq!(e.delivery.get().mode, DeliveryMode::Paste);
}

fn cards(e: &Env) -> Vec<Card> {
    e.reporter.cards.lock().unwrap().clone()
}

#[tokio::test]
async fn a_capture_while_recording_copies_but_does_not_paste() {
    let e = serve().await;
    e.recording.store(true, Ordering::SeqCst);
    let body = json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(body["delivery"]["result"], "copied", "{body}");
    assert!(e.deliverer.calls.lock().unwrap().is_empty());
    assert_eq!(e.deliverer.copies.lock().unwrap().len(), 1);
    // Saved too.
    assert_eq!(names(&e.downloads).len(), 1);
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    let card = &cards[0];
    assert_eq!(card.status, CardStatus::Held);
    assert_eq!(card.kind, CardKind::Photo);
    assert_eq!(card.title, "Photo from phone copied");
    assert_eq!(
        card.detail,
        "Not pasted while you record. It's on the clipboard."
    );
    let [CardAction::Paste { capture }] = card.actions.as_slice() else {
        panic!("{:?}", card.actions);
    };
    assert!(capture.starts_with(&e.captures), "{capture:?}");
    assert_eq!(
        capture.file_stem().unwrap().to_string_lossy(),
        body["id"].as_str().unwrap()
    );
}

#[tokio::test]
async fn a_capture_when_idle_pastes_and_reports_done() {
    let e = serve().await;
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert_eq!(e.deliverer.calls.lock().unwrap().len(), 1);
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    let card = &cards[0];
    assert_eq!(card.status, CardStatus::Done);
    assert_eq!(card.kind, CardKind::Photo);
    assert_eq!(card.title, "Photo from phone copied");
    let saved = names(&e.downloads);
    assert_eq!(card.detail, format!("Downloads \u{b7} {}", saved[0]));
    assert_eq!(card.file, Some(e.downloads.join(&saved[0])));
    assert!(card
        .thumb
        .as_deref()
        .unwrap()
        .starts_with("data:image/jpeg;base64,"));
    assert!(card.actions.is_empty());
    assert!(card.id.starts_with("phone-"), "{}", card.id);
}

#[tokio::test]
async fn a_video_capture_reports_a_video_card() {
    let e = serve().await;
    json(send(&e, "video/quicktime", "IMG_0002.MOV").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].kind, CardKind::Video);
    assert_eq!(cards[0].status, CardStatus::Done);
    assert_eq!(cards[0].title, "Video from phone copied");
    assert_eq!(cards[0].thumb, None);
}

#[tokio::test]
async fn with_the_card_off_a_done_capture_is_silent_but_a_held_one_reports() {
    let e = serve().await;
    e.delivery.set_card(false).unwrap();
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    assert!(cards(&e).is_empty(), "{:?}", cards(&e));
    e.recording.store(true, Ordering::SeqCst);
    json(send(&e, "image/jpeg", "IMG_0002.JPG").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].status, CardStatus::Held);
}

#[tokio::test]
async fn a_failed_delivery_reports_a_failed_card() {
    let e = serve_with(Arc::new(BrokenMedia), true).await;
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].status, CardStatus::Failed);
    assert_eq!(cards[0].title, "Couldn't copy the photo from phone");
    assert_eq!(cards[0].detail, "Cannot read this photo.");
}

#[tokio::test]
async fn paste_on_a_held_card_pastes_it_and_the_card_goes() {
    let e = serve().await;
    e.recording.store(true, Ordering::SeqCst);
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    let card = cards(&e).remove(0);
    let paste = card.actions[0].clone();
    // Nothing took the keystroke: not pasted, and still held.
    let actions = e.actions.clone();
    let p = paste.clone();
    let done = tokio::task::spawn_blocking(move || actions.act(&p))
        .await
        .unwrap();
    assert!(matches!(done, Some(Err(_))), "{done:?}");
    assert!(e.reporter.expired.lock().unwrap().is_empty());
    // Now it pastes.
    e.deliverer.pastes.store(true, Ordering::SeqCst);
    let actions = e.actions.clone();
    let done = tokio::task::spawn_blocking(move || actions.act(&paste))
        .await
        .unwrap();
    assert_eq!(done, Some(Ok(())));
    assert_eq!(*e.handed_back.lock().unwrap(), 2);
    let calls = e.deliverer.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].kind, CaptureKind::Photo);
    assert!(calls[1].agent_jpeg.is_some());
    assert_eq!(*e.reporter.expired.lock().unwrap(), vec![card.id.clone()]);
    // Pasted once: it is no longer held.
    assert!(matches!(e.actions.act(&card.actions[0]), Some(Err(_))));
    // Not a capture it held, or not its action.
    let unknown = CardAction::Paste {
        capture: e.captures.join("nope.jpg"),
    };
    assert!(matches!(e.actions.act(&unknown), Some(Err(_))));
    assert_eq!(e.actions.act(&CardAction::CancelExport { job: 1 }), None);
}

#[tokio::test]
async fn a_capture_copied_but_not_saved_is_a_failed_card() {
    let e = serve_with(Arc::new(FakeMedia), false).await;
    // Shown even with the setting off: a failure notifies.
    e.delivery.set_card(false).unwrap();
    json(send(&e, "video/quicktime", "IMG_0002.MOV").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].status, CardStatus::Failed);
    assert_eq!(cards[0].title, "Video from phone copied, not saved");
    assert_eq!(
        cards[0].detail,
        "No Downloads folder found. Choose a folder in SnapToCursor's Settings."
    );
    assert_eq!(cards[0].file, None);
}

#[tokio::test]
async fn a_held_capture_not_saved_says_so_and_can_still_paste() {
    let e = serve_with(Arc::new(FakeMedia), false).await;
    e.recording.store(true, Ordering::SeqCst);
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].status, CardStatus::Failed);
    assert_eq!(cards[0].title, "Photo from phone copied, not saved");
    assert!(matches!(
        cards[0].actions.as_slice(),
        [CardAction::Paste { .. }]
    ));
}

#[tokio::test]
async fn a_file_gets_a_card_only_when_held() {
    let e = serve().await;
    json(send(&e, "text/plain", "notes.txt").await).await;
    assert!(cards(&e).is_empty(), "{:?}", cards(&e));
    e.recording.store(true, Ordering::SeqCst);
    json(send(&e, "text/plain", "notes.txt").await).await;
    let cards = cards(&e);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].kind, CardKind::File);
    assert_eq!(cards[0].status, CardStatus::Held);
    assert_eq!(cards[0].title, "File from phone copied");
    // Only the first, sent when no recording was on, was pasted.
    assert_eq!(e.deliverer.calls.lock().unwrap().len(), 1);
}
