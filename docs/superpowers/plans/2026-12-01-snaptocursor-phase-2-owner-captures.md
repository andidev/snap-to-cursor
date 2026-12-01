# SnapToCursor phase 2: owner-initiated captures. Implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The owner can send a photo or video from the phone at any time. It is pasted at the Mac's cursor, or saved to Downloads or a chosen folder, and an agent can fetch the latest one.

**Architecture:** A new `delivery` module holds the platform-neutral part: settings, file copy, the latest-capture record and the keystroke table. It sits behind `Delivery` and `Permissions` traits with a macOS implementation that uses objc2 for NSPasteboard and CGEvent. The phone server gets `/api/captures` and `/api/delivery`, and a `delivery` SSE event. The MCP server gets `get_latest_capture`. The settings window gets Delivery and Permissions sections and token masking. The phone page gets a "Send to your Mac" section.

**Tech Stack:** The phase 1 stack: Tauri 2, axum, rmcp 3.12, objc2, React 19 + Vite + Tailwind 4 + vitest. Plus `tauri-plugin-dialog` for the folder picker.

**Spec:** `docs/superpowers/specs/2026-12-01-snaptocursor-phase-2-design.md`. It builds on `docs/superpowers/specs/2026-12-01-snaptocursor-design.md`.

## Global Constraints

- All of phase 1's Global Constraints still apply verbatim. See `docs/superpowers/plans/2026-12-01-snaptocursor-phase-1-agent-asks.md`, section "Global Constraints".
- Commands:
  - Every cargo command is prefixed with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`.
  - Every long command is bounded: `perl -e 'alarm N; exec @ARGV' …`.
  - pnpm runs as `npx -y pnpm@10.29.3`.
  - Never edit shell profiles.
- The pairing token is never printed or logged. Logs show `t=…redacted`.
- Debug builds use `~/Library/Application Support/SnapToCursor-dev`, and the release build uses `…/SnapToCursor`. Tests and e2e never touch the release data folder, the owner's Downloads, or the owner's apps:
  - no real keystrokes in tests
  - delivery dry-run in debug e2e
- Debug hooks are `cfg(debug_assertions)` only. They live on the loopback MCP listener and refuse any `Origin`.
- Delivery copy, verbatim:

  | When | Copy |
  |---|---|
  | `pasted` | "Pasted into {app}" |
  | `copied`, not trusted | "Copied on your Mac. Press ⌘V to paste. To paste automatically, allow Accessibility in SnapToCursor's Settings." |
  | `copied`, no target | "Copied on your Mac. Press ⌘V to paste." |
  | `saved` | "Saved to {folder}" |
  | `failed` | "{message} It's also in SnapToCursor's captures folder." |
  | Folder mode with no folder set | "No custom folder set. Choose one in SnapToCursor's Settings." |
  | Old pairing | "This link is from an old pairing. Scan the new QR code in SnapToCursor's Settings." |
  | Accessibility hint | "After updating SnapToCursor you may need to allow it again." |

- Section and label names, verbatim: phone section "Send to your Mac", picker label "Goes to", options "Paste at cursor" / "Downloads" / "Custom folder". Settings sections "Captures you send" and "Permissions".
- The saved-file name is `SnapToCursor YYYY-MM-DD at HH.MM.SS.<ext>` in local time. A clash appends ` (2)`, ` (3)`, and so on.
- Keystrokes:
  - Ctrl+V for **photos** in these terminals: `com.apple.Terminal`, `com.googlecode.iterm2`, `com.mitchellh.ghostty`, `dev.warp.Warp-Stable`, `net.kovidgoyal.kitty`, `com.github.wez.wezterm`, `org.alacritty`, `co.zeit.hyper`.
  - ⌘V for everything else, and for **videos everywhere**.
  - `paste-keys.json` in the data folder (`{"<bundle id>": "cmd"|"ctrl"}`) overrides the photo table.

## Review Focus

1. **Paste into the frontmost app while SnapToCursor's own Settings window is in front.** Expected: copy only, never a paste into itself (`result: copied`, no target). Test `paste_skips_self` in Task 2.
2. **Two free captures sent within the same second.** Expected: no overwrite. The second file gets ` (2)`. Test `copy_resolves_name_clash` in Task 1.
3. **Delivery mode changed on the phone while a free upload is in flight.** Expected: the capture is delivered with the mode read at the moment it is saved, and the response reports the mode actually used. Test `delivery_uses_mode_at_save_time` in Task 3.
4. **Custom folder deleted or not writable after it was chosen.** Expected: `failed`, with the OS message, and the capture kept in the captures folder. Test `folder_missing_reports_failed` in Task 1.
5. **`get_latest_capture` called right after an agent-requested capture.** Expected: it ignores captures that answered a request, and returns only `origin: owner` ones. Test `latest_ignores_agent_captures` in Task 4.

---

### Task 1: Delivery core (platform-neutral)

**Files:**
- Create: `apps/desktop/src-tauri/src/delivery/mod.rs`, `apps/desktop/src-tauri/src/delivery/paste_keys.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (add `pub mod delivery;`), `apps/desktop/src-tauri/src/config.rs` (add `delivery_file: root.join("delivery.json")` and `paste_keys_file: root.join("paste-keys.json")` to `Paths`)
- Test: unit tests in both new files

