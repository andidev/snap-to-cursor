//! MCP tools over Streamable HTTP: an rmcp client against the in-process server,
//! with a fake media backend and a fake notifier.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use image::{DynamicImage, GenericImageView};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientRequest, ContentBlock, ProgressNotificationParam,
    Request,
};
use rmcp::service::{NotificationContext, PeerRequestOptions, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{ClientHandler, RoleClient, ServiceExt};

use snaptocursor::delivery::LatestCapture;
use snaptocursor::mcp_server::{self, McpDeps};
use snaptocursor::media::MediaBackend;
use snaptocursor::notify::Notifier;
use snaptocursor::phone_server::{self, PhoneState, Presence};
use snaptocursor::phones::Phones;
use snaptocursor::queue::{Outcome, PendingRequest, Queue};
use snaptocursor::store::{CaptureKind, CaptureRecord, Store};
use support::phone_client::PhoneClient;

#[derive(Default)]
struct FakeMedia {
    frames_asked: Mutex<Vec<u32>>,
    /// Times (seconds) asked of `frames_between`, one entry per call.
    times_asked: Mutex<Vec<Vec<f64>>>,
}

impl MediaBackend for FakeMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Ok(DynamicImage::new_rgb8(4032, 3024))
    }
    fn video_frames(&self, _path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        self.frames_asked.lock().unwrap().push(n);
        Ok((0..n).map(|_| DynamicImage::new_rgb8(1920, 1080)).collect())
    }
    fn frames_between(&self, _path: &Path, times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        self.times_asked.lock().unwrap().push(times_s.to_vec());
        Ok(times_s
            .iter()
            .map(|_| Ok(DynamicImage::new_rgb8(1120, 840)))
            .collect())
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        Ok(12.34)
    }
}

#[derive(Default)]
struct FakeNotifier {
    sent: Mutex<Vec<(String, String)>>,
}

impl Notifier for FakeNotifier {
    fn notify(&self, title: &str, body: &str) {
        self.sent
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string()));
    }
}

/// Counts progress notifications the server sends.
#[derive(Clone, Default)]
struct Client {
    progress: Arc<AtomicUsize>,
}

impl ClientHandler for Client {
    async fn on_progress(
        &self,
        _params: ProgressNotificationParam,
        _cx: NotificationContext<RoleClient>,
    ) {
        self.progress.fetch_add(1, Ordering::SeqCst);
    }
}

struct Env {
    base: String,
    queue: Arc<Queue>,
    presence: Arc<Presence>,
    media: Arc<FakeMedia>,
    notifier: Arc<FakeNotifier>,
    latest: Arc<LatestCapture>,
    /// How often the server asked the app to show the pairing QR code.
    qr_shown: Arc<AtomicUsize>,
    dir: tempfile::TempDir,
}

const PROGRESS_EVERY: Duration = Duration::from_secs(1);

fn deps(
    queue: &Arc<Queue>,
    presence: &Arc<Presence>,
    media: &Arc<FakeMedia>,
    notifier: &Arc<FakeNotifier>,
    latest: &Arc<LatestCapture>,
) -> McpDeps {
    let mut deps = McpDeps::new(
        queue.clone(),
        media.clone(),
        presence.clone(),
        notifier.clone(),
        latest.clone(),
    );
    deps.progress_every = PROGRESS_EVERY;
    deps
}

async fn start() -> Env {
    let queue = Queue::new();
    let presence = Arc::new(Presence::default());
    let media = Arc::new(FakeMedia::default());
    let notifier = Arc::new(FakeNotifier::default());
    let latest = Arc::new(LatestCapture::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut d = deps(&queue, &presence, &media, &notifier, &latest);
    let qr_shown = Arc::new(AtomicUsize::new(0));
    let shown = qr_shown.clone();
    d.on_no_phone = Arc::new(move || {
        shown.fetch_add(1, Ordering::SeqCst);
    });
    tokio::spawn(async move { mcp_server::serve_on(listener, d).await.unwrap() });
    Env {
        base: format!("http://{addr}"),
        queue,
        presence,
        media,
        notifier,
        latest,
        qr_shown,
        dir: tempfile::tempdir().unwrap(),
    }
}

async fn connect(e: &Env) -> (RunningService<RoleClient, Client>, Arc<AtomicUsize>) {
    let handler = Client::default();
    let progress = handler.progress.clone();
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(format!("{}/mcp", e.base)),
    );
    (handler.serve(transport).await.unwrap(), progress)
}

fn call(name: &'static str, args: serde_json::Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name).with_arguments(serde_json::from_value(args).unwrap())
}

/// Calls a tool in the background so the test can play the phone meanwhile.
fn spawn_call(
    client: &RunningService<RoleClient, Client>,
    params: CallToolRequestParams,
) -> tokio::task::JoinHandle<CallToolResult> {
    let peer = client.peer().clone();
    tokio::spawn(async move { peer.call_tool(params).await.unwrap() })
}

