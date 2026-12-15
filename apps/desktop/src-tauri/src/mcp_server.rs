//! MCP server (Streamable HTTP on loopback) with the tools agents use to ask
//! the person at the computer for a photo or video from their phone.
//!
//! Every call ends: with the capture, a decline, or, when the wait runs out,
//! the `request_id` to keep waiting with `wait_for_capture`.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::Router;
use base64::Engine;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, ProgressNotificationParam, RequestMetaObject,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{schemars, tool, tool_handler, tool_router, ErrorData, Peer, RoleServer, ServerHandler};
use serde::Deserialize;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::{DEFAULT_FRAMES, DEFAULT_TIMEOUT_SECS, MCP_SERVER_NAME, PROGRESS_EVERY_SECS};
use crate::delivery::LatestCapture;
use crate::media::{to_agent_jpeg, MediaBackend};
use crate::notify::Notifier;
use crate::phone_server::Presence;
use crate::queue::{Outcome, Queue, QueueError, WaitResult};
use crate::recording::contact;
use crate::recording::events::{clicks_text, fmt_time, kept, motion_text, on_wayland};
use crate::recording::frames::{self, FramesQuery};
use crate::recording::model::{Audio, Export, Media, Muted};
use crate::store::{CaptureKind, CaptureRecord, Store};

const MAX_PROMPT_CHARS: usize = 500;
const MAX_FRAMES: i64 = 12;
const MIN_TIMEOUT_SECS: i64 = 10;
const MAX_TIMEOUT_SECS: i64 = 3600;
const MAX_HINT_SECS: i64 = 3600;
const WAITING_MESSAGE: &str = "Waiting for the person to capture…";
/// Progress while no phone has the page open: the agent can relay what to do.
fn no_phone_message() -> String {
    format!(
        "No phone is connected. A QR code is showing on the {}: scan it with the phone's camera, or open SnapToCursor from the phone's Home Screen.",
        crate::platform::Platform::current().computer()
    )
}

const PHOTO_DESCRIPTION: &str = "Ask the person at the computer to take a photo with their phone, for when you need to see something in the physical world. Phrase `prompt` as an instruction to a person, e.g. \"Photo of the router's front panel with all LEDs visible\". Blocks until they send it, decline, or the wait ends. They may send a video, or a file such as an earlier screenshot, instead; the result says what arrived.";
const VIDEO_DESCRIPTION: &str = "Ask the person at the computer to record a short video with their phone, for when you need to see something in the physical world. Phrase `prompt` as an instruction to a person, e.g. \"Video of the router's LEDs while it restarts\". Blocks until they send it, decline, or the wait ends. You receive still frames spread across the video and the path to the video file. They may send a photo, or a file made earlier, instead; the result says what arrived.";
const LATEST_DESCRIPTION: &str = "Get the most recent photo, video or file the person sent from their phone, or screenshot or screen recording they made on the computer, on their own (not one you requested). Use it when they say they just sent, took, recorded or showed you something.";
const FRAMES_DESCRIPTION: &str = "Frames of a screen recording from get_latest_capture. Check its overview first; it often answers. Times count from the kept range, as m:ss.s or seconds. Every image costs tokens: make one narrow call, about 0.5 s around a motion time, cropped to its box. Images are scaled down, so crop to read detail.";
const DEFAULT_LATEST_MINUTES: i64 = 15;
const MAX_LATEST_MINUTES: i64 = 1440;
const WAIT_DESCRIPTION: &str =
    "Keep waiting for a photo or video you already requested, using the request_id from an earlier result.";

#[derive(Clone)]
pub struct McpDeps {
    pub queue: Arc<Queue>,
    pub media: Arc<dyn MediaBackend>,
    pub presence: Arc<Presence>,
    pub notifier: Arc<dyn Notifier>,
    /// The most recent owner-sent capture; the same instance the phone server sets.
    pub latest: Arc<LatestCapture>,
    /// How often to send a progress notification while a call waits.
    pub progress_every: Duration,
    /// Called when an agent asks and no phone is connected: the app shows the pairing QR code.
    pub on_no_phone: Arc<dyn Fn() + Send + Sync>,
    /// Where recordings are stored, to look one up by `id`. Without it only the latest is found.
    pub captures_dir: Option<std::path::PathBuf>,
}

