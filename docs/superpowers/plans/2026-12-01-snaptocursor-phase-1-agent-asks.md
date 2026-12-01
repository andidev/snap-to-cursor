# SnapToCursor Phase 1 (Agent Asks) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An agent calls `request_photo` / `request_video`; the paired iPhone shows the request; the owner captures it with the native camera; the agent receives the image (or frames) plus the file path.

**Architecture:** A Tauri 2 menu-bar app on the Mac runs two servers in one process: a token-protected phone server on the LAN (serves an embedded React phone page, takes uploads, pushes pending requests over SSE) and an MCP server on `127.0.0.1` (Streamable HTTP, plus a `--mcp-stdio` shim mode of the same binary). A shared request queue connects them; a capture store and a macOS media backend turn uploads into agent-sized JPEGs and video frames.

**Tech Stack:** Rust (Tauri 2, tokio, axum, rmcp, image, objc2 AVFoundation/ImageIO bindings), TypeScript + React 19.2.3 + Vite 8 + Tailwind 4 + vitest 4, pnpm 10.29.3 workspace, Node 24.

**Spec:** `docs/superpowers/specs/2026-12-01-snaptocursor-design.md` (phase 1 only; phase 2 delivery gets its own plan).

## Global Constraints

- Name is final: `SnapToCursor`; bundle id `dev.andidev.snaptocursor`; MCP server name `snaptocursor`; all three are constants in `config.rs`, used everywhere.
- iPhone **Chrome is a must**, Safari second. If capture fails in Chrome, stop and investigate (time-boxed) before other work; Safari-only is not acceptable.
- Same Wi-Fi only; phone server is plain HTTP on the LAN; every `/api/*` call needs the pairing token.
- MCP endpoint binds `127.0.0.1` only and rejects any `Origin` other than absent, `http://127.0.0.1:<port>`, `http://localhost:<port>` (403).
- Capture on the phone uses `<input type="file" accept="image/*" capture="environment">` / `accept="video/*"`; no `getUserMedia`.
- Returned images: JPEG, long edge ≤ 1568 px. Video: default 6 frames, evenly spread over the whole video. Upload cap 1 GB (1 073 741 824 bytes), streamed to disk.
- Default tool wait 300 s; progress notification at least every 10 s while waiting.
- Every phone-page failure says on screen what failed; nothing fails silently.
- Neutral wording everywhere the agent or phone shows text: "the agent", never "Claude".
- Launch at login on by default; app is single-instance; no Dock icon (menu bar only).
- Web versions as in vibe-pos: react/react-dom 19.2.3, vite ^8.3.2, tailwindcss + @tailwindcss/vite ^4.3.3, typescript ^7.0.2, vitest ^4.1.11.

## Review Focus

1. **Mac changes IP / Wi-Fi drops while the page is open** — page shows "Reconnecting…", reconnects SSE by itself, pending list recovers. Test in Task 6.
2. **Two agents ask at once** — both requests show; a capture resolves only the request it was sent for. Test in Task 4.
3. **Upload cut off mid-way** (phone locks, Wi-Fi drops) — no partial file left, request stays pending, phone shows retry. Test in Task 3.
4. **Capture arrives after the agent's call ended** — held, `wait_for_capture` returns it; a capture for a declined/unknown request gets 409/404 and the phone says so. Tests in Tasks 4 and 6.
5. **Odd tool arguments** (empty prompt, `frames: 500`, `timeout_seconds: 0`) — empty/whitespace prompt is a tool error; `frames` clamps to 1..=12; `timeout_seconds` clamps to 10..=3600; `prompt` truncates at 500 chars. Test in Task 7.

---

## File Structure

```
package.json, pnpm-workspace.yaml        pnpm workspace (apps/*), root scripts
apps/phone/                              phone page (Vite + React), built to dist/, embedded in the Rust binary
  src/main.tsx, src/App.tsx              shell: connection badge, banner, request list
  src/api.ts                             token, base URL, fetch/XHR upload, EventSource with reconnect
  src/errors.ts                          upload/connection failure → on-screen message
  src/RequestCard.tsx                    one pending request: capture input, preview, send/retake, decline
  src/ConnectionBadge.tsx
  test/*.test.ts(x)                      vitest + testing-library (jsdom)
apps/settings/                           settings window UI (Vite + React), Tauri frontendDist
  src/App.tsx                            QR, status, setup snippets, revoke, launch at login
apps/desktop/src-tauri/
  Cargo.toml, tauri.conf.json, build.rs, capabilities/default.json
  src/main.rs                            arg dispatch: --mcp-stdio → shim, else app
  src/app.rs                             Tauri builder: tray, single-instance, autostart, accessory policy, starts servers
  src/config.rs                          constants + Paths
  src/pairing.rs                         token load/create/revoke, pairing URLs
  src/hostname.rs                        Bonjour LocalHostName + LAN IP fallback
  src/store.rs                           streamed save, sidecar JSON, CaptureRecord
  src/queue.rs                           request queue, waits, held outcomes, events
  src/media/mod.rs                       MediaBackend trait, to_agent_jpeg
  src/media/macos.rs                     ImageIO decode (incl. HEIC), AVFoundation frames + duration
  src/phone_server.rs                    axum router, token middleware, SSE, presence
  src/mcp_server.rs                      rmcp tools, progress, origin check, results
  src/stdio_shim.rs                      stdio ↔ HTTP proxy, launch-and-wait, not-running fallback
  src/notify.rs                          Notifier trait + Tauri notification impl
  src/commands.rs                        Tauri commands for the settings window
  tests/fixtures/                        sample.jpg, sample.heic, sample.mov (from scripts/make-fixtures.sh)
scripts/make-fixtures.sh                 generates the fixtures with sips + a Swift AVAssetWriter snippet
docs/client-timeouts.md                  measured per-client tool-call limits (Task 10)
```

