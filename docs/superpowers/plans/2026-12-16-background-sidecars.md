# Per-source sound files after the editor opens — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Stop on macOS no longer waits for `mic.m4a` / `computer.m4a`; they are written in the background and the editor picks them up when they are there.

**Architecture:** The Mac recorder's `stop` keeps the pieces' sound files and remembers, per take folder, what to join; `TakeInfo.sidecars_pending` says so. The session hands that work (`Recorder::write_sidecars`) to a small job registry (`SidecarJobs`), which runs it on a thread, lets Done wait on it, lets Esc hand the folder's removal to it, and bumps a counter when one ends. The UI turns the counter into a `recording://sidecars` event; the editor then fetches the files' URLs with a new command.

**Tech Stack:** Rust (Tauri 2, objc2 AVFoundation), React 19 + Vitest.

**Spec:** `docs/superpowers/specs/2026-12-16-background-sidecars-design.md`

## Global Constraints

- macOS only: Windows and Linux recorders keep writing their files at stop (`sidecars_pending: false`).
- A window take whose computer audio is written apart (`a.capture.sound.is_some()`, "apart" in `macos.rs`) keeps today's behavior: both files written at stop, nothing pending. (Its computer audio goes into the video; splitting the mic out is not worth it here. Builder's call, recorded in the spec's spirit.)
- Per-source files stay optional: a failed job never fails the take or its plain export.
- A muted source must never end up in an export: an export with a mute waits for the job; a failed job fails that export.
- Esc never waits for the job.
- Cargo: prefix with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`, bound with `perl -e 'alarm 1800; exec @ARGV'`, run from `apps/desktop/src-tauri`. pnpm: `npx -y pnpm@12.29.0`.

## Review Focus

1. Sidecars arrive while the editor is playing: the sound must switch from the take's own sound to the sidecars without a moment of double sound or silence (Task 4 test: `sidecars_arriving_while_playing_switch_the_sound_once`).
2. Esc right after Stop on a long take: the editor closes at once, and the folder is gone once the job ends (Task 3 test: `esc_while_the_files_are_written_doesnt_wait_and_leaves_nothing`).
3. A mute pressed the moment the buttons appear, then Done at once: the export uses the kept source's file, never the take's mixed sound (Task 3 test: `mutes_are_refused_until_the_files_are_there`).
4. A take picked with ⌥ (straight to export): the job still runs, and the export doesn't wait for it (Task 3 test: `a_take_sent_straight_to_export_still_gets_its_files`).
5. App quit mid-job: next launch leaves no `mic_<n>.m4a`, `computer_<n>.m4a`, `*.part` or `*.silence.wav` in a finished take's folder (Task 5 test).

---

### Task 1: The Mac recorder defers the per-source files

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/recorder.rs` (TakeInfo, trait)
- Modify: `apps/desktop/src-tauri/src/recording/macos.rs` (`stop`, `write_sidecars_with`, new pending map)
- Modify: every other `TakeInfo { .. }` constructor: `windows.rs`, `linux.rs`, `ui.rs` test fake, `session.rs` test fake (add `sidecars_pending: false`)

**Interfaces:**
- Produces: `TakeInfo.sidecars_pending: bool`
- Produces: `Recorder::write_sidecars(&self, dir: &Path, cancel: &AtomicBool) -> anyhow::Result<()>`, default `Ok(())`
- Produces (macos.rs, private): `struct PendingSidecars { segments: Vec<Done>, lengths: Vec<u64>, format: SoundFormat }`, `MacRecorder.pending: Mutex<HashMap<PathBuf, PendingSidecars>>`, `fn finish_pending(dir: &Path, p: PendingSidecars, cancel: &AtomicBool, join: &(dyn Fn(&[JoinStep], &Path) -> anyhow::Result<()> + Sync)) -> anyhow::Result<()>`

