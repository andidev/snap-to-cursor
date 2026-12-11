# Lazy Phone Server Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Open no network port (phone server, Windows/Linux mDNS responder) until the owner
connects a phone, so a screenshot-only user never sees a firewall prompt.

**Architecture:** A new `PhoneService` owns the phone server's prepared `PhoneState`, its port and
the mDNS start, and binds on the first `ensure_started()` (idempotent, retryable after a failure).
At launch it starts only when `Presence::seen_before()` (a phone has paired). Otherwise it starts
when a QR code is about to be shown: the Connect a Phone window (tray, a phone-less agent
request via `on_no_phone`) or the new "Connect a Phone" button in Settings. Once started it runs
until quit; unpairing does not stop it (the next launch will not start it).

**Tech Stack:** Rust (Tauri 2, axum, tokio), React + Vitest (apps/settings), Fluent (`locales/`).

**Spec:** No separate spec. The design was agreed in the conversation of 2026-12-11 and is
summarized in Goal and Architecture above.

## Global Constraints

- The MCP server (loopback, 47801) and the Linux editor loopback server keep starting at launch, unchanged.
- A user with `phone-seen` present (paired since v0.1.0) must get the phone server at launch, as today.
- Port-in-use text reuses `tray-port-in-use` (`Port { $port } is in use — change it in settings.json`).
- New owner-facing strings go in `locales/en/settings.ftl`; the `en-XA` pseudo-locale is derived from `locales/pseudo.json`, add nothing there.
- No new dependencies.
- `cargo fmt`, `cargo clippy`, `pnpm typecheck`, `pnpm test` stay clean.

## Review Focus

1. **Two callers at once:** an agent's `on_no_phone` (MCP thread) and a tray click (main thread) call `ensure_started` together → exactly one bind, both `Ok`. Test in Task 1.
2. **Port held on a fresh install when an agent asks:** the Connect a Phone window shows the port error and a Try Again button, not a QR code nobody can reach. Test in Task 4.
3. **Server started from the Pair window while Settings is open:** Settings' next status poll swaps the button for the QR code. Test in Task 4.
4. **Unpair while running:** the server stays up and Settings keeps showing the new QR code (state `on`). Test in Task 3.
5. **Windows "network is Public" warning** is only meaningful once the server runs: show it only when `phone_server.state === "on"`. Test in Task 4.

---

### Task 1: `PhoneService` — bind on demand, once

**Files:**
- Create: `apps/desktop/src-tauri/src/phone_service.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (add `pub mod phone_service;`)
- Modify: `apps/desktop/src-tauri/src/app.rs:328-364` (move the body of `start_phone_server`'s bind-and-spawn loop into `PhoneService::ensure_started`; delete `start_phone_server`)

**Interfaces:**
- Consumes: `phone_server::{bind_phone_listeners, serve, PhoneState}` (unchanged).
- Produces:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
  #[serde(tag = "state", rename_all = "lowercase")]
  pub enum PhoneServiceView { Off, On, Failed { message: String } }

  pub struct PhoneService { /* state: PhoneState, port: u16,
      on_first_start: Mutex<Option<Box<dyn FnOnce() + Send>>>, run: Mutex<PhoneServiceView> */ }

  impl PhoneService {
      pub fn new(state: PhoneState, port: u16, on_first_start: Box<dyn FnOnce() + Send>) -> Arc<PhoneService>;
      /// Binds and serves on the first call; later calls return Ok at once. After a failure the
      /// next call tries again. Err carries `t("tray-port-in-use", port)`.
      pub fn ensure_started(&self) -> Result<(), String>;
      pub fn view(&self) -> PhoneServiceView;
  }
  ```
  `on_first_start` runs once, after the first successful bind (app.rs passes the mDNS start).
  Hold the `run` lock across the bind so concurrent callers bind once.

- [ ] **Step 1: Write the failing tests** (in `phone_service.rs`, `#[cfg(test)]`, using the `PhoneState` test constructor already used by `tests/phone_auth.rs`)