async fn next_pending(queue: &Queue) -> PendingRequest {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(r) = queue.pending().into_iter().next() {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the tool call should create a request")
}

fn capture(e: &Env, req: &PendingRequest) -> CaptureRecord {
    let (name, mime) = match req.kind {
        CaptureKind::Photo => ("photo.jpg", "image/jpeg"),
        CaptureKind::Video => ("clip.mov", "video/quicktime"),
        CaptureKind::File => unreachable!("agents never request files yet"),
        CaptureKind::Screenshot => unreachable!("agents never request screenshots"),
        CaptureKind::Recording => unreachable!("agents never request recordings"),
    };
    let path: PathBuf = e.dir.path().join(name);
    CaptureRecord {
        request_id: Some(req.id.clone()),
        kind: req.kind,
        path,
        mime: mime.into(),
        bytes: 1,
        captured_at: chrono::Utc::now(),
        prompt: Some(req.prompt.clone()),
        origin: snaptocursor::store::Origin::Agent,
        name: None,
        media: None,
    }
}

fn texts(r: &CallToolResult) -> Vec<String> {
    r.content
        .iter()
        .filter_map(|c| match c {
            ContentBlock::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

fn images(r: &CallToolResult) -> Vec<DynamicImage> {
    r.content
        .iter()
        .filter_map(|c| match c {
            ContentBlock::Image(i) => {
                assert_eq!(i.mime_type, "image/jpeg");
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(&i.data)
                    .unwrap();
                Some(image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).unwrap())
            }
            _ => None,
        })
        .collect()
}

fn is_error(r: &CallToolResult) -> bool {
    r.is_error == Some(true)
}

#[tokio::test]
async fn photo_round_trip_returns_image_and_path() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call(
            "request_photo",
            serde_json::json!({"prompt": "  Photo of the desk  "}),
        ),
    );
    let req = next_pending(&e.queue).await;
    assert_eq!(req.kind, CaptureKind::Photo);
    assert_eq!(req.prompt, "Photo of the desk");
    let rec = capture(&e, &req);
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r));
    let imgs = images(&r);
    assert_eq!(imgs.len(), 1);
    let (w, h) = imgs[0].dimensions();
    assert!(w.max(h) <= 1568, "long edge {w}x{h}");
    assert_eq!(w.max(h), 1568);
    assert_eq!(
        texts(&r),
        vec![format!("Photo saved at {}", rec.path.display())]
    );
    assert!(
        matches!(r.content.last(), Some(ContentBlock::Text(_))),
        "image first, then path"
    );
}

#[tokio::test]
async fn video_returns_n_frames_and_path() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call(
            "request_video",
            serde_json::json!({"prompt": "Video of the fan spinning", "max_seconds": 10}),
        ),
    );
    let req = next_pending(&e.queue).await;
    assert_eq!(
        (req.kind, req.frames, req.max_seconds),
        (CaptureKind::Video, 6, Some(10))
    );
    let rec = capture(&e, &req);
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r));
    assert_eq!(images(&r).len(), 6);
    assert_eq!(
        texts(&r),
        vec![format!(
            "Video saved at {} (12.3 s). The images are 6 frames spread evenly across it.",
            rec.path.display()
        )]
    );
    assert_eq!(*e.media.frames_asked.lock().unwrap(), vec![6]);
}

#[tokio::test]
async fn photo_request_answered_with_video_says_so_and_spreads_frames() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "the desk"})),
    );
    let req = next_pending(&e.queue).await;
    let rec = CaptureRecord {
        kind: CaptureKind::Video,
        path: e.dir.path().join("clip.mov"),
        mime: "video/quicktime".into(),
        ..capture(&e, &req)
    };
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 6);
    assert_eq!(
        texts(&r),
        vec![format!(
            "You asked for a photo; the person sent a video instead. Video saved at {} (12.3 s). The images are 6 frames spread evenly across it.",
            rec.path.display()
        )]
    );
}

#[tokio::test]
async fn video_request_answered_with_file_says_so() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call("request_video", serde_json::json!({"prompt": "the fan"})),
    );
    let req = next_pending(&e.queue).await;
    let rec = CaptureRecord {
        kind: CaptureKind::File,
        path: e.dir.path().join("notes.pdf"),
        mime: "application/pdf".into(),
        bytes: 8,
        name: Some("notes.pdf".into()),
        ..capture(&e, &req)
    };
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r), "{r:?}");
    assert!(images(&r).is_empty());
    assert_eq!(
        texts(&r),
        vec![format!(
            "You asked for a video; the person sent a file instead. File saved at {} (application/pdf, 8 bytes)",
            rec.path.display()
        )]
    );
}

#[tokio::test]
async fn decline_text() {
    let e = start().await;
    let (client, _) = connect(&e).await;

    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "x"})),
    );
    let req = next_pending(&e.queue).await;
    e.queue
        .resolve(
            &req.id,
            Outcome::Declined {
                reason: Some("Not at my desk".into()),
            },
        )
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r));
    assert_eq!(
        texts(&r),
        vec!["The person declined: Not at my desk".to_string()]
    );

    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "y"})),
    );
    let req = next_pending(&e.queue).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    let r = task.await.unwrap();
    assert!(!is_error(&r));
    assert_eq!(
        texts(&r),
        vec!["The person declined without giving a reason.".to_string()]
    );
}