- [ ] **Step 1: Write the failing tests** in `macos.rs`'s non-ignored test module (next to the existing `write_sidecars_with` tests; reuse their fake `Done` builders and fake `join` that writes a small file):
  - `pending_files_are_written_and_the_pieces_removed`: `finish_pending` with two segments and an un-set cancel → `Ok`, `mic.m4a` and `computer.m4a` exist, no `mic_1.m4a`/`computer_1.m4a`/`*.part` left.
  - `a_cancelled_job_leaves_no_files`: cancel set before the call → `Err`, none of `mic.m4a`, `computer.m4a`, `*.part`, nor the pieces' files left.
  - `a_cancel_between_the_sources_removes_what_was_written`: fake `join` sets cancel after its first call → `Err`, no `mic.m4a`/`computer.m4a` left.
- [ ] **Step 2: Run them, expect FAIL** (`finish_pending` not defined): `cargo test --lib recording::macos::tests::pending`
- [ ] **Step 3: Implement.** `finish_pending` checks `cancel` before each source's join and after both (the two joins may stay on their own threads as in `write_sidecars_with`; check before spawning and after joining), removes the pieces' sound (`Done::remove_audio`) whatever happens, and on cancel or error removes `mic.m4a`, `computer.m4a` and `.part`s. In `stop`: when `!apart && keep`, instead of `write_sidecars` + `remove_audio`, store `PendingSidecars` under `a.dir` and return `sidecars_pending: true`; every other case unchanged. `write_sidecars(dir, cancel)` takes the entry out of `pending` (none → `Ok(())`) and calls `finish_pending` with `export::join_sidecar`. `discard` drops nothing from `pending` (discard happens before stop). Keep the `recording timing:` steps: rename the stop step to `sidecars deferred` when pending; add a `Timing::new("sidecars")` with `join` / `clean up` steps in `write_sidecars`.
- [ ] **Step 4: Run, expect PASS**, then `cargo test --lib recording::` (all green; fakes compile with the new field).
- [ ] **Step 5: Commit** `recording(mac): stop leaves the per-source files to a later job`

