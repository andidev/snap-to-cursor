# Check for Updates Any Time Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the owner check for an update from the menu bar menu or Settings at any time, and make the background schedule catch new releases within hours.

**Architecture:** `updates.rs` gains one shared check (`check_now`) serialized by an async lock, a recorded last-check time and failure flag, and a schedule kept in `Updates` so a manual check pushes the next background check back. The background loop checks every 6 h and on wake. The tray gets a "Check for Updates…" item that reports through a dialog; Settings always shows the Update group with a "Check now" button.

**Tech Stack:** Rust (Tauri 2, tokio, tauri-plugin-updater, tauri-plugin-dialog), React + vitest for Settings.

**Spec:** `docs/superpowers/specs/2026-12-07-check-for-updates-design.md`

## Global Constraints

- No automatic install; installing still needs the owner's click.
- `CHECK_EVERY` = 6 h; `RETRY_AFTER` stays 1 h; `TICK` stays 10 min.
- A check found on wake only when the last check is over 1 h old.
- Two checks never run at once; a version is notified at most once (existing `update-notified` file).
- Menu item text: `Check for Updates…` / `Checking for Updates…`. Settings copy is sentence case.
- Debug builds still never check in the background (`should_check`). A manual check in a debug build doesn't check either: the menu dialog says `Update checks are off in development builds.`

## Review Focus

- Clicking "Check for Updates…" while the background check is mid-flight: the click waits for it, then checks, and shows one dialog — test `a_manual_check_waits_for_a_running_one`.
- A manual check that finds a version already announced must still show the dialog (the dialog is the answer), and must not send a second notification — test `a_quiet_find_marks_the_version_announced`.
- A manual check that finds nothing while an update is downloading must not take the offer back (existing `none_available` keeps Downloading) — covered by `record_up_to_date_keeps_a_download`.
- Laptop asleep overnight: the first tick after wake checks if the last check is over 1 h old — test `checks_on_wake_only_when_stale`.
- Settings with no check yet (first 10 s after launch): shows `Not checked yet`, not "NaN ago" — test in `checkedAgo`.

---

### Task 1: Shared check, record and schedule in `updates.rs`

**Files:**
- Modify: `apps/desktop/src-tauri/src/updates.rs` (constants, `UpdateView`, `Updates`, `run`; tests in its `mod tests`)

**Interfaces:**
- Produces:
  - `pub enum CheckOutcome { Found(String), UpToDate, Failed(String) }` (`Clone, Debug, PartialEq, Eq`)
  - `pub enum Announce { Notify, Quiet }`
  - `impl Updates { pub fn record(&self, result: Result<Option<String>, String>, announce: Announce, now: SystemTime) -> CheckOutcome }` — applies `found_with` / `none_available` / `check_failed`, stores `checked_at = now`, `check_failed = result.is_err()`, and `due = next_check(result.is_ok(), now)`.
  - `impl Updates { pub fn found_with(&self, version: &str, announce: Announce) }` — `found(v)` becomes `found_with(v, Announce::Notify)`; `Quiet` sets the phase and writes the notified file but sends no notification.
  - `impl Updates { pub fn due(&self) -> SystemTime; pub fn checked_at(&self) -> Option<SystemTime> }`
  - `impl Updates { pub async fn lock_check(&self) -> tokio::sync::MutexGuard<'_, ()>; pub fn checking(&self) -> bool }` (`checking` = `try_lock` fails)
  - `pub fn should_check_now(now: SystemTime, due: SystemTime, last_tick: SystemTime, checked_at: Option<SystemTime>) -> bool`
  - `pub async fn check_now(app: &AppHandle, updates: &Updates, announce: Announce) -> CheckOutcome` — takes `lock_check`, runs `check_once`, maps the `Update` to its version, calls `record` with `SystemTime::now()`.
  - `UpdateView` gains `checking: bool`, `checked_at: Option<u64>` (unix seconds), `check_failed: bool`.

- [ ] **Step 1: Write the failing tests** in `mod tests`:

```rust
#[test]
fn record_sets_schedule_and_view() {
    let dir = tempfile::tempdir().unwrap();
    let n = Arc::new(FakeNotifier::default());
    let u = updates(&dir, &n);
    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    assert_eq!(u.view().checked_at, None);
    assert_eq!(u.record(Ok(None), Announce::Notify, t), CheckOutcome::UpToDate);
    assert_eq!(u.due(), t + Duration::from_secs(6 * 3600));
    assert_eq!(u.view().checked_at, Some(1_000_000));
    assert!(!u.view().check_failed);
    assert_eq!(u.record(Err("offline".into()), Announce::Notify, t), CheckOutcome::Failed("offline".into()));
    assert_eq!(u.due(), t + Duration::from_secs(3600));
    assert!(u.view().check_failed);
    assert_eq!(u.record(Ok(Some("0.2.0".into())), Announce::Notify, t), CheckOutcome::Found("0.2.0".into()));
    assert_eq!(u.view().available.as_deref(), Some("0.2.0"));
}

#[test]
fn a_quiet_find_marks_the_version_announced() {
    let dir = tempfile::tempdir().unwrap();
    let n = Arc::new(FakeNotifier::default());
    let u = updates(&dir, &n);
    u.found_with("0.2.0", Announce::Quiet);
    assert!(n.sent().is_empty());
    assert_eq!(u.phase(), Phase::Available { version: "0.2.0".into() });
    u.found_with("0.2.0", Announce::Notify);
    assert!(n.sent().is_empty());
}

#[test]
fn record_up_to_date_keeps_a_download() {
    // found 0.2.0, downloading(), then record(Ok(None)) → phase stays Downloading.
}

#[test]
fn checks_on_wake_only_when_stale() {
    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let h = |n: u64| Duration::from_secs(n * 3600);
    let due = t0 + h(6);
    // Normal tick, not due.
    assert!(!should_check_now(t0 + h(1), due, t0 + h(1) - Duration::from_secs(600), Some(t0)));
    // Due.
    assert!(should_check_now(t0 + h(6), due, t0 + h(6) - Duration::from_secs(600), Some(t0)));
    // Woke after 3 h asleep, last check 3 h old → check.
    assert!(should_check_now(t0 + h(3), due, t0, Some(t0)));
    // Woke after 40 min asleep, last check 40 min old → no.
    assert!(!should_check_now(t0 + Duration::from_secs(2400), due, t0, Some(t0)));
}

#[tokio::test]
async fn a_manual_check_waits_for_a_running_one() {
    // Hold lock_check(); assert checking() is true; spawn a second lock_check() and assert it
    // has not completed after a 50 ms yield; drop the first guard; the second completes.
}
```

Fill the two commented tests with the assertions their comments state.

- [ ] **Step 2: Run them to verify they fail**

Run: `cd apps/desktop/src-tauri && cargo test updates::`
Expected: compile errors for `record`, `Announce`, `should_check_now`, `lock_check`.

- [ ] **Step 3: Implement** the Produces list. `CHECK_EVERY` → `6 * 60 * 60`. Add `const WAKE_GAP: Duration = Duration::from_secs(15 * 60);` (a tick later than `TICK + 5 min` means the computer slept) and `const WAKE_STALE: Duration = Duration::from_secs(60 * 60);`. `should_check_now` = `now >= due || (now - last_tick > WAKE_GAP && checked_at.map_or(true, |c| now - c > WAKE_STALE))` (use `duration_since(...).unwrap_or_default()`). New fields on `Updates`: `check: tokio::sync::Mutex<()>`, `schedule: Mutex<Schedule>` with `due: SystemTime` (initially `UNIX_EPOCH`), `checked_at: Option<SystemTime>`, `check_failed: bool`. Rewrite `run`: sleep `FIRST_CHECK_DELAY`, then loop { if `should_check_now(now, updates.due(), last_tick, updates.checked_at())` → `check_now(&app, &updates, Announce::Notify)`; `last_tick = now`; sleep `TICK` }. Update the doc comment on `run` (6 h, and on wake).

- [ ] **Step 4: Run tests**

Run: `cd apps/desktop/src-tauri && cargo test updates:: && cargo clippy --all-targets -- -D warnings`
Expected: all pass, no warnings.

- [ ] **Step 5: Commit** — `feat(updates): one shared check, a 6-hour schedule and a check on wake`

---

### Task 2: Menu bar "Check for Updates…" and the Settings command

**Files:**
- Modify: `apps/desktop/src-tauri/src/updates.rs` (dialog texts + `check_from_menu`)
- Modify: `apps/desktop/src-tauri/src/app.rs` (menu item after `settings`, menu event)
- Modify: `apps/desktop/src-tauri/src/commands.rs` (`check_for_updates` command) and register it next to `commands::install_update` in `app.rs`

**Interfaces:**
- Consumes: `check_now`, `Announce::Quiet`, `CheckOutcome`, `start_install` (Task 1 / existing).
- Produces:
  - `pub fn result_dialog(outcome: &CheckOutcome, current: &str, self_update: bool) -> (String, String, Option<String>)` — title, message, and the label of the action button (`None` = OK only).
  - `pub fn check_from_menu(app: AppHandle, updates: Arc<Updates>, queue: Arc<Queue>, item: MenuItem<tauri::Wry>)`
  - `#[tauri::command] pub async fn check_for_updates(app: AppHandle, state: State<'_, Arc<SettingsState>>) -> Result<(), String>`

- [ ] **Step 1: Write the failing test** `result_dialog_texts` in `updates.rs` tests:

```rust
assert_eq!(
    result_dialog(&CheckOutcome::Found("0.4.0".into()), "0.3.0", true),
    ("SnapToCursor 0.4.0 is available".into(), "You have 0.3.0. Updating restarts SnapToCursor.".into(), Some("Update and Restart".into()))
);
assert_eq!(
    result_dialog(&CheckOutcome::Found("0.4.0".into()), "0.3.0", false).2,
    Some("Get 0.4.0".into())
);
assert_eq!(
    result_dialog(&CheckOutcome::UpToDate, "0.4.0", true),
    ("You\u{2019}re up to date".into(), "SnapToCursor 0.4.0 is the latest version.".into(), None)
);
assert_eq!(
    result_dialog(&CheckOutcome::Failed("timed out".into()), "0.4.0", true),
    ("Couldn\u{2019}t check for updates".into(), "timed out".into(), None)
);
```