**Interfaces (produces):**
- `#[serde(rename_all="lowercase")] pub enum DeliveryMode { Paste, Downloads, Folder }`. Default `Paste`. On the wire: `"paste"|"downloads"|"folder"`.
- `pub struct DeliveryConfig { pub mode: DeliveryMode, pub folder: Option<PathBuf> }` (serde; `delivery.json`).
- `pub struct DeliverySettings` holds the config behind a mutex, a `tokio::sync::watch::Sender<DeliveryConfig>` and the file path.
  - `load(path: &Path) -> Arc<DeliverySettings>`. A missing or bad file gives the default.
  - `get(&self) -> DeliveryConfig`.
  - `set_mode(&self, DeliveryMode) -> io::Result<DeliveryConfig>`.
  - `set_folder(&self, Option<PathBuf>) -> io::Result<DeliveryConfig>`.
  - `subscribe(&self) -> watch::Receiver<DeliveryConfig>`.
  - Writes are atomic, using a temp file then a rename.
- `pub fn folder_display_name(p: &Path) -> String`. This is the last path component; for `~/Downloads` it is "Downloads".
- `#[serde(rename_all="lowercase")] pub enum DeliveryOutcome { Pasted, Copied, Saved, Failed }`.
- `pub struct DeliveryResult { pub mode: DeliveryMode, pub result: DeliveryOutcome, pub app: Option<String>, pub folder: Option<String>, pub message: Option<String>, pub reason: Option<CopyReason> }`, with `#[serde(rename_all="snake_case")] pub enum CopyReason { NotTrusted, NoTarget }`.
- `pub fn timestamped_name(at: DateTime<Local>, ext: &str) -> String` returns `SnapToCursor 2026-12-01 at 23.20.03.jpg`.
- `pub fn copy_to_folder(src: &Path, dir: &Path, at: DateTime<Local>) -> io::Result<PathBuf>`. It resolves clashes with ` (2)`, ` (3)` and so on, and never overwrites.
- `pub trait Delivery: Send + Sync { fn paste(&self, cap: &PasteInput) -> DeliveryResult; }`, with `pub struct PasteInput { pub kind: CaptureKind, pub original: PathBuf, pub agent_jpeg: Option<PathBuf> }`.
- `pub trait Permissions: Send + Sync { fn accessibility(&self) -> bool; fn notifications(&self) -> NotificationStatus; fn prompt_accessibility(&self); fn open_settings(&self, which: PermissionPane); }`. `NotificationStatus { Granted, Denied, NotDetermined }` and `PermissionPane { Accessibility, Notifications }` are serde lowercase / snake_case.
- `pub struct LatestCapture`, a mutex holding `Option<CaptureRecord>`:
  - `set(&self, CaptureRecord)`;
  - `get_since(&self, max_age: chrono::Duration) -> Option<CaptureRecord>`.
- `pub fn deliver(cfg: &DeliveryConfig, input: &PasteInput, backend: &dyn Delivery, downloads_dir: &Path, now: DateTime<Local>) -> DeliveryResult`:
  - `Paste` goes to `backend.paste`.
  - `Downloads` copies to `downloads_dir`.
  - `Folder` copies to `cfg.folder`. With no folder set, the result is `Failed` with the "No custom folder set…" copy.
