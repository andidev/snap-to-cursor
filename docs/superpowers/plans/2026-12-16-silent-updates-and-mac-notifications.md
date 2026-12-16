# Silent Updates and Mac Notifications Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mac notifications reach the owner whatever window opened first, and updates install by themselves at a quiet moment, never interrupting anything.

**Architecture:** A `MacNotifier` on `UNUserNotificationCenter` replaces the plugin notifier on macOS, built once by `notify::app_notifier`. The updater gains a `Ready` phase: with the new setting on, a found version is fetched at once (Mac/AppImage: put in place on disk; Windows: bytes kept in memory) and the app restarts later when a pure quiet-moment rule (launch with no input yet, 10 min idle, wake before input) and a pure busy rule both allow it. Platform idle time and the busy signals are read behind small functions so the rules stay unit-testable with fakes.

**Tech Stack:** Rust (Tauri v2, tauri-plugin-updater 2.14, objc2 0.6 / objc2-user-notifications 0.3 / objc2-core-graphics 0.3, windows 0.101, zbus 6), React settings app (`apps/settings`), Fluent (`locales/*`).

**Spec:** `docs/superpowers/specs/2026-12-16-silent-updates-and-mac-notifications-design.md`

All Rust paths below are relative to `apps/desktop/src-tauri/`. Run cargo with
`export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"` and bound long commands with
`perl -e 'alarm 900; exec @ARGV' cargo …`.

## Global Constraints

- Release builds only: debug and e2e builds never check (`should_check`) and never restart.
- The automatic path never shows a dialog or prompt; an agent waiting counts as busy. The click path keeps today's confirmation when an agent is waiting.
- `restart` still calls `crate::screenshot::ui::discard_on_exit` before `app.restart()`.
- Never install or restart at quit or logout.
- Setting: **Install updates automatically**, on by default; hidden where `self_update_supported()` is false (Linux `.deb`). Off = today's behaviour exactly.
- Quiet moments: **Launch** only if no keyboard/mouse input since the app started; **Idle** = no input for 10 minutes; **Wake** from sleep before any input since waking.
- Busy = recording (Ready, Countdown incl. start-key wait, Recording, Paused), picker open, editor open, export running, `queue.pending()` not empty, phone upload under way, pairing request waiting, Settings or Connect a Phone window open (ignored at the Idle moment only). The busy check runs immediately before restarting.
- A failed automatic download shows nothing; it is logged and retried at the next check.
- A Mac install the app can't write to (its `.app` or the folder holding it) takes today's click-to-install path for that version, with the "new version" notification.
- "Updated to X" shows on the first launch of any version newer than the one last run, never on a first install (no `last-version` file).
- Release notes URL: `https://github.com/andidev/snap-to-cursor/releases/tag/v{version}`.
- Every new string goes through Fluent in all eight locales: de, en, es, fr, ja, pt-BR, sv, zh-Hans (machine translation for non-English, as today).
- Windows and Linux notifications keep `TauriNotifier`.

## Review Focus

1. **The owner presses a shortcut in the same second a quiet moment fires** — the busy check is read after any await and right before `restart`, so the started picker/recording wins and no restart happens (test in Task 6: busy flips between fetch and restart).
2. **A newer release appears while one is `Ready`** — the newer one replaces it; Mac/AppImage fetch again over the top, Windows drops the old bytes; never restarts into the older version (test in Task 5).
3. **The setting is turned off while a version is `Ready`** — no automatic restart happens; the menu still offers "Restart to Update to X" (the bits are on disk on the Mac) (test in Task 6).
4. **Idle time can't be read** (Linux without Mutter/ScreenSaver, or an error) — `idle_seconds()` returns `None`: Launch and Idle never fire, Wake fires only by the tick gap with `None` treated as "not quiet"; nothing restarts on guesswork (test in Task 4).
5. **Clock jumps / sleep across the launch window** — Launch uses monotonic `Instant` since start compared to idle seconds; a laptop that sleeps right after login doesn't count as "no input since start" on wake unless idle ≥ time since wake (test in Task 4).

