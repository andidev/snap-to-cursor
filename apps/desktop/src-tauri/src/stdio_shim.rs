//! `--mcp-stdio`: MCP on stdin/stdout for clients that can only launch a
//! command. It proxies `tools/list` and `tools/call` (with progress and
//! cancellation) to the running app's HTTP MCP endpoint, launching the app if
//! it isn't up. When the app can't be reached it still lists the same tools
//! and answers each call with how to start the app; later calls try again.
//!
//! Only MCP JSON-RPC goes to stdout; diagnostics go to stderr.

use std::collections::HashMap;
use std::io;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ClientRequest, ContentBlock,
    ListToolsResult, PaginatedRequestParams, ProgressNotificationParam, ProgressToken, Request,
    ServerConfig, ServerResult,
};
use rmcp::service::{
    NotificationContext, PeerRequestOptions, RequestContext, RunningService, ServiceError,
};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{IntoTransport, StreamableHttpClientTransport};
use rmcp::{ClientHandler, ErrorData, Peer, RoleClient, RoleServer, ServerHandler, ServiceExt};
use tokio::sync::OnceCell;
use tokio::time::Instant;
use url::Url;

use crate::config::{Paths, Ports, BUNDLE_ID, MCP_PORT};
use crate::mcp_server::{self, SnapServer};

pub const NOT_RUNNING: &str =
    "SnapToCursor isn't running. Open it from Applications, then try again.";
/// How long to wait for the app after launching it.
pub const LAUNCH_WAIT: Duration = Duration::from_secs(10);
/// Overrides the endpoint (tests).
pub const URL_ENV: &str = "SNAPTOCURSOR_MCP_URL";
/// `1` disables launching the app, and so the wait for it (tests).
pub const NO_LAUNCH_ENV: &str = "SNAPTOCURSOR_NO_LAUNCH";

const POLL_EVERY: Duration = Duration::from_millis(200);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

type Launcher = Arc<dyn Fn() -> io::Result<()> + Send + Sync>;
type Upstream = Arc<RunningService<RoleClient, Forwarder>>;
type Routes = Arc<Mutex<HashMap<ProgressToken, (ProgressToken, Peer<RoleServer>)>>>;

/// The upstream client's handler: relays progress for a forwarded call to the
/// stdio client, under the stdio client's own token.
#[derive(Clone, Default)]
struct Forwarder {
    routes: Routes,
}

impl ClientHandler for Forwarder {
    async fn on_progress(
        &self,
        mut params: ProgressNotificationParam,
        _cx: NotificationContext<RoleClient>,
    ) {
        let route = self
            .routes
            .lock()
            .unwrap()
            .get(&params.progress_token)
            .cloned();
        if let Some((token, peer)) = route {
            params.progress_token = token;
            let _ = peer.notify_progress(params).await;
        }
    }
}

/// Removes a progress route when the forwarded call ends.
struct Route {
    routes: Routes,
    upstream_token: ProgressToken,
}

impl Drop for Route {
    fn drop(&mut self) {
        self.routes.lock().unwrap().remove(&self.upstream_token);
    }
}

struct Inner {
    endpoint: Url,
    launcher: Launcher,
    wait: Duration,
    started: OnceCell<()>,
    upstream: tokio::sync::Mutex<Option<Upstream>>,
    forwarder: Forwarder,
}

#[derive(Clone)]
struct Shim(Arc<Inner>);

impl Shim {
    async fn connect(&self) -> Option<Upstream> {
        let config =
            StreamableHttpClientTransportConfig::with_uri(self.0.endpoint.as_str().to_owned());
        let transport = StreamableHttpClientTransport::from_config(config);
        match tokio::time::timeout(CONNECT_TIMEOUT, self.0.forwarder.clone().serve(transport)).await
        {
            Ok(Ok(service)) => Some(Arc::new(service)),
            _ => None,
        }
    }

