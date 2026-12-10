//! Token test, arm C (scripts/eval/recording-tokens): the app's own MCP server
//! (`SnapServer`, the same tools and rendering) over stdio, without the GUI app, serving the
//! recordings in a captures folder with one of them set as the latest capture.
//!
//! ```text
//! mcp_eval_stdio CAPTURES_DIR REC_DIR
//! ```
//! `REC_DIR` is a `rec_<id>` folder (a name inside `CAPTURES_DIR`, or a path). Its record is
//! set as latest with `captured_at` moved to now (in memory only), as if the person had just
//! recorded it, so `get_latest_capture`'s default 15-minute window finds it. No phone is ever
//! connected, so `request_photo` / `request_video` only wait out their timeout.
//! Only MCP JSON-RPC goes to stdout.

use std::path::PathBuf;
use std::sync::Arc;

use rmcp::ServiceExt;
use snaptocursor::delivery::LatestCapture;
use snaptocursor::mcp_server::{McpDeps, SnapServer};
use snaptocursor::media::PlatformMedia;
use snaptocursor::notify::NoNotifier;
use snaptocursor::phone_server::Presence;
use snaptocursor::queue::Queue;
use snaptocursor::store::{CaptureKind, Store};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: mcp_eval_stdio CAPTURES_DIR REC_DIR";
    let captures = PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!(usage))?);
    let rec = PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!(usage))?);
    let rec_dir = if rec.is_absolute() { rec } else { captures.join(rec) };

    let mut record = Store::read_recording_record(&rec_dir)
        .map_err(|e| anyhow::anyhow!("{}: {e}", rec_dir.display()))?;
    anyhow::ensure!(record.kind == CaptureKind::Recording, "not a recording");
    record.captured_at = chrono::Utc::now();
    let latest = Arc::new(LatestCapture::default());
    latest.set(record);

    let mut deps = McpDeps::new(
        Queue::new(),
        Arc::new(PlatformMedia),
        Arc::new(Presence::default()),
        Arc::new(NoNotifier),
        latest,
    );
    deps.captures_dir = Some(captures);
    let running = SnapServer::new(deps)
        .serve(rmcp::transport::stdio())
        .await?;
    running.waiting().await?;
    Ok(())
}