---

### Task 1: Workspace and menu-bar app skeleton

**Files:**
- Create: `package.json`, `pnpm-workspace.yaml`, `.gitignore`, `apps/desktop/src-tauri/*` (Cargo.toml, tauri.conf.json, build.rs, capabilities/default.json, src/main.rs, src/app.rs, src/config.rs), `apps/settings/` (Vite React app, placeholder App.tsx)
- Test: `apps/desktop/src-tauri/src/config.rs` (unit tests module)

**Interfaces:**
- Produces:
  - `config::{APP_NAME: &str = "SnapToCursor", BUNDLE_ID: &str = "dev.andidev.snaptocursor", MCP_SERVER_NAME: &str = "snaptocursor", PHONE_PORT: u16 = 47800, MCP_PORT: u16 = 47801, MAX_UPLOAD_BYTES: u64 = 1_073_741_824, IMAGE_LONG_EDGE: u32 = 1568, DEFAULT_FRAMES: u32 = 6, DEFAULT_TIMEOUT_SECS: u64 = 300, PROGRESS_EVERY_SECS: u64 = 10, REQUEST_TTL_SECS: u64 = 3600}`
  - `config::Paths { data_dir: PathBuf, captures_dir: PathBuf, token_file: PathBuf, settings_file: PathBuf }` and `Paths::under(root: &Path) -> Paths` (tests use a temp root; the app uses `~/Library/Application Support/SnapToCursor`).
  - `config::Ports { phone: u16, mcp: u16 }` and `Ports::load(settings_file: &Path) -> Ports`: reads optional `{"phone_port": n, "mcp_port": n}` from `settings.json`, defaults to `PHONE_PORT`/`MCP_PORT` (spec: fixed default port, configurable if taken).
  - root scripts: `pnpm dev` (tauri dev), `pnpm build`, `pnpm test` (vitest in all apps + `cargo test`).

- [ ] **Step 1:** Owner installs Rust if missing (`rustc` is not on this Mac): `brew install rustup && rustup-init -y` or the rustup.rs installer. Verify: `rustc --version` prints 1.8x+. Then `cargo install tauri-cli --version "^2" --locked`; verify `cargo tauri --version` prints `tauri-cli 2.x`.
- [ ] **Step 2:** Write failing tests `paths_under_root_layout` (`Paths::under("/tmp/x")` gives `captures_dir == /tmp/x/captures`, `token_file == /tmp/x/pairing-token`, `settings_file == /tmp/x/settings.json`) and `ports_default_and_override` (missing file → 47800/47801; `{"phone_port":5000}` → 5000/47801).
- [ ] **Step 3:** Run `cargo test -p snaptocursor paths_under_root_layout` (from `apps/desktop/src-tauri`). Expected: FAIL (no `Paths`).
- [ ] **Step 4:** Scaffold the workspace (`packageManager: "pnpm@10.29.3"`), the Tauri app (identifier = `BUNDLE_ID`, `frontendDist: ../../settings/dist`, no default window opened at launch; settings window created on demand), `config.rs`. In `app.rs`: `tauri-plugin-single-instance` (second launch focuses settings), `tauri-plugin-autostart` enabled on first run, `ActivationPolicy::Accessory`, tray icon with menu items "Settings…", "Open captures folder", "Quit".
- [ ] **Step 5:** Run `cargo test` → PASS; `pnpm dev` → a tray icon appears, no Dock icon, "Settings…" opens the placeholder window, "Quit" exits.
- [ ] **Step 6:** Commit `feat: workspace and menu-bar app skeleton`.

---

### Task 2: Capture gate — real iPhone Chrome uploads a photo and a video

The riskiest part goes first (spec: *Testing*). Minimal page + upload route; no queue, no pairing yet.

**Files:**
- Create: `apps/phone/` (Vite React app; `src/main.tsx`, `src/App.tsx` with two capture controls), `apps/desktop/src-tauri/src/store.rs`, `apps/desktop/src-tauri/src/phone_server.rs`
- Test: `apps/desktop/src-tauri/src/store.rs` (unit), `apps/desktop/src-tauri/tests/phone_upload.rs`

**Interfaces:**
- Produces:
  - `store::CaptureKind { Photo, Video }` (serde `"photo"`/`"video"`)
  - `store::CaptureRecord { request_id: Option<String>, kind: CaptureKind, path: PathBuf, mime: String, bytes: u64, captured_at: chrono::DateTime<Utc>, prompt: Option<String> }` (serde)
  - `store::Store::new(captures_dir: PathBuf) -> Store`
  - `store::Store::save_stream<S>(&self, meta: SaveMeta, body: S, max_bytes: u64) -> Result<CaptureRecord, StoreError>` where `S: Stream<Item = Result<Bytes, E>> + Unpin`, `SaveMeta { request_id: Option<String>, kind: CaptureKind, mime: String, original_name: String, prompt: Option<String> }`, `StoreError { TooLarge, Aborted, Io(std::io::Error) }`
  - `phone_server::router(state: PhoneState) -> axum::Router`; `PhoneState` holds `Arc<Store>` (grows in later tasks). Assets embedded from `apps/phone/dist` (e.g. `rust-embed`); `GET /` serves `index.html`.
  - Temporary route `POST /api/upload` (multipart field `file`) → `201` + `CaptureRecord` JSON. Task 6 replaces it.