- In `paste_keys.rs`:
  - `pub enum PasteKey { Cmd, Ctrl }`;
  - `pub fn paste_key(bundle_id: &str, kind: CaptureKind, overrides: &HashMap<String, PasteKey>) -> PasteKey`;
  - `pub fn load_overrides(path: &Path) -> HashMap<String, PasteKey>`. A missing or bad file gives an empty map.
- Consumes: `CaptureKind` and `CaptureRecord` from `store.rs`.

- [ ] **Step 1: Failing tests.**
  - `settings_default_is_paste`.
  - `settings_round_trip`: set the mode to Folder and the folder to a tmp dir, reload from the file, and get the same values.
  - `settings_bad_file_defaults`.
  - `set_mode_notifies_subscribers`: `subscribe()`, then `set_mode`, then `changed()` resolves within 1 s.
  - `timestamped_name_format`: `Local.with_ymd_and_hms(2026,12,1,23,20,3)` with `"jpg"` gives `"SnapToCursor 2026-12-01 at 23.20.03.jpg"`.
  - `copy_resolves_name_clash`: two copies at the same time give `… .jpg` and `… (2).jpg`, both exist, and the bytes are equal.
  - `folder_missing_reports_failed`: `deliver` with mode Folder and folder = a nonexistent dir gives `Failed`, the message is non-empty, and the source still exists.
  - `folder_unset_reports_failed`: the message equals the "No custom folder set…" copy.
  - `paste_mode_calls_backend`: a fake backend records one call.
  - Paste keys:
    - `paste_key_terminal_photo_is_ctrl` for each of the 8 bundle ids;
    - `paste_key_video_is_cmd_everywhere`;
    - `paste_key_other_app_is_cmd`;
    - `paste_key_override_wins`.
  - `latest_respects_max_age`.
- [ ] **Step 2:** Run `cargo test delivery::` and see it FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test delivery::` (PASS), then the full `cargo test` and `cargo clippy --all-targets`, which must be clean.
- [ ] **Step 5:** Commit `feat: delivery core — settings, folder copy, paste keys`.

### Task 2: macOS delivery and permissions

**Files:**
- Create: `apps/desktop/src-tauri/src/delivery/macos.rs`
- Modify: `apps/desktop/src-tauri/Cargo.toml` (objc2-app-kit / objc2-core-graphics / objc2-application-services features as needed; `UserNotifications` via objc2 if available, otherwise `tauri-plugin-notification`'s permission state)

**Interfaces (produces):**
- `pub struct MacDelivery { overrides_file: PathBuf, dry_run: AtomicBool }`, with `new(overrides_file)` and `#[cfg(debug_assertions)] pub fn set_dry_run(&self, on: bool)`. It implements `Delivery`.
- `pub struct MacPermissions` implements `Permissions`.
- `pub fn frontmost_app() -> Option<(String /*bundle id*/, String /*localized name*/)>`
- `pub fn write_clipboard(input: &PasteInput) -> anyhow::Result<()>`
- Pure helper: `pub fn decide_target(front: Option<(String,String)>, own_bundle: &str) -> Option<(String,String)>`. It returns `None` when the front app is missing or is `dev.andidev.snaptocursor`.

**Behaviour:**

`paste()`:
1. Write the clipboard.
2. Pick the target with `decide_target`. With no target, return `Copied` with reason `NoTarget`.
3. If `!AXIsProcessTrusted()`, call `prompt_accessibility()` once per app run, then return `Copied` with reason `NotTrusted`.
4. If dry-run is on, return `Copied` with reason `NoTarget`. This is debug only.
5. Otherwise post the key-down and key-up for V with the `paste_key` modifier through `CGEvent` to the HID event tap, then return `Pasted` with `app` set to the localized name.

Clipboard contents:
- Photo: `public.jpeg` and `public.tiff` from the `agent_jpeg` file, plus its file URL.
- Video: the file URL of `original`, plus `public.utf8-plain-text` with the absolute path.

`open_settings` runs `open` with `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility` or `x-apple.systempreferences:com.apple.Notifications-Settings.extension`.

