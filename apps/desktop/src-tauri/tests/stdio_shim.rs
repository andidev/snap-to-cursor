//! The `--mcp-stdio` shim: the built binary (and, where a launcher must be
//! observed, the shim in-process) driven by an rmcp stdio client, proxying to
//! an in-process MCP server with a fake media backend and notifier.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::DynamicImage;
use rmcp::model::{
    CallToolRequestParams, ClientRequest, ContentBlock, ProgressNotificationParam, ProgressToken,
    Request, ServerResult, Tool,
};
use rmcp::service::{NotificationContext, PeerRequestOptions, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{ClientHandler, RoleClient, ServiceExt};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use snaptocursor::mcp_server::{self, McpDeps};
use snaptocursor::media::MediaBackend;
use snaptocursor::notify::Notifier;
use snaptocursor::phone_server::Presence;
use snaptocursor::queue::{Outcome, PendingRequest, Queue};
use snaptocursor::stdio_shim;
use snaptocursor::store::{CaptureKind, CaptureRecord};

const NOT_RUNNING: &str = "SnapToCursor isn't running. Open it from Applications, then try again.";
const PROGRESS_EVERY: Duration = Duration::from_secs(1);
/// Upper bound for any single step that talks to the shim, so a broken shim
/// fails the test instead of hanging it.
const STEP: Duration = Duration::from_secs(20);

async fn bounded<T>(what: &str, fut: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(STEP, fut)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

struct FakeMedia;

impl MediaBackend for FakeMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Ok(DynamicImage::new_rgb8(400, 300))
    }
    fn video_frames(&self, _path: &Path, n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Ok((0..n).map(|_| DynamicImage::new_rgb8(192, 108)).collect())
    }
    fn frames_between(&self, _path: &Path, _times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<DynamicImage>>> {
        anyhow::bail!("no frames")
    }
    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        Ok(3.0)
    }
}

struct FakeNotifier;

impl Notifier for FakeNotifier {
    fn notify(&self, _title: &str, _body: &str) {}
}

/// Records the progress tokens of the notifications it receives.
#[derive(Clone, Default)]
struct Client {
    progress: Arc<Mutex<Vec<ProgressToken>>>,
}

impl ClientHandler for Client {
    async fn on_progress(
        &self,
        params: ProgressNotificationParam,
        _cx: NotificationContext<RoleClient>,
    ) {
        self.progress.lock().unwrap().push(params.progress_token);
    }
}

struct Server {
    url: String,
    queue: Arc<Queue>,
    dir: tempfile::TempDir,
}

async fn start_server_on(listener: tokio::net::TcpListener) -> Server {
    let queue = Queue::new();
    let mut deps = McpDeps::new(
        queue.clone(),
        Arc::new(FakeMedia),
        Arc::new(Presence::default()),
        Arc::new(FakeNotifier),
        Default::default(),
    );
    deps.progress_every = PROGRESS_EVERY;
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move { mcp_server::serve_on(listener, deps).await.unwrap() });
    Server {
        url,
        queue,
        dir: tempfile::tempdir().unwrap(),
    }
}

async fn start_server() -> Server {
    start_server_on(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()).await
}

/// A loopback port held for one test, so no other test's server can be given it. Until
/// `start_server_at` serves on it, every connection is closed at once: no MCP server answers
/// there, as when the app isn't running. (A port that is merely picked and let go can be
/// handed to a test running in parallel, whose server then gets this test's requests.)
struct Reserved {
    port: u16,
    listener: Arc<tokio::net::TcpListener>,
    closer: tokio::task::JoinHandle<()>,
}

async fn reserve_port() -> Reserved {
    let listener = Arc::new(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap());
    let port = listener.local_addr().unwrap().port();
    let l = listener.clone();
    let closer = tokio::spawn(async move {
        loop {
            if let Ok((conn, _)) = l.accept().await {
                drop(conn);
            }
        }
    });
    Reserved { port, listener, closer }
}

impl Reserved {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }
}

/// A loopback URL with no MCP server, for as long as the returned port is kept.
async fn dead_url() -> (String, Reserved) {
    let r = reserve_port().await;
    (r.url(), r)
}

/// Starts the server on a port reserved earlier.
async fn start_server_at(reserved: Reserved) -> Server {
    reserved.closer.abort();
    let _ = reserved.closer.await;
    let listener = Arc::try_unwrap(reserved.listener).expect("only the server holds the port now");
    start_server_on(listener).await
}