#[tokio::test]
async fn timeout_returns_request_id_then_wait_for_capture_gets_it() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let started = Instant::now();
    let task = spawn_call(
        &client,
        call(
            "request_video",
            serde_json::json!({"prompt": "x", "frames": 3, "timeout_seconds": 10}),
        ),
    );
    let req = next_pending(&e.queue).await;
    let r = task.await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(10));
    assert!(!is_error(&r));
    assert_eq!(
        texts(&r),
        vec![format!(
            "No capture yet; no phone is connected, so the request has not reached a phone yet. A QR code is showing on the {}: ask the person to scan it with their phone's camera, or to open SnapToCursor from their phone's Home Screen. The request stays open and appears as soon as the phone connects. To keep waiting, call wait_for_capture with request_id \"{}\".",
            snaptocursor::platform::Platform::current().computer(),
            req.id
        )]
    );
    assert_eq!(
        e.queue.pending(),
        vec![req.clone()],
        "request stays open on the phone"
    );

    // The capture lands between calls and is held until collected.
    let rec = capture(&e, &req);
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let r = client
        .peer()
        .call_tool(call(
            "wait_for_capture",
            serde_json::json!({"request_id": req.id}),
        ))
        .await
        .unwrap();
    assert!(!is_error(&r));
    assert_eq!(
        images(&r).len(),
        3,
        "uses the frames of the original request"
    );
    assert_eq!(
        texts(&r),
        vec![format!(
            "Video saved at {} (12.3 s). The images are 3 frames spread evenly across it.",
            rec.path.display()
        )]
    );
}

#[tokio::test]
async fn wait_for_unknown_request_is_error() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let r = client
        .peer()
        .call_tool(call(
            "wait_for_capture",
            serde_json::json!({"request_id": "nope1234"}),
        ))
        .await
        .unwrap();
    assert!(is_error(&r));
    assert_eq!(
        texts(&r),
        vec!["Unknown or expired request_id \"nope1234\".".to_string()]
    );
}

#[tokio::test]
async fn progress_sent_while_waiting() {
    let e = start().await;
    let (client, progress) = connect(&e).await;
    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "x"})),
    );
    let req = next_pending(&e.queue).await;
    tokio::time::sleep(PROGRESS_EVERY * 5 / 2).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    task.await.unwrap();
    let n = progress.load(Ordering::SeqCst);
    assert!(n >= 2, "got {n} progress notifications");
}

#[tokio::test]
async fn notifies_when_no_phone_connected() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call(
            "request_photo",
            serde_json::json!({"prompt": "Photo of the router"}),
        ),
    );
    let req = next_pending(&e.queue).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    task.await.unwrap();
    let task = spawn_call(
        &client,
        call(
            "request_video",
            serde_json::json!({"prompt": "Video of the fan"}),
        ),
    );
    let req = next_pending(&e.queue).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    task.await.unwrap();
    assert_eq!(
        *e.notifier.sent.lock().unwrap(),
        vec![
            (
                "An agent is asking for a photo".to_string(),
                "Photo of the router".to_string()
            ),
            (
                "An agent is asking for a video".to_string(),
                "Video of the fan".to_string()
            ),
        ]
    );
    assert_eq!(
        e.qr_shown.load(Ordering::SeqCst),
        2,
        "the QR code is shown for each ask"
    );
}

#[tokio::test]
async fn does_not_notify_when_connected() {
    let e = start().await;
    // A real phone page connection: the phone server's SSE stream on the shared presence.
    let phones = Arc::new(Phones::load_or_create(e.dir.path()).unwrap());
    let token = phones.secret();
    let store = Arc::new(Store::new(e.dir.path().join("captures")));
    let state = PhoneState::new(
        store,
        phones,
        e.queue.clone(),
        e.presence.clone(),
        support::delivery_deps(e.dir.path(), e.latest.clone()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let phone = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, phone_server::router(state))
            .await
            .unwrap()
    });
    let paired = PhoneClient::pair(&format!("http://{phone}"), &token).await;
    let _sse = paired.open_events().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !e.presence.connected() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "x"})),
    );
    let req = next_pending(&e.queue).await;
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    task.await.unwrap();
    assert!(e.notifier.sent.lock().unwrap().is_empty());
    assert_eq!(
        e.qr_shown.load(Ordering::SeqCst),
        0,
        "no QR code while a phone is connected"
    );
}

#[tokio::test]
async fn empty_prompt_is_error() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    for prompt in ["", "   \n\t "] {
        let r = client
            .peer()
            .call_tool(call("request_photo", serde_json::json!({"prompt": prompt})))
            .await
            .unwrap();
        assert!(is_error(&r));
        assert_eq!(
            texts(&r),
            vec!["prompt must describe what to capture.".to_string()]
        );
    }
    assert!(e.queue.pending().is_empty(), "no request is created");
    assert!(e.notifier.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn long_prompt_is_truncated_to_500_chars() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let long: String = "é".repeat(600);
    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": long})),
    );
    let req = next_pending(&e.queue).await;
    assert_eq!(req.prompt, "é".repeat(500));
    e.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn frames_clamped_to_12() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    for (asked, expected) in [(500, 12), (0, 1)] {
        let task = spawn_call(
            &client,
            call(
                "request_video",
                serde_json::json!({"prompt": "x", "frames": asked}),
            ),
        );
        let req = next_pending(&e.queue).await;
        assert_eq!(req.frames, expected);
        let rec = capture(&e, &req);
        e.queue.resolve(&req.id, Outcome::Captured(rec)).unwrap();
        let r = task.await.unwrap();
        assert_eq!(images(&r).len(), expected as usize);
    }
    assert_eq!(*e.media.frames_asked.lock().unwrap(), vec![12, 1]);
}