impl McpDeps {
    pub fn new(
        queue: Arc<Queue>,
        media: Arc<dyn MediaBackend>,
        presence: Arc<Presence>,
        notifier: Arc<dyn Notifier>,
        latest: Arc<LatestCapture>,
    ) -> McpDeps {
        McpDeps {
            queue,
            media,
            presence,
            notifier,
            latest,
            progress_every: Duration::from_secs(PROGRESS_EVERY_SECS),
            on_no_phone: Arc::new(|| {}),
            captures_dir: None,
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PhotoArgs {
    /// What to photograph, phrased as an instruction to a person.
    pub prompt: String,
    /// How long to wait for the photo, in seconds (10 to 3600, default 300).
    pub timeout_seconds: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct VideoArgs {
    /// What to record, phrased as an instruction to a person.
    pub prompt: String,
    /// Suggested video length in seconds, shown to the person.
    pub max_seconds: Option<i64>,
    /// How many still frames to return (1 to 12, default 6).
    pub frames: Option<i64>,
    /// How long to wait for the video, in seconds (10 to 3600, default 300).
    pub timeout_seconds: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WaitArgs {
    /// The request_id from an earlier result.
    pub request_id: String,
    /// How long to wait, in seconds (10 to 3600, default 300).
    pub timeout_seconds: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LatestArgs {
    /// How far back to look, in minutes (1 to 1440, default 15).
    pub max_age_minutes: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FramesArgs {
    /// Start: "0:06.0" or "6.0".
    pub from: String,
    /// End, same format.
    pub to: String,
    /// Default 10.
    pub fps: Option<u32>,
    /// [x, y, width, height] in recording pixels.
    pub crop: Option<Vec<u32>>,
    /// Most images: default 8, up to 20.
    pub max: Option<u32>,
    /// Recording id (`rec_<id>`); default the latest.
    pub id: Option<String>,
}

/// "m:ss.s" (seconds under 60) or plain seconds, to milliseconds. "1:85" is refused rather
/// than read as 2:25, since an agent writing it almost always meant 1.85 s.
fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim();
    let (mins, secs, max) = match s.split_once(':') {
        Some((m, sec)) => (m.trim().parse::<u64>().ok()?, sec.trim(), 60.0),
        None => (0, s, f64::INFINITY),
    };
    let secs: f64 = secs.parse().ok()?;
    if !(secs.is_finite() && secs >= 0.0 && secs < max) {
        return None;
    }
    mins.checked_mul(60_000)?
        .checked_add((secs * 1000.0).round() as u64)
}

const TIME_ERROR: &str = "from and to must be times like \"0:05.0\" (m:ss.s, seconds under 60) or plain seconds like \"5.0\". Five seconds is 0:05.0 or 5.0; 5:00.0 is five minutes.";

/// The text for a recording whose export is not `Ready`; `None` when it is. A muted take's path
/// is left out: the take still has the muted sound.
fn not_ready_text(m: &Media, take: &std::path::Path) -> Option<String> {
    match &m.export {
        Export::Pending => {
            Some("The screen recording is still being saved; try again in a few seconds.".into())
        }
        Export::Failed { reason } if !m.effective_muted().is_none() => Some(format!(
            "The screen recording could not be saved: {reason}."
        )),
        Export::Failed { reason } => Some(format!(
            "The screen recording could not be saved: {reason}. Its take is at {}.",
            take.display()
        )),
        Export::Ready => None,
    }
}

/// A recording id: one optional `rec_` prefix, then letters, digits, `_` or `-`.
fn clean_recording_id(id: &str) -> Option<&str> {
    let id = id.trim();
    let id = id.strip_prefix("rec_").unwrap_or(id);
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .then_some(id)
}

fn audio_text(a: Audio) -> &'static str {
    match a {
        Audio::None => "none",
        Audio::Mic => "microphone",
        Audio::Computer => "computer",
        Audio::Both => "microphone and computer",
    }
}

/// The audio of the kept range: a source turned on mid-take says from when, a mic lost
/// mid-recording until when (kept-range time), then a source muted after recording says so.
fn kept_audio_text(m: &Media) -> String {
    let has_mic = matches!(m.audio, Audio::Mic | Audio::Both);
    let has_computer = matches!(m.audio, Audio::Computer | Audio::Both);
    let Muted {
        mic: mic_muted,
        computer: computer_muted,
    } = m.effective_muted();
    let note = match (mic_muted, computer_muted) {
        (false, false) => return sources_text(m, m.audio),
        (true, false) => "microphone muted after recording",
        (false, true) => "computer audio muted after recording",
        (true, true) => "microphone and computer audio muted after recording",
    };
    let left = match (has_mic && !mic_muted, has_computer && !computer_muted) {
        (true, true) => Audio::Both,
        (true, false) => Audio::Mic,
        (false, true) => Audio::Computer,
        (false, false) => return format!("none ({note})"),
    };
    // The kept source may be none after all (the mic lost before the kept range).
    match sources_text(m, left) {
        kept if kept == audio_text(Audio::None) => format!("{kept} ({note})"),
        kept => format!("{kept}; {note}"),
    }
}

/// `audio` as kept, with when each source came on and a mic lost mid-recording said (kept-range
/// time). A source that came on at or after the range's end, or a mic lost at or before its
/// start, is left out.
fn sources_text(m: &Media, audio: Audio) -> String {
    let (start, end) = (m.trim.start_ms, m.trim.end_ms);
    // A source's "from" when it came on inside the range, after its start.
    let from = |started: Option<u64>| started.filter(|&t| t > start).map(|t| t - start);
    let came_on_in_range = |started: Option<u64>| started.is_none_or(|t| t < end);
    let mut kept: Vec<(&str, String)> = Vec::new();
    if audio.has_mic()
        && came_on_in_range(m.mic_started_ms)
        && m.mic_stopped_ms.is_none_or(|t| t > start)
    {
        let mut q = String::new();
        if let Some(t) = from(m.mic_started_ms) {
            q += &format!(" from {}", fmt_time(t));
        }
        if let Some(t) = m.mic_stopped_ms.filter(|&t| t < end) {
            q += &format!(" until {}", fmt_time(t - start));
        }
        kept.push(("microphone", q));
    }
    if audio.has_computer() && came_on_in_range(m.computer_started_ms) {
        let q = from(m.computer_started_ms)
            .map(|t| format!(" from {}", fmt_time(t)))
            .unwrap_or_default();
        kept.push(("computer", q));
    }
    let plain: Vec<_> = kept.iter().filter(|(_, q)| q.is_empty()).collect();
    let qualified: Vec<_> = kept.iter().filter(|(_, q)| !q.is_empty()).collect();
    match (kept.len(), qualified.len()) {
        (0, _) => audio_text(Audio::None).into(),
        (1, 0) => kept[0].0.into(),
        (2, 0) => audio_text(Audio::Both).into(),
        (1, _) => format!("{}{}", kept[0].0, kept[0].1),
        (_, 2) => format!("{}{}, and {}{}", kept[0].0, kept[0].1, kept[1].0, kept[1].1),
        _ => format!("{}, and {}{}", plain[0].0, qualified[0].0, qualified[0].1),
    }
}

/// The sentence naming the untrimmed take, with its leading space; none once a source is muted
/// (the take still has the muted sound).
fn untrimmed_text(m: &Media, take: &std::path::Path) -> String {
    if m.effective_muted().is_none() {
        format!(" Untrimmed take: {}.", take.display())
    } else {
        String::new()
    }
}

/// What the contact sheet shows, as the overview says it (see [`contact::pick`]).
fn sheet_text(ranges: usize) -> String {
    let (after, before) = contact::coverage(ranges);
    if ranges == 0 {
        "The sheet shows the first frame, frames spread over the kept range, and the screen as the recording ends.".into()
    } else if after == ranges && before == ranges {
        "The sheet shows the first frame, the frames just before and after each motion range, and the screen as the recording ends.".into()
    } else {
        let before = if before > 0 {
            format!(", with the frame just before for the biggest {before}")
        } else {
            String::new()
        };
        format!("The sheet shows the first frame, the screen as the recording ends, and the frame just after each of the {after} biggest of the {ranges} motion ranges (by area \u{d7} time){before}.")
    }
}

/// How to drill down, honest about how much of the motion the sheet holds.
fn drill_text(ranges: usize) -> &'static str {
    let (after, before) = contact::coverage(ranges);
    if after == ranges && before == ranges {
        "If the sheet already shows what changed, you don't need frames. If not, call get_recording_frames once, on about 0.5 s around one motion time, with `crop` set to its box plus a margin; its images are scaled down, so crop to read detail."
    } else {
        "If what you need is in a range the sheet leaves out, or the sheet doesn't show what changed, call get_recording_frames on about 0.5 s around that motion time, with `crop` set to its box plus a margin; its images are scaled down, so crop to read detail."
    }
}

fn clean_prompt(prompt: &str) -> Option<String> {
    let p = prompt.trim();
    (!p.is_empty()).then(|| p.chars().take(MAX_PROMPT_CHARS).collect())
}

fn timeout(secs: Option<i64>) -> Duration {
    let secs = secs
        .unwrap_or(DEFAULT_TIMEOUT_SECS as i64)
        .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);
    Duration::from_secs(secs as u64)
}

fn error_text(text: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(text)])
}

fn base64_jpeg(jpeg: &[u8]) -> ContentBlock {
    ContentBlock::image(
        base64::engine::general_purpose::STANDARD.encode(jpeg),
        "image/jpeg",
    )
}

#[derive(Clone)]
pub struct SnapServer {
    deps: McpDeps,
    tool_router: ToolRouter<SnapServer>,
}

#[tool_router]
impl SnapServer {
    pub fn new(deps: McpDeps) -> SnapServer {
        SnapServer {
            deps,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = PHOTO_DESCRIPTION)]
    async fn request_photo(
        &self,
        Parameters(args): Parameters<PhotoArgs>,
        meta: RequestMetaObject,
        peer: Peer<RoleServer>,
        ct: CancellationToken,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(self
            .ask(
                CaptureKind::Photo,
                &args.prompt,
                None,
                1,
                args.timeout_seconds,
                Waiter { meta, peer, ct },
            )
            .await)
    }