fn shim_command(url: &str) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_snaptocursor"));
    cmd.arg("--mcp-stdio")
        .env("SNAPTOCURSOR_MCP_URL", url)
        .env("SNAPTOCURSOR_NO_LAUNCH", "1")
        .kill_on_drop(true);
    cmd
}

/// Spawns the built binary in `--mcp-stdio` mode and connects a stdio client to it.
async fn spawn_shim(url: &str) -> (RunningService<RoleClient, Client>, Client) {
    let (transport, _) = TokioChildProcess::builder(shim_command(url))
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let handler = Client::default();
    (
        bounded("initialize via the shim", handler.clone().serve(transport))
            .await
            .unwrap(),
        handler,
    )
}

async fn connect_direct(s: &Server) -> RunningService<RoleClient, Client> {
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(s.url.clone()),
    );
    bounded("connect to the server", Client::default().serve(transport))
        .await
        .unwrap()
}

fn call(name: &'static str, args: serde_json::Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name).with_arguments(serde_json::from_value(args).unwrap())
}

fn call_request(name: &'static str, args: serde_json::Value) -> ClientRequest {
    ClientRequest::CallToolRequest(Request::new(call(name, args)))
}

async fn next_pending(queue: &Queue) -> PendingRequest {
    tokio::time::timeout(Duration::from_secs(10), async {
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

fn photo(s: &Server, req: &PendingRequest) -> CaptureRecord {
    CaptureRecord {
        request_id: Some(req.id.clone()),
        kind: CaptureKind::Photo,
        path: s.dir.path().join("photo.jpg"),
        mime: "image/jpeg".into(),
        bytes: 1,
        captured_at: chrono::Utc::now(),
        prompt: Some(req.prompt.clone()),
        origin: snaptocursor::store::Origin::Agent,
        name: None,
        media: None,
    }
}

fn texts(content: &[ContentBlock]) -> Vec<String> {
    content
        .iter()
        .filter_map(|c| match c {
            ContentBlock::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

fn image_count(content: &[ContentBlock]) -> usize {
    content
        .iter()
        .filter(|c| matches!(c, ContentBlock::Image(_)))
        .count()
}

fn by_name(mut tools: Vec<Tool>) -> Vec<Tool> {
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

#[tokio::test]
async fn proxies_tools_list() {
    let s = start_server().await;
    let (shim, _) = spawn_shim(&s.url).await;
    let tools = by_name(
        bounded("tools/list via the shim", shim.peer().list_all_tools())
            .await
            .unwrap(),
    );
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    assert_eq!(
        names,
        vec![
            "get_latest_capture",
            "get_recording_frames",
            "request_photo",
            "request_video",
            "wait_for_capture"
        ]
    );
    let direct = by_name(
        bounded(
            "tools/list direct",
            connect_direct(&s).await.peer().list_all_tools(),
        )
        .await
        .unwrap(),
    );
    assert_eq!(
        tools, direct,
        "same descriptions and schemas as the app's server"
    );
}

#[tokio::test]
async fn proxies_call_and_progress() {
    let s = start_server().await;
    let (shim, handler) = spawn_shim(&s.url).await;
    let handle = shim
        .peer()
        .send_cancellable_request(
            call_request(
                "request_photo",
                serde_json::json!({"prompt": "Photo of the desk"}),
            ),
            PeerRequestOptions::no_options(),
        )
        .await
        .unwrap();
    let own_token = handle.progress_token.clone();
    let req = next_pending(&s.queue).await;
    assert_eq!(req.prompt, "Photo of the desk");
    tokio::time::sleep(PROGRESS_EVERY * 5 / 2).await;
    let rec = photo(&s, &req);
    s.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    let ServerResult::CallToolResult(r) =
        bounded("request_photo via the shim", handle.await_response())
            .await
            .unwrap()
    else {
        panic!("expected a tool result");
    };
    assert_ne!(r.is_error, Some(true));
    assert_eq!(image_count(&r.content), 1);
    assert_eq!(
        texts(&r.content),
        vec![format!("Photo saved at {}", rec.path.display())]
    );
    let progress = handler.progress.lock().unwrap().clone();
    assert!(
        progress.len() >= 2,
        "got {} progress notifications",
        progress.len()
    );
    assert!(
        progress.iter().all(|t| *t == own_token),
        "keyed to the caller's token: {progress:?} vs {own_token:?}"
    );
}

#[tokio::test]
async fn proxies_cancellation() {
    let s = start_server().await;
    let (shim, _) = spawn_shim(&s.url).await;
    let handle = shim
        .peer()
        .send_cancellable_request(
            call_request("request_photo", serde_json::json!({"prompt": "x"})),
            PeerRequestOptions::no_options(),
        )
        .await
        .unwrap();
    let req = next_pending(&s.queue).await;
    bounded("cancel via the shim", handle.cancel(None))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        s.queue.pending(),
        vec![req.clone()],
        "request outlives the call"
    );
    let rec = photo(&s, &req);
    s.queue
        .resolve(&req.id, Outcome::Captured(rec.clone()))
        .unwrap();
    // If the upstream call were still waiting it would collect the capture now.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let direct = connect_direct(&s).await;
    let r = bounded(
        "wait_for_capture direct",
        direct.peer().call_tool(call(
            "wait_for_capture",
            serde_json::json!({"request_id": req.id}),
        )),
    )
    .await
    .unwrap();
    assert_ne!(r.is_error, Some(true), "got {:?}", texts(&r.content));
    assert_eq!(
        texts(&r.content),
        vec![format!("Photo saved at {}", rec.path.display())]
    );
}

#[tokio::test]
async fn not_running_returns_message() {
    let (url, _port) = dead_url().await;
    let (shim, _) = spawn_shim(&url).await;
    let tools = by_name(
        bounded("tools/list via the shim", shim.peer().list_all_tools())
            .await
            .unwrap(),
    );
    let s = start_server().await; // only to compare the tool definitions
    let direct = by_name(
        bounded(
            "tools/list direct",
            connect_direct(&s).await.peer().list_all_tools(),
        )
        .await
        .unwrap(),
    );
    assert_eq!(tools, direct, "same tools when the app isn't running");
    for (name, args) in [
        ("request_photo", serde_json::json!({"prompt": "x"})),
        ("request_video", serde_json::json!({"prompt": "x"})),
        ("wait_for_capture", serde_json::json!({"request_id": "abc"})),
    ] {
        let r = bounded(name, shim.peer().call_tool(call(name, args)))
            .await
            .unwrap();
        assert_eq!(texts(&r.content), vec![NOT_RUNNING.to_string()], "{name}");
    }
}

#[tokio::test]
async fn stdout_is_only_json_rpc() {
    let (url, _port) = dead_url().await;
    let mut child = shim_command(&url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    for msg in [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "request_photo", "arguments": {"prompt": "x"}}}),
    ] {
        stdin
            .write_all(format!("{msg}\n").as_bytes())
            .await
            .unwrap();
    }
    stdin.flush().await.unwrap();
    for id in [1, 2] {
        let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON ({e}): {line}"));
        assert_eq!(v["jsonrpc"], "2.0", "{line}");
        assert_eq!(v["id"], id, "{line}");
    }
    drop(stdin);
    let status = tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(
        status.success(),
        "exits cleanly when stdin closes: {status}"
    );
    assert_eq!(
        bounded("stdout EOF", lines.next_line()).await.unwrap(),
        None,
        "nothing else on stdout"
    );
}

/// In-process shim over an in-memory pipe, with an injected launcher.
async fn in_process_shim(
    url: &str,
    launcher: impl Fn() -> std::io::Result<()> + Send + Sync + 'static,
    wait: Duration,
) -> RunningService<RoleClient, Client> {
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    let endpoint = url.parse().unwrap();
    tokio::spawn(async move {
        stdio_shim::serve(theirs, endpoint, launcher, wait)
            .await
            .unwrap()
    });
    bounded(
        "initialize the in-process shim",
        Client::default().serve(ours),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn launches_once_then_reports_not_running() {
    let launches = Arc::new(AtomicUsize::new(0));
    let counter = launches.clone();
    let started = Instant::now();
    let (url, _port) = dead_url().await;
    let shim = in_process_shim(
        &url,
        move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        Duration::from_secs(1),
    )
    .await;
    let r = bounded(
        "request_photo",
        shim.peer()
            .call_tool(call("request_photo", serde_json::json!({"prompt": "x"}))),
    )
    .await
    .unwrap();
    assert_eq!(texts(&r.content), vec![NOT_RUNNING.to_string()]);
    assert!(
        started.elapsed() >= Duration::from_secs(1),
        "polls for the whole wait"
    );
    let r = bounded(
        "request_photo",
        shim.peer()
            .call_tool(call("request_photo", serde_json::json!({"prompt": "x"}))),
    )
    .await
    .unwrap();
    assert_eq!(texts(&r.content), vec![NOT_RUNNING.to_string()]);
    assert_eq!(launches.load(Ordering::SeqCst), 1, "launches the app once");
}

#[tokio::test]
async fn launched_app_is_used_once_it_listens() {
    let reserved = reserve_port().await;
    let url = reserved.url();
    let (tx, rx) = tokio::sync::oneshot::channel::<Server>();
    let slot = Mutex::new(Some((tx, reserved)));
    // The "app" starts listening half a second after it is launched.
    let launcher = move || {
        if let Some((tx, reserved)) = slot.lock().unwrap().take() {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let _ = tx.send(start_server_at(reserved).await);
            });
        }
        Ok(())
    };
    let shim = in_process_shim(&url, launcher, Duration::from_secs(10)).await;
    let task = {
        let peer = shim.peer().clone();
        tokio::spawn(async move {
            peer.call_tool(call("request_photo", serde_json::json!({"prompt": "x"})))
                .await
                .unwrap()
        })
    };
    let s = bounded("the launched app starts", rx).await.unwrap();
    let req = next_pending(&s.queue).await;
    s.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    let r = bounded("request_photo", task).await.unwrap();
    assert_eq!(
        texts(&r.content),
        vec!["The person declined without giving a reason.".to_string()]
    );
}

#[tokio::test]
async fn app_started_later_is_picked_up() {
    let reserved = reserve_port().await;
    let url = reserved.url();
    let shim = in_process_shim(&url, || Ok(()), Duration::ZERO).await;
    let r = bounded(
        "request_photo",
        shim.peer()
            .call_tool(call("request_photo", serde_json::json!({"prompt": "x"}))),
    )
    .await
    .unwrap();
    assert_eq!(texts(&r.content), vec![NOT_RUNNING.to_string()]);
    let s = start_server_at(reserved).await;
    let task = {
        let peer = shim.peer().clone();
        tokio::spawn(async move {
            peer.call_tool(call("request_photo", serde_json::json!({"prompt": "x"})))
                .await
                .unwrap()
        })
    };
    let req = next_pending(&s.queue).await;
    s.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    assert_eq!(
        texts(&bounded("request_photo", task).await.unwrap().content),
        vec!["The person declined without giving a reason.".to_string()]
    );
}

/// A reverse proxy in front of `target` that can make the next `tools/call`
/// fail at the HTTP level, as a call on a stale upstream session does.
async fn flaky_proxy(target: String) -> (String, Arc<std::sync::atomic::AtomicBool>) {
    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{Request, Response, StatusCode};
    let fail_next = Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[derive(Clone)]
    struct St {
        target: String,
        fail_next: Arc<std::sync::atomic::AtomicBool>,
        http: reqwest::Client,
    }
    async fn forward(State(st): State<St>, req: Request<Body>) -> Response<Body> {
        let (parts, body) = req.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        if String::from_utf8_lossy(&bytes).contains("\"tools/call\"")
            && st.fail_next.swap(false, Ordering::SeqCst)
        {
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap();
        }
        let mut out = st.http.request(parts.method, &st.target).body(bytes);
        for (k, v) in &parts.headers {
            if k != "host" && k != "content-length" {
                out = out.header(k, v);
            }
        }
        let resp = out.send().await.unwrap();
        let mut builder = Response::builder().status(resp.status());
        for (k, v) in resp.headers() {
            builder = builder.header(k, v);
        }
        builder
            .body(Body::from_stream(resp.bytes_stream()))
            .unwrap()
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let app = axum::Router::new().fallback(forward).with_state(St {
        target,
        fail_next: fail_next.clone(),
        http: reqwest::Client::new(),
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, fail_next)
}

#[tokio::test]
async fn call_failing_on_a_stale_session_is_retried_once_on_a_new_one() {
    let s = start_server().await;
    let (url, fail_next) = flaky_proxy(s.url.clone()).await;
    let shim = in_process_shim(&url, || Ok(()), Duration::from_secs(5)).await;
    // Connected and working.
    let tools = bounded("tools/list", shim.peer().list_all_tools())
        .await
        .unwrap();
    assert!(!tools.is_empty());
    fail_next.store(true, Ordering::SeqCst);
    let task = {
        let peer = shim.peer().clone();
        tokio::spawn(async move {
            peer.call_tool(call("request_photo", serde_json::json!({"prompt": "x"})))
                .await
                .unwrap()
        })
    };
    let req = next_pending(&s.queue).await;
    s.queue
        .resolve(&req.id, Outcome::Declined { reason: None })
        .unwrap();
    assert_eq!(
        texts(&bounded("retried call", task).await.unwrap().content),
        vec!["The person declined without giving a reason.".to_string()],
        "a transport failure on the first attempt is retried on a fresh upstream"
    );
}