#[tokio::test]
async fn timeout_clamped_to_10() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    // Unclamped, a 0 s wait would return "still open" at once; clamped to 10 s it
    // is still waiting when the photo arrives a second later.
    let task = spawn_call(
        &client,
        call(
            "request_photo",
            serde_json::json!({"prompt": "x", "timeout_seconds": 0}),
        ),
    );
    let req = next_pending(&e.queue).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!task.is_finished(), "a 0 s timeout must clamp up to 10 s");
    e.queue
        .resolve(&req.id, Outcome::Captured(capture(&e, &req)))
        .unwrap();
    let r = task.await.unwrap();
    assert_eq!(images(&r).len(), 1);
}

async fn post_with_origin(base: &str, origin: Option<&str>) -> reqwest::StatusCode {
    let body = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}
    });
    let mut req = reqwest::Client::new()
        .post(format!("{base}/mcp"))
        .header("Accept", "application/json, text/event-stream")
        .json(&body);
    if let Some(o) = origin {
        req = req.header("Origin", o);
    }
    req.send().await.unwrap().status()
}

#[tokio::test]
async fn foreign_origin_is_403() {
    let e = start().await;
    let port = e.base.rsplit(':').next().unwrap().to_string();
    for bad in [
        "http://evil.example".to_string(),
        "null".to_string(),
        format!("https://127.0.0.1:{port}"),
        format!("http://127.0.0.1:{}", port.parse::<u16>().unwrap() + 1),
        format!("http://localhost.evil.example:{port}"),
    ] {
        assert_eq!(
            post_with_origin(&e.base, Some(&bad)).await,
            reqwest::StatusCode::FORBIDDEN,
            "{bad}"
        );
    }
    for good in [
        None,
        Some(format!("http://127.0.0.1:{port}")),
        Some(format!("http://localhost:{port}")),
    ] {
        assert_eq!(
            post_with_origin(&e.base, good.as_deref()).await,
            reqwest::StatusCode::OK,
            "{good:?}"
        );
    }
}

/// The address this machine uses on the LAN, if it has one.
fn lan_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?; // TEST-NET-1; UDP connect sends nothing
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[tokio::test]
async fn server_not_reachable_on_lan_ip() {
    let Some(lan) = lan_ip() else {
        eprintln!("no LAN address on this machine; nothing to check");
        return;
    };
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let queue = Queue::new();
    let presence = Arc::new(Presence::default());
    let d = deps(
        &queue,
        &presence,
        &Arc::new(FakeMedia::default()),
        &Arc::new(FakeNotifier::default()),
        &Arc::new(LatestCapture::default()),
    );
    let addr = mcp_server::local_addr(port);
    assert!(addr.ip().is_loopback());
    tokio::spawn(async move { mcp_server::serve(addr, d).await.unwrap() });
    tokio::time::timeout(Duration::from_secs(5), async {
        while tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("server should listen on loopback");
    let lan_connect = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect((lan, port)),
    )
    .await;
    assert!(
        !matches!(lan_connect, Ok(Ok(_))),
        "reachable on {lan}:{port}"
    );
}

/// After the agent's call ends early, the capture must stay in the queue for
/// `wait_for_capture`; an orphaned call must not collect and drop it.
/// `settle` is how long the server may take to see the call end.
async fn assert_capture_still_collectable(e: &Env, req: &PendingRequest, settle: Duration) {
    tokio::time::sleep(settle).await;
    assert_eq!(
        e.queue.pending(),
        vec![req.clone()],
        "request outlives the call"
    );
    let rec = capture(e, req);
    e.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (client, _) = connect(e).await;
    let r = client
        .peer()
        .call_tool(call(
            "wait_for_capture",
            serde_json::json!({"request_id": req.id}),
        ))
        .await
        .unwrap();
    assert!(!is_error(&r), "got {:?}", texts(&r));
    assert_eq!(images(&r).len(), 1);
    assert_eq!(
        texts(&r),
        vec![format!("Photo saved at {}", rec.path.display())]
    );
}

#[tokio::test]
async fn cancelled_call_leaves_capture_for_wait_for_capture() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let handle = client
        .peer()
        .send_cancellable_request(
            ClientRequest::CallToolRequest(Request::new(call(
                "request_photo",
                serde_json::json!({"prompt": "x"}),
            ))),
            PeerRequestOptions::no_options(),
        )
        .await
        .unwrap();
    let req = next_pending(&e.queue).await;
    handle.cancel(None).await.unwrap();
    assert_capture_still_collectable(&e, &req, Duration::from_millis(500)).await;
}

#[tokio::test]
async fn closed_session_leaves_capture_for_wait_for_capture() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let peer = client.peer().clone();
    // The call fails once the session closes; only the server side matters here.
    let _task = tokio::spawn(async move {
        peer.call_tool(call("request_photo", serde_json::json!({"prompt": "x"})))
            .await
    });
    let req = next_pending(&e.queue).await;
    client.cancel().await.unwrap();
    // rmcp lets in-flight handlers finish for up to 5 s after a session closes,
    // then cancels them.
    assert_capture_still_collectable(&e, &req, Duration::from_secs(6)).await;
}

