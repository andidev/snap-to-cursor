//! Uploads in pieces (`/api/uploads`), the captures the owner sends on their own, and the
//! delivery API.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use std::sync::atomic::{AtomicBool, Ordering};

use image::DynamicImage;
use reqwest::Method;
use snaptocursor::card::ui::Reporter;
use snaptocursor::card::{Card, CardAction, CardKind, CardStatus};
use snaptocursor::delivery::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, DeliverySettings,
    LatestCapture, PasteInput,
};
use snaptocursor::media::MediaBackend;
use snaptocursor::phone_crypto::{aad, seal_raw};
use snaptocursor::phone_server::{router, DeliveryDeps, PhoneState, Presence};
use snaptocursor::phone_uploads::{Uploads, UPLOAD_IDLE};
use snaptocursor::phones::Phones;
use snaptocursor::queue::{Outcome, Queue, WaitResult};
use snaptocursor::store::{CaptureKind, Origin, Store};
use support::phone_client::{fresh_nonce, Answer, Body, Events, PhoneClient, PIECE_BYTES};

const WAIT: Duration = Duration::from_secs(5);

struct FakeMedia;

impl MediaBackend for FakeMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Ok(DynamicImage::new_rgb8(64, 48))
    }
    fn video_frames(&self, _path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Ok((0..n).map(|_| DynamicImage::new_rgb8(16, 9)).collect())
    }
    fn frames_between(
        &self,
        _path: &Path,
        _times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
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
    phone: PhoneClient,
    queue: Arc<Queue>,
    delivery: Arc<DeliverySettings>,
    deliverer: Arc<FakeDelivery>,
    latest: Arc<LatestCapture>,
    downloads: PathBuf,
    captures: PathBuf,
    /// The QR code's secret, to pair another phone.
    secret: String,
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
    fn frames_between(
        &self,
        _path: &Path,
        _times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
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
    fn frames_between(
        &self,
        _path: &Path,
        _times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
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
    serve_full(media, has_downloads, |_| {}).await
}

/// `tweak` sees the state before the server starts.
async fn serve_full(
    media: Arc<dyn MediaBackend>,
    has_downloads: bool,
    tweak: impl FnOnce(&mut PhoneState),
) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let captures = dir.path().join("captures");
    let downloads = dir.path().join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let store = Arc::new(Store::new(captures.clone()));
    let phones = Arc::new(Phones::load_or_create(dir.path()).unwrap());
    let secret = phones.secret();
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
        phones,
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
    tweak(&mut state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
    let base = format!("http://{addr}");
    let phone = PhoneClient::pair(&base, &secret).await;
    Env {
        base,
        reporter,
        recording,
        actions,
        handed_back,
        phone,
        queue,
        delivery,
        deliverer,
        latest,
        downloads,
        captures,
        secret,
        _dir: dir,
    }
}

/// A free capture of "photo bytes", sent in pieces.
async fn send(e: &Env, mime: &str, name: &str) -> Answer {
    tokio::time::timeout(WAIT, e.phone.upload(name, mime, b"photo bytes", None))
        .await
        .expect("upload timed out")
}

async fn json(a: Answer) -> serde_json::Value {
    assert!(a.sealed, "{a:?}");
    a.json()
}

async fn put_mode(e: &Env, body: serde_json::Value) -> Answer {
    tokio::time::timeout(WAIT, e.phone.send(Method::PUT, "/api/delivery", Some(body)))
        .await
        .expect("PUT timed out")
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

async fn open_events(e: &Env) -> Events {
    let res = tokio::time::timeout(WAIT, e.phone.open_events())
        .await
        .expect("SSE connect timed out");
    assert_eq!(res.status(), 200);
    Events::new(res)
}

#[tokio::test]
async fn free_photo_saved_with_owner_origin() {
    let e = serve().await;
    let res = send(&e, "image/jpeg", "IMG_0001.JPG").await;
    assert_eq!(res.status, 200);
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
        e.phone
            .upload("a.jpg", "image/jpeg", b"agent bytes", Some(&req.id)),
    )
    .await
    .unwrap();
    assert_eq!(res.status, 201);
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
    assert_eq!(res.status, 200);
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
    assert_eq!(res.status, 200);
    assert_eq!(json(res).await["kind"], "file");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.kind, CaptureKind::File);
    assert_eq!(latest.name.as_deref(), Some("README"));
}

#[tokio::test]
async fn free_file_name_cannot_escape() {
    let e = serve().await;
    let res = send(&e, "application/pdf", "../../evil.pdf").await;
    assert_eq!(res.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.path.parent(), Some(e.captures.as_path()));
    assert_eq!(latest.name.as_deref(), Some("evil.pdf"));
}

#[tokio::test]
async fn owner_capture_extension_from_mime() {
    let e = serve().await;
    let res = send(&e, "image/jpeg", "Installer.pkg").await;
    assert_eq!(res.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(
        latest.path.extension().and_then(|x| x.to_str()),
        Some("jpg"),
        "{:?}",
        latest.path
    );
    // A MIME outside phase 1's table must not fall back to the filename either.
    assert_eq!(send(&e, "image/webp", "Installer.pkg").await.status, 200);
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
    assert_eq!(res.status, 200);
    assert_eq!(json(res).await["kind"], "file");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.kind, CaptureKind::File);
}

#[tokio::test]
async fn free_capture_requires_a_paired_phone() {
    let e = serve().await;
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .post(format!("{}/api/uploads", e.base))
            .json(&serde_json::json!({ "name": "a.jpg", "type": "image/jpeg", "size": 1 }))
            .send(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(res.status(), 401);
    let res = tokio::time::timeout(
        WAIT,
        reqwest::Client::new()
            .put(format!("{}/api/uploads/AAAAAAAAAAAAAAAAAAAAAA/0", e.base))
            .body("x")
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
    assert!(names(&e.captures).is_empty());
}

fn is_timestamped(name: &str, ext: &str) -> bool {
    // Phone Photo 2026-12-01 at 23.20.03.jpg, Phone Video … .mp4
    let kind = if ext == "jpg" || ext == "png" {
        "Phone Photo"
    } else {
        "Phone Video"
    };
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
        body["delivery"]["message"], "Windows can't read HEIC photos, so it went as a file.",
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
    assert_eq!(res.status, 400);
    assert_eq!(e.delivery.get().mode, DeliveryMode::Paste);
}

#[tokio::test]
async fn put_delivery_rejects_oversized_body() {
    let e = serve().await;
    let res = tokio::time::timeout(
        WAIT,
        e.phone.send_once(
            Method::PUT,
            "/api/delivery",
            Body::Raw(vec![b' '; 10 * 1024]),
        ),
    )
    .await
    .expect("PUT timed out");
    assert_eq!(res.status, 413);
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
    let bytes = b"first half second half";
    let created = e
        .phone
        .create_upload("IMG_0003.JPG", "image/jpeg", bytes.len(), None)
        .await;
    assert_eq!(created.status, 200, "{created:?}");
    let id = created.json()["upload_id"].as_str().unwrap().to_string();
    e.phone.put_pieces(&id, bytes, &[0]).await;
    // The phone changes the mode while the upload is under way: the mode when it is saved wins.
    let res = put_mode(&e, serde_json::json!({ "mode": "folder" })).await;
    assert_eq!(res.status, 200);
    let res = tokio::time::timeout(WAIT, e.phone.finish_upload(&id))
        .await
        .expect("finish timed out");
    assert_eq!(res.status, 200);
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
    let res = tokio::time::timeout(WAIT, e.phone.get("/api/delivery"))
        .await
        .unwrap();
    assert_eq!(res.status, 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "mode": "paste", "folder_name": "Screens" })
    );
}

#[tokio::test]
async fn put_delivery_changes_and_broadcasts() {
    let e = serve().await;
    let mut sse = open_events(&e).await;
    sse.until(&e.phone, "delivery", WAIT, |_| true).await;
    let res = put_mode(&e, serde_json::json!({ "mode": "folder" })).await;
    assert_eq!(res.status, 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "mode": "folder", "folder_name": null })
    );
    assert_eq!(e.delivery.get().mode, DeliveryMode::Folder);
    let v = sse
        .until(&e.phone, "delivery", Duration::from_secs(2), |_| true)
        .await;
    assert_eq!(
        v,
        serde_json::json!({ "mode": "folder", "folder_name": null })
    );
}