    #[tool(description = VIDEO_DESCRIPTION)]
    async fn request_video(
        &self,
        Parameters(args): Parameters<VideoArgs>,
        meta: RequestMetaObject,
        peer: Peer<RoleServer>,
        ct: CancellationToken,
    ) -> Result<CallToolResult, ErrorData> {
        let frames = args
            .frames
            .unwrap_or(DEFAULT_FRAMES as i64)
            .clamp(1, MAX_FRAMES) as u32;
        let hint = args
            .max_seconds
            .filter(|s| *s > 0)
            .map(|s| s.min(MAX_HINT_SECS) as u32);
        Ok(self
            .ask(
                CaptureKind::Video,
                &args.prompt,
                hint,
                frames,
                args.timeout_seconds,
                Waiter { meta, peer, ct },
            )
            .await)
    }

    #[tool(description = WAIT_DESCRIPTION)]
    async fn wait_for_capture(
        &self,
        Parameters(args): Parameters<WaitArgs>,
        meta: RequestMetaObject,
        peer: Peer<RoleServer>,
        ct: CancellationToken,
    ) -> Result<CallToolResult, ErrorData> {
        let id = args.request_id;
        let Some(request) = self.deps.queue.request(&id) else {
            return Ok(unknown(&id));
        };
        Ok(self
            .wait_and_render(
                &id,
                request.kind,
                request.frames,
                timeout(args.timeout_seconds),
                Waiter { meta, peer, ct },
            )
            .await)
    }