    /// First connection: try, else launch the app once and poll for `wait`.
    async fn start(&self) {
        if let Some(u) = self.connect().await {
            *self.0.upstream.lock().await = Some(u);
            return;
        }
        let launcher = self.0.launcher.clone();
        let launched = tokio::task::spawn_blocking(move || launcher())
            .await
            .map_err(io::Error::other)
            .and_then(|r| r);
        if let Err(e) = launched {
            eprintln!("could not launch SnapToCursor: {e}");
            return;
        }
        let deadline = Instant::now() + self.0.wait;
        while Instant::now() < deadline {
            tokio::time::sleep(POLL_EVERY.min(deadline - Instant::now())).await;
            if let Some(u) = self.connect().await {
                *self.0.upstream.lock().await = Some(u);
                return;
            }
        }
        eprintln!("SnapToCursor is not reachable at {}", self.0.endpoint);
    }

    /// The upstream connection, if the app can be reached. Waits for the
    /// first connection; after that, tries once more whenever there is none.
    async fn upstream(&self) -> Option<Upstream> {
        self.0.started.get_or_init(|| self.start()).await;
        let mut guard = self.0.upstream.lock().await;
        if guard.is_none() {
            *guard = self.connect().await;
        }
        guard.clone()
    }

    /// Drops a connection that failed, so the next call reconnects.
    async fn forget(&self, broken: &Upstream, e: &ServiceError) {
        eprintln!("lost the connection to SnapToCursor: {e}");
        let mut guard = self.0.upstream.lock().await;
        if guard.as_ref().is_some_and(|u| Arc::ptr_eq(u, broken)) {
            *guard = None;
        }
    }

    /// One attempt at a forwarded call. A broken connection comes back as
    /// `Err(Failure::Transport)` so the caller may reconnect and retry.
    async fn forward_call(
        &self,
        u: &Upstream,
        request: CallToolRequestParams,
        cx: &RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, Failure> {
        let sent = u
            .peer()
            .send_cancellable_request(
                ClientRequest::CallToolRequest(Request::new(request)),
                PeerRequestOptions::no_options(),
            )
            .await;
        let mut handle = match sent {
            Ok(h) => h,
            Err(e) => return Err(Failure::from(e)),
        };
        // rmcp gives every upstream request its own progress token; map it back.
        let _route = cx.meta.get_progress_token().map(|token| {
            let routes = self.0.forwarder.routes.clone();
            routes
                .lock()
                .unwrap()
                .insert(handle.progress_token.clone(), (token, cx.peer.clone()));
            Route {
                routes,
                upstream_token: handle.progress_token.clone(),
            }
        });
        let response = tokio::select! {
            r = &mut handle.rx => Some(r),
            _ = cx.ct.cancelled() => None,
        };
        match response {
            None => {
                // The stdio client cancelled: cancel upstream so the app's wait
                // lets go and the capture stays queued for wait_for_capture.
                let _ = handle.cancel(Some("cancelled by the client".into())).await;
                Err(Failure::Mcp(ErrorData::internal_error("cancelled", None)))
            }
            Some(Ok(Ok(ServerResult::CallToolResult(r)))) => Ok(CallToolResponse::Complete(r)),
            Some(Ok(Ok(_))) => Err(Failure::Mcp(ErrorData::internal_error(
                "unexpected response from SnapToCursor",
                None,
            ))),
            Some(Ok(Err(e))) => Err(Failure::from(e)),
            Some(Err(_)) => Err(Failure::Transport(ServiceError::TransportClosed)),
        }
    }

    /// Forwards a call. If the connection turns out to be broken (the app
    /// restarted, so the upstream session is stale), reconnects and tries once
    /// more before saying the app isn't running. MCP errors pass through.
    async fn forward_with_retry(
        &self,
        u: Upstream,
        request: CallToolRequestParams,
        cx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let e = match self.forward_call(&u, request.clone(), &cx).await {
            Err(Failure::Transport(e)) => e,
            other => return other.map_err(|f| f.into_error()),
        };
        self.forget(&u, &e).await;
        let Some(u) = self.upstream().await else {
            return Ok(not_running());
        };
        match self.forward_call(&u, request, &cx).await {
            Err(Failure::Transport(e)) => {
                self.forget(&u, &e).await;
                Ok(not_running())
            }
            other => other.map_err(|f| f.into_error()),
        }
    }
}

/// Why a forwarded call attempt failed.
enum Failure {
    /// The app answered with an MCP error (or the call was cancelled): pass it on.
    Mcp(ErrorData),
    /// The connection to the app is broken.
    Transport(ServiceError),
}

impl Failure {
    fn into_error(self) -> ErrorData {
        match self {
            Failure::Mcp(e) => e,
            Failure::Transport(_) => unreachable!("transport failures are handled by the caller"),
        }
    }
}

impl From<ServiceError> for Failure {
    fn from(e: ServiceError) -> Self {
        match e {
            ServiceError::McpError(e) => Failure::Mcp(e),
            e => Failure::Transport(e),
        }
    }
}

fn not_running() -> CallToolResponse {
    CallToolResponse::Complete(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING)]))
}