#[tokio::test]
async fn sse_sends_delivery_on_connect() {
    let e = serve().await;
    let mut sse = open_events(&e).await;
    let mut names = Vec::new();
    loop {
        let (name, data) = sse.next_raw(WAIT).await.expect("stream ended");
        if name == "delivery" {
            let v = e.phone.open_event(&name, &data);
            assert_eq!(
                v,
                serde_json::json!({ "mode": "paste", "folder_name": null })
            );
            break;
        }
        names.push(name);
    }
    assert!(
        names.iter().any(|n| n == "pending"),
        "pending before delivery: {names:?}"
    );
}

#[tokio::test]
async fn put_delivery_rejects_bad_mode() {
    let e = serve().await;
    assert_eq!(
        put_mode(&e, serde_json::json!({ "mode": "elsewhere" }))
            .await
            .status,
        400
    );
    assert_eq!(put_mode(&e, serde_json::json!({})).await.status, 400);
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
    let [CardAction::Paste { capture }, CardAction::Edit { file }] = card.actions.as_slice() else {
        panic!("{:?}", card.actions);
    };
    assert_eq!(Some(file), card.file.as_ref());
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
    // A saved JPEG offers Edit on the file in the folder.
    assert_eq!(
        card.actions,
        vec![CardAction::Edit {
            file: e.downloads.join(&saved[0])
        }]
    );
    assert!(card.id.starts_with("phone-"), "{}", card.id);
}