- [ ] **Step 2: Run** `cargo test updates::tests::result_dialog_texts` — expect FAIL (not defined).

- [ ] **Step 3: Implement.** `result_dialog` per the test. `check_from_menu` spawns: set item text `Checking for Updates…` and disabled; in a debug build skip the check and use `CheckOutcome::Failed("Update checks are off in development builds.".into())`; otherwise `check_now(.., Announce::Quiet)`; restore text `Check for Updates…` and enabled; show the dialog with `tauri_plugin_dialog` from `spawn_blocking` as `TauriInstallHost::confirm` does — `OkCancelCustom(action, "Later")` when there is an action, `Ok` otherwise; on the action, `start_install(app, updates, queue)`. In `app.rs` build `MenuItemBuilder::with_id("check-updates", "Check for Updates…")`, add it right after `&settings` in the `.items(...)` list, and route `"check-updates"` to `check_from_menu` (clone the item into the handler like `tray_updates`). `check_for_updates` command: no-op `Ok(())` in debug builds, else `check_now(&app, &s.updates, Announce::Quiet).await` and return `Ok(())` (Settings reads the result from the status poll).

- [ ] **Step 4: Run** `cd apps/desktop/src-tauri && cargo test && cargo clippy --all-targets -- -D warnings` — expect pass.

- [ ] **Step 5: Commit** — `feat(updates): Check for Updates… in the menu bar menu`

---

### Task 3: Settings always shows the Update group with "Check now"

**Files:**
- Modify: `apps/settings/src/App.tsx` (the `update` type at line ~43, the Update group at ~477)
- Modify: `apps/settings/src/ui.tsx` (add `checkedAgo`)
- Test: `apps/settings/test/App.test.tsx` (`describe("updates")`), `apps/settings/test/text.test.ts` or a new `apps/settings/test/checkedAgo.test.ts`

**Interfaces:**
- Consumes: `check_for_updates` command; `UpdateView` fields `checking`, `checked_at`, `check_failed`.
- Produces: `export function checkedAgo(checkedAt: number | null, nowSeconds: number): string`

- [ ] **Step 1: Write failing tests.**

```ts
expect(checkedAgo(null, 1000)).toBe("Not checked yet");
expect(checkedAgo(1000, 1030)).toBe("Checked just now");
expect(checkedAgo(1000, 1000 + 60)).toBe("Checked 1 minute ago");
expect(checkedAgo(1000, 1000 + 5 * 60)).toBe("Checked 5 minutes ago");
expect(checkedAgo(1000, 1000 + 3600)).toBe("Checked 1 hour ago");
expect(checkedAgo(1000, 1000 + 9 * 3600)).toBe("Checked 9 hours ago");
expect(checkedAgo(1000, 1000 + 2 * 86400)).toBe("Checked 2 days ago");
```

In `App.test.tsx` `describe("updates")`, replace "no update row when up to date" with:
- `shows the version and a Check now button when up to date` — status `update: { current: "0.1.0", available: null, downloading: false, checking: false, checked_at: null, check_failed: false }`; expect text `SnapToCursor 0.1.0`, text `Not checked yet`; clicking button `Check now` calls `invoke("check_for_updates")`.
- `shows checking` — `checking: true` → text `Checking…`.
- `shows a failed check` — `check_failed: true` → text `Couldn't reach GitHub. Try again.`
- Existing "offers an available update" tests keep passing unchanged.

- [ ] **Step 2: Run** `pnpm --filter settings test` (check the package name in `apps/settings/package.json`) — expect the new tests to FAIL.

- [ ] **Step 3: Implement.** Extend the `update` type with `checking?: boolean; checked_at?: number | null; check_failed?: boolean`. Render the Update group always: when `available`, today's row unchanged; otherwise a row with `SnapToCursor {current}` and a muted second line — `Checking…` if checking, else `Couldn't reach GitHub. Try again.` (danger text) if `check_failed`, else `checkedAgo(checked_at, Date.now()/1000)` + ` · checks every 6 hours` — and a `MacButton` `Check now` calling `act(() => invoke("check_for_updates"))`.

- [ ] **Step 4: Run** `pnpm --filter <settings pkg> test && pnpm --filter <settings pkg> typecheck` — expect pass.

- [ ] **Step 5: Commit** — `feat(settings): the Update group shows the version and Check now`

---

### Task 4: Changelog

- [ ] Add under an `## Unreleased` heading in `CHANGELOG.md` (follow its existing format): "Check for Updates… in the menu bar menu and Check now in Settings; the app also checks every 6 hours and when the computer wakes."
- [ ] Commit — `docs: changelog for checking for updates any time`