---

## Part 1 — Mac notifications

### Task 1: `MacNotifier` and one notifier factory

**Files:**
- Create: `src/notify_macos.rs` (`#[cfg(target_os = "macos")]`)
- Modify: `src/notify.rs`, `src/lib.rs`, `src/app.rs` (lines ~627–635, 659, 744, 774), `src/screenshot/ui.rs` (lines ~750, 763, 814), `src/delivery/macos.rs` (export the bundle guard)
- Modify: `docs/manual-checklist.md`

**Interfaces:**
- Produces: `pub fn app_notifier(app: &AppHandle) -> Arc<dyn Notifier>` in `notify.rs` — `MacNotifier` on macOS, `TauriNotifier` elsewhere. Every former `TauriNotifier(app.clone())` / `Arc::new(TauriNotifier(...))` call site uses it.
- Produces: `Notifier::notify_link(&self, title: &str, body: &str, url: &str)` with a default body that calls `notify(title, body)` (Task 8 overrides it on macOS).
- Produces: `pub fn in_app_bundle() -> bool` in `delivery/macos.rs` (the existing `.app` bundle-path check, lifted out of `notification_status`).
- Produces in `notify_macos.rs`: `pub enum Post { Ask, Send, Drop }` and `pub fn post_decision(status: NotificationStatus) -> Post` (`NotDetermined → Ask`, `Granted → Send`, `Denied → Drop`).

- [ ] **Step 1: Write the failing test** in `notify_macos.rs`:

```rust
#[test]
fn asks_once_then_sends_or_drops() {
    assert_eq!(post_decision(NotificationStatus::NotDetermined), Post::Ask);
    assert_eq!(post_decision(NotificationStatus::Granted), Post::Send);
    assert_eq!(post_decision(NotificationStatus::Denied), Post::Drop);
}
```

- [ ] **Step 2: Run** `cargo test --lib notify_macos` — Expected: FAIL (module missing).

- [ ] **Step 3: Implement `MacNotifier`.** `notify` runs off the caller's thread (spawn a std thread so a call from the main thread never blocks it): if `!in_app_bundle()` log `notification (no bundle): {title}` and return. Read status with `getNotificationSettingsWithCompletionHandler` (as `notification_status`). `Ask` → `requestAuthorizationWithOptions_completionHandler(Alert | Sound)`, wait up to 60 s for the answer, then `Send` if granted else log and drop. `Send` → `UNMutableNotificationContent` with title/body, `UNNotificationRequest::requestWithIdentifier_content_trigger(uuid, content, None)`, `addNotificationRequest_withCompletionHandler`; a non-nil `NSError` is logged as `notification refused: {localizedDescription}`. Serialize the ask with a `Mutex<()>` so two first posts don't ask twice. Add `notify_macos` to `lib.rs`, `app_notifier` to `notify.rs`, and replace every `TauriNotifier(` construction outside `notify.rs`.

- [ ] **Step 4: Add the hand-run test** in `notify_macos.rs`, `#[test] #[ignore = "needs a bundled app and notification permission"] fn posts_after_the_status_check()`: calls `crate::delivery::macos::notification_status()` (make it `pub(crate)`) first, then posts through the same code path with a completion channel and asserts no error and that the identifier appears in `getDeliveredNotificationsWithCompletionHandler` within 5 s. Document in the test comment how to run it from a bundled dev build (as the other ignored Mac tests do).

- [ ] **Step 5: Run** `cargo test --lib notify` and `cargo clippy --all-targets -- -D warnings` — Expected: PASS, no warnings.

- [ ] **Step 6: Checklist row** in `docs/manual-checklist.md` under notifications: "Open Settings, close it, then ask for a photo from an agent with no phone connected → the banner shows." 

- [ ] **Step 7: Commit** `fix(notify): post Mac notifications through UNUserNotificationCenter`.