#[tokio::test]
async fn an_idle_editable_card_is_not_held() {
    let e = serve().await;
    e.deliverer.pastes.store(true, Ordering::SeqCst);
    json(send(&e, "image/jpeg", "IMG_0001.JPG").await).await;
    let card = cards(&e).remove(0);
    // It has Edit but no Paste: the paste already happened.
    assert!(matches!(card.actions.as_slice(), [CardAction::Edit { .. }]));
    let calls = e.deliverer.calls.lock().unwrap().len();
    // Nothing in the store is held for a later Paste.
    let mut tried = 0;
    for entry in std::fs::read_dir(&e.captures).unwrap().flatten() {
        let paste = CardAction::Paste {
            capture: entry.path(),
        };
        assert!(matches!(e.actions.act(&paste), Some(Err(_))), "{:?}", entry.path());
        tried += 1;
    }
    assert!(tried > 0);
    assert_eq!(e.deliverer.calls.lock().unwrap().len(), calls);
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

// ---- uploads in pieces ----

/// `len` bytes that differ from piece to piece, so a piece at the wrong offset shows.
fn file_of(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

/// Opens an upload of `bytes` (a video, so nothing decodes it); returns its id.
async fn open_upload(e: &Env, bytes: &[u8]) -> String {
    let res = e
        .phone
        .create_upload("clip.mp4", "video/mp4", bytes.len(), None)
        .await;
    assert_eq!(res.status, 200, "{res:?}");
    assert!(res.sealed);
    res.json()["upload_id"].as_str().unwrap().to_string()
}

/// The `.part` files in the captures folder.
fn parts(e: &Env) -> Vec<String> {
    names(&e.captures)
        .into_iter()
        .filter(|n| n.ends_with(".part"))
        .collect()
}

async fn status_of(phone: &PhoneClient, id: &str) -> Answer {
    phone.get(&format!("/api/uploads/{id}")).await
}

#[tokio::test]
async fn pieces_in_any_order_make_the_file() {
    let e = serve().await;
    let bytes = file_of(2 * PIECE_BYTES + 5);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[2, 0, 1]).await;
    let res = e.phone.finish_upload(&id).await;
    assert_eq!(res.status, 200, "{res:?}");
    assert_eq!(json(res).await["kind"], "video");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.bytes, bytes.len() as u64);
    assert!(std::fs::read(&latest.path).unwrap() == bytes);
    assert!(parts(&e).is_empty(), "{:?}", parts(&e));
}