    #[tool(description = LATEST_DESCRIPTION)]
    async fn get_latest_capture(
        &self,
        Parameters(args): Parameters<LatestArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let minutes = args
            .max_age_minutes
            .unwrap_or(DEFAULT_LATEST_MINUTES)
            .clamp(1, MAX_LATEST_MINUTES);
        match self
            .deps
            .latest
            .get_since(chrono::Duration::minutes(minutes))
        {
            Some(rec) => Ok(self.render_capture(rec, None, DEFAULT_FRAMES).await),
            None => Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "No photo, video or file from the phone, and no screenshot or screen recording, in the last {minutes} minutes."
            ))])),
        }
    }

    #[tool(description = FRAMES_DESCRIPTION)]
    async fn get_recording_frames(
        &self,
        Parameters(args): Parameters<FramesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(self.recording_frames(args).await)
    }
}

/// "a photo", "a video" or "a file".
fn a_kind(kind: CaptureKind) -> &'static str {
    match kind {
        CaptureKind::Photo => "a photo",
        CaptureKind::Video => "a video",
        CaptureKind::File => "a file",
        CaptureKind::Screenshot => "a screenshot",
        CaptureKind::Recording => "a screen recording",
    }
}

/// What a waiting call needs from its MCP request: progress token, peer, cancellation.
struct Waiter {
    meta: RequestMetaObject,
    peer: Peer<RoleServer>,
    ct: CancellationToken,
}

fn unknown(id: &str) -> CallToolResult {
    error_text(format!("Unknown or expired request_id \"{id}\"."))
}

impl SnapServer {
    /// The tools this server offers, as `tools/list` returns them.
    pub fn tool_definitions() -> Vec<Tool> {
        Self::tool_router().list_all()
    }

    async fn ask(
        &self,
        kind: CaptureKind,
        prompt: &str,
        max_seconds: Option<u32>,
        frames: u32,
        timeout_seconds: Option<i64>,
        waiter: Waiter,
    ) -> CallToolResult {
        let Some(prompt) = clean_prompt(prompt) else {
            return error_text("prompt must describe what to capture.");
        };
        let request = self
            .deps
            .queue
            .create(kind, prompt.clone(), max_seconds, frames);
        if !self.deps.presence.connected() {
            // The owner's notification, in the owner's language (built in `notify`).
            let title = crate::notify::agent_waiting_title(kind);
            self.deps.notifier.notify(&title, &prompt);
            (self.deps.on_no_phone)();
        }
        self.wait_and_render(&request.id, kind, frames, timeout(timeout_seconds), waiter)
            .await
    }