---

## Part 2 — Silent updates

### Task 2: The setting

**Files:**
- Modify: `src/config.rs` (`Paths.update_file: root.join("updates.json")` + test), `src/updates.rs` (`UpdateConfig`, `UpdateView.auto_install`), `src/commands.rs` (`set_auto_update`, register in the handler list), `src/app.rs` (load + pass to `Updates::new`)
- Modify: `../../apps/settings/src/App.tsx` (type at ~69–80, Update group at ~736–795)
- Modify: `../../locales/*/settings.ftl` (8 files)
- Test: `src/updates.rs` tests, `src/config.rs` tests

**Interfaces:**
- Produces: `#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)] #[serde(default)] pub struct UpdateConfig { pub auto_install: bool }`, `Default` = `true`; `UpdateConfig::load(path: &Path) -> UpdateConfig` (missing/broken file → default) and `save(&self, path: &Path) -> Result<(), String>` via the project's `write_atomic`.
- Produces: `Updates::new(current, notified_file, notifier, self_update, config_file: PathBuf)` — reads config at construction; `Updates::auto_install(&self) -> bool` (false when `!self_update`); `Updates::set_auto_install(&self, on: bool) -> Result<(), String>`.
- Produces: `UpdateView.auto_install: bool`; tauri command `set_auto_update(state, on: bool) -> Result<bool, String>`.
- Produces (TS): `update.auto_install?: boolean`, switch `id="auto-update"` shown only when `update.self_update`.

- [ ] **Step 1: Failing tests:** `update_config_defaults_on_and_round_trips` (missing file → `auto_install == true`; save `false`, load → `false`; garbage file → `true`) and `auto_install_is_off_for_a_package_install` (`Updates::new(.., self_update=false, ..)` → `auto_install() == false`, `view().auto_install == false`).
- [ ] **Step 2: Run** `cargo test --lib updates::tests::update_config` — FAIL.
- [ ] **Step 3: Implement** the struct, path, constructor argument (update the two test helpers and `SettingsState::new` placeholder at `commands.rs:66`), command and view field.
- [ ] **Step 4: Settings UI:** switch in the Update group, label `settings-update-auto` = "Install updates automatically", help `settings-update-auto-help` = "Updates download in the background and install when you're not using SnapToCursor." Pattern: the `capture_card` switch (App.tsx:1032).
- [ ] **Step 5: Run** `cargo test --lib`, `npx pnpm --filter settings test` and `npx pnpm --filter settings typecheck` (or the scripts in `apps/settings/package.json`) — PASS; the i18n key-parity test passes for all eight locales.
- [ ] **Step 6: Commit** `feat(updates): Install updates automatically setting`.

### Task 3: Busy signals

**Files:**
- Create: `src/busy.rs`
- Modify: `src/app.rs` (getters beside `set_editor_open`/`sync_dock`), `src/screenshot/ui.rs` (`picker_open`), `src/recording/session.rs` (lock-free export count), `src/phone_uploads.rs` (`Uploads::busy`), `src/phone_service.rs` (`uploads()` getter), `src/lib.rs`

