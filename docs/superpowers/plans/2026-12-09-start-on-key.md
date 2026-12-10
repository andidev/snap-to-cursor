# Start on a key press Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One Start setting (now, countdown, key) replaces the countdown's on/off switch; "key" waits on the countdown screen until any key starts the recording.

**Architecture:** `RecordingConfig.countdown: bool` becomes `start: StartMode`. The session's Countdown phase serves both waits: the page runs the timer for `countdown` and waits for a key for `key`; both end in the existing `recording_record`. The state payload carries `start` instead of `countdown`.

**Tech Stack:** Rust (Tauri 2) in `apps/desktop/src-tauri`, React + Vitest in `apps/settings`.

**Spec:** `docs/superpowers/specs/2026-12-09-start-on-key-design.md`

## Global Constraints

- Values: `start` is `"now" | "countdown" | "key"`; `countdown_s` stays 3, 5 or 10 (default 3).
- Saved files: no `start` and `countdown: false` loads as `now`; otherwise `countdown`.
- Toolbar labels: `Now`, `<countdown_s> s`, `On key`; the timer icon always; T and a click cycle now → countdown → key.
- Waiting screen copy: "Any key starts · Esc cancels"; a keyboard icon in the circle.
- Settings row: "Start recording": Right away / After a countdown / When I press a key.
- Commands: run cargo with the PATH prefix and pnpm via `npx -y pnpm@12.26.0`, each bounded with `perl -e 'alarm N; exec @ARGV'`.

## Review Focus

- A modifier pressed alone (⌘, ⇧, ⌥, ⌃) while waiting: nothing starts.
- A held key's repeat while waiting: starts once, never cancels what it started.
- Esc while waiting: cancels, nothing recorded.
- A settings file from 0.4.1 (no `countdown`, no `start`): loads as countdown, 3 s.
- Settings changed to `now` while the waiting screen shows: the open wait still starts on a key (the phase decides, not the setting).

---

### Task 1: Rust: the Start setting

**Files:**
- Modify: `src/recording/settings.rs`, `src/recording/session.rs` (`record`), `src/recording/ui.rs` (`StatePayload`, `record_starts_now`, `shown_settings_changed`, their tests), `src/commands.rs`, `src/app.rs`

**Interfaces:**
- Produces: `pub enum StartMode { Now, Countdown, Key }` (serde `snake_case`, default `Countdown`); `RecordingConfig.start: StartMode`; `RecordingConfig::countdown_secs(&self) -> u8` (countdown_s for `Countdown`, else 0); `RecordingConfig::waits(&self) -> bool` (not `Now`); command `set_recording_start(start: StartMode)` replacing `set_recording_countdown_on`; `StatePayload.start: StartMode` replacing `countdown`.

- [ ] **Step 1: Write the failing tests** in `settings.rs`: `start_defaults_to_the_countdown` (default `start == Countdown`, `countdown_secs() == 3`); `an_older_file_keeps_its_countdown_choice` (`{"countdown":false}` → `Now`; `{"countdown":true,"countdown_s":5}` → `Countdown`, 5; `{}` → `Countdown`; `{"start":"key"}` → `Key`, `countdown_secs() == 0`, `waits()`). In `session.rs`: `start_on_key_waits_in_the_countdown_phase` (start `Key`: `ready`+`record` → `Phase::Countdown`; `record` again → `Recording`; with `Now` → `Recording` at once).
- [ ] **Step 2: Run** `cargo test --lib recording::settings recording::session` — expect compile failures on `start`.
- [ ] **Step 3: Implement**: the enum and field; the legacy `countdown` read in `RecordingSettings::load` (parse to `serde_json::Value` first: no `start` and `countdown == false` → `Now`); `record()` goes to Countdown when `waits()`; `record_starts_now(phase, waits: bool)`; `shown_settings_changed` compares `start`; the command and its registration; fix the existing tests that set `countdown`.
- [ ] **Step 4: Run** `cargo test --lib` — all pass; `cargo clippy --all-targets` — no new warnings in the touched files.
- [ ] **Step 5: Commit** `feat(recording): one Start setting: now, countdown or key`.

### Task 2: UI: toolbar, waiting screen and Settings

**Files:**
- Modify: `apps/settings/src/recording/state.tsx` (`StatePayload.start`, a keyboard icon `I.keyboard`), `src/screenshot/Picker.tsx` (`toggleCountdown` → `cycleStart`), `src/recording/Ready.tsx` (the wait), `src/App.tsx` (the Settings row)
- Test: `test/Picker.test.tsx`, `test/Recording.test.tsx`, `test/App.test.tsx`

**Interfaces:**
- Consumes: `set_recording_start { start }`, `recording_record`, `recording_cancel_countdown`, `StatePayload.start`.
- Produces: `nextStart(s: Start): Start` (now → countdown → key → now), exported from `state.tsx`.

- [ ] **Step 1: Write the failing tests**:
  - Picker `t_and_the_timer_cycle_now_countdown_key`: labels `Now`, `3 s`, `On key` (by `start`); T and a click send `set_recording_start` with the next value.
  - Recording `waiting_for_a_key_starts_on_any_key_and_esc_cancels`: phase countdown, start key: the circle shows no number (`data-testid="count"` holds the keyboard icon), "Any key starts · Esc cancels"; `Shift` alone and `Meta` alone call nothing; a repeat calls nothing; `a` calls `recording_record` once; Esc calls `recording_cancel_countdown`; a click on the circle calls `recording_record`; no timer fires `recording_record` after 4 s (fake timers).
  - Recording: the existing countdown test still sees "Any key cancels" with start `countdown`.
  - App `start_recording_has_three_choices`: the segmented "Start recording" sends `set_recording_start`; "Count down from" shows only for `countdown`.
- [ ] **Step 2: Run** `npx -y pnpm@12.26.0 --filter settings test` — the new tests fail.
- [ ] **Step 3: Implement**: Ready's timer runs only for `start === "countdown"`; its key handler while `phase === "countdown"`: for `key`, Esc cancels, a modifier alone or a repeat is ignored, anything else records; for `countdown` as today. The circle is a button for `key`. Picker's T and the timer button call `set_recording_start` with `nextStart`.
- [ ] **Step 4: Run** the settings tests and `typecheck` — all pass.
- [ ] **Step 5: Commit** `feat(recording): start on a key press from the picker and Settings`.

### Task 3: Ship it

- [ ] **Step 1:** CHANGELOG (Unreleased, Changed): the countdown toggle becomes Start: Now, a countdown, or On key.
- [ ] **Step 2:** `scripts/build-mac.sh` (the updater bundle's signing may fail without its password; the app bundle is what counts), run it from the worktree, and check with the owner: each of the three starts after a pick, Esc while waiting, a modifier alone while waiting.
- [ ] **Step 3: Commit** `docs: changelog for Start on key`.