```rust
#[test]
fn nothing_listens_until_started() {
    let port = free_port();
    let _svc = service(port, counter());
    assert!(std::net::TcpListener::bind(("0.0.0.0", port)).is_ok());
}

#[test]
fn starts_once_and_runs_first_start_once() {
    let port = free_port();
    let calls = counter();
    let svc = service(port, calls.clone());
    svc.ensure_started().unwrap();
    svc.ensure_started().unwrap();
    assert_eq!(svc.view(), PhoneServiceView::On);
    assert_eq!(calls.load(SeqCst), 1);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
}

#[test]
fn concurrent_callers_bind_once() {
    let svc = service(free_port(), counter());
    let a = { let s = svc.clone(); std::thread::spawn(move || s.ensure_started()) };
    let b = { let s = svc.clone(); std::thread::spawn(move || s.ensure_started()) };
    assert!(a.join().unwrap().is_ok() && b.join().unwrap().is_ok());
}

#[test]
fn a_held_port_fails_then_retries() {
    let held = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let calls = counter();
    let svc = service(port, calls.clone());
    let err = svc.ensure_started().unwrap_err();
    assert!(err.contains(&port.to_string()));
    assert!(matches!(svc.view(), PhoneServiceView::Failed { .. }));
    assert_eq!(calls.load(SeqCst), 0);
    drop(held);
    svc.ensure_started().unwrap();
    assert_eq!(svc.view(), PhoneServiceView::On);
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p snaptocursor phone_service` (from `apps/desktop/src-tauri`)
Expected: compile error, `phone_service` module not found.

- [ ] **Step 3: Implement `PhoneService` in `phone_service.rs`**, moving the bind/`set_nonblocking`/`tauri::async_runtime::spawn(phone_server::serve…)` loop from `app.rs:338-363` into `ensure_started`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p snaptocursor phone_service`
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/phone_service.rs apps/desktop/src-tauri/src/lib.rs apps/desktop/src-tauri/src/app.rs
git commit -m "feat(desktop): PhoneService binds the phone server on demand"
```

### Task 2: Start at launch only for a paired phone; start when a QR code opens

**Files:**
- Modify: `apps/desktop/src-tauri/src/app.rs:276-302` (`show_pair`, `show_pairing`), `:604-625` (mDNS starts move into the `on_first_start` closure), `:775-799` (build `PhoneService`; start only if `presence.seen_before()`), `:846` (tray `connect-phone`)
- Modify: `apps/desktop/src-tauri/src/commands.rs:40-90` (`SettingsState` gets `pub phone_service: Option<Arc<PhoneService>>`, `None` in `SettingsState::new`; `add_problem` skips a message already in the list)

**Interfaces:**
- Consumes: `PhoneService::{new, ensure_started}` (Task 1).
- Produces: `fn start_phone(app: &AppHandle)` in app.rs: `ensure_started()` on the managed service, `add_problem(err)` on failure. `show_pair` and `show_pairing` call it before showing the window. Settings and the window read the outcome from `get_status` (Task 3).

- [ ] **Step 1: Write the failing test** (commands.rs tests)

```rust
#[test]
fn a_problem_is_listed_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    s.add_problem("Port 47800 is in use".into());
    s.add_problem("Port 47800 is in use".into());
    assert_eq!(s.problems.lock().unwrap().len(), 1);
}
```

- [ ] **Step 2: Run it and see it fail**

Run: `cargo test -p snaptocursor a_problem_is_listed_once`
Expected: FAIL, `left: 2, right: 1`.

- [ ] **Step 3: Wire it up in app.rs**
  - Build the `PhoneState` as `start_phone_server`'s `configure` closure did, then `PhoneService::new(state, ports.phone, on_first_start)`, where `on_first_start` holds the Windows (`OneShotOnly`) and Linux-without-Avahi (`All`) `start_mdns_responder` calls, with their `#[cfg]`s.
  - `if presence.seen_before()`: `ensure_started()`, and on `Err` keep today's tray `port-in-use` item and `add_problem`.
  - Store the service in `settings_state.phone_service` before `app.manage(settings_state)`.
  - `show_pair` / `show_pairing` call `start_phone(app)` first.