- [ ] **Step 1: Failing tests.**
  - Pure `decide_target` tests:
    - `paste_skips_self`: `Some(("dev.andidev.snaptocursor", "SnapToCursor"))` gives `None`.
    - `paste_none_front`: no front app gives `None`.
    - `paste_other_app_target`.
  - `#[ignore] clipboard_photo_round_trip`: write a fixture JPEG, then read `NSPasteboard` types and find `public.jpeg` and `public.file-url`.
  - `#[ignore] clipboard_video_has_path_text`.
- [ ] **Step 2:** Run them and see them FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test delivery::macos` (PASS). Also run `perl -e 'alarm 120; exec @ARGV' cargo test delivery::macos -- --ignored` once. It overwrites the Mac clipboard, which is acceptable. Record the output.
- [ ] **Step 5:** Commit `feat: macOS paste delivery and permission checks`.

### Task 3: Phone server: free captures and delivery API

**Files:**
- Modify: `apps/desktop/src-tauri/src/phone_server.rs`, `apps/desktop/src-tauri/src/store.rs` (add `pub origin: Origin`, `#[serde(rename_all="lowercase")] enum Origin { Agent, Owner }`, default `Agent`, to `CaptureRecord`/`SaveMeta`), `apps/desktop/src-tauri/src/app.rs` (wiring), `apps/desktop/src-tauri/src/debug_hooks.rs`
- Test: `apps/desktop/src-tauri/tests/phone_captures.rs`

**Interfaces:**
- Consumes everything from Task 1. Task 2 provides `MacDelivery` for the app, and tests use a fake `Delivery`.
- `PhoneState` gains:
  - `delivery: Arc<DeliverySettings>`
  - `deliverer: Arc<dyn Delivery>`
  - `latest: Arc<LatestCapture>`
  - `media: Arc<dyn MediaBackend>`, for the agent JPEG
  - `downloads_dir: PathBuf`
- Routes. Each `DeliveryView` is `{"mode","folder_name"}`.
  - `POST /api/captures`: multipart field `file`.
    1. The MIME type must be `image/*` or `video/*`, otherwise 415 "Only photos and videos can be sent".
    2. `save_stream` with `origin: Owner` and `request_id: None`.
    3. For a photo, write `<stem>.agent.jpg` via `media.decode` and `to_agent_jpeg` in `spawn_blocking`.
    4. `latest.set`.
    5. `deliver(...)` in `spawn_blocking`, with the config read **after** the save.
    6. Return `200 {"id","kind","delivery": DeliveryResult}`.
  - `GET /api/delivery` returns `DeliveryView`.
  - `PUT /api/delivery` takes `{"mode"}` and returns `DeliveryView`. A bad mode gives 400.
  - SSE `/api/events`: a `delivery` event with `DeliveryView` right after the first `pending`, and on every `subscribe()` change.
- Debug hooks, under `cfg(debug_assertions)`:
  - `POST /debug/delivery-folder` with `{"path": string|null}`;
  - `POST /debug/delivery-dry-run` with `{"on": bool}`.
- The app uses `dirs`/`home` for `~/Downloads`; tests pass a tmp dir.

- [ ] **Step 1: Failing tests.**
  - `free_photo_saved_with_owner_origin`: the sidecar has `"origin":"owner"` and the response kind is `photo`.
  - `free_capture_rejects_non_media`: `text/plain` gives 415.
  - `free_capture_requires_token`: 401.
  - `free_photo_downloads_mode_saves_copy`: mode Downloads and a tmp `downloads_dir` give `result: "saved"`, `folder: "<dir name>"`, and the file exists with the timestamped name.
  - `free_photo_paste_mode_uses_backend`: the fake records `agent_jpeg` = Some(existing file).
  - `delivery_uses_mode_at_save_time`:
    1. Start an upload with a slow body (a channel-fed stream).
    2. `PUT` mode=downloads mid-stream.
    3. Finish.
    4. The response mode is `downloads`.
  - `put_delivery_changes_and_broadcasts`: an SSE client receives a `delivery` event with the new mode within 2 s.
  - `sse_sends_delivery_on_connect`.
  - `put_delivery_rejects_bad_mode`: 400.
  - Every wait goes inside `tokio::time::timeout`.