**Interfaces:**
- Produces: `#[derive(Default, Clone, Copy, Debug)] pub struct Busy { pub recording: bool, pub picker: bool, pub editor: bool, pub export: bool, pub agent_waiting: bool, pub phone_upload: bool, pub pairing: bool, pub window: bool }`.
- Produces: `pub enum Moment { Launch, Idle, Wake }` (used by Task 4 too).
- Produces: `pub fn blocks(b: &Busy, moment: Moment) -> bool` — any field true, except `window` is ignored when `moment == Moment::Idle`.
- Produces: `pub fn gather(app: &AppHandle) -> Busy`, reading:
  - `recording`: `recording::ui::holds_paste(app)` (Ready/Countdown/Recording/Paused);
  - `picker`: new `screenshot::ui::picker_open() -> bool` reading `SHOWN` (any overlay open, photo or video mode);
  - `editor`: new `app::editor_open() -> bool` = `EDITOR_OPEN || VIDEO_EDITOR_OPEN`;
  - `export`: new `RecSession::exports_running() -> bool` backed by an `AtomicUsize` updated wherever `jobs` is pushed/removed (session.rs ~1715, 1755, 1797, 1982, 1987);
  - `agent_waiting`: `SettingsState.queue.pending()` non-empty;
  - `phone_upload`: new `Uploads::busy() -> bool` = any `open` entry touched within `UPLOAD_IDLE` or any `FinishState::Finishing`; reached via new `PhoneService::uploads() -> Arc<Uploads>`;
  - `pairing`: `SettingsState.pair_requests.pending().is_some()`;
  - `window`: new `app::settings_or_pair_open(app) -> bool` = `SETTINGS_LABEL` or `PAIR_LABEL` window visible.
  A missing managed state counts as not busy for that signal.

- [ ] **Step 1: Failing tests** in `busy.rs`: `nothing_running_is_quiet` (`Busy::default()` doesn't block at any moment); `each_signal_blocks` (each field alone blocks at Launch and Wake); `an_open_settings_window_waits_except_when_idle` (`window` alone blocks Launch and Wake, not Idle). Plus `Uploads::busy` tests in `phone_uploads.rs`: false when empty, true with a fresh open piece upload, true while finishing, false for an upload last touched more than `UPLOAD_IDLE` ago. Plus in `recording/session.rs`: `exports_running` true after an export starts and false after it finishes and after `cancel_export` (follow the existing export tests' fakes).
- [ ] **Step 2: Run** `cargo test --lib busy phone_uploads recording::session` — FAIL.
- [ ] **Step 3: Implement** the getters and `gather`.
- [ ] **Step 4: Run** the same tests and `cargo clippy --all-targets -- -D warnings` — PASS.
- [ ] **Step 5: Commit** `feat(updates): one busy check across recording, editors, exports, phone and agents`.

### Task 4: Idle time and the quiet-moment rule

**Files:**
- Create: `src/platform/idle.rs` (per-OS `idle_seconds`), `src/quiet.rs`
- Modify: `src/platform/mod.rs`, `src/lib.rs`, `Cargo.toml` (only if `CGEventSource` needs an `objc2-core-graphics` feature)

**Interfaces:**
- Produces: `pub fn idle_seconds() -> Option<u64>` in `platform` — macOS `CGEventSourceSecondsSinceLastEventType(CombinedSessionState, kCGAnyInputEventType)`; Windows `GetLastInputInfo` with `GetTickCount` (wrapping subtraction); Linux: `org.gnome.Mutter.IdleMonitor` `GetIdletime` (ms) then `org.freedesktop.ScreenSaver.GetSessionIdleTime` via the existing zbus, else `None`. It may block for D-Bus; callers use `spawn_blocking`.
- Produces in `quiet.rs`: `pub const IDLE_AFTER: Duration = Duration::from_secs(600);` and
  `pub fn is_quiet(moment: Moment, idle: Option<Duration>, since_start: Duration, since_wake: Option<Duration>) -> bool`:
  - `None` idle → false at every moment;
  - `Launch` → `idle >= since_start`;
  - `Idle` → `idle >= IDLE_AFTER`;
  - `Wake` → `since_wake.is_some_and(|w| idle >= w)`.