    async fn wait_and_render(
        &self,
        id: &str,
        asked: CaptureKind,
        frames: u32,
        timeout: Duration,
        waiter: Waiter,
    ) -> CallToolResult {
        match self.wait_with_progress(id, timeout, waiter).await {
            Ok(WaitResult::Resolved(Outcome::Captured(rec))) => {
                // A photo request asks for one frame; a video sent instead gets the usual spread.
                let frames = if asked != CaptureKind::Video && rec.kind == CaptureKind::Video {
                    DEFAULT_FRAMES
                } else {
                    frames
                };
                self.render_capture(rec, Some(asked), frames).await
            }
            Ok(WaitResult::Resolved(Outcome::Declined { reason })) => {
                let text = match reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                    Some(r) => format!("The person declined: {r}"),
                    None => "The person declined without giving a reason.".to_string(),
                };
                CallToolResult::success(vec![ContentBlock::text(text)])
            }
            Ok(WaitResult::StillPending) => {
                let state = if self.deps.presence.connected() {
                    "the request is still open on the phone.".to_string()
                } else {
                    format!("no phone is connected, so the request has not reached a phone yet. A QR code is showing on the {}: ask the person to scan it with their phone's camera, or to open SnapToCursor from their phone's Home Screen. The request stays open and appears as soon as the phone connects.", crate::platform::Platform::current().computer())
                };
                CallToolResult::success(vec![ContentBlock::text(format!(
                    "No capture yet; {state} To keep waiting, call wait_for_capture with request_id \"{id}\"."
                ))])
            }
            Err(QueueError::Unknown | QueueError::AlreadyResolved) => unknown(id),
        }
    }

    /// Waits on the queue, sending a progress notification every `progress_every`
    /// if the caller asked for progress. If the call is cancelled (or its session
    /// ends) the wait is dropped before it can collect an outcome, so the request
    /// and any capture stay in the queue for `wait_for_capture`.
    async fn wait_with_progress(
        &self,
        id: &str,
        timeout: Duration,
        waiter: Waiter,
    ) -> Result<WaitResult, QueueError> {
        let Waiter { meta, peer, ct } = waiter;
        let wait = self.deps.queue.wait(id, timeout);
        tokio::pin!(wait);
        let token = meta.get_progress_token();
        let every = self.deps.progress_every;
        let start = Instant::now();
        let mut ticks = tokio::time::interval_at(start + every, every);
        loop {
            tokio::select! {
                // Checked first: once cancelled, never collect.
                biased;
                _ = ct.cancelled() => return Ok(WaitResult::StillPending),
                result = &mut wait => return result,
                _ = ticks.tick(), if token.is_some() => {
                    let token = token.clone().expect("guarded by the select condition");
                    let param = ProgressNotificationParam::new(token, start.elapsed().as_secs_f64())
                        .with_total(timeout.as_secs_f64())
                        .with_message(if self.deps.presence.connected() {
                            WAITING_MESSAGE.to_string()
                        } else {
                            no_phone_message()
                        });
                    let _ = peer.notify_progress(param).await;
                }
            }
        }
    }

    /// Turns a capture into image blocks plus its path. `asked` is the kind the request was
    /// for, if any: when another kind arrived, the text says so first. Media calls block, so
    /// they run on the blocking pool.
    async fn render_capture(
        &self,
        rec: CaptureRecord,
        asked: Option<CaptureKind>,
        frames: u32,
    ) -> CallToolResult {
        if rec.kind == CaptureKind::Recording {
            return self.render_recording(rec).await;
        }
        let media = self.deps.media.clone();
        let path = rec.path.clone();
        let kind = rec.kind;
        let work =
            tokio::task::spawn_blocking(move || -> anyhow::Result<(Vec<Vec<u8>>, Option<f64>)> {
                match kind {
                    CaptureKind::Photo | CaptureKind::Screenshot => {
                        Ok((vec![to_agent_jpeg(&media.decode(&path)?)], None))
                    }
                    CaptureKind::Video => {
                        let stills = media.video_frames(&path, frames)?;
                        let duration = media.video_duration_secs(&path)?;
                        Ok((stills.iter().map(to_agent_jpeg).collect(), Some(duration)))
                    }
                    // Files are never decoded; the agent reads them from the path.
                    CaptureKind::File => Ok((vec![], None)),
                    // Handled before this closure.
                    CaptureKind::Recording => Ok((vec![], None)),
                }
            });
        let shown = rec.path.display();
        let (jpegs, duration) = match work.await.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(v) => v,
            Err(e) => {
                return error_text(format!(
                    "The capture was saved at {shown}, but it could not be read: {e}"
                ))
            }
        };
        let text = match (kind, duration) {
            (CaptureKind::File, _) => {
                format!("File saved at {shown} ({}, {} bytes)", rec.mime, rec.bytes)
            }
            (CaptureKind::Screenshot, _) => format!("Screenshot saved at {shown}"),
            (_, None) => format!("Photo saved at {shown}"),
            (_, Some(d)) => format!(
                "Video saved at {shown} ({d:.1} s). The images are {} frames spread evenly across it.",
                jpegs.len()
            ),
        };
        let text = match asked.filter(|a| *a != kind) {
            Some(a) => format!(
                "You asked for {}; the person sent {} instead. {text}",
                a_kind(a),
                a_kind(kind)
            ),
            None => text,
        };
        let mut content: Vec<ContentBlock> = jpegs.iter().map(|j| base64_jpeg(j)).collect();
        content.push(ContentBlock::text(text));
        CallToolResult::success(content)
    }
}