/// An owner capture backed by a real fixture file, as `free_capture` would record it.
fn owner_capture(e: &Env, kind: CaptureKind, age: chrono::Duration) -> CaptureRecord {
    let (src, name, mime) = match kind {
        CaptureKind::Photo => ("sample.jpg", "owner.jpg", "image/jpeg"),
        CaptureKind::Video => ("sample.mov", "owner.mov", "video/quicktime"),
        CaptureKind::File => ("", "notes.txt", "text/plain"),
        CaptureKind::Screenshot => ("", "shot.png", "image/png"),
        CaptureKind::Recording => unreachable!("recordings are not made by this helper"),
    };
    let path = e.dir.path().join(name);
    let bytes = if kind == CaptureKind::Screenshot {
        image::DynamicImage::new_rgb8(8, 6)
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        std::fs::metadata(&path).unwrap().len()
    } else if kind == CaptureKind::File {
        let body = b"meeting notes\n";
        std::fs::write(&path, body).unwrap();
        body.len() as u64
    } else {
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(src),
            &path,
        )
        .unwrap();
        1
    };
    CaptureRecord {
        request_id: None,
        kind,
        path,
        mime: mime.into(),
        bytes,
        captured_at: chrono::Utc::now() - age,
        prompt: None,
        origin: snaptocursor::store::Origin::Owner,
        name: (kind == CaptureKind::File).then(|| "notes.txt".into()),
        media: None,
    }
}

async fn call_latest(e: &Env, args: serde_json::Value) -> CallToolResult {
    let (client, _) = connect(e).await;
    client
        .peer()
        .call_tool(call("get_latest_capture", args))
        .await
        .unwrap()
}

#[tokio::test]
async fn latest_returns_newest_owner_photo() {
    let e = start().await;
    e.latest.set(owner_capture(
        &e,
        CaptureKind::Photo,
        chrono::Duration::seconds(30),
    ));
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 1);
    assert!(
        texts(&r).iter().any(|t| t.contains("Photo saved at")),
        "{:?}",
        texts(&r)
    );
}

#[tokio::test]
async fn latest_screenshot_is_returned_as_an_image() {
    let e = start().await;
    e.latest.set(owner_capture(
        &e,
        CaptureKind::Screenshot,
        chrono::Duration::seconds(30),
    ));
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 1);
    assert!(
        texts(&r)
            .iter()
            .any(|t| t.starts_with("Screenshot saved at")),
        "{:?}",
        texts(&r)
    );
}

#[tokio::test]
async fn latest_returns_owner_video_frames() {
    let e = start().await;
    e.latest.set(owner_capture(
        &e,
        CaptureKind::Video,
        chrono::Duration::seconds(30),
    ));
    let r = call_latest(&e, serde_json::json!({})).await;
    assert_eq!(images(&r).len(), 6);
    assert!(
        texts(&r).iter().any(|t| t.contains("Video saved at")),
        "{:?}",
        texts(&r)
    );
}

#[tokio::test]
async fn latest_file_capture_is_path_only() {
    let e = start().await;
    let rec = owner_capture(&e, CaptureKind::File, chrono::Duration::seconds(30));
    let want = format!(
        "File saved at {} (text/plain, {} bytes)",
        rec.path.display(),
        rec.bytes
    );
    e.latest.set(rec);
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(r.content.len(), 1, "{r:?}");
    assert_eq!(texts(&r), vec![want]);
    assert!(images(&r).is_empty());
}

#[tokio::test]
async fn latest_ignores_agent_captures() {
    let e = start().await;
    // The real phone server, sharing the MCP server's LatestCapture.
    let phones = Arc::new(Phones::load_or_create(e.dir.path()).unwrap());
    let token = phones.secret();
    let state = PhoneState::new(
        Arc::new(Store::new(e.dir.path().join("captures"))),
        phones,
        e.queue.clone(),
        e.presence.clone(),
        support::delivery_deps(e.dir.path(), e.latest.clone()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let phone = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, phone_server::router(state))
            .await
            .unwrap()
    });
    let (client, _) = connect(&e).await;
    let task = spawn_call(
        &client,
        call("request_photo", serde_json::json!({"prompt": "x"})),
    );
    let req = next_pending(&e.queue).await;
    let paired = PhoneClient::pair(&format!("http://{phone}"), &token).await;
    let res = paired
        .upload("a.jpg", "image/jpeg", b"photo bytes", Some(&req.id))
        .await;
    assert_eq!(res.status, 201);
    let answered = task.await.unwrap();
    assert_eq!(images(&answered).len(), 1);

    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert!(images(&r).is_empty());
    assert_eq!(
        texts(&r),
        vec!["No photo, video or file from the phone, and no screenshot or screen recording, in the last 15 minutes."]
    );
}

#[tokio::test]
async fn latest_none_text() {
    let e = start().await;
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r));
    assert_eq!(
        texts(&r),
        vec!["No photo, video or file from the phone, and no screenshot or screen recording, in the last 15 minutes."]
    );
}

#[tokio::test]
async fn latest_respects_max_age() {
    let e = start().await;
    e.latest.set(owner_capture(
        &e,
        CaptureKind::Photo,
        chrono::Duration::minutes(20),
    ));
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(images(&r).is_empty());
    let r = call_latest(&e, serde_json::json!({"max_age_minutes": 30})).await;
    assert_eq!(images(&r).len(), 1);
}

#[tokio::test]
async fn latest_clamps_age() {
    let e = start().await;
    for (asked, shown) in [(0, 1), (-5, 1), (5000, 1440)] {
        let r = call_latest(&e, serde_json::json!({"max_age_minutes": asked})).await;
        assert_eq!(
            texts(&r),
            vec![format!(
                "No photo, video or file from the phone, and no screenshot or screen recording, in the last {shown} minutes."
            )]
        );
    }
}