#[tokio::test]
async fn a_piece_sent_twice_is_harmless() {
    let e = serve().await;
    let bytes = file_of(PIECE_BYTES + 3);
    let id = open_upload(&e, &bytes).await;
    // A retry after a lost answer sends the piece again, as a new request.
    e.phone.put_pieces(&id, &bytes, &[0, 1, 0, 1]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert!(std::fs::read(&latest.path).unwrap() == bytes);

    // The very same request again (same nonce) is a replay, refused.
    let id = open_upload(&e, b"tiny").await;
    let (t, nonce) = (e.phone.time_ms(), fresh_nonce());
    let path = format!("/api/uploads/{id}/0");
    for want in [204, 409] {
        let req = e.phone.build_piece(&id, 0, true, b"tiny", t, &nonce);
        let res = e.phone.answer(req, &Method::PUT, &path, &nonce).await;
        assert_eq!(res.status, want, "{res:?}");
    }
}

#[tokio::test]
async fn finish_with_a_missing_piece_is_409_with_the_list() {
    let e = serve().await;
    let bytes = file_of(2 * PIECE_BYTES + 1);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[1]).await;
    let res = e.phone.finish_upload(&id).await;
    assert_eq!(res.status, 409);
    assert_eq!(json(res).await, serde_json::json!({ "missing": [0, 2] }));
    assert!(e.latest.get_since(chrono::Duration::seconds(60)).is_none());
    // Still open: the rest completes it.
    e.phone.put_pieces(&id, &bytes, &[0, 2]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
}

/// Review Focus 2, the computer's side: after a lost connection or a locked screen, the phone
/// asks which pieces arrived and sends only the rest.
#[tokio::test]
async fn status_lists_received_pieces() {
    let e = serve().await;
    let bytes = file_of(2 * PIECE_BYTES + 7);
    let id = open_upload(&e, &bytes).await;
    let res = status_of(&e.phone, &id).await;
    assert_eq!(res.status, 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "received": [], "size": bytes.len() })
    );
    e.phone.put_pieces(&id, &bytes, &[2, 0]).await;
    let res = status_of(&e.phone, &id).await;
    assert_eq!(
        json(res).await,
        serde_json::json!({ "received": [0, 2], "size": bytes.len() })
    );
    e.phone.put_pieces(&id, &bytes, &[1]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert!(std::fs::read(&latest.path).unwrap() == bytes);
}

/// A phone whose answer to finish was lost asks the status route: it gets that answer, and
/// never has to finish (and deliver) again.
#[tokio::test]
async fn status_after_finish_returns_the_finish_answer() {
    let e = serve().await;
    let bytes = file_of(PIECE_BYTES + 9);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[0, 1]).await;
    let finished = e.phone.finish_upload(&id).await;
    assert_eq!(finished.status, 200);
    let answer = json(finished).await;
    let res = status_of(&e.phone, &id).await;
    assert_eq!(res.status, 200);
    assert_eq!(
        json(res).await,
        serde_json::json!({ "finished": true, "status": 200, "answer": answer })
    );
    // Finished is not open: no more pieces, and no second delivery.
    assert_eq!(e.phone.finish_upload(&id).await.status, 404);
    let res = e.phone.put_piece(&id, 1, true, &bytes[PIECE_BYTES..]).await;
    assert_eq!(res.status, 404);

    // A request's answer is kept the same way.
    let req = e
        .queue
        .create(CaptureKind::Photo, "the whiteboard".into(), None, 1);
    let res = e
        .phone
        .create_upload("a.jpg", "image/jpeg", 4, Some(&req.id))
        .await;
    let id = res.json()["upload_id"].as_str().unwrap().to_string();
    e.phone.put_pieces(&id, b"jpeg", &[0]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 201);
    assert_eq!(
        json(status_of(&e.phone, &id).await).await,
        serde_json::json!({ "finished": true, "status": 201, "answer": { "ok": true } })
    );
}