impl SnapServer {
    /// The overview of a screen recording: its contact sheet, then clicks and motion as text.
    async fn render_recording(&self, rec: CaptureRecord) -> CallToolResult {
        let dir = rec.path.parent().map(|p| p.to_path_buf());
        // The record on disk is the freshest: an export may have finished since it was set.
        let rec = dir
            .as_deref()
            .and_then(|d| Store::read_recording_record(d).ok())
            .unwrap_or(rec);
        let text = |t: String| CallToolResult::success(vec![ContentBlock::text(t)]);
        let take = dir.as_deref().map(|d| crate::recording::take_path(d)).unwrap_or_default();
        let Some(m) = rec.media.as_ref() else {
            return text(format!("Screen recording saved at {}", rec.path.display()));
        };
        if let Some(t) = not_ready_text(m, &take) {
            return text(t);
        }
        let (clicks, motion) = kept(&m.clicks, &m.motion, m.trim);
        let secs = m.trim.end_ms.saturating_sub(m.trim.start_ms) as f64 / 1000.0;
        let summary = format!(
            "Screen recording saved at {} ({secs:.1} s, {} \u{d7} {}, {} fps, audio: {}).{} The image is a contact sheet of the kept range. Times count from the start of the kept range; x, y are recording pixels. {}\nClicks:\n{}\nMotion:\n{}\n{}",
            rec.path.display(),
            m.width,
            m.height,
            m.fps,
            kept_audio_text(m),
            untrimmed_text(m, &take),
            sheet_text(motion.len()),
            clicks_text(&clicks, m.clicks_unseen, on_wayland()),
            motion_text(&motion),
            drill_text(motion.len()),
        );
        let contact = dir.map(|d| d.join("contact.jpg")).filter(|p| p.exists());
        let media = self.deps.media.clone();
        let jpeg = match contact {
            Some(p) => tokio::task::spawn_blocking(move || {
                media.decode(&p).map(|img| to_agent_jpeg(&img))
            })
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r),
            None => Err(anyhow::anyhow!("no contact sheet")),
        };
        let mut content = vec![];
        let summary = match jpeg {
            Ok(j) => {
                content.push(base64_jpeg(&j));
                summary
            }
            Err(e) => format!("{summary}\n(The contact sheet could not be read: {e}.)"),
        };
        content.push(ContentBlock::text(summary));
        CallToolResult::success(content)
    }

    /// Finds the recording `get_recording_frames` is about: by id, else the latest.
    fn find_recording(&self, id: Option<&str>) -> Result<CaptureRecord, String> {
        let latest = || {
            self.deps
                .latest
                .get()
                .filter(|r| r.kind == CaptureKind::Recording)
        };
        match id {
            Some(id) => {
                let Some(id) = clean_recording_id(id) else {
                    return Err(
                        "id must be a recording id: letters, digits, _ and - only.".to_string()
                    );
                };
                let from_disk = self.deps.captures_dir.as_ref().and_then(|d| {
                    Store::read_recording_record(&d.join(format!("rec_{id}"))).ok()
                });
                from_disk
                    .or_else(|| {
                        latest().filter(|r| {
                            r.path
                                .parent()
                                .and_then(|p| p.file_name())
                                .is_some_and(|n| n.to_string_lossy() == format!("rec_{id}"))
                        })
                    })
                    .ok_or_else(|| format!("No recording with id \"{id}\"."))
            }
            None => latest().ok_or_else(|| "There is no screen recording to read.".to_string()),
        }
    }

    async fn recording_frames(&self, args: FramesArgs) -> CallToolResult {
        let (Some(from_ms), Some(to_ms)) = (parse_time(&args.from), parse_time(&args.to)) else {
            return error_text(TIME_ERROR);
        };
        if to_ms <= from_ms {
            return error_text("to must be later than from.");
        }
        let crop = match args.crop.as_deref() {
            None => None,
            Some(&[x, y, w, h]) => Some((x, y, w, h)),
            Some(_) => return error_text("crop must be [x, y, width, height] in recording pixels."),
        };
        let rec = match self.find_recording(args.id.as_deref()) {
            Ok(r) => r,
            Err(e) => return error_text(e),
        };
        let Some(dir) = rec.path.parent().map(|p| p.to_path_buf()) else {
            return error_text("The recording has no folder.");
        };
        let rec = Store::read_recording_record(&dir).unwrap_or(rec);
        let Some(m): Option<&Media> = rec.media.as_ref() else {
            return error_text("That capture is not a screen recording.");
        };
        if let Some(t) = not_ready_text(m, &crate::recording::take_path(&dir)) {
            return error_text(t);
        }
        let trim = m.trim;
        let kept_ms = trim.end_ms.saturating_sub(trim.start_ms);
        if from_ms >= kept_ms {
            return error_text(format!(
                "from is past the end of the recording, which is {} long.",
                fmt_time(kept_ms)
            ));
        }
        let plan = frames::plan(
            &FramesQuery {
                from_ms,
                to_ms,
                fps: args.fps,
                crop,
                max: args.max,
            },
            trim,
            m.fps,
        );
        let thinned = plan.thinned;
        let take = crate::recording::take_path(&dir);
        let media = self.deps.media.clone();
        let rendered = tokio::task::spawn_blocking(move || {
            frames::render(media.as_ref(), &take, &plan, crop)
        })
        .await
        .map_err(anyhow::Error::from)
        .and_then(|r| r);
        let rendered = match rendered {
            Ok(r) => r,
            Err(e) => return error_text(format!("{e:#}")),
        };
        let lines: Vec<String> = rendered
            .frames
            .iter()
            .enumerate()
            .map(|(i, (t, _))| format!("{}. {}", i + 1, fmt_time(t.saturating_sub(trim.start_ms))))
            .collect();
        let mut text = if lines.is_empty() {
            "No frames could be read.".to_string()
        } else {
            format!("Frame times, from the start of the kept range:\n{}", lines.join("\n"))
        };
        if !rendered.failed.is_empty() {
            let failed: Vec<String> = rendered
                .failed
                .iter()
                .map(|(t, why)| format!("{} ({why})", fmt_time(t.saturating_sub(trim.start_ms))))
                .collect();
            text.push_str(&format!("\nCould not read frames at: {}.", failed.join(", ")));
        }
        if to_ms > kept_ms {
            text.push_str(&format!(
                "\nto was past the end of the kept range, so frames stop at {}.",
                fmt_time(kept_ms)
            ));
        }
        if thinned {
            text.push_str(&format!(
                "\nThinned to {} frames; narrow the range or lower fps for every frame.",
                rendered.frames.len() + rendered.failed.len()
            ));
        }
        if rendered.scale < 1.0 {
            text.push_str(&format!(
                "\nShown at {:.0}% of recording pixels; crop to see detail.",
                rendered.scale * 100.0
            ));
        }
        let mut content: Vec<ContentBlock> =
            rendered.frames.iter().map(|(_, j)| base64_jpeg(j)).collect();
        content.push(ContentBlock::text(text));
        CallToolResult::success(content)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for SnapServer {
    fn get_info(&self) -> ServerConfig {
        server_info()
    }
}

/// What this server says about itself on `initialize`: name and tools capability.
pub fn server_info() -> ServerConfig {
    ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
        Implementation::new(MCP_SERVER_NAME, env!("CARGO_PKG_VERSION")),
    )
}