#[tokio::test]
async fn tools_list_includes_latest() {
    let e = start().await;
    let (client, _) = connect(&e).await;
    let mut names: Vec<String> = client
        .peer()
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "get_latest_capture",
            "get_recording_frames",
            "request_photo",
            "request_video",
            "wait_for_capture"
        ]
    );
}

#[tokio::test]
async fn free_capture_through_phone_server_is_the_latest() {
    let e = start().await;
    // Save to folder, which defaults to a temp Downloads: no paste, no keystrokes.
    let downloads = e.dir.path().join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let settings =
        snaptocursor::delivery::DeliverySettings::load(&e.dir.path().join("delivery.json"));
    settings
        .set_mode(snaptocursor::delivery::DeliveryMode::Folder)
        .unwrap();
    let deps = phone_server::DeliveryDeps {
        delivery: settings,
        deliverer: Arc::new(support::NoopDelivery),
        latest: e.latest.clone(),
        media: e.media.clone(),
        downloads_dir: Some(downloads),
    };
    let phones = Arc::new(Phones::load_or_create(e.dir.path()).unwrap());
    let token = phones.secret();
    let state = PhoneState::new(
        Arc::new(Store::new(e.dir.path().join("captures"))),
        phones,
        e.queue.clone(),
        e.presence.clone(),
        deps,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let phone = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, phone_server::router(state))
            .await
            .unwrap()
    });
    let paired = PhoneClient::pair(&format!("http://{phone}"), &token).await;
    let res = paired
        .upload("IMG_0001.JPG", "image/jpeg", b"photo bytes", None)
        .await;
    assert_eq!(res.status, 200);
    let body = res.json();
    // Paste at cursor off: saved and copied.
    assert_eq!(body["delivery"]["result"], "copied", "{body}");
    assert_eq!(body["delivery"]["folder"], "Downloads", "{body}");

    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 1);
    assert!(
        texts(&r).iter().any(|t| t.contains("Photo saved at")),
        "{:?}",
        texts(&r)
    );
}

// ---- screen recordings ----

use snaptocursor::recording::model::{
    Audio, Click, Export, Format, Media, Motion, Source, Trim,
};

/// A recording folder in the test dir with a record, a contact sheet and a take; set as latest.
fn recording_in(e: &Env, export: Export) -> PathBuf {
    let store = Store::new(e.dir.path().to_path_buf());
    let (_, dir) = store.new_recording_dir().unwrap();
    std::fs::write(dir.join("take.mov"), b"mov").unwrap();
    std::fs::write(dir.join("video.mp4"), b"mp4").unwrap();
    std::fs::write(dir.join("contact.jpg"), b"jpg").unwrap();
    let rec = CaptureRecord {
        request_id: None,
        kind: CaptureKind::Recording,
        path: dir.join("video.mp4"),
        mime: "video/mp4".into(),
        bytes: 3,
        captured_at: chrono::Utc::now(),
        prompt: None,
        origin: snaptocursor::store::Origin::Owner,
        name: None,
        media: Some(Media {
            source: Source::Display { id: 1 },
            duration_ms: 20_000,
            width: 1120,
            height: 840,
            fps: 30,
            audio: Audio::None,
            mic_stopped_ms: None,
            mic_started_ms: None,
            computer_started_ms: None,
            format: Format::Mp4,
            trim: Trim {
                start_ms: 1_000,
                end_ms: 16_500,
            },
            export,
            clicks: vec![
                Click { t_ms: 500, x: 1, y: 1 },
                Click { t_ms: 7_400, x: 640, y: 300 },
            ],
            motion: vec![Motion {
                start_ms: 2_000,
                end_ms: 3_000,
                rect: (10, 20, 300, 200),
            }],
            clicks_unseen: false,
            muted: Default::default(),
            opened_from: None,
            scratch: false,
            skipped_editor: false,
        }),
    };
    store.write_recording_record(&dir, &rec).unwrap();
    e.latest.set(rec);
    dir
}

async fn call_frames(e: &Env, args: serde_json::Value) -> CallToolResult {
    let (client, _) = connect(e).await;
    client
        .peer()
        .call_tool(call("get_recording_frames", args))
        .await
        .unwrap()
}

#[tokio::test]
async fn latest_recording_overview_text_and_one_image() {
    let e = start().await;
    let dir = recording_in(&e, Export::Ready);
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 1);
    let t = texts(&r).join("\n");
    let video = dir.join("video.mp4");
    let take = dir.join("take.mov");
    let want = format!(
        "Screen recording saved at {} (15.5 s, 1120 \u{d7} 840, 30 fps, audio: none). Untrimmed take: {}. The image is a contact sheet of the kept range. Times count from the start of the kept range; x, y are recording pixels. The sheet shows the first frame, the frames just before and after each motion range, and the screen as the recording ends.\nClicks:\n0:06.4 click at (640, 300)\nMotion:\n0:01.0\u{2013}0:02.0 motion in (10, 20, 300\u{d7}200)\nIf the sheet already shows what changed, you don't need frames. If not, call get_recording_frames once, on about 0.5 s around one motion time, with `crop` set to its box plus a margin; its images are scaled down, so crop to read detail.",
        video.display(),
        take.display()
    );
    assert_eq!(t, want);
}