- [ ] **Step 1: Failing tests** in `quiet.rs`: `launch_is_quiet_only_with_no_input_since_start` (start 40 s ago, idle 45 s → true; idle 5 s → false); `idle_needs_ten_minutes` (599 s false, 600 s true); `wake_is_quiet_until_the_first_input` (woke 30 s ago, idle 31 s → true; idle 3 s → false; `since_wake None` → false); `unknown_idle_is_never_quiet` (all three moments false with `None`); `sleep_after_login_is_not_launch_quiet_by_itself` (since_start 3 h, idle 20 s → Launch false).
- [ ] **Step 2: Run** `cargo test --lib quiet` — FAIL.
- [ ] **Step 3: Implement** `is_quiet` and `idle_seconds` for the three systems.
- [ ] **Step 4: Hand-run test** `#[ignore] fn idle_seconds_reads_this_session()` in `platform/idle.rs`: `idle_seconds()` is `Some` and under 60 right after the developer touched the keyboard (macOS/Windows; Linux GNOME).
- [ ] **Step 5: Run** `cargo test --lib quiet platform` and clippy — PASS.
- [ ] **Step 6: Commit** `feat(updates): read idle time and decide quiet moments`.

### Task 5: Automatic fetch and the `Ready` phase

**Files:**
- Modify: `src/updates.rs`
- Modify: `../../locales/*/desktop.ftl` (8 files)