/// Decodes like `FakeMedia`, but only once the gate is open: a photo's delivery (its agent
/// JPEG) waits there, so a test can look at a finish in progress.
#[derive(Clone, Default)]
struct GatedMedia {
    open: Arc<(Mutex<bool>, std::sync::Condvar)>,
}

impl GatedMedia {
    fn open_gate(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}

impl MediaBackend for GatedMedia {
    fn decode(&self, path: &Path) -> anyhow::Result<DynamicImage> {
        let (lock, cvar) = &*self.open;
        // Bounded, so a failing test still ends (its runtime waits for this thread).
        let _open = cvar
            .wait_timeout_while(lock.lock().unwrap(), WAIT, |open| !*open)
            .unwrap();
        FakeMedia.decode(path)
    }
    fn video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        FakeMedia.video_frames(path, n)
    }
    fn frames_between(
        &self,
        path: &Path,
        times_s: &[f64],
    ) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        FakeMedia.frames_between(path, times_s)
    }
    fn video_duration_secs(&self, path: &Path) -> anyhow::Result<f64> {
        FakeMedia.video_duration_secs(path)
    }
}

/// A photo upload with every piece in, ready to finish.
async fn photo_ready(e: &Env) -> String {
    let res = e.phone.create_upload("a.jpg", "image/jpeg", 11, None).await;
    let id = res.json()["upload_id"].as_str().unwrap().to_string();
    e.phone.put_pieces(&id, b"photo bytes", &[0]).await;
    id
}