#[tokio::test]
async fn muted_recording_answer_leaves_out_the_untrimmed_take() {
    let e = start().await;
    let dir = recording_in(&e, Export::Ready);
    let store = Store::new(e.dir.path().to_path_buf());
    let mut rec = Store::read_recording_record(&dir).unwrap();
    let m = rec.media.as_mut().unwrap();
    m.audio = Audio::Both;
    m.muted = snaptocursor::recording::model::Muted {
        mic: false,
        computer: true,
    };
    store.write_recording_record(&dir, &rec).unwrap();
    e.latest.set(rec);
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(!is_error(&r), "{r:?}");
    let t = texts(&r).join("\n");
    assert!(!t.contains("Untrimmed take"), "{t}");
    assert!(!t.contains("take.mov"), "{t}");
    assert!(
        t.contains("audio: microphone; computer audio muted after recording). The image is"),
        "{t}"
    );
}

#[tokio::test]
async fn pending_and_failed_texts() {
    let e = start().await;
    recording_in(&e, Export::Pending);
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(images(&r).is_empty());
    assert_eq!(
        texts(&r),
        ["The screen recording is still being saved; try again in a few seconds."]
    );
    let dir = recording_in(
        &e,
        Export::Failed {
            reason: "disk full".into(),
        },
    );
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(images(&r).is_empty());
    assert_eq!(
        texts(&r),
        [format!(
            "The screen recording could not be saved: disk full. Its take is at {}.",
            dir.join("take.mov").display()
        )]
    );
}

#[tokio::test]
async fn muted_failed_recording_names_no_take() {
    let e = start().await;
    let dir = recording_in(
        &e,
        Export::Failed {
            reason: "disk full".into(),
        },
    );
    let store = Store::new(e.dir.path().to_path_buf());
    let mut rec = Store::read_recording_record(&dir).unwrap();
    let m = rec.media.as_mut().unwrap();
    m.audio = Audio::Both;
    m.muted = snaptocursor::recording::model::Muted {
        mic: true,
        computer: false,
    };
    store.write_recording_record(&dir, &rec).unwrap();
    e.latest.set(rec);
    let r = call_latest(&e, serde_json::json!({})).await;
    assert!(images(&r).is_empty());
    assert_eq!(
        texts(&r),
        ["The screen recording could not be saved: disk full."]
    );
    // The frames tool says the same, without the take's path ("Its take is at ...").
    let frames = call_frames(&e, serde_json::json!({"from": "0:01.0", "to": "0:02.0"})).await;
    assert_eq!(
        texts(&frames),
        ["The screen recording could not be saved: disk full."]
    );
}

/// Rewrites the latest recording's record with `f` applied.
fn edit_recording(e: &Env, dir: &std::path::Path, f: impl FnOnce(&mut Media)) {
    let store = Store::new(e.dir.path().to_path_buf());
    let mut rec = Store::read_recording_record(dir).unwrap();
    f(rec.media.as_mut().unwrap());
    store.write_recording_record(dir, &rec).unwrap();
    e.latest.set(rec);
}

/// With more motion ranges than the sheet has room for, the overview says which ones it shows.
#[tokio::test]
async fn overview_says_what_the_sheet_covers_for_many_ranges() {
    let e = start().await;
    let dir = recording_in(&e, Export::Ready);
    edit_recording(&e, &dir, |m| {
        m.motion = (0..5)
            .map(|i| Motion {
                start_ms: 2_000 + i * 2_000,
                end_ms: 2_500 + i * 2_000,
                rect: (10, 20, 30, 40),
            })
            .collect();
    });
    let t = texts(&call_latest(&e, serde_json::json!({})).await).join("\n");
    assert!(
        t.contains("The sheet shows the first frame, the screen as the recording ends, and the frame just after each of the 5 biggest of the 5 motion ranges (by area \u{d7} time), with the frame just before for the biggest 1."),
        "{t}"
    );
    assert!(!t.contains("before and after each motion range"), "{t}");
    assert!(!t.contains("you don't need frames"), "{t}");
    assert!(t.contains("If what you need is in a range the sheet leaves out"), "{t}");
    // No motion: no claim about ranges.
    edit_recording(&e, &dir, |m| m.motion.clear());
    let t = texts(&call_latest(&e, serde_json::json!({})).await).join("\n");
    assert!(
        t.contains("The sheet shows the first frame, frames spread over the kept range, and the screen as the recording ends."),
        "{t}"
    );
}

/// A mic lost mid-recording: the overview says when, in kept-range time.
#[tokio::test]
async fn overview_says_when_the_mic_stopped() {
    let e = start().await;
    let dir = recording_in(&e, Export::Ready);
    edit_recording(&e, &dir, |m| {
        m.audio = Audio::Mic;
        m.mic_stopped_ms = Some(4_200);
    });
    let t = texts(&call_latest(&e, serde_json::json!({})).await).join("\n");
    assert!(t.contains("audio: microphone until 0:03.2)"), "{t}");
    // Lost before the kept range: none of it has the mic.
    edit_recording(&e, &dir, |m| m.mic_stopped_ms = Some(500));
    let t = texts(&call_latest(&e, serde_json::json!({})).await).join("\n");
    assert!(t.contains("audio: none)"), "{t}");
}