- [ ] **Step 2:** Run `cargo test --test phone_captures` and see it FAIL.
- [ ] **Step 3:** Implement, and wire `app.rs` (`DeliverySettings::load(&paths.delivery_file)`, `MacDelivery`, `LatestCapture`).
- [ ] **Step 4:** Run the full `cargo test` and clippy. PASS.
- [ ] **Step 5:** Commit `feat: phone can send captures with a delivery mode`.

### Task 4: MCP tool `get_latest_capture`

**Files:**
- Modify: `apps/desktop/src-tauri/src/mcp_server.rs` (`McpDeps` gains `latest: Arc<LatestCapture>`)
- Test: `apps/desktop/src-tauri/tests/mcp_tools.rs`

**Interfaces:**
- Tool `get_latest_capture`, with argument `max_age_minutes: Option<i64>`, clamped to 1..=1440, default 15.
- Description, verbatim: "Get the most recent photo or video the person sent from their phone on their own (not one you requested). Use it when they say they just sent or showed you something."
- The result goes through the existing `render_capture(rec, DEFAULT_FRAMES)`.
- None found gives text, not an error: `No photo or video from the phone in the last {N} minutes.`

- [ ] **Step 1: Failing tests.**
  - `latest_returns_newest_owner_photo`: an image block, plus text containing "Photo saved at".
  - `latest_ignores_agent_captures`.
  - `latest_none_text`: N=15.
  - `latest_clamps_age`: 0 → 1 and 5000 → 1440, as reflected in the text.
  - `tools_list_includes_latest`: 4 tools.