- [ ] **Step 4: Run the tests and a fresh-profile launch**

Run: `cargo test -p snaptocursor`
Expected: all pass.
Manual: `lsof -iTCP:47800 -sTCP:LISTEN` with a debug build on an empty data dir: nothing listening. Choose Connect a phone… in the tray menu: the port is listening.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/app.rs apps/desktop/src-tauri/src/commands.rs
git commit -m "feat(desktop): start the phone server only once a phone is paired or being connected"
```

### Task 3: Status reports the phone server; `start_phone_server` command; debug hook

**Files:**
- Modify: `apps/desktop/src-tauri/src/commands.rs:333-369` (`Status`), `:398-` (`build_status`), new command
- Modify: `apps/desktop/src-tauri/src/app.rs` (`invoke_handler` registers `start_phone_server`)
- Modify: `apps/desktop/src-tauri/src/debug_hooks.rs:177-192` (route `POST /debug/phone-start`)
- Modify: `e2e/README.md:60` (list the hook), `e2e/mac/orchestrator.mjs` (POST `${DEBUG_URL}/phone-start` before the first phone step)

**Interfaces:**
- Consumes: `SettingsState.phone_service` (Task 2), `PhoneServiceView` (Task 1).
- Produces:
  - `Status.phone_server: PhoneServiceView`, JSON `{"state":"off"}` / `{"state":"on"}` / `{"state":"failed","message":"…"}`; `Off` when `phone_service` is `None`.
  - `pub(crate) fn start_phone(s: &SettingsState) -> Result<(), String>`: `ensure_started`, `add_problem` on Err.
  - `#[tauri::command] pub fn start_phone_server(state: State<'_, Arc<SettingsState>>) -> Result<(), String>` calls `start_phone`.