/// Where the MCP server listens in production: loopback only.
pub fn local_addr(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

/// Allows a request with no `Origin`, or one from this server's own loopback origin.
fn origin_allowed(origin: Option<&[u8]>, port: u16) -> bool {
    match origin {
        None => true,
        Some(o) => {
            o == format!("http://127.0.0.1:{port}").as_bytes()
                || o == format!("http://localhost:{port}").as_bytes()
        }
    }
}

/// The `/mcp` endpoint with the Origin check, for a server listening on `port`.
pub fn router(deps: McpDeps, port: u16) -> Router {
    let service: StreamableHttpService<SnapServer, LocalSessionManager> =
        StreamableHttpService::new(
            move || Ok(SnapServer::new(deps.clone())),
            Default::default(),
            StreamableHttpServerConfig::default(),
        );
    Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn(
            move |req: Request, next: Next| async move {
                if origin_allowed(
                    req.headers().get(header::ORIGIN).map(|v| v.as_bytes()),
                    port,
                ) {
                    next.run(req).await
                } else {
                    (StatusCode::FORBIDDEN, "Origin not allowed").into_response()
                }
            },
        ))
}

/// Serves on an already bound listener.
pub async fn serve_on(listener: tokio::net::TcpListener, deps: McpDeps) -> anyhow::Result<()> {
    let port = listener.local_addr()?.port();
    axum::serve(listener, router(deps, port)).await?;
    Ok(())
}

/// Binds `addr` (production: [`local_addr`]) and serves until the runtime stops.
pub async fn serve(addr: SocketAddr, deps: McpDeps) -> anyhow::Result<()> {
    serve_on(tokio::net::TcpListener::bind(addr).await?, deps).await
}

#[cfg(test)]
mod time_tests {
    use super::parse_time;

