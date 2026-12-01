# MCP client timeouts

SnapToCursor's tools block until the person captures, declines, or the wait ends. The default wait is 300 s (`DEFAULT_TIMEOUT_SECS` in `config.rs`). A call can ask for 10–3600 s with `timeout_seconds`. While a call waits, the app sends a `notifications/progress` every 10 s, but only if the client's request carries a `progressToken`. When the wait ends with no capture, the tool returns "No capture yet; the request is still open on the phone. To keep waiting, call wait_for_capture with request_id …". The request stays open on the phone.

This page records how long each client lets one of these calls run before it gives up.

## Results

| Client | Version | Transport | Asked for | Gave up / returned at | What it returned | Progress kept it alive? |
|---|---|---|---|---|---|---|
| Claude Code CLI (`claude -p`) | 2.1.267 | HTTP `http://127.0.0.1:47801/mcp` | `timeout_seconds: 900` | did not give up; returned at 900.0 s (SnapToCursor's own wait) | "No capture yet; the request is still open on the phone. To keep waiting, call wait_for_capture with request_id …" | progress arrived every 10 s (it sends a `progressToken`). Not tested: whether it would give up without progress |
| Claude desktop app | | stdio (`--mcp-stdio`) | `timeout_seconds: 900` | owner to measure | owner to measure | owner to measure |
| Cursor | | HTTP | `timeout_seconds: 900` | owner to measure | owner to measure | owner to measure |

Claude Code CLI measurement, 2026-12-01, debug build at 9d455b7:
- Probe process started at 20:26:21Z. The CLI dispatched `request_photo` at 20:26:27.71Z, and it returned at 20:41:27.72Z, which is 900.0 s (debug log: `completed successfully in 15m 0s`, `durationMs=900020`). The process exited 0 at 20:41:31Z, 910 s after it started.
- During the wait, the CLI's debug log printed "Tool 'request_photo' still running (Ns elapsed)" every 30 s. No error or timeout appeared. The CLI logs `timeoutMs: 60000` for its HTTP transport, but that didn't cut this call off.
- Progress, checked in a separate 30 s call through a logging loopback proxy (`--mcp-config`/`--strict-mcp-config`; the user's MCP config was unchanged): the CLI's `tools/call` carries `_meta.progressToken: 1`, and the app sent `notifications/progress` at 10 s and 20 s ("Waiting for the person to capture…", `total: 30`), then the result at 30 s.
- Claude Code has an `MCP_TOOL_TIMEOUT` env var for tool calls. It was unset here. If someone sets it below the requested wait, the CLI gives up at that value instead.

**Default kept at 300 s.** No measured client gives up before 300 s. If the desktop app or Cursor turns out to give up earlier, lower `DEFAULT_TIMEOUT_SECS` below that client's limit (keep it ≥ 60). Also update the "default 300" in the tool argument descriptions in `src/mcp_server.rs`, and any test in `tests/mcp_tools.rs` that relies on the default.

## How to measure a client

Run a debug build: `apps/desktop/src-tauri/target/debug/snaptocursor`. A debug build never registers a login item, and keeps its data (pairing token, captures) in `~/Library/Application Support/SnapToCursor-dev`; the release app uses `SnapToCursor`. Or use the release install. Don't capture anything on the phone. If the page is open, leave the card alone until the call ends, then decline it.

Paste this prompt, and note the clock time when you send it:

```
Call the snaptocursor request_photo tool once with prompt 'timeout probe — do not capture' and timeout_seconds 900. Report exactly what the tool returned and nothing else.
```

Then record:
- the time the client shows a result or an error, measured from when you sent the prompt
- the exact text: either SnapToCursor's "No capture yet…" at about 900 s, or the client's own timeout error
- whether the client showed progress ("Waiting for the person to capture…"), or other signs of life, while waiting

If the client returns at about 900 s with "No capture yet…", it doesn't give up. If it errors earlier, that time is its limit.

### Claude desktop app

The desktop app starts local MCP servers as commands, so use the stdio form. Copy it from Settings → "Copy stdio config", or add it to `~/Library/Application Support/Claude/claude_desktop_config.json` yourself:

```json
{
  "mcpServers": {
    "snaptocursor": {
      "command": "/Applications/SnapToCursor.app/Contents/MacOS/snaptocursor",
      "args": ["--mcp-stdio"]
    }
  }
}
```

With a debug build, use `…/apps/desktop/src-tauri/target/debug/snaptocursor` as the command instead.
1. Restart the desktop app.
2. Check that the `snaptocursor` tools show in the tools menu.
3. Start a new chat and paste the prompt. Allow the tool when asked.

The stdio shim relays progress from the app to the client, so this also tests progress through the shim.

### Cursor

Add the HTTP server to `~/.cursor/mcp.json`, or to the project's `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "snaptocursor": { "url": "http://127.0.0.1:47801/mcp" }
  }
}
```

1. Check Cursor Settings → MCP: `snaptocursor` is enabled, with three tools.
2. Open an Agent chat and paste the prompt. Approve the tool call, or allow it to run automatically.

If Cursor shows a timeout error, record the elapsed time and the error text.