- [ ] **Step 1: Write the failing tests** (commands.rs tests; `service_on_free_port()` builds a `PhoneService` like Task 1's helper)

```rust
#[test]
fn status_says_off_until_started() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.phone_service = Some(service_on_free_port());
    assert_eq!(build_status(&s, None, None, false, "x").phone_server, PhoneServiceView::Off);
    start_phone(&s).unwrap();
    assert_eq!(build_status(&s, None, None, false, "x").phone_server, PhoneServiceView::On);
}

#[test]
fn unpairing_leaves_the_server_running() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.phone_service = Some(service_on_free_port());
    start_phone(&s).unwrap();
    revoke_urls(&s, Some("Mac"), None).unwrap();
    assert_eq!(build_status(&s, None, None, false, "x").phone_server, PhoneServiceView::On);
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p snaptocursor status_says_off_until_started unpairing_leaves_the_server_running`
Expected: compile error, no field `phone_server`.

- [ ] **Step 3: Implement `Status.phone_server`, `start_phone`, `start_phone_server`, register the command, and add the `/debug/phone-start` route (calls `start_phone`, 200 or 500 with the message). Update the orchestrator and `e2e/README.md`.**

- [ ] **Step 4: Run the tests**

Run: `cargo test -p snaptocursor`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src e2e
git commit -m "feat(desktop): report the phone server in status and start it on request"
```

### Task 4: Settings and Connect a Phone window follow the server's state

**Files:**
- Modify: `apps/settings/src/App.tsx:32-50` (`Status` type), `:597-625` (phone group), the Windows `network_public` warning
- Modify: `apps/settings/src/PairWindow.tsx:15-25` (`PairStatus`), `:110-125` (QR area)
- Modify: `locales/en/settings.ftl`
- Test: `apps/settings/test/App.test.tsx`, `apps/settings/test/PairWindow.test.tsx`

**Interfaces:**
- Consumes: `get_status` → `phone_server: { state: "off" } | { state: "on" } | { state: "failed"; message: string }`; command `start_phone_server` (Task 3).
- Produces: new strings in `locales/en/settings.ftl`:
  ```
  settings-phone-off = Send photos and videos from your phone to this { $computer }.
  settings-connect-phone = Connect a Phone…
  settings-phone-firewall = Windows will ask to let SnapToCursor use your network. Leave Private networks ticked and click Allow.
  settings-try-again = Try Again
  ```
  (Check `settings.ftl` for an existing `try-again`/`connect` key first and reuse it if there is one.)

- [ ] **Step 1: Write the failing tests**

App.test.tsx:
- `shows a Connect a Phone button instead of the QR code while the phone server is off`: status `phone_server: {state:"off"}` → button `Connect a Phone…` present, no `PairingQr` / pairing URL text.
- `starts the phone server from the button`: click → `invoke` called with `"start_phone_server"`, then `get_status` again; with the second status `{state:"on"}` the QR code appears.
- `shows the QR code once another window started the server`: first poll `off`, next poll `on` → QR appears without a click.
- `shows the port error with Try Again when starting failed`: `{state:"failed", message:"Port 47800 is in use — change it in settings.json"}` → message and `Try Again` shown; click invokes `start_phone_server`.
- `shows the firewall note on Windows only`: `platform:"windows"` + `off` → `settings-phone-firewall` text present; `platform:"mac"` → absent.
- `hides the Public network warning while the server is off`: `network_public:true`, `off` → warning absent; `on` → present.

PairWindow.test.tsx:
- `shows the port error and Try Again instead of the QR code`: `failed` → message, `Try Again`, no QR; click invokes `start_phone_server`.

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @snaptocursor/settings test`
Expected: the new tests fail (button not found / QR shown).

- [ ] **Step 3: Implement.** In App.tsx the phone group renders by `status.phone_server.state`: `off` shows a Row with `settings-phone-off`, the Windows firewall note and the button. `failed` shows the message and `Try Again`. `on` shows today's QR block, including the `pairing_urls.length === 0` no-network case. Both buttons run `act(async () => { await invoke("start_phone_server"); await refresh(); })`. PairWindow renders `failed` the same way. Otherwise it shows today's QR, since Rust started the server before showing the window.

- [ ] **Step 4: Run the tests and typecheck**

Run: `pnpm --filter @snaptocursor/settings test && pnpm typecheck`
Expected: all pass, no type errors.

- [ ] **Step 5: Commit**

```bash
git add apps/settings locales/en/settings.ftl
git commit -m "feat(settings): connect a phone on demand instead of serving from launch"
```

### Task 5: Docs say the firewall prompt comes when you connect a phone

**Files:**
- Modify: `README.md:143` (install step 4), `README.md:263-264` (FAQ)
- Modify: `site/index.html:118`
- Modify: `SECURITY.md:9-15` (the phone server listens only after you first connect a phone, then at every launch until you unpair; the same for UDP 5353)
- Modify: `CHANGELOG.md` (Unreleased: "SnapToCursor opens no network port until you connect a phone, so Windows no longer asks about the firewall at first launch.")

- [ ] **Step 1: Edit the four files.** Move the Windows Firewall step from "first launch" to "when you click Connect a Phone".

- [ ] **Step 2: Check no stale wording remains**

Run: `grep -rn "Firewall asks\|firewall prompt on first run" README.md site SECURITY.md`
Expected: only lines that now say "when you connect a phone".

- [ ] **Step 3: Commit**

```bash
git add README.md site/index.html SECURITY.md CHANGELOG.md
git commit -m "docs: the firewall prompt comes when you connect a phone"
```

### Task 6: Verify on Windows

- [ ] **Step 1:** Fresh Windows profile (VM or host2), release build: launch, take a screenshot, open Settings. Expected: no Windows Defender Firewall prompt, and `netstat -ano | findstr 47800` shows nothing.
- [ ] **Step 2:** Click Connect a Phone… in Settings. Expected: the firewall prompt appears. Allow it on Private, and the QR code shows. Pair a phone.
- [ ] **Step 3:** Quit and relaunch. Expected: 47800 listens at launch and the phone reconnects.
- [ ] **Step 4:** Record the results in `docs/checklist-results-<date>-windows-lazy-phone.md`.