#[tokio::test]
async fn frames_tool_says_when_to_was_past_the_end() {
    let e = start().await;
    recording_in(&e, Export::Ready);
    let r = call_frames(&e, serde_json::json!({"from": "0:15.0", "to": "0:20.0"})).await;
    assert!(!is_error(&r), "{r:?}");
    let t = texts(&r).join("\n");
    assert!(
        t.contains("to was past the end of the kept range, so frames stop at 0:15.5."),
        "{t}"
    );
    let r = call_frames(&e, serde_json::json!({"from": "0:01.0", "to": "0:02.0"})).await;
    assert!(!texts(&r).join("\n").contains("past the end"));
}

#[tokio::test]
async fn frames_tool_returns_requested_times_and_crop() {
    let e = start().await;
    recording_in(&e, Export::Ready);
    let r = call_frames(
        &e,
        serde_json::json!({"from": "0:06.0", "to": "6.5", "fps": 4, "crop": [100, 50, 200, 100]}),
    )
    .await;
    assert!(!is_error(&r), "{r:?}");
    // 0.5 s at 4 fps: two frames, in take time (kept time + 1.0 s trim start).
    assert_eq!(e.media.times_asked.lock().unwrap().clone(), vec![vec![7.0, 7.25]]);
    let imgs = images(&r);
    assert_eq!(imgs.len(), 2);
    assert_eq!(imgs[0].dimensions(), (200, 100));
    let t = texts(&r).join("\n");
    assert!(t.contains("1. 0:06.0") && t.contains("2. 0:06.2"), "{t}");
    assert!(!t.contains("Thinned"), "{t}");
}

#[tokio::test]
async fn frames_tool_says_when_thinned() {
    let e = start().await;
    recording_in(&e, Export::Ready);
    let r = call_frames(
        &e,
        serde_json::json!({"from": "0:00.0", "to": "0:10.0", "fps": 30, "max": 20}),
    )
    .await;
    assert!(!is_error(&r), "{r:?}");
    assert_eq!(images(&r).len(), 20);
    assert!(
        texts(&r).join("\n").contains(
            "Thinned to 20 frames; narrow the range or lower fps for every frame."
        ),
        "{:?}",
        texts(&r)
    );
    // Twenty 1120x840 frames are past the per-call pixel budget, so they come back smaller.
    assert!(images(&r)[0].dimensions().0 < 1120);
    assert!(
        texts(&r).join("\n").contains("% of recording pixels; crop to see detail."),
        "{:?}",
        texts(&r)
    );
}

#[tokio::test]
async fn frames_tool_reports_bad_crop_and_no_recording() {
    let e = start().await;
    let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1"})).await;
    assert!(is_error(&r));
    recording_in(&e, Export::Ready);
    let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1", "crop": [5000, 0, 10, 10]})).await;
    assert!(is_error(&r));
    assert!(texts(&r).join("").contains("1120\u{d7}840"), "{:?}", texts(&r));
}

#[tokio::test]
async fn frames_tool_not_ready_texts() {
    let e = start().await;
    recording_in(&e, Export::Pending);
    let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1"})).await;
    assert!(is_error(&r) && images(&r).is_empty());
    assert_eq!(
        texts(&r),
        ["The screen recording is still being saved; try again in a few seconds."]
    );
    let dir = recording_in(&e, Export::Failed { reason: "disk full".into() });
    let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1"})).await;
    assert!(is_error(&r));
    assert_eq!(
        texts(&r),
        [format!(
            "The screen recording could not be saved: disk full. Its take is at {}.",
            dir.join("take.mov").display()
        )]
    );
}

#[tokio::test]
async fn frames_tool_id_lookup_is_confined_to_the_captures_dir() {
    // A server with captures_dir set; the latest is empty, so only the disk lookup can answer.
    let mut e = start().await;
    let dir = recording_in(&e, Export::Ready);
    let id = dir.file_name().unwrap().to_string_lossy().trim_start_matches("rec_").to_string();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut d = deps(
        &e.queue,
        &e.presence,
        &e.media,
        &e.notifier,
        &Arc::new(LatestCapture::default()),
    );
    d.captures_dir = Some(e.dir.path().to_path_buf());
    tokio::spawn(async move { mcp_server::serve_on(listener, d).await.unwrap() });
    e.base = format!("http://{addr}");

    for ok in [id.clone(), format!("rec_{id}")] {
        let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1", "id": ok})).await;
        assert!(!is_error(&r), "{r:?}");
        assert!(!images(&r).is_empty());
    }
    // A second recording a hostile id could reach by walking out of and back into the dir.
    let hostile = [
        format!("{id}/../../{}", e.dir.path().file_name().unwrap().to_string_lossy()),
        format!("{id}/../{id}"),
        // These two would reach the real recording if the id weren't checked.
        format!("x/../rec_{id}"),
        format!("{id}/../rec_{id}"),
        "x/../../y".to_string(),
        "../x".to_string(),
        "/abs".to_string(),
        "rec_rec_".to_string() + &id,
        "".to_string(),
    ];
    // rec_x exists, so rec_x/../rec_<id> resolves.
    std::fs::create_dir_all(e.dir.path().join("rec_x")).unwrap();
    for bad in hostile {
        let r = call_frames(&e, serde_json::json!({"from": "0", "to": "1", "id": bad})).await;
        assert!(is_error(&r), "{bad:?} was accepted: {r:?}");
        assert!(images(&r).is_empty());
    }
}