impl ServerHandler for Shim {
    fn get_info(&self) -> ServerConfig {
        mcp_server::server_info()
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _cx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if let Some(u) = self.upstream().await {
            match u.peer().list_tools(request).await {
                Ok(r) => return Ok(r),
                Err(ServiceError::McpError(e)) => return Err(e),
                Err(e) => self.forget(&u, &e).await,
            }
        }
        Ok(ListToolsResult::with_all_items(
            SnapServer::tool_definitions(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        cx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        match self.upstream().await {
            Some(u) => self.forward_with_retry(u, request, cx).await,
            None => Ok(not_running()),
        }
    }
}

/// Serves MCP on `transport`, proxying to `endpoint`. If the endpoint can't be
/// reached, calls `launcher` once and polls for up to `wait`. Returns when the
/// client closes the transport.
pub async fn serve<T, E, A>(
    transport: T,
    endpoint: Url,
    launcher: impl Fn() -> io::Result<()> + Send + Sync + 'static,
    wait: Duration,
) -> anyhow::Result<()>
where
    T: IntoTransport<RoleServer, E, A> + Send + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    let shim = Shim(Arc::new(Inner {
        endpoint,
        launcher: Arc::new(launcher),
        wait,
        started: OnceCell::new(),
        upstream: tokio::sync::Mutex::new(None),
        forwarder: Forwarder::default(),
    }));
    // Connect (and launch the app) right away rather than on the first call.
    let early = shim.clone();
    tokio::spawn(async move {
        early.0.started.get_or_init(|| early.start()).await;
    });
    let running = shim.clone().serve(transport).await?;
    running.waiting().await?;
    let upstream = shim.0.upstream.lock().await.take();
    if let Some(u) = upstream.and_then(|u| Arc::try_unwrap(u).ok()) {
        let _ = u.cancel().await;
    }
    Ok(())
}

/// [`serve`] on stdin/stdout.
pub async fn run(
    endpoint: Url,
    launcher: impl Fn() -> io::Result<()> + Send + Sync + 'static,
    wait: Duration,
) -> anyhow::Result<()> {
    serve(rmcp::transport::stdio(), endpoint, launcher, wait).await
}

/// `--mcp-stdio` entry point: reads the endpoint like the app does and runs
/// the shim on a plain tokio runtime.
pub fn run_from_env() -> anyhow::Result<()> {
    let endpoint = match std::env::var(URL_ENV) {
        Ok(url) => url.parse()?,
        Err(_) => default_endpoint(),
    };
    let no_launch = std::env::var(NO_LAUNCH_ENV).is_ok_and(|v| v == "1");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    if no_launch {
        runtime.block_on(run(endpoint, || Ok(()), Duration::ZERO))
    } else {
        runtime.block_on(run(endpoint, launch_app, LAUNCH_WAIT))
    }
}

/// `http://127.0.0.1:<mcp port from settings.json>/mcp`
fn default_endpoint() -> Url {
    let port = Paths::default_root().map_or(MCP_PORT, |p| Ports::load(&p.settings_file).mcp);
    Url::parse(&format!("http://127.0.0.1:{port}/mcp")).expect("a valid loopback URL")
}

/// `open -b dev.andidev.snaptocursor`, keeping its output off our stdout.
pub fn launch_app() -> io::Result<()> {
    let status = Command::new("open")
        .args(["-b", BUNDLE_ID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "open -b {BUNDLE_ID} failed: {status}"
        )))
    }
}
