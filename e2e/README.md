# iPhone end-to-end checks

These checks drive the real phone page on a real iPhone, in Chrome (required) and Safari, against a debug build of SnapToCursor on this Mac.

```sh
e2e/run.sh                                  # Chrome, every scenario
E2E_BROWSERS="chrome safari" e2e/run.sh     # both browsers
e2e/run.sh photo video                      # some scenarios (pair always runs first)
```

`run.sh` does the following:
1. Builds the phone page and `cargo build`.
2. Starts `target/debug/snaptocursor`, unless a debug app already answers on `127.0.0.1:47801/debug/status`.
3. Builds the UI tests with `xcodebuild build-for-testing -allowProvisioningUpdates`.
4. Runs the scenarios, prints a summary, and stops the app.

Every external command is bounded with `perl -e 'alarm N; exec …'`. Output goes to `e2e/out/`, which is gitignored:
- per-test logs (redacted)
- `summary-<browser>.json`
- on failure, `<browser>-<test>-attachments/`: a screenshot plus the browser's element tree

## Scenarios

| name | phone (XCUITest) | Mac (orchestrator) checks |
|---|---|---|
| pair | opens the pairing URL; badge "Connected" | `/debug/status` gives `phone_connected: true` |
| photo | card shows; Take photo → shutter → Use Photo; sending starts at once (no Send button) | `request_photo` returns 1 JPEG, long edge ≤ 1568, and "Photo saved at" |
| decline | types a reason, then Decline | result is `The person declined: <reason>` |
| cancel | Take photo → shutter → Use Photo → Cancel while sending; card is back at Take photo; then Decline | capture bodies are stalled (`/debug/capture-stall`) so Cancel lands mid-upload; after Cancel the call hasn't returned, the request is still pending and no `.part` file is left; result is `The person declined: <reason>` |
| video | Record video → about 3 s → stop → Use Video; sending starts at once | `request_video` returns 6 JPEG frames and "Video saved at … (n s)" |
| owner capture | phone sends a photo on its own (not for a request) | `get_latest_capture` returns 1 JPEG and "Photo saved at"; with nothing sent, "No photo or video from the phone in the last 15 minutes." |
| liveness | badge goes "Reconnecting…", then "Connected" again | SSE writes are paused for 25 s; presence goes false, then true |
| unpair | not-paired message is shown | revoke (the settings command path); message within 5 s; presence drops; re-pair with the new URL |

Each scenario is its own UI test, `E2EUITests/test<Name>`, so it can run alone. The tests print `E2E-MARK …` lines; the orchestrator reacts to them, e.g. by pausing or revoking once the page is connected.

## Layout

- `ios/E2E.xcodeproj` holds one UI-test bundle, `dev.snaptocursor.e2e.uitests`. It has no host app; the tests drive the browser by bundle id.
  - Signing is automatic with the Personal Team `JY279B9GCP` (override it with `E2E_TEAM`).
  - Chrome opens the URL through `googlechrome://`. Safari has no http scheme, and the phone's default browser is Chrome, so the URL is typed into Safari's address bar.
- `mac/orchestrator.mjs` is Node with built-ins only, and runs on Node 22 and 24. It talks to the app over:
  - MCP at `http://127.0.0.1:47801/mcp`
  - the phone API (`/api/state`, with the token)
  - the debug hooks (see below)

  It reads the pairing token from `~/Library/Application Support/SnapToCursor-dev/pairing-token`. Debug builds use `SnapToCursor-dev`; only the release app uses `SnapToCursor`, so a run never touches the owner's pairing or captures. A phone paired with the release app has to pair again with the debug app. Failure screenshots can show the token.. It builds the URL the way the app does: `http://<LocalHostName>.local:47800/?t=…`. Set `E2E_PAIRING_HOST` to use an IP instead.
- Debug hooks live in `apps/desktop/src-tauri/src/debug_hooks.rs` and exist only under `cfg(debug_assertions)`. They're served on the loopback MCP listener, never on the phone port. Any request with an `Origin` header is refused.
  - `POST /debug/sse-pause?secs=N`
  - `POST /debug/capture-stall?secs=N` (0 ends it)
  - `POST /debug/revoke`
  - `GET /debug/status`

## The token

The orchestrator never prints the pairing token. Every line it prints or writes passes through a redactor (`t=…redacted`).

XCUITest itself logs the URL it opens for Chrome, token included, in the xcresult bundle. It truncates typed text, so the URL typed into Safari isn't logged in full. The orchestrator deletes each xcresult after exporting the failure attachments, and drops screen recordings from the export. Set `E2E_KEEP_XCRESULT=1` to keep them for debugging. Treat kept bundles as secret, and unpair afterwards.

## Other env vars

`E2E_DEVICE` (UDID; defaults to the owner's iPhone 15 Pro), `E2E_BROWSER` (orchestrator) / `E2E_BROWSERS` (run.sh), `E2E_PHONE_PORT`, `E2E_MCP_PORT`, `E2E_OUT`.

## One-time setup (owner, on the phone)

1. **Developer Mode** on: Settings → Privacy & Security → Developer Mode. The phone restarts.
2. The phone is paired with this Mac in Xcode, over USB or the same Wi-Fi. `xcrun devicectl list devices` shows it as `available (paired)`.
3. **UI automation** allowed: Settings → Developer → Enable UI Automation.
4. **Trust the developer certificate** after the first install. The first run fails with "Developer App Certificate is not trusted". Go to Settings → General → VPN & Device Management → "Apple Development: …" → Trust.
5. **Camera access** granted to Chrome, and to Safari for Safari runs. Take one photo from the phone page by hand once, so the permission prompt doesn't appear during a run.
6. Mac and iPhone are on the same Wi-Fi, and the owner's release or dev SnapToCursor isn't running. Ports 47800 and 47801 must be free, or held by a debug build.

The camera takes real pictures of whatever is in front of it. Keep the phone unlocked, and set Auto-Lock to Never during a run.

## Limits

- Liveness is faked by pausing the app's SSE writes. Real Wi-Fi loss can't be tested here, because the device tunnel itself runs over Wi-Fi. So the Mac-side TCP drop (`TCP_RXT_CONNDROPTIME` 15 s) isn't exercised.
- Free Personal Team provisioning profiles expire after 7 days. `-allowProvisioningUpdates` renews them on the next build.