### Task 2: `SidecarJobs`, the background job registry

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/sidecar_jobs.rs` (add `pub mod sidecar_jobs;` in `recording/mod.rs`)

**Interfaces:**
- Produces:
  - `pub struct SidecarJobs` with `pub fn new() -> Self`
  - `pub fn start(&self, dir: PathBuf, work: impl FnOnce(&AtomicBool) -> anyhow::Result<()> + Send + 'static)` — runs `work` on a thread named `rec-sidecars`
  - `pub fn wait(&self, dir: &Path) -> Result<(), String>` — `Ok(())` when no job for `dir`; else blocks until it ends and returns its result (`Err` carries `format!("{e:#}")`)
  - `pub fn running(&self, dir: &Path) -> bool`
  - `pub fn remove_dir(&self, dir: &Path)` — sets the job's cancel and marks the folder for removal; the job thread removes it when it ends; with no running job, removes it now (errors logged, as `drop_take` does today)
  - `pub fn subscribe(&self) -> watch::Receiver<u64>` — bumped once per ended job (finished, failed or cancelled)

- [ ] **Step 1: Write the failing tests** in the new file (gate the `work` closure on an `mpsc` channel like `session.rs`'s `add_gate`):
  - `wait_returns_at_once_without_a_job`
  - `wait_blocks_until_the_job_ends_and_gives_its_result` (an `Err("no")` job → `wait` returns `Err` containing `"no"`)
  - `remove_dir_while_running_cancels_and_the_job_removes_the_folder` (folder exists right after `remove_dir`, `running` was true, the work saw cancel set; after the job ends the folder is gone)
  - `remove_dir_without_a_job_removes_at_once`
  - `each_ended_job_bumps_the_counter_once`
- [ ] **Step 2: Run, expect FAIL** (module missing): `cargo test --lib recording::sidecar_jobs`
- [ ] **Step 3: Implement** with `Mutex<HashMap<PathBuf, Arc<Job>>>`, `Job { cancel: AtomicBool, remove: AtomicBool, result: Mutex<Option<Result<(), String>>>, ended: Condvar }`, and `watch::Sender<u64>`. Finished entries stay in the map (a later `wait` returns their result) until `remove_dir` or a new `start` for the same folder.
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** `recording: a registry for background per-source file jobs`

### Task 3: The session runs the job, Done waits for a mute, Esc hands over the folder

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/session.rs`

**Interfaces:**
- Consumes: `TakeInfo.sidecars_pending`, `Recorder::write_sidecars` (Task 1); `SidecarJobs` (Task 2)
- Produces: `RecSession.sidecars: SidecarJobs` (field, built in `with_hooks`); `pub fn subscribe_sidecars(&self) -> watch::Receiver<u64>`

- [ ] **Step 1: Write the failing tests.** Extend `FakeRecorder`: a `pending_sidecars: AtomicBool` that its `stop` copies into `TakeInfo.sidecars_pending`, a `sidecar_gate` (same shape as `add_gate`) waited on in `write_sidecars`, which then writes `mic.m4a` and `computer.m4a` into `dir` unless cancel is set. Tests:
  - `stop_doesnt_wait_for_the_per_source_files`: gate held → `stop()` returns `Editing`; `editor_init` works; after releasing the gate, `wait` ends and both files exist.
  - `mutes_are_refused_until_the_files_are_there`: gate held → `set_muted(Muted { mic: true, computer: false })` is `Err`; release the gate and `wait` → the same call is `Ok`, and `done(Format::Mp4)` exports with `ExportAudio::Only(dir.join("computer.m4a"))`. (A mute needs both files, so Done's wait is a safety net; the test pins that the mute path works once the job is done.)
  - `an_export_without_a_mute_doesnt_wait`: gate held; `done(Format::Mp4)`; the export ends while the gate is still held.
  - `esc_while_the_files_are_written_doesnt_wait_and_leaves_nothing`: gate held; Esc until the take is dropped (`esc()` twice past the short-take rule, as existing Esc tests do) returns at once; phase `Idle`; after releasing the gate the folder is gone.
  - `a_take_sent_straight_to_export_still_gets_its_files`: `set_skip_editor(true)`; gate held; `stop()` returns `Exporting`; the export ends; after releasing the gate both files exist.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** In `stop_locked`, right after the recorder's stop succeeds and before the skip-editor branch: if `info.sidecars_pending`, `self.sidecars.start(dir, move |c| recorder.write_sidecars(&dir, c))` (clone the `Arc<dyn Recorder>`). In `drop_take`, replace `remove_dir_all(&t.dir)` with `self.sidecars.remove_dir(&t.dir)`. In the export (the `Format::Mp4` arm before `sidecar::export_audio`), when `media.muted.mic || media.muted.computer`, `self.sidecars.wait(dir).map_err(anyhow::Error::msg)?` (outside the session lock; it already runs on the export thread). Leave the `stopping` signal as is: it ends when Stop returns, before the job.
- [ ] **Step 4: Run, expect PASS**, then all `recording::` tests.
- [ ] **Step 5: Commit** `recording: per-source files are written after Stop; Done waits only for a mute`

### Task 4: The editor gets the files when they are ready

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs` (event follower, command, `editor_view` refactor, register the command in `app.rs`)
- Modify: `apps/desktop/src-tauri/src/app.rs` (invoke handler list)
- Modify: `apps/settings/src/recording/VideoEditor.tsx`
- Test: `apps/settings/test/VideoEditor.test.tsx`

**Interfaces:**
- Consumes: `RecSession::subscribe_sidecars` (Task 3)
- Produces: event `recording://sidecars` (no payload); command `recording_editor_sidecars() -> Option<SidecarUrls>` (`{ mic, computer }` URLs of the editor's take, `None` when not both there); `fn sidecar_urls(take: &Path) -> Option<SidecarUrls>` used by both `editor_view` and the command.

- [ ] **Step 1: Write the failing page tests** in `VideoEditor.test.tsx` (reuse its `INIT`, `SIDECARS`, event `handlers` helpers):
  - `the_mute_buttons_appear_when_the_files_are_ready`: init without `sidecars` → no lane mute buttons; fire `recording://sidecars` with `recording_editor_sidecars` resolving `SIDECARS` → both lanes with their mute buttons; trim and format unchanged.
  - `sidecars_arriving_while_playing_switch_the_sound_once`: playing, init with `mic: true` and no sidecars (the take's separate sound plays) → event → the separate sound stops and the sidecar sound starts, each once (assert on the existing sound mocks' play/pause counts).
- [ ] **Step 2: Run, expect FAIL:** `npx -y pnpm@12.29.0 --filter @snaptocursor/settings exec vitest run test/VideoEditor.test.tsx`
- [ ] **Step 3: Implement.** Rust: `follow_sidecars(app, rec)` thread like `follow_stopping`, emitting `recording://sidecars` to the editor windows on each counter change; the command reads the editing take's folder (`editor_init()`'s `take.parent()`) and calls `sidecar_urls`. Page: listen to the event, invoke the command, and `setInit(i => i && { ...i, sidecars })` when non-null; nothing else in the editor's state changes.
- [ ] **Step 4: Run, expect PASS**; then the whole settings suite and `cargo test --lib recording::`.
- [ ] **Step 5: Commit** `editor: per-source mutes appear when the files are ready`

### Task 5: Launch removes a quit job's leftovers

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/sidecar.rs` (new fn + test)
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs` (`setup`, after `recover_recordings`)

**Interfaces:**
- Produces: `pub fn remove_leftovers(captures: &Path) -> usize` — in each `rec_*` folder whose take file exists (`crate::recording::take_path(dir).is_file()`), removes files named `mic_<digits>.m4a`, `computer_<digits>.m4a`, or ending `.m4a.part` or `.silence.wav`; returns how many it removed. Never touches `mic.m4a`, `computer.m4a`, the take, or a folder without a take file (a take still being recorded elsewhere can't exist at launch, but stay safe).

- [ ] **Step 1: Write the failing test** `leftovers_of_a_quit_job_are_removed_and_nothing_else`: a temp captures dir with one finished take (take file, `mic_1.m4a`, `computer_2.m4a`, `mic.m4a.part`, `computer.silence.wav`, `mic.m4a`, `record.json`) and one folder without a take file holding `mic_1.m4a` → returns 4; the finished take keeps `mic.m4a`, the take and `record.json`; the other folder is untouched.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement**, and call it in `setup` with `store.captures_dir()`, logging `recording: removed {n} leftover sound file(s)` when `n > 0`.
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** `recording: launch removes the pieces of a per-source job cut short`

### Task 6: Check it in the dev build

- [ ] **Step 1:** `cargo clippy --all-targets` shows no new warnings in touched files (the 27 existing errors elsewhere stay); full `cargo test --lib` and settings tests green.
- [ ] **Step 2:** Coordinate with the crash-fix session before launching (only one app holds ⌘⇧2). Run the dev build, then drive a ~25 s take with two mic mutes and a pause using the scripted driver (`⌘⇧2`, drag, Space, `⌃⌘M` ×4, `⌃⌘P` ×2, `⌘⇧2`). Expected log: `recording timing: stop` without a `sidecars` step and well under the earlier 1150 ms; a separate `recording timing: sidecars` line after it; the take folder ends with `mic.m4a` and `computer.m4a` and no pieces.
- [ ] **Step 3:** Ask the owner to try it: Stop, then the editor's per-source mute buttons appear a moment later.