**Interfaces:**
- Consumes: `UpdateConfig`/`Updates::auto_install` (Task 2).
- Produces: `Phase::Ready { version: String }` — fetched, waiting to restart. `UpdateView` reports it as `available = Some(version)`, `downloading = false`, plus new `ready: bool`.
- Produces: `InstallHost` gains
  - `fn can_replace_self(&self) -> bool` (Mac: write access to `current_exe()`'s `.app` and its parent folder via `libc::access(W_OK)`; Windows and AppImage: true);
  - `fn fetch(&self) -> BoxFuture<'_, Result<(), String>>` — Mac/AppImage: `download_and_install` of the version `check` kept; Windows: `Update::download` and keep the bytes (replacing earlier bytes);
  - `fn apply_and_restart(&self)` — Mac/AppImage: `restart()`; Windows: `Update::install(bytes)` (installer reopens the app).
  Existing `download`/`restart` stay for the click path.
- Produces: `pub async fn auto_fetch_with(updates: &Updates, host: &dyn InstallHost)` — called after a check finds a version while `auto_install()`; uses the `try_start_install` guard; `check` again → same version → `fetch` → `Phase::Ready`; error → log, phase back to `Available` without notifying (retry at next check); `!can_replace_self()` → today's announcement via `found_with(.., Announce::Notify)` and no fetch.
- Changes: `found_with` skips the notification (but still writes `update-notified`) when `auto_install()`; a found version newer than a `Ready` one moves to `Available` so `auto_fetch_with` fetches it; `Ready` is never taken back by `none_available`.
- Produces: `menu_label(Phase::Ready{version}, _)` → `t("update-menu-restart", version)` = "Restart to Update to {version}", clickable. A click on `Ready` goes to `restart_ready_with(updates, host)`: confirmation if an agent is waiting (as today), then `apply_and_restart`.

- [ ] **Step 1: Failing tests** (extend `FakeHost` with `replaceable: bool`, `fetched: Mutex<Vec<String>>`, `restarted: AtomicBool`, `applied: AtomicBool`):
  - `auto_on_fetches_silently_and_waits` — `auto_install` on, found 0.2.0, `auto_fetch_with` → phase `Ready{0.2.0}`, notifier sent nothing, not restarted.
  - `auto_off_announces_as_today` — setting off: found → one "is available" notification, phase `Available`, nothing fetched.
  - `a_failed_fetch_is_silent_and_retried` — `fetch` errors → phase `Available{0.2.0}`, no notification; a second `auto_fetch_with` fetches again.
  - `an_install_it_cant_write_falls_back_to_the_click` — `replaceable=false` → one "is available" notification, nothing fetched, phase `Available`.
  - `a_newer_release_replaces_the_ready_one` — `Ready{0.2.0}`, found 0.3.0 → fetch runs for 0.3.0 → `Ready{0.3.0}` (Review Focus 2).
  - `the_menu_offers_restart_when_ready` — `menu_label(&Phase::Ready{..})` == `("Restart to Update to 0.2.0", true)`.
  - `clicking_ready_restarts_after_confirming_a_waiting_agent` — one pending request: confirm asked; declined → no restart; accepted → `applied`.
- [ ] **Step 2: Run** `cargo test --lib updates` — FAIL.
- [ ] **Step 3: Implement** the phase, host methods (real `TauriInstallHost` keeps `Option<Vec<u8>>` bytes on Windows), `auto_fetch_with`, `restart_ready_with`, `found_with` change, menu label, Settings button text when `ready` ("Restart to update"). Windows installer mode: use quiet (`/S`, via `tauri.conf.json` `plugins.updater.windows.installMode: "quiet"`) if the app reopens by itself after it in a hand test; otherwise keep passive. Strings: `update-menu-restart` in desktop.ftl ×8; Settings label in settings.ftl ×8.
- [ ] **Step 4: Run** `cargo test --lib updates` and clippy — PASS.
- [ ] **Step 5: Commit** `feat(updates): fetch updates silently and hold them ready`.

### Task 6: Restart at a quiet moment

**Files:**
- Modify: `src/updates.rs` (`run`, new `QuietHost` trait), `src/app.rs` (record start `Instant`, pass app clock in)

**Interfaces:**
- Consumes: `busy::{gather, blocks, Moment}` (Task 3), `quiet::is_quiet`, `platform::idle_seconds` (Task 4), `Phase::Ready`, `InstallHost::apply_and_restart` (Task 5).
- Produces: `pub trait QuietHost: Send + Sync { fn idle(&self) -> Option<Duration>; fn busy(&self) -> Busy; fn since_start(&self) -> Duration; }`.
- Produces: `pub fn try_quiet_restart(updates: &Updates, quiet: &dyn QuietHost, host: &dyn InstallHost, moment: Moment, since_wake: Option<Duration>) -> bool` — true and calls `apply_and_restart` only when `updates.auto_install()`, phase is `Ready`, `is_quiet(..)` and `!blocks(&quiet.busy(), moment)`; reads `busy` last.
- `run` changes: `TICK` becomes 60 s; checks still follow `due`/`should_check_now` (6 h by the clock, wake if stale; `WAKE_GAP` stays 15 min). After each check, if a version was found and `auto_install()`, await `auto_fetch_with`. Then each tick: Launch moment when `Ready` and no Launch attempt yet this run *and* `since_start < 5 min` *(builder's call: the window in which a launch can still be "launch")*; Wake moment when the tick gap > `WAKE_GAP` (keep `since_wake` from that tick); otherwise Idle. Idle is read with `spawn_blocking(idle_seconds)`.

- [ ] **Step 1: Failing tests** with a `FakeQuiet { idle, busy, since_start }`:
  - `restarts_at_launch_before_any_input` — `Ready`, since_start 40 s, idle 40 s, not busy → true, applied.
  - `waits_when_typing_after_login` — idle 3 s at Launch → false.
  - `restarts_after_ten_idle_minutes_even_with_settings_open` — Idle, idle 601 s, `busy.window = true` → true.
  - `never_restarts_while_busy` — each `Busy` field (except `window` at Idle) → false.
  - `a_shortcut_in_the_last_second_wins` — `FakeQuiet::busy` returns busy on the call made in `try_quiet_restart` (the only call) → false (Review Focus 1).
  - `turning_the_setting_off_stops_the_wait` — `Ready`, setting off, quiet → false; `menu_label` still offers restart (Review Focus 3).
  - `nothing_ready_nothing_restarts` — phase `Available` or `Idle` → false.
- [ ] **Step 2: Run** `cargo test --lib updates` — FAIL.
- [ ] **Step 3: Implement** `QuietHost` (real one over `gather`, `idle_seconds`, a start `Instant` stored when `Updates` is built in `app.rs` ~627), `try_quiet_restart`, and the loop.
- [ ] **Step 4: Run** `cargo test --lib` and clippy — PASS.
- [ ] **Step 5: Commit** `feat(updates): restart into a ready update at a quiet moment`.

### Task 7: "Updated to X"

**Files:**
- Modify: `src/config.rs` (`Paths.last_version_file: root.join("last-version")`), `src/updates.rs`, `src/notify_macos.rs` (click delegate), `src/app.rs` (call at launch; tray item), `Cargo.toml` (`semver = "1"`, already in the tree via the updater)
- Modify: `../../locales/*/desktop.ftl` (8 files)

**Interfaces:**
- Produces: `pub fn updated_from(last: Option<&str>, current: &str) -> bool` — true only if `last` parses and `current` is a higher semver; `None`/garbage → false.
- Produces: `pub fn note_launch(last_version_file: &Path, current: &str, notifier: &dyn Notifier) -> Option<String>` — reads the file, notifies if `updated_from`, always writes `current`; returns the version announced.
- Produces: `pub fn release_notes_url(version: &str) -> String` = `https://github.com/andidev/snap-to-cursor/releases/tag/v{version}`.
- Produces: `MacNotifier::notify_link` — puts `url` in `content.userInfo["url"]`; a `UNUserNotificationCenterDelegate` set once at startup opens `userInfo["url"]` with `platform::open_url` on `didReceiveNotificationResponse`, and presents banners while the app is frontmost (`willPresentNotification` → banner+sound).
- Produces: tray `MenuItem` id `"whats-new"`, text `t("update-whats-new", version)` = "What's New in {version}", on Windows and Linux only, visible from a launch where `note_launch` returned `Some` until the next `Ready`/update; click opens `release_notes_url`.
- Strings: `update-updated-title` = "Updated to {version}"; `update-updated-text-mac` = "See what's new"; `update-updated-text-menu` = "See what's new from {menu}." (`menu` as in `announcement`).

- [ ] **Step 1: Failing tests:** `updated_only_when_newer` (`(None,"0.7.0")` false, `("0.6.0","0.7.0")` true, `("0.7.0","0.7.0")` false, `("0.8.0","0.7.0")` false, `("junk","0.7.0")` false); `note_launch_announces_once_and_remembers` (first install: no file → no notification, file now "0.7.0"; file "0.6.0" → one notification titled "Updated to 0.7.0", file "0.7.0"; second call → none); `release_notes_link` (`release_notes_url("0.7.0")` == the spec URL).
- [ ] **Step 2: Run** `cargo test --lib updates` — FAIL.
- [ ] **Step 3: Implement**, call `note_launch` in `app.rs` setup right after `Updates::new`, using `notify_link` with `release_notes_url`.
- [ ] **Step 4: Run** `cargo test --lib`, clippy — PASS.
- [ ] **Step 5: Checklist rows** in `docs/manual-checklist.md`: Mac: install the previous release, let it auto-update while idle (or click "Restart to Update"), see "Updated to X", click it → the release page opens. Windows: same, then the menu shows "What's New in X".
- [ ] **Step 6: Commit** `feat(updates): say once that it updated, with the release notes`.

### Task 8: Docs and changelog

**Files:**
- Modify: `CHANGELOG.md` (`## [Unreleased]`), `README.md` ("How do I update?" FAQ, "Stays up to date" feature), `site/index.html` (matching text)

- [ ] **Step 1:** CHANGELOG Unreleased — Added: updates download in the background and install at a quiet moment (after login before you start working, after 10 minutes away, or on wake), never during a recording, editor, export, phone upload or agent request; "Updated to X" notification with release notes; Settings → Install updates automatically (on). Fixed: Mac notifications were dropped once Settings or Connect a Phone had been opened. Note: updating from 0.6.0 or earlier still needs one click on the menu item.
- [ ] **Step 2:** README and site: describe the same behaviour, the setting, and that a Linux `.deb` still opens the download page.
- [ ] **Step 3: Run** the repo's docs/site checks if any (`npx pnpm -w lint` or as in CONTRIBUTING.md) — PASS.
- [ ] **Step 4: Commit** `docs: silent updates and the notification fix`.