- [ ] **Step 2:** Run them and see them FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test --test mcp_tools` and the full suite. PASS.
- [ ] **Step 5:** Commit `feat: get_latest_capture tool`.

### Task 5: Settings window: Captures you send, Permissions, token masking

**Files:**
- Modify: `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/app.rs` (register commands and the dialog plugin), `apps/desktop/src-tauri/Cargo.toml` + `capabilities/default.json` (`tauri-plugin-dialog`), `apps/settings/src/App.tsx`
- Test: `commands.rs` unit tests, `apps/settings/test/App.test.tsx`

**Interfaces:**
- `Status` gains:
  - `delivery: DeliveryView`
  - `permissions: { accessibility: bool, notifications: NotificationStatus }`
- Commands:
  - `set_delivery_mode(mode: DeliveryMode) -> DeliveryView`
  - `choose_delivery_folder() -> Option<String>`: dialog folder pick, then `set_folder`; returns the display name
  - `open_permission_settings(which: PermissionPane)`
- UI:
  - **Captures you send:** radios "Paste at cursor" / "Downloads" / "Custom folder", "Choose folder…" with the name shown, and "Open captures folder", moved here.
  - **Permissions:** an Accessibility row and a Notifications row. Each shows its status and an "Open System Settings" button. Under Accessibility goes the hint copy.
  - **Warning banner** at the top when accessibility is false while the mode is Paste, or notifications are not granted. Its text names the permission, and it has the same button.
  - **Masking:** every pairing URL shown as text has its `t=` value replaced by `••••••`. A "Show" toggle reveals them, and "Copy link" copies `pairing_urls[0]` in full.

- [ ] **Step 1: Failing tests.**
  - Rust: `status_includes_delivery_and_permissions`, using fake `Permissions`.
  - vitest:
    - `masks_token_in_urls`: no text node contains the token, and `••••••` is present.
    - `show_reveals_token`.
    - `copy_link_copies_full_first_url`.
    - `delivery_radio_calls_set_delivery_mode`.
    - `choose_folder_shows_name`.
    - `warning_when_accessibility_missing_in_paste_mode`.
    - `no_warning_in_downloads_mode_without_accessibility`.
    - `notifications_denied_shows_warning`.
    - `open_settings_button_invokes_command`.
- [ ] **Step 2:** Run them and see them FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run cargo test + clippy + `npx -y pnpm@10.29.3 --filter @snaptocursor/settings test`. PASS.
- [ ] **Step 5:** Commit `feat: settings for captures you send, permissions, masked pairing link`.

### Task 6: Phone page: Send to your Mac, and the old-pairing message

**Files:**
- Create: `apps/phone/src/SendSection.tsx`, `apps/phone/src/useCaptureUpload.ts` (extracted from RequestCard's pick → upload → cancel / try again / retake flow; RequestCard uses it too)
- Modify: `apps/phone/src/api.ts` (`uploadFreeCapture(file, onProgress, signal) -> Promise<FreeCaptureResponse>`, `getDelivery()`, `putDelivery(mode)`, a `delivery` SSE listener passed through `connectEvents`, and `tokenWasPresented(): boolean`), `apps/phone/src/App.tsx`, `apps/phone/src/errors.ts` (delivery result copy, old-pairing copy)
- Test: `apps/phone/test/SendSection.test.tsx`, `apps/phone/test/api.test.ts`, `apps/phone/test/App.test.tsx`

**Interfaces:**
- `connectEvents(onPending, onState, onDelivery?)`, where the event is `delivery` with `{mode, folder_name}`.
- `describeDelivery(r: DeliveryResult): string`. It maps the result to the verbatim copy in Global Constraints.

- [ ] **Step 1: Failing tests.**
  - `send_section_always_visible`: no pending requests, and the "Send to your Mac" heading plus both buttons are present.
  - `picking_photo_uploads_to_captures`: `uploadFreeCapture` is called once.
  - One test per result copy:
    - `shows_pasted_copy`
    - `shows_copied_not_trusted_copy`
    - `shows_copied_no_target_copy`
    - `shows_saved_copy`
    - `shows_failed_copy`
  - `goes_to_picker_puts_mode`.
  - `picker_reflects_sse_delivery`.
  - `folder_option_shows_not_set`.
  - `section_disabled_when_unpaired`, and the same for reconnecting.
  - `free_upload_independent_of_request_card`: both in flight, each with its own progress.
  - `old_pairing_message_when_token_rejected`: token in the URL plus a 401 probe gives the old-pairing copy.
  - `no_token_shows_generic_unpaired`.
  - All existing RequestCard tests still pass after the hook extraction.
- [ ] **Step 2:** Run them and see them FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run phone vitest + `tsc --noEmit` + `npx -y pnpm@10.29.3 --filter @snaptocursor/phone build`. PASS.
- [ ] **Step 5:** Commit `feat: phone can send photos and videos any time`.

### Task 7: e2e scenarios, docs and the device run

**Files:**
- Modify: `e2e/mac/orchestrator.mjs`, `e2e/ios/E2EUITests/E2EUITests.swift`, `e2e/README.md`, `docs/manual-checklist.md`, `docs/client-timeouts.md` (no change unless the tool list is mentioned)
- Create: none

**Scenarios. Each is its own XCUITest, and the orchestrator names them:**
- `freefolder`:
  1. The orchestrator sets `/debug/delivery-folder` to `<dev data>/e2e-out-folder`, then `PUT /api/delivery` mode=folder.
  2. The phone taps "Take photo" in "Send to your Mac", shoots, and taps Use Photo.
  3. The phone shows "Saved to e2e-out-folder".
  4. The file exists with the timestamped name.
  5. Cleanup removes the folder.
- `freepaste`:
  1. The orchestrator sets dry-run on, and the mode to paste.
  2. The phone sends a photo and shows "Copied on your Mac…", either variant.
  3. `osascript -e 'clipboard info'` lists JPEG or TIFF.
- `latest`: after `freefolder`, MCP `get_latest_capture` returns an image block.
- `picker`:
  1. On the phone, choose "Downloads" in "Goes to".
  2. `GET /api/delivery` returns mode downloads.
  3. Restore the previous mode.

Docs:
- Manual checklist: add "Paste at cursor into a real app (Claude Code CLI in Terminal: Ctrl+V photo; a chat app: ⌘V; a video into Terminal pastes the path)" and the Accessibility re-grant note.
- `e2e/README.md`: document the new scenarios.
- Note the video quality limit (360×480 from iOS `<input capture>`) in `docs/manual-checklist.md` or the README.

- [ ] **Step 1:** Add the scenarios.
- [ ] **Step 2:** Run `e2e/run.sh` with all scenarios on Chrome, then `E2E_BROWSERS=safari`. Record the results table in the report.
  - The device is paired to the **debug** build's own data folder. If pairing is needed, the existing `pair` scenario does it.
  - After a phone reconnect, the first run can fail with "Timed out while enabling automation mode" until the owner enters the passcode. If so, report NEEDS_CONTEXT.
- [ ] **Step 3:** Update the docs.
- [ ] **Step 4:** Commit `test: e2e for captures you send; docs`.