    #[test]
    fn parse_time_accepts_both_forms_and_refuses_seconds_past_59() {
        assert_eq!(parse_time("0:05.0"), Some(5_000));
        assert_eq!(parse_time("5.0"), Some(5_000));
        assert_eq!(parse_time(" 1:05.5 "), Some(65_500));
        assert_eq!(parse_time("85"), Some(85_000));
        assert_eq!(parse_time("1:85"), None);
        assert_eq!(parse_time("0:60"), None);
        assert_eq!(parse_time("-1"), None);
        assert_eq!(parse_time("abc"), None);
        // What the error text says.
        assert_eq!(parse_time("5:00.0"), Some(300_000));
        assert_eq!(parse_time("0:50"), Some(50_000));
        assert!(!super::TIME_ERROR.contains("not"));
        // Too big for milliseconds: refused, not wrapped.
        assert_eq!(parse_time("307445734561826:00"), None);
        assert_eq!(parse_time(&format!("{}:00", u64::MAX)), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::model::{Format, Source, Trim};

    fn media(audio: Audio, muted: Muted) -> Media {
        Media {
            source: Source::Display { id: 1 },
            duration_ms: 10_000,
            width: 10,
            height: 10,
            fps: 30,
            audio,
            mic_stopped_ms: None,
            mic_started_ms: None,
            computer_started_ms: None,
            format: Format::Mp4,
            trim: Trim {
                start_ms: 0,
                end_ms: 10_000,
            },
            export: Export::Ready,
            clicks: vec![],
            motion: vec![],
            clicks_unseen: false,
            muted,
            opened_from: None,
            scratch: false,
            skipped_editor: false,
        }
    }

    const COMPUTER: Muted = Muted {
        mic: false,
        computer: true,
    };
    const MIC: Muted = Muted {
        mic: true,
        computer: false,
    };
    const BOTH: Muted = Muted {
        mic: true,
        computer: true,
    };

    #[test]
    fn muted_take_has_no_untrimmed_path() {
        let take = std::path::Path::new("/r/take.mov");
        let m = media(Audio::Both, COMPUTER);
        assert_eq!(untrimmed_text(&m, take), "");
        assert_eq!(
            kept_audio_text(&m),
            "microphone; computer audio muted after recording"
        );
        let m = media(Audio::Both, MIC);
        assert_eq!(untrimmed_text(&m, take), "");
        assert_eq!(
            kept_audio_text(&m),
            "computer; microphone muted after recording"
        );
    }

    #[test]
    fn both_muted_reads_no_sound() {
        let m = media(Audio::Both, BOTH);
        assert_eq!(
            kept_audio_text(&m),
            "none (microphone and computer audio muted after recording)"
        );
    }

    #[test]
    fn muted_mic_on_a_mic_only_take_reads_none() {
        let m = media(Audio::Mic, MIC);
        assert_eq!(
            kept_audio_text(&m),
            "none (microphone muted after recording)"
        );
    }

    #[test]
    fn mic_lost_rule_applies_first_then_the_mutes() {
        let mut m = media(Audio::Both, COMPUTER);
        m.mic_stopped_ms = Some(4_000);
        assert_eq!(
            kept_audio_text(&m),
            "microphone until 0:04.0; computer audio muted after recording"
        );
        // A muted mic is muted after recording wherever it stopped.
        let mut m = media(Audio::Both, MIC);
        m.mic_stopped_ms = Some(4_000);
        assert_eq!(
            kept_audio_text(&m),
            "computer; microphone muted after recording"
        );
    }

    /// The mic lost before the kept range and computer audio muted: no sound is left.
    #[test]
    fn mic_lost_before_the_range_and_computer_muted_reads_none() {
        let mut m = media(Audio::Both, COMPUTER);
        m.trim.start_ms = 5_000;
        m.mic_stopped_ms = Some(4_000);
        assert_eq!(
            kept_audio_text(&m),
            "none (computer audio muted after recording)"
        );
    }

    /// A muted flag for a source the take never had is a stray: the answer is as unmuted,
    /// the untrimmed take named, in the audio text and the take line alike.
    #[test]
    fn a_stray_mute_is_no_mute() {
        let take = std::path::Path::new("/r/take.mov");
        let m = media(Audio::Mic, COMPUTER);
        assert_eq!(kept_audio_text(&m), "microphone");
        assert_eq!(untrimmed_text(&m, take), " Untrimmed take: /r/take.mov.");
        let mut failed = m.clone();
        failed.export = Export::Failed {
            reason: "disk full".into(),
        };
        assert_eq!(
            not_ready_text(&failed, take).as_deref(),
            Some("The screen recording could not be saved: disk full. Its take is at /r/take.mov.")
        );
    }

    #[test]
    fn unmuted_take_answer_is_unchanged() {
        let take = std::path::Path::new("/r/take.mov");
        let m = media(Audio::Both, Muted::default());
        assert_eq!(untrimmed_text(&m, take), " Untrimmed take: /r/take.mov.");
        assert_eq!(kept_audio_text(&m), "microphone and computer");
    }

    #[test]
    fn a_source_turned_on_mid_take_says_from_when() {
        let mut m = media(Audio::Mic, Muted::default());
        m.mic_started_ms = Some(2_000);
        assert_eq!(kept_audio_text(&m), "microphone from 0:02.0");
        m.trim.start_ms = 1_000;
        assert_eq!(kept_audio_text(&m), "microphone from 0:01.0");
        m.trim.start_ms = 3_000;
        assert_eq!(kept_audio_text(&m), "microphone");
        // Turned on while paused, then stopped: not in the kept range.
        m.trim.start_ms = 0;
        m.trim.end_ms = 2_000;
        assert_eq!(kept_audio_text(&m), "none");
        m.trim.end_ms = 1_500;
        assert_eq!(kept_audio_text(&m), "none");

        let mut m = media(Audio::Both, Muted::default());
        m.computer_started_ms = Some(4_000);
        assert_eq!(kept_audio_text(&m), "microphone, and computer from 0:04.0");

        let mut m = media(Audio::Mic, Muted::default());
        m.mic_started_ms = Some(2_000);
        m.mic_stopped_ms = Some(8_000);
        assert_eq!(kept_audio_text(&m), "microphone from 0:02.0 until 0:08.0");

        let mut m = media(Audio::Both, Muted::default());
        m.mic_started_ms = Some(2_000);
        m.computer_started_ms = Some(4_000);
        assert_eq!(
            kept_audio_text(&m),
            "microphone from 0:02.0, and computer from 0:04.0"
        );

        let mut m = media(Audio::Both, MIC);
        m.computer_started_ms = Some(4_000);
        assert_eq!(
            kept_audio_text(&m),
            "computer from 0:04.0; microphone muted after recording"
        );
    }
}