/// Waits until the status route answers `want` for upload `id`.
async fn status_until(e: &Env, id: &str, want: &serde_json::Value) {
    tokio::time::timeout(WAIT, async {
        loop {
            let res = status_of(&e.phone, id).await;
            if res.status == 200 && res.json() == *want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("status never said {want}"));
}

#[tokio::test]
async fn status_while_finish_is_in_progress_says_finishing() {
    let media = GatedMedia::default();
    let e = serve_with(Arc::new(media.clone()), true).await;
    let id = photo_ready(&e).await;
    let other = PhoneClient::pair(&e.base, &e.secret).await;
    let (finished, ()) = tokio::join!(e.phone.finish_upload(&id), async {
        // Delivery is held: neither open nor finished, and never "gone".
        status_until(&e, &id, &serde_json::json!({ "finishing": true })).await;
        assert_eq!(status_of(&other, &id).await.status, 404);
        assert_eq!(e.phone.finish_upload(&id).await.status, 404);
        media.open_gate();
    });
    assert_eq!(finished.status, 200, "{finished:?}");
    let answer = json(finished).await;
    assert_eq!(answer["delivery"]["result"], "copied");
    status_until(
        &e,
        &id,
        &serde_json::json!({ "finished": true, "status": 200, "answer": answer }),
    )
    .await;
}

#[tokio::test]
async fn a_finish_whose_client_disconnects_still_keeps_its_answer() {
    let media = GatedMedia::default();
    let e = serve_with(Arc::new(media.clone()), true).await;
    let id = photo_ready(&e).await;
    // The phone gives up on finish (its timeout, or the screen locked) mid-delivery.
    let gave_up =
        tokio::time::timeout(Duration::from_millis(300), e.phone.finish_upload(&id)).await;
    assert!(gave_up.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    media.open_gate();
    // Delivery went on: the capture was delivered once and its answer is kept.
    tokio::time::timeout(WAIT, async {
        loop {
            let res = status_of(&e.phone, &id).await;
            if res.status == 200 && res.json()["finished"] == true {
                let kept = res.json();
                assert_eq!(kept["status"], 200);
                assert_eq!(kept["answer"]["delivery"]["result"], "copied");
                return;
            }
            assert_eq!(res.status, 200, "{res:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the answer was never kept");
    assert!(e.latest.get_since(chrono::Duration::seconds(60)).is_some());
    assert_eq!(e.deliverer.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn another_phone_cannot_read_a_finished_upload() {
    let e = serve().await;
    let other = PhoneClient::pair(&e.base, &e.secret).await;
    let id = open_upload(&e, b"mine").await;
    e.phone.put_pieces(&id, b"mine", &[0]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
    assert_eq!(status_of(&other, &id).await.status, 404);
    assert_eq!(status_of(&e.phone, &id).await.status, 200);
}

#[tokio::test]
async fn an_idle_upload_is_swept_after_ten_minutes() {
    assert_eq!(UPLOAD_IDLE, Duration::from_secs(600));
    // Idle must outlast sending one encrypted 4 MiB piece, which takes over 400 ms on CI runners.
    let idle = Duration::from_secs(3);
    let e = serve_full(Arc::new(FakeMedia), true, |s| {
        s.uploads = Arc::new(Uploads::with_timing(
            s.store.captures_dir().to_path_buf(),
            idle,
            Duration::from_millis(50),
        ));
    })
    .await;
    let bytes = file_of(PIECE_BYTES + 1);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[0]).await;
    // Touched just now: still there.
    assert_eq!(status_of(&e.phone, &id).await.status, 200);
    assert_eq!(parts(&e).len(), 1);
    tokio::time::timeout(idle + WAIT, async {
        while !parts(&e).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the idle upload was never swept");
    assert_eq!(status_of(&e.phone, &id).await.status, 404);
    let res = e.phone.put_piece(&id, 1, true, &bytes[PIECE_BYTES..]).await;
    assert_eq!(res.status, 404);
}

#[tokio::test]
async fn leftover_part_files_of_unknown_uploads_are_removed_at_start() {
    let leftover = "AAAAAAAAAAAAAAAAAAAAAA.part";
    let others = ["2026-12-12_10-00-00_photo_abc123.jpg.part", "kept.jpg"];
    let e = serve_full(Arc::new(FakeMedia), true, |s| {
        let dir = s.store.captures_dir();
        std::fs::create_dir_all(dir).unwrap();
        for name in std::iter::once(leftover).chain(others) {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
    })
    .await;
    tokio::time::timeout(WAIT, async {
        while names(&e.captures).iter().any(|n| n == leftover) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the leftover .part file stayed");
    let mut left = names(&e.captures);
    left.sort();
    assert_eq!(left, others.map(String::from).to_vec());
}

#[tokio::test]
async fn over_the_cap_is_413_before_any_piece() {
    let e = serve_full(Arc::new(FakeMedia), true, |s| s.max_upload_bytes = 10).await;
    let res = e
        .phone
        .create_upload("big.mp4", "video/mp4", 11, None)
        .await;
    assert_eq!(res.status, 413);
    assert!(parts(&e).is_empty());
    let res = e.phone.create_upload("ok.mp4", "video/mp4", 10, None).await;
    assert_eq!(res.status, 200);
}

#[tokio::test]
async fn an_empty_file_is_refused() {
    let e = serve().await;
    let res = e
        .phone
        .create_upload("empty.txt", "text/plain", 0, None)
        .await;
    assert_eq!(res.status, 400);
    assert!(parts(&e).is_empty());
}

#[tokio::test]
async fn answering_a_gone_request_is_refused_at_create() {
    let e = serve().await;
    let res = e
        .phone
        .create_upload("a.jpg", "image/jpeg", 4, Some("nope"))
        .await;
    assert_eq!(res.status, 404);
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    let res = e
        .phone
        .create_upload("a.jpg", "image/jpeg", 4, Some(&req.id))
        .await;
    assert_eq!(res.status, 409);
    assert!(parts(&e).is_empty());
}

#[tokio::test]
async fn a_request_answered_while_uploading_drops_the_file() {
    let e = serve().await;
    let req = e.queue.create(CaptureKind::Photo, "x".into(), None, 1);
    let res = e
        .phone
        .create_upload("a.jpg", "image/jpeg", 4, Some(&req.id))
        .await;
    assert_eq!(res.status, 200);
    let id = res.json()["upload_id"].as_str().unwrap().to_string();
    e.phone.put_pieces(&id, b"abcd", &[0]).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    assert_eq!(e.phone.finish_upload(&id).await.status, 409);
    assert!(names(&e.captures).is_empty(), "{:?}", names(&e.captures));
}

#[tokio::test]
async fn cancel_removes_the_part_file() {
    let e = serve().await;
    let bytes = file_of(PIECE_BYTES + 1);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[0]).await;
    assert_eq!(parts(&e).len(), 1);
    let path = format!("/api/uploads/{id}");
    let res = e.phone.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, 204);
    assert!(parts(&e).is_empty());
    assert_eq!(status_of(&e.phone, &id).await.status, 404);
    let res = e.phone.put_piece(&id, 1, true, &bytes[PIECE_BYTES..]).await;
    assert_eq!(res.status, 404);
    assert!(parts(&e).is_empty(), "a late piece must not bring it back");
    assert_eq!(e.phone.finish_upload(&id).await.status, 404);
    assert_eq!(e.phone.send(Method::DELETE, &path, None).await.status, 404);
}

#[tokio::test]
async fn an_upload_belongs_to_the_phone_that_opened_it() {
    let e = serve().await;
    let other = PhoneClient::pair(&e.base, &e.secret).await;
    let id = open_upload(&e, b"mine").await;
    assert_eq!(status_of(&other, &id).await.status, 404);
    assert_eq!(other.put_piece(&id, 0, true, b"evil").await.status, 404);
    assert_eq!(other.finish_upload(&id).await.status, 404);
    let path = format!("/api/uploads/{id}");
    assert_eq!(other.send(Method::DELETE, &path, None).await.status, 404);
    e.phone.put_pieces(&id, b"mine", &[0]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(std::fs::read(&latest.path).unwrap(), b"mine");
}

/// Piece `n`, the last, of upload `id`, claiming to be from `phone`, with a fresh `X-Nonce`
/// but sealed with `seal_nonce` under this phone's key.
async fn raw_piece(
    e: &Env,
    phone: &str,
    id: &str,
    n: usize,
    seal_nonce: &str,
    bytes: &[u8],
) -> reqwest::Response {
    let t = e.phone.time_ms().to_string();
    let a = aad(&["piece", id, &n.to_string(), "1", &t, seal_nonce]);
    reqwest::Client::new()
        .put(format!("{}/api/uploads/{id}/{n}", e.base))
        .header("X-Phone", phone)
        .header("X-Time", &t)
        .header("X-Nonce", fresh_nonce())
        .body(seal_raw(&e.phone.key, &a, bytes))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_bad_piece_is_refused() {
    let e = serve().await;
    let bytes = file_of(PIECE_BYTES + 2);
    let id = open_upload(&e, &bytes).await;
    let (first, last) = bytes.split_at(PIECE_BYTES);
    // The last-piece flag must match the upload's size.
    assert_eq!(e.phone.put_piece(&id, 0, true, first).await.status, 400);
    assert_eq!(e.phone.put_piece(&id, 1, false, last).await.status, 400);
    // Past the end.
    assert_eq!(e.phone.put_piece(&id, 2, false, last).await.status, 400);
    // The wrong length.
    let short = &first[..PIECE_BYTES - 1];
    assert_eq!(e.phone.put_piece(&id, 0, false, short).await.status, 400);
    assert_eq!(e.phone.put_piece(&id, 1, true, b"x").await.status, 400);
    // Sealed for another nonce than it carries.
    let res = raw_piece(&e, &e.phone.id, &id, 1, &fresh_nonce(), last).await;
    assert_eq!(res.status(), 400);
    // None of them counted.
    assert_eq!(
        json(status_of(&e.phone, &id).await).await["received"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn a_piece_needs_a_known_phone_and_the_right_time() {
    let e = serve().await;
    let id = open_upload(&e, b"abc").await;
    e.phone.set_clock_off(-10 * 60 * 1000);
    let res = e.phone.put_piece(&id, 0, true, b"abc").await;
    assert_eq!(res.status, 400);
    assert_eq!(res.reason(), "stale_time");
    e.phone.set_clock_off(0);
    let res = raw_piece(&e, "nobody", &id, 0, &fresh_nonce(), b"abc").await;
    assert_eq!(res.status(), 401);
    assert_eq!(
        json(status_of(&e.phone, &id).await).await["received"],
        serde_json::json!([])
    );
}

/// `PUT …/finish` is not a piece (`finish` is a `POST`): refused with a 4xx, whatever it
/// carries, and the upload is left as it was: nothing received, nothing saved, still usable.
#[tokio::test]
async fn a_put_to_finish_is_refused_and_changes_nothing() {
    let e = serve().await;
    let bytes = file_of(PIECE_BYTES + 11);
    let id = open_upload(&e, &bytes).await;
    e.phone.put_pieces(&id, &bytes, &[0]).await;
    let before = names(&e.captures);

    let path = format!("/api/uploads/{id}/finish");
    let client = reqwest::Client::new();
    // With the headers of a piece and a body sealed as a piece would be (as "n" = finish, last).
    for body in [
        Some(seal_raw(
            &e.phone.key,
            &aad(&["piece", &id, "finish", "1", "0", "x"]),
            &bytes[PIECE_BYTES..],
        )),
        Some(b"junk".to_vec()),
        None,
    ] {
        let t = e.phone.time_ms().to_string();
        let nonce = fresh_nonce();
        let mut req = client
            .put(format!("{}{path}", e.base))
            .header("X-Phone", &e.phone.id)
            .header("X-Time", &t)
            .header("X-Nonce", &nonce)
            .header("Content-Type", "application/octet-stream");
        if let Some(b) = body {
            req = req.body(b);
        }
        let res = req.send().await.unwrap();
        let status = res.status().as_u16();
        assert!((400..500).contains(&status), "PUT finish gave {status}");
        assert_ne!(status, 204);
    }
    // Sealed the way a bodyless request is (`X-Seal`), as a PUT: refused too.
    let res = e.phone.send(Method::PUT, &path, None).await;
    assert!((400..500).contains(&res.status), "{res:?}");

    // Nothing changed: the same pieces, no file, no leftovers; the upload still finishes.
    assert_eq!(names(&e.captures), before);
    assert!(e.latest.get_since(chrono::Duration::seconds(60)).is_none());
    assert_eq!(
        json(status_of(&e.phone, &id).await).await,
        serde_json::json!({ "received": [0], "size": bytes.len() })
    );
    e.phone.put_pieces(&id, &bytes, &[1]).await;
    assert_eq!(e.phone.finish_upload(&id).await.status, 200);
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert!(std::fs::read(&latest.path).unwrap() == bytes);
}

/// Two pieces of one upload at the same moment both land, and finish puts the file together
/// from them, byte for byte.
#[tokio::test]
async fn two_pieces_sent_at_once_both_land() {
    let e = serve().await;
    let bytes = file_of(2 * PIECE_BYTES + 17);
    let id = open_upload(&e, &bytes).await;
    for round in 0..3 {
        let (a, b, c) = (&bytes[..PIECE_BYTES], &bytes[PIECE_BYTES..2 * PIECE_BYTES], &bytes[2 * PIECE_BYTES..]);
        let (ra, rb) = tokio::join!(
            e.phone.put_piece(&id, 0, false, a),
            e.phone.put_piece(&id, 1, false, b)
        );
        assert_eq!((ra.status, rb.status), (204, 204), "round {round}: {ra:?} {rb:?}");
        // The last piece together with a resend of piece 0.
        let (rc, ra) = tokio::join!(
            e.phone.put_piece(&id, 2, true, c),
            e.phone.put_piece(&id, 0, false, a)
        );
        assert_eq!((rc.status, ra.status), (204, 204), "round {round}: {rc:?} {ra:?}");
        let status = json(status_of(&e.phone, &id).await).await;
        assert_eq!(status["received"], serde_json::json!([0, 1, 2]));
    }
    let res = e.phone.finish_upload(&id).await;
    assert_eq!(res.status, 200, "{res:?}");
    let latest = e.latest.get_since(chrono::Duration::seconds(60)).unwrap();
    assert_eq!(latest.bytes, bytes.len() as u64);
    assert!(std::fs::read(&latest.path).unwrap() == bytes);
    assert!(parts(&e).is_empty(), "{:?}", parts(&e));
}