- [ ] **Step 1:** Failing tests in `store.rs`:
  - `saves_stream_and_sidecar`: 3 chunks → file exists with those bytes; `<file>.json` sidecar deserializes to the returned record; name matches `^\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}_photo_[a-z0-9]{6}\.jpg$`.
  - `too_large_leaves_nothing`: `max_bytes = 10`, 11 bytes → `Err(TooLarge)`, captures dir empty (no `.part`).
  - `aborted_stream_leaves_nothing`: stream yields `Err` after 1 chunk → `Err(Aborted)`, dir empty. *(Review Focus 3)*
- [ ] **Step 2:** `cargo test store::` → FAIL.
- [ ] **Step 3:** Implement `Store::save_stream`: write to `<name>.part`, enforce `max_bytes` while streaming, rename on success, remove `.part` on any error. Extension from `mime` (`image/jpeg`→jpg, `image/heic`→heic, `image/png`→png, `video/quicktime`→mov, `video/mp4`→mp4, else from `original_name`).
- [ ] **Step 4:** `cargo test store::` → PASS.
- [ ] **Step 5:** Failing integration test `tests/phone_upload.rs::multipart_upload_saves_file`: start `router` on an ephemeral port with a temp `Store`, POST multipart `file=sample bytes; type image/jpeg` → `201`, file on disk. Also `upload_over_cap_is_413` with a store cap of 10 bytes (make the cap a `PhoneState` field defaulting to `MAX_UPLOAD_BYTES`).
- [ ] **Step 6:** Implement the route with streaming multipart (no full-body buffering; raise axum's body limit to the cap). Wire `phone_server` into `app.rs`, bound to `0.0.0.0:<Ports.phone>`. If binding fails, the tray menu shows a disabled item "Port <n> is in use — change it in settings.json" and the app keeps running.
- [ ] **Step 7:** Phone page: two big buttons, "Take photo" and "Record video". Each is a `<label>` wrapping a real `<input type="file" accept="image/*" capture="environment">` (resp. `video/*`) — **no programmatic `.click()`**, so iOS always sees a direct user tap. On `change`: upload with `XMLHttpRequest` (for upload progress), show percent, then "Saved" or the HTTP status / network error text on screen.
- [ ] **Step 8:** `cargo test` and `pnpm --filter phone build` → PASS.
- [ ] **Step 9 — Gate (manual, owner):** run the app, open `http://<mac-ip>:47800/` in **Chrome on the iPhone**: take a photo → file in captures dir; record a 5 s video → `.mov` in captures dir. Repeat in Safari. Record results (device, iOS version, both browsers, pass/fail) in the commit message. **If Chrome fails: stop, investigate up to half a day (input attributes, label vs. overlay, page served over IP vs `.local`, iOS version), report findings to the owner before Task 3.**
- [ ] **Step 10:** Commit `feat: phone capture upload (gate passed on iPhone Chrome)`.

---

### Task 3: Pairing token and hostname

**Files:**
- Create: `apps/desktop/src-tauri/src/pairing.rs`, `apps/desktop/src-tauri/src/hostname.rs`
- Modify: `phone_server.rs` (token middleware), `apps/phone/src/api.ts` (new), `apps/phone/src/App.tsx`
- Test: `pairing.rs` unit, `tests/phone_auth.rs`, `apps/phone/test/api.test.ts`

**Interfaces:**
- Consumes: `config::Paths.token_file`
- Produces:
  - `pairing::Pairing::load_or_create(token_file: &Path) -> io::Result<Pairing>`; `Pairing::token(&self) -> String`; `Pairing::revoke(&self) -> io::Result<String>` (new token, persisted, file mode 0600); 32 random bytes, base64url.
  - `pairing::pairing_urls(host_local: Option<&str>, ip: Option<IpAddr>, port: u16, token: &str) -> Vec<String>` — `.local` URL first, then IP; each `http://<host>:<port>/?t=<token>`.
  - `hostname::local_host_name() -> Option<String>` (macOS `SCDynamicStoreCopyLocalHostName`, e.g. `Anders-MacBook-Pro`, used as `<name>.local`); `hostname::lan_ipv4() -> Option<Ipv4Addr>`.
  - Phone server: every `/api/*` route requires `Authorization: Bearer <token>` **or** `?t=<token>` (EventSource can't set headers); missing/wrong → `401`. Comparison is constant-time. `GET /` and assets need no token.
  - `api.ts`: `getToken(): string | null` reads `?t=` from `location.search`, falls back to `localStorage["stc.token"]`, saves to localStorage. The token **stays in the URL** so a bookmark or home-screen icon keeps working (iOS home-screen apps don't share Safari's storage).

- [ ] **Step 1:** Failing tests: `token_persists_across_loads`, `revoke_changes_token_and_persists`, `token_file_is_0600`; `pairing_urls_prefers_local_then_ip` (`Some("Mac")`, `192.168.1.5`, 47800, `"abc"` → `["http://Mac.local:47800/?t=abc", "http://192.168.1.5:47800/?t=abc"]`); `tests/phone_auth.rs`: `api_without_token_is_401`, `api_with_wrong_token_is_401`, `api_with_bearer_or_query_token_ok`, `index_needs_no_token`; `api.test.ts`: `reads token from query, then from localStorage`.
- [ ] **Step 2:** Run `cargo test` and `pnpm --filter phone test` → FAIL.
- [ ] **Step 3:** Implement `pairing.rs`, `hostname.rs`, the middleware, `api.ts`; phone page with no token or a `401` shows: "This phone isn't paired. Scan the QR code in SnapToCursor's settings on your Mac."
- [ ] **Step 4:** Run tests → PASS.
- [ ] **Step 5:** Commit `feat: pairing token and LAN address`.

---

### Task 4: Request queue

**Files:**
- Create: `apps/desktop/src-tauri/src/queue.rs`
- Test: `queue.rs` unit (tokio, `start_paused = true`)

**Interfaces:**
- Consumes: `store::{CaptureKind, CaptureRecord}`
- Produces:
  - `queue::PendingRequest { id: String, kind: CaptureKind, prompt: String, max_seconds: Option<u32>, frames: u32, created_at: DateTime<Utc> }` (serde; `id` = 8-char lowercase alphanumeric)
  - `queue::Outcome { Captured(CaptureRecord), Declined { reason: Option<String> } }`
  - `queue::WaitResult { Resolved(Outcome), StillPending }`
  - `queue::QueueError { Unknown, AlreadyResolved }`
  - `queue::Queue::new() -> Arc<Queue>`; `create(&self, kind, prompt: String, max_seconds: Option<u32>, frames: u32) -> PendingRequest`; `async wait(&self, id: &str, timeout: Duration) -> Result<WaitResult, QueueError>`; `resolve(&self, id: &str, outcome: Outcome) -> Result<(), QueueError>`; `pending(&self) -> Vec<PendingRequest>` (newest first); `subscribe(&self) -> broadcast::Receiver<()>` (fires on any change to `pending()`).
  - Semantics: a resolved outcome is held until one `wait` collects it, then removed. Pending requests and held outcomes are dropped after `REQUEST_TTL_SECS`.

- [ ] **Step 1:** Failing tests:
  - `wait_returns_capture_when_resolved` (resolve during wait).
  - `wait_times_out_still_pending_and_request_stays_listed`.
  - `capture_after_wait_timeout_is_held_for_next_wait` *(Review Focus 4)*.
  - `outcome_collected_once` (second wait → `Err(Unknown)`).
  - `two_requests_resolve_independently` *(Review Focus 2)*: create A and B, resolve B, `wait(A)` with 1 s → `StillPending`, `wait(B)` → B's record.
  - `resolve_twice_is_already_resolved`; `resolve_unknown_is_unknown`.
  - `pending_newest_first`; `subscribe_fires_on_create_and_resolve`.
  - `expires_after_ttl` (advance 3601 s → `pending()` empty, `wait` → `Unknown`).
- [ ] **Step 2:** `cargo test queue::` → FAIL.
- [ ] **Step 3:** Implement with a `Mutex<HashMap<String, Entry>>` plus a per-entry `tokio::sync::watch`/`Notify`; expiry swept lazily on each call.
- [ ] **Step 4:** `cargo test queue::` → PASS.
- [ ] **Step 5:** Commit `feat: request queue`.

---

### Task 5: Media — agent JPEGs, HEIC, video frames

**Files:**
- Create: `apps/desktop/src-tauri/src/media/mod.rs`, `src/media/macos.rs`, `scripts/make-fixtures.sh`, `apps/desktop/src-tauri/tests/fixtures/{sample.jpg,sample.heic,sample.mov}`
- Test: `apps/desktop/src-tauri/tests/media.rs`

**Interfaces:**
- Produces:
  - `media::MediaBackend` trait (`Send + Sync`): `decode(&self, path: &Path) -> anyhow::Result<image::DynamicImage>`; `video_frames(&self, path: &Path, n: u32) -> anyhow::Result<Vec<image::DynamicImage>>`; `video_duration_secs(&self, path: &Path) -> anyhow::Result<f64>`.
  - `media::macos::MacMedia` implements it (ImageIO for stills incl. HEIC, honoring EXIF orientation; AVFoundation `AVAssetImageGenerator` at times `(i + 0.5) * duration / n`, `appliesPreferredTrackTransform = true`).
  - `media::to_agent_jpeg(img: &DynamicImage) -> Vec<u8>`: downscale so the long edge ≤ `IMAGE_LONG_EDGE` (never upscale), JPEG quality 85.

- [ ] **Step 1:** Write `scripts/make-fixtures.sh`: 4032×3024 JPEG via `sips`, HEIC from it via `sips -s format heic`, and a 3 s 640×360 H.264 `.mov` whose frames are solid colors changing each second (Swift `AVAssetWriter` snippet run with `swift`). Run it; commit fixtures (each < 1 MB).
- [ ] **Step 2:** Failing tests: `jpeg_downscaled_to_1568_long_edge` (4032×3024 → 1568×1176); `small_image_not_upscaled` (800×600 stays); `heic_decodes`; `six_frames_spread_over_video` (n=6 → 6 images; frame 0 is the first second's color, frame 5 the last second's); `duration_about_3s` (2.9..3.1).
- [ ] **Step 3:** `cargo test --test media` → FAIL.
- [ ] **Step 4:** Implement `mod.rs` and `macos.rs` (objc2 crates: `objc2-av-foundation`, `objc2-image-io`, `objc2-core-graphics`, `objc2-foundation`; builder may pick equivalents).
- [ ] **Step 5:** `cargo test --test media` → PASS.
- [ ] **Step 6:** Commit `feat: agent-sized images and video frames`.

---

### Task 6: Phone page with pending requests

**Files:**
- Modify: `phone_server.rs` (request routes, SSE, presence; remove `/api/upload`), `apps/phone/src/App.tsx`, `src/api.ts`
- Create: `apps/phone/src/RequestCard.tsx`, `src/ConnectionBadge.tsx`, `src/errors.ts`
- Test: `tests/phone_requests.rs`, `apps/phone/test/{RequestCard.test.tsx,api.test.ts,errors.test.ts}`

**Interfaces:**
- Consumes: `Queue` (Task 4), `Store` (Task 2), token middleware (Task 3).
- Produces (HTTP, all token-protected):
  - `GET /api/state` → `{ pending: PendingRequest[] }`
  - `GET /api/events` → SSE; event `pending` with the full `PendingRequest[]` JSON on connect and on every queue change; comment heartbeat every 15 s.
  - `POST /api/requests/{id}/capture` (multipart `file`) → `201 {ok:true}`; `404` unknown; `409` already resolved; `413` too large; `415` when the MIME family doesn't match the request kind (`image/*` for photo, `video/*` for video).
  - `POST /api/requests/{id}/decline` body `{ reason?: string }` → `204`; `404`/`409` as above.
  - `phone_server::Presence` with `connected(&self) -> bool` = at least one open SSE stream (shared with Task 8).
- Produces (phone):
  - `api.ts`: `connectEvents(onPending: (p: PendingRequest[]) => void, onState: (s: "connected" | "reconnecting" | "unpaired") => void): () => void` — reconnects with backoff 1 s → 2 s → 5 s (cap); on `401` reports `"unpaired"` and stops.
  - `api.ts`: `uploadCapture(id: string, file: File, onProgress: (pct: number) => void): Promise<void>` (XHR); `decline(id: string, reason?: string): Promise<void>`.
  - `errors.ts`: `describeFailure(f: { status?: number; network?: boolean }): string` with exact copy:
    - network → "Can't reach your Mac. Check that it's on the same Wi-Fi and SnapToCursor is running."
    - 401 → "This phone isn't paired. Scan the QR code in SnapToCursor's settings on your Mac."
    - 404 → "This request is gone — the agent may have stopped waiting."
    - 409 → "This request was already answered."
    - 413 → "That file is too big (limit 1 GB)."
    - 415 → "That's the wrong kind of file for this request."
    - other → "Upload failed (error <status>). Try again."

- [ ] **Step 1:** Failing Rust tests in `tests/phone_requests.rs`: `capture_resolves_request_and_saves_file` (queue `wait` gets `Captured` with `request_id` and `prompt` set); `capture_for_declined_is_409` and `unknown_is_404` *(Review Focus 4)*; `photo_request_rejects_video_415`; `decline_resolves_with_reason`; `sse_sends_pending_on_connect_and_change`; `presence_true_while_sse_open_false_after`.
- [ ] **Step 2:** Failing phone tests: `RequestCard` shows the prompt and a video hint "about 10 s" when `max_seconds = 10`; picking a file shows a preview with Send / Retake; Send shows progress then "Sent to the agent"; a mocked 409 shows the 409 copy; Decline with a typed reason calls `decline(id, reason)`. `api.test.ts`: `reconnects after error and reports reconnecting then connected` with a fake EventSource *(Review Focus 1)*; `401 reports unpaired and stops`. `errors.test.ts`: each status → its exact copy.
- [ ] **Step 3:** Run `cargo test --test phone_requests` and `pnpm --filter phone test` → FAIL.
- [ ] **Step 4:** Implement the routes, SSE, `Presence`; `RequestCard` keeps the Task 2 `<label>`-wrapped input pattern (capture per kind); the page shows pending requests newest first, an empty state ("No requests right now. When an agent asks for a photo or video, it shows up here."), and `ConnectionBadge` (Connected / Reconnecting… / Not paired). Remove the temporary free-capture buttons and `/api/upload`.
- [ ] **Step 5:** Run both suites → PASS.
- [ ] **Step 6:** Manual on iPhone Chrome: create a request via a temporary debug tray item "Test request" (kept, labelled "Send test request"), capture, see it resolve; toggle the Mac's Wi-Fi off/on and watch Reconnecting… → Connected.
- [ ] **Step 7:** Commit `feat: phone page shows and answers agent requests`.

---

### Task 7: MCP server and tools

**Files:**
- Create: `apps/desktop/src-tauri/src/mcp_server.rs`, `src/notify.rs`
- Modify: `app.rs` (start MCP server on `127.0.0.1:<Ports.mcp>`, path `/mcp`; a bind failure is shown in the tray like the phone port)
- Test: `tests/mcp_tools.rs` (rmcp client over Streamable HTTP against an in-process server with a fake `MediaBackend` and fake `Notifier`)

**Interfaces:**
- Consumes: `Queue`, `MediaBackend`, `to_agent_jpeg`, `Presence`.
- Produces:
  - `notify::Notifier` trait: `notify(&self, title: &str, body: &str)`; `TauriNotifier` (tauri-plugin-notification).
  - `mcp_server::serve(addr: SocketAddr, deps: McpDeps) -> anyhow::Result<()>`, `McpDeps { queue, media: Arc<dyn MediaBackend>, presence, notifier: Arc<dyn Notifier> }`.
  - Tools (names, params, copy are exact):
    - `request_photo { prompt: string, timeout_seconds?: integer }` — description: "Ask the person at the computer to take a photo with their phone, for when you need to see something in the physical world. Phrase `prompt` as an instruction to a person, e.g. \"Photo of the router's front panel with all LEDs visible\". Blocks until they send it, decline, or the wait ends."
    - `request_video { prompt: string, max_seconds?: integer, frames?: integer, timeout_seconds?: integer }` — description: same first two sentences with "record a short video", plus "You receive still frames spread across the video and the path to the video file."
    - `wait_for_capture { request_id: string, timeout_seconds?: integer }` — description: "Keep waiting for a photo or video you already requested, using the request_id from an earlier result."
  - Results:
    - photo → `[Image(jpeg base64, "image/jpeg"), Text("Photo saved at <abs path>")]`
    - video → `frames` Images, then `Text("Video saved at <abs path> (<duration rounded to 0.1> s). The images are <n> frames spread evenly across it.")`
    - declined → `Text("The person declined: <reason>")` or `Text("The person declined without giving a reason.")`
    - still pending → `Text("No capture yet; the request is still open on the phone. To keep waiting, call wait_for_capture with request_id \"<id>\".")`
    - unknown id → error result `Text("Unknown or expired request_id \"<id>\".")`
  - Argument rules *(Review Focus 5)*: `prompt` trimmed; empty → error result "prompt must describe what to capture."; > 500 chars truncated; `frames` clamp 1..=12 (default 6); `timeout_seconds` clamp 10..=3600 (default 300).
  - While waiting: if the request carries a `progressToken`, send a progress notification every `PROGRESS_EVERY_SECS` (message "Waiting for the person to capture…").
  - On create: if `!presence.connected()`, `notifier.notify("An agent is asking for a photo"|"…for a video", prompt)`.
  - HTTP layer: bind `127.0.0.1` only; middleware rejects a non-allowed `Origin` with 403 (Global Constraints).

- [ ] **Step 1:** Failing tests: `photo_round_trip_returns_image_and_path` (call tool, resolve via queue from the test, assert one image block whose decoded long edge ≤ 1568 and a text block with the path); `video_returns_n_frames_and_path` (fake media returns 6 frames, duration 12.34 → "12.3 s"); `decline_text`; `timeout_returns_request_id_then_wait_for_capture_gets_it`; `progress_sent_while_waiting` (tokio paused clock, 25 s → ≥ 2 progress notifications); `notifies_when_no_phone_connected` and `does_not_notify_when_connected`; `empty_prompt_is_error`, `frames_clamped_to_12`, `timeout_clamped_to_10`; `foreign_origin_is_403`; `server_not_reachable_on_lan_ip` (connect to LAN IP:port fails).
- [ ] **Step 2:** `cargo test --test mcp_tools` → FAIL.
- [ ] **Step 3:** Implement with `rmcp` (server + `transport-streamable-http-server` features) on axum.
- [ ] **Step 4:** `cargo test --test mcp_tools` → PASS.
- [ ] **Step 5:** Manual: `claude mcp add --transport http --scope user snaptocursor http://127.0.0.1:47801/mcp`; in a new Claude Code session ask "use snaptocursor to get a photo of my desk"; capture on iPhone Chrome; Claude describes it.
- [ ] **Step 6:** Commit `feat: MCP tools request_photo, request_video, wait_for_capture`.

---

### Task 8: stdio shim

**Files:**
- Create: `apps/desktop/src-tauri/src/stdio_shim.rs`
- Modify: `main.rs` (if `--mcp-stdio` is in args, run the shim on a plain tokio runtime and never start Tauri or the single-instance plugin)
- Test: `tests/stdio_shim.rs`

**Interfaces:**
- Consumes: the MCP HTTP endpoint (Task 7); `config::{BUNDLE_ID, MCP_PORT}`.
- Produces: `stdio_shim::run(endpoint: Url, launcher: impl Fn() -> io::Result<()>, wait: Duration) -> anyhow::Result<()>` — serves MCP on stdin/stdout and forwards `tools/list` and `tools/call` (including progress notifications) to `endpoint`. If the endpoint refuses connections it calls `launcher` once (real: `open -b dev.andidev.snaptocursor`) and polls for up to `wait` (real: 10 s). If still unreachable it serves the same three tools locally, each returning `Text("SnapToCursor isn't running. Open it from Applications, then try again.")`.

- [ ] **Step 1:** Failing tests (spawn the built binary with `--mcp-stdio` and a test-only env override `SNAPTOCURSOR_MCP_URL`, drive it with an rmcp stdio client): `proxies_tools_list` (three tool names); `proxies_call_and_progress` (against an in-process Task 7 server); `not_running_returns_message` (no server, launcher no-op, wait 1 s).
- [ ] **Step 2:** `cargo test --test stdio_shim` → FAIL.
- [ ] **Step 3:** Implement (rmcp stdio server + rmcp HTTP client).
- [ ] **Step 4:** `cargo test --test stdio_shim` → PASS.
- [ ] **Step 5:** Commit `feat: stdio shim for stdio-only MCP clients`.

---

### Task 9: Settings window

**Files:**
- Create: `apps/desktop/src-tauri/src/commands.rs`
- Modify: `apps/settings/src/App.tsx`, `app.rs` (register commands, "Settings…" tray item)
- Test: `apps/settings/test/App.test.tsx`, `commands.rs` unit

**Interfaces:**
- Consumes: `Pairing`, `pairing_urls`, `hostname`, `Presence`, autostart plugin.
- Produces Tauri commands:
  - `get_status() -> Status { pairing_urls: Vec<String>, phone_connected: bool, mcp_url: String, stdio_command: String, launch_at_login: bool, captures_dir: String, problems: Vec<String> }` (`problems` = bind failures, shown at the top of the window) (`mcp_url` = `http://127.0.0.1:47801/mcp`; `stdio_command` = absolute path of the running binary)
  - `revoke_pairing() -> Vec<String>` (new URLs)
  - `set_launch_at_login(enabled: bool) -> ()`
  - `open_captures_folder() -> ()`
- UI (exact section titles): **Pair your phone** (QR of `pairing_urls[0]` via the `qrcode` npm package, the URLs as text below, "Phone connected" / "No phone connected"), **Connect an agent** (copy buttons for `claude mcp add --transport http --scope user snaptocursor http://127.0.0.1:47801/mcp`, the JSON `{"mcpServers":{"snaptocursor":{"url":"http://127.0.0.1:47801/mcp"}}}`, and the stdio JSON `{"mcpServers":{"snaptocursor":{"command":"<stdio_command>","args":["--mcp-stdio"]}}}`; note "Tools that only start a command use the stdio form; they launch SnapToCursor if it isn't running."), **General** (Launch at login toggle, Open captures folder), **Danger zone** ("Unpair phone" → confirm → `revoke_pairing`, QR refreshes).

- [ ] **Step 1:** Failing tests: `commands.rs` `status_contains_mcp_url_and_urls`; `App.test.tsx` (mock `@tauri-apps/api/core` `invoke`): renders the QR for the first URL, shows "No phone connected", copy buttons hold the exact strings, Unpair → confirm → calls `revoke_pairing` and re-renders the new URL.
- [ ] **Step 2:** Run `cargo test commands::` and `pnpm --filter settings test` → FAIL.
- [ ] **Step 3:** Implement; status polls every 2 s while the window is open.
- [ ] **Step 4:** Run both → PASS.
- [ ] **Step 5:** Manual: scan the QR with iPhone Chrome → page shows Connected and settings shows "Phone connected"; Unpair → phone shows the not-paired message.
- [ ] **Step 6:** Commit `feat: settings window`.

---

### Task 10: Client checks and release build

**Files:**
- Create: `docs/client-timeouts.md`, `docs/manual-checklist.md`
- Modify: `tauri.conf.json` (bundle `.app`/`.dmg`, version `0.1.0`)

- [ ] **Step 1:** Measure, for the Claude Code CLI, the Claude desktop app and Cursor: call `request_photo` with `timeout_seconds: 900`, don't capture, note when the client gives up (or that it doesn't) and whether progress kept it alive. Record a table in `docs/client-timeouts.md`. If a client gives up before 300 s, lower `DEFAULT_TIMEOUT_SECS` below its limit (keep ≥ 60) and update the Task 7 test default.
- [ ] **Step 2:** Write `docs/manual-checklist.md` and run it on iPhone Chrome, then Safari: pairing by QR; request while the page is closed (macOS notification appears); request while open (card appears in under 2 s); decline with reason; video round trip with frames; Mac Wi-Fi off/on; Mac IP change (renew DHCP lease) with the `.local` bookmark; Mac app quit → stdio client gets the not-running message, HTTP client shows the server down; second launch focuses settings; reboot → app starts at login.
- [ ] **Step 3:** `pnpm build` → `.app` and `.dmg` in `apps/desktop/src-tauri/target/release/bundle/`; install to `/Applications`, re-point the MCP config at it, repeat the Task 7 manual check.
- [ ] **Step 4:** Commit `docs: client timeouts and manual checklist; release bundle`.

## Addendum (2026-12-01, after the owner's Task 9 manual check)

The owner's check found two spec gaps: the phone page stayed "Connected" through a 10 s Mac Wi-Fi outage (spec: "Connection state always visible (connected / reconnecting / not paired)"), and Unpair was inconsistent (spec: revoke makes the old token stop working). The owner also asked for the iPhone checks to be automated and allowed testing on the Mac and the paired iPhone. Tasks 11 and 12 run before Task 10, whose checklist they shorten.

### Task 11: Liveness and revoke

**Files:**
- Modify: `apps/desktop/src-tauri/src/phone_server.rs`, `apps/desktop/src-tauri/src/pairing.rs` (if a revoke signal lives there), `apps/phone/src/api.ts`
- Test: `apps/desktop/src-tauri/tests/phone_requests.rs` (or a new `tests/phone_liveness.rs`), `apps/phone/test/api.test.ts`

**Root causes (controller's investigation):**
- The SSE keep-alive is an SSE comment every 15 s (`KeepAlive::new().interval(15 s)`). `EventSource` never surfaces comments to JS, and a short outage produces no TCP error, so `connectEvents` never calls `onError` and the badge stays "Connected".
- `Presence` counts open SSE streams. A phone that vanishes silently keeps its stream "open" on the Mac until a write fails, which can take minutes, so the settings window can say "Phone connected" for a phone that's gone.
- `Pairing::revoke` swaps the token, but streams that are already open keep running: an unpaired phone stays "Connected" and keeps receiving the pending list (including prompts) until its stream drops.

**Interfaces:**
- SSE: the server sends a named `ping` event every `PING_INTERVAL` = 5 s, alongside the existing `pending` events.
- Phone: `connectEvents` treats the stream as dead if no event (`ping` or `pending`) arrives within `STALE_AFTER_MS` = 12000. It closes the stream, reports `"reconnecting"`, and reconnects through the existing backoff and probe path, so the 401 probe still yields `"unpaired"`.
- Presence: "connected" means an open stream whose most recent write was within 12 s. Keep `Presence::connected() -> bool`. The implementer chooses how, for example a last-flushed timestamp per stream, or ending a stream when it can't flush within 12 s. It must be testable without real network loss.
- Revoke: `revoke_pairing` ends every open SSE stream immediately. The phone's next probe gets 401 and shows the not-paired message within about 2 s.

- [ ] **Step 1: failing tests**
  - Rust: `events_stream_sends_ping` (a `ping` event arrives within the interval, using an injectable interval as in R3); `revoke_ends_open_streams` (an open stream ends after `revoke`, and a reconnect with the old token gets 401); `presence_drops_for_stale_stream` (or the equivalent for the chosen design).
  - vitest with fake timers: `goes_reconnecting_when_stream_is_silent` (open, then no events for 12 s, gives `"reconnecting"` and a new EventSource); `ping_keeps_connected` (pings every 5 s for 60 s keep it `"connected"` with no reconnect); `revoked_stream_shows_unpaired` (error, then a 401 probe, gives `"unpaired"`).
- [ ] **Step 2:** run them and see them FAIL.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** run all of `cargo test`, phone vitest and settings vitest, and see them PASS.
- [ ] **Step 5:** commit `fix: phone notices a dead connection; unpair ends open streams`.

### Task 12: Automated end-to-end checks on the real iPhone

**Files:**
- Create: `e2e/README.md`, `e2e/run.sh`, `e2e/mac/` (orchestrator), `e2e/ios/` (an Xcode project with a UI-test target that drives Chrome on the iPhone)

**Decisions (controller):**
- Device: the owner's paired iPhone 15 Pro, UDID `00008130-001865D42ED0001C`, with Developer Mode on and UI automation allowed by the owner. Browser: Chrome (`com.google.chrome.ios`), which is a must, then Safari (`com.apple.mobilesafari`).
- Signing: automatic, with the owner's Personal Team `JY279B9GCP` (`-allowProvisioningUpdates`). Don't use the company team. The runner's bundle id is `dev.snaptocursor.e2e` (`.uitests`).
- The orchestrator talks to the running app only through its public surfaces: MCP at `http://127.0.0.1:47801/mcp` for `request_photo`, `request_video` and `wait_for_capture`, and the phone HTTP API. It reads the pairing URL from `~/Library/Application Support/SnapToCursor/` the way the app builds it, or from an env var. It passes the URL to the UI test through `xcodebuild test` env (`TEST_RUNNER_PAIRING_URL`). The token must never be printed to stdout or logs, only `t=…redacted`.
- Scenarios, each a separate UI test the orchestrator can run alone:
  1. pair: open the URL in Chrome; the badge shows Connected; the settings status shows `phone_connected`.
  2. photo round trip: the orchestrator calls `request_photo`; the card appears; tap Take photo; the camera opens; take the shot, then Use Photo; the MCP result has an image.
  3. decline with a reason: the MCP result is a decline carrying that reason.
  4. video round trip: a 3 s recording returns frames.
  5. liveness: the orchestrator makes the phone's stream go silent and checks the badge goes Reconnecting…, then Connected after the outage. Use a mechanism that doesn't cut the device tunnel. If the device tunnel is USB, toggling Mac Wi-Fi with `networksetup -setairportpower <wifi device> off`, 10 s, `on` is allowed. Otherwise use a debug-only fault injection in the app that pauses SSE writes, compiled only under `cfg(debug_assertions)`.
  6. unpair: the orchestrator triggers revoke (the debug hook or the settings command path); the phone shows the not-paired message within 5 s; then re-pair with the new URL.
- Every external command has a timeout. A failing scenario prints which step failed and saves a screenshot (XCUITest attachment, exported to `e2e/out/`, which is gitignored).

- [ ] **Step 1:** scaffold the iOS UI-test project and a smoke test that launches Chrome; run it on the device.
- [ ] **Step 2:** the orchestrator plus scenarios 1–4; run them on the device.
- [ ] **Step 3:** scenarios 5–6, which need Task 11; run them on the device.
- [ ] **Step 4:** `e2e/README.md` covers the prerequisites (Developer Mode, UI automation, Chrome camera permission, the first-run trust of the developer certificate) and the single command `e2e/run.sh`.
- [ ] **Step 5:** commit `test: automated iPhone end-to-end checks`.

### Task 13: One tap to send

The owner asked for this after the Task 12 run. Sending takes two taps today: the iPhone camera's **Use Photo** / **Use Video**, then the page's **Send**. The camera's button is system UI and stays. The page's Send goes.

**Files:**
- Modify: `apps/phone/src/RequestCard.tsx` (and `api.ts` if upload cancel needs it)
- Modify: `e2e/ios/E2EUITests/E2EUITests.swift` (photo and video scenarios no longer tap Send; one new scenario taps Cancel)
- Test: `apps/phone/test/RequestCard.test.tsx`

**Behavior:**
- When the file input's `change` delivers a file, the upload starts at once. There is no Send button.
- The card shows the preview (image or video), "Sending… N%" and a **Cancel** button.
- Cancel aborts the upload. Nothing is saved: the server already discards partial `.part` files. The card returns to its start state: Take photo / Record video, and Decline.
- Success and error copy stay as they are. On a failure, the card shows the existing error and a **Try again** button that re-sends the same file without opening the camera again.
- The 1 GB pre-check still runs before the upload starts. An over-limit file never starts uploading, and the card shows the existing message.

- [ ] **Step 1:** failing vitest tests:
  - `picking_a_file_starts_upload` (no Send button exists; the upload is called once with the file)
  - `cancel_aborts_and_resets` (abort called; the Take photo button is back; no confirmation shown)
  - `failed_upload_offers_try_again` (Try again re-sends the same file)
  - `over_limit_file_never_uploads`
- [ ] **Step 2:** run them and see them FAIL.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** run them and see them PASS, plus all phone vitest.
- [ ] **Step 5:** update the e2e photo and video scenarios and add `testCancel` (pick a photo, tap Cancel within the upload, then the MCP call is still pending and can then be declined). Run `e2e/run.sh` on Chrome, then on Safari.
- [ ] **Step 6:** commit `feat: phone sends as soon as the camera returns`.
