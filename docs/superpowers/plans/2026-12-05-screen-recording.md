# Screen recording (Mac and shared parts) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build screen recording for the Mac, plus every part the three OSes share:
- ⌘⇧1 opens the picker in Video mode;
- a ready control, then a recording pill;
- an editor with trim, MP4 or GIF, and Clipboard or folder;
- background export;
- an agent overview, plus frame-by-frame drill-down over MCP.

**Architecture:**
- **Platform-neutral core** in `src/recording/`:
  - a session state machine;
  - the settings;
  - a "tap" of small frames written while recording;
  - analysis that works from the tap: GIF, contact sheet, motion, clicks.
- **The per-OS part** is the `Recorder` trait. The Mac implementation records with ScreenCaptureKit, writes the take with `SCRecordingOutput` (macOS 15), and exports the trim with AVFoundation.
- **Decoding the take** for the drill-down extends the existing per-OS `MediaBackend`.
- **The UI** is new hash routes in `apps/settings`, reusing the screenshot picker and editor.
- **Windows and Linux** each implement `Recorder` and `MediaBackend::frames_between` in later sessions, with plans of their own.

**Tech Stack:**
- Rust and Tauri 2;
- `objc2-screen-capture-kit` 0.3 and `objc2-av-foundation` 0.3, both already dependencies;
- Cap's `scap-screencapturekit` (MIT), copied into `crates/`;
- `gif` 0.14 (MIT or Apache-2.0) and `color_quant` 1.1 (MIT);
- `image` 0.25;
- React 19 + Tailwind, Vitest;
- `claude -p` for the token test.

**Spec:** `docs/superpowers/specs/2026-12-05-screen-recording-design.md`. Read it, and the mock linked in it, before any task.

## Global Constraints

**Commands on the owner's Mac**
- Prefix cargo with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`.
- Run pnpm as `npx -y pnpm@10.29.3`.
- Bound every long command with `perl -e 'alarm 600; exec @ARGV' …`.
- Never launch the release app, and never edit shell profiles.
- Before any synthetic key press, activate the target app by pid and confirm it's frontmost (memory: dev environment).
- Rust tests: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`.
- Web tests: `npx -y pnpm@10.29.3 --filter @snaptocursor/settings test`.

**Licences**
- No ffmpeg, and no AGPL or GPL code. The app stays Apache-2.0.
- From Cap, only the MIT `scap-*` crates, with their LICENSE-MIT and a NOTICE line.

**Platform**
- Recording needs **macOS 15**, checked at runtime. Below that:
  - Record Screen is greyed out, showing `Needs macOS 15`;
  - the picker has no Video segment;
  - Settings says `Screen recordings need macOS 15 Sequoia or later.`
- Windows and Linux compile, and their `Recorder` returns `unsupported`.

**Shortcuts and defaults**
- Record shortcut: `CmdOrCtrl+Shift+1` on the Mac, `Alt+Shift+1` elsewhere.
- Defaults:
  - `goes_to` clipboard, `format` mp4, `countdown_s` 0;
  - `mic_device` null (off), `computer_audio` false, `show_clicks` true.
- Mic and Show clicks set in the ready control **stick**: they're saved to the setting.

**Limits and thresholds**
- Tap: JPEG at quality 80, at most 15 fps, long edge at most 960 px.
- GIF: at most 15 fps, kept range at most **30 s**.
- Contact sheet: at most **8** tiles.
- Drill-down: at most **20** images per call. Overview stills: long edge at most 1568 px, so the existing `to_agent_jpeg`.
- Discard, Restart, and Esc-on-a-fresh-take ask first when the take is longer than **10 s**. Esc also asks for any trimmed take.
- Disk: the pill warns below **2 GB** free; below **500 MB** the recording stops on its own and keeps what it has.
- Minimum kept range: **1 s**.

**Store**
- Each recording gets a folder `rec_<id>/` in the store, holding:
  - `take.mov`, with `segment_<n>.mov` while paused or joined;
  - `video.mp4` or `video.gif`;
  - `contact.jpg`;
  - `tap/` and `tap/index.json`;
  - `events.json`.
- Kind `Recording`, origin `Owner`.
- Times are stored in take time (ms). Text for agents uses kept-range time `m:ss.s` and recording pixels.

**Copy**
- `Copied. Press ⌘V where you want it.`
- `Saved to <folder name>: <file name>`
- `Press Esc again to discard this recording`
- `GIFs are kept under 30 s; trim to enable`
- `GIF has no sound`
- `Exporting recording… <n>%`
- `Couldn't save the recording: <reason>.`, with `Try again` and `Open in editor`
- `Closed. The recording is unchanged.`
- Saved file name: `SnapToCursor <YYYY-MM-DD> at <HH.MM.SS>.<ext>`, using the existing `timestamped_name`, never overwriting.

**Rules for agents and the store**
- A recording becomes the latest capture (`LatestCapture::set`) once its export is `Ready`. It never answers an open agent request.
- One recording at a time.
- ⌘⇧2 still takes screenshots during a recording or export.
- Record Screen and Edit Last Capture are greyed out while a recording or its editor is open.

**Execution order:** 1, 2, 3, 4, 7, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15. Task 7 (GIF, contact sheet, `Deliver`) runs before Task 5, which uses all three. Task 7's `platform_deliver` needs no `Recorder`.

## Review Focus

1. **The recorded window closes, or the display goes away, mid-recording.** The recording should stop on its own, keep what it has and open the editor. It must never hang or lose the take. → `source_lost_stops_and_keeps_take` (Task 5).
2. **The mic is unplugged mid-recording.** The recording should go on without sound, and the pill's mic icon should show it off. → `mic_lost_keeps_recording_without_audio` (Task 5).
3. **The app quits or crashes during a recording or an export.** At the next start, the folder should be marked failed with its take kept, and Edit Last Capture should reopen it. It must never be a pending export forever. → `startup_recovers_interrupted_recordings` (Task 1).
4. **An area on a secondary Retina display, or one with a negative origin.** Click and motion coordinates must be in that recording's pixels. → `clicks_map_to_recording_pixels_on_scaled_offset_display` (Task 4).
5. **Trim handles dragged past each other, or to under 1 s.** The kept range should stay at least 1 s and in order, and the GIF limit should follow the kept length. → `trim_keeps_one_second_and_order` (Task 9).

---

### Task 1: Recording kind, media block, folder and cleanup

**Files:**
- Modify: `apps/desktop/src-tauri/src/store.rs` (`CaptureKind`, `CaptureRecord`, `Store`)
- Modify: `apps/desktop/src-tauri/src/cleanup.rs` (`prune`)
- Create: `apps/desktop/src-tauri/src/recording/model.rs`
- Test: in-file `#[cfg(test)]` modules

**Interfaces:**
- Produces, in `recording::model`:
  ```rust
  pub enum Source { Display { id: u32 }, Area { display: u32, rect: Rect }, Window { id: u32, title: String } }
  pub enum Audio { None, Mic, Computer, Both }
  pub enum Format { Mp4, Gif }
  pub enum Export { Pending, Ready, Failed { reason: String } }
  pub struct Click { pub t_ms: u64, pub x: u32, pub y: u32 }
  pub struct Motion { pub start_ms: u64, pub end_ms: u64, pub rect: (u32, u32, u32, u32) }
  pub struct Trim { pub start_ms: u64, pub end_ms: u64 }
  pub struct Media { pub source: Source, pub duration_ms: u64, pub width: u32, pub height: u32,
      pub fps: u32, pub audio: Audio, pub format: Format, pub trim: Trim, pub export: Export,
      pub clicks: Vec<Click>, pub motion: Vec<Motion> }
  ```
  All are serde, with snake_case tags. `Rect` is `crate::screenshot::Rect`.
- Produces, in the store:
  - `CaptureKind::Recording` (as_str `"recording"`);
  - `CaptureRecord.media: Option<Media>`, with `#[serde(default, skip_serializing_if = "Option::is_none")]`;
  - `Store::new_recording_dir(&self) -> io::Result<(String, PathBuf)>`, which returns the id and `<captures>/rec_<id>/`;
  - `Store::write_recording_record(&self, dir: &Path, rec: &CaptureRecord) -> io::Result<()>` and `Store::read_recording_record(dir) -> io::Result<CaptureRecord>`, which keep the record as `dir/record.json`;
  - `Store::recover_recordings(&self) -> Vec<CaptureRecord>`.
- Produces, in cleanup: `prune` also deletes `rec_*` folders whose `record.json` was last modified before the cutoff. Other folders stay untouched.

- [ ] **Step 1: Write the failing tests**
  - `recording_record_round_trips`: a `CaptureRecord` with `kind: Recording` and a full `Media` survives write and read. A record from before (no `media`) still reads, with `media == None`.
  - `prune_deletes_old_recording_folders_only`: given `rec_a/` (8 days old), `rec_b/` (1 day), `other/` (8 days) and `old.jpg` (8 days), `prune(dir, 7, now)` removes `rec_a` and `old.jpg` and returns 2.
  - `startup_recovers_interrupted_recordings`: a folder with `export: Pending`, and a folder with no `record.json` but a `take.mov`, both come back as `Failed { reason: "interrupted" }`, written back. A `Ready` record is untouched.
- [ ] **Step 2: Run** `cargo test … store:: cleanup::` and expect FAIL: `Recording`, `Media`, `new_recording_dir` and `recover_recordings` don't exist yet.
- [ ] **Step 3: Implement** the types and functions above. The `a_kind` match in `mcp_server.rs` gains `Recording => "a screen recording"`. `render_capture` gets a temporary `CaptureKind::Recording => Ok((vec![], None))` arm, which Task 13 replaces.
- [ ] **Step 4: Run** the same tests and expect PASS. The full `cargo test` must also pass.
- [ ] **Step 5: Commit** `feat(recording): recording kind, media block and store folder`

### Task 2: Recording settings

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/settings.rs`
- Modify: `apps/desktop/src-tauri/src/recording/mod.rs` (a new module tree; `lib.rs` declares `mod recording;`)

**Interfaces:**
- Produces:
  ```rust
  pub const DEFAULT_SHORTCUT: &str; // "CmdOrCtrl+Shift+1" (macOS) / "Alt+Shift+1"
  pub struct RecordingConfig { pub shortcut: String, pub goes_to: crate::screenshot::settings::GoesTo,
      pub format: Format, pub countdown_s: u8, pub mic_device: Option<String>,
      pub last_mic_device: Option<String>, pub computer_audio: bool, pub show_clicks: bool }
  pub struct RecordingSettings; // like ScreenshotSettings
  impl RecordingSettings {
      pub fn load(path: &Path) -> Arc<RecordingSettings>;          // recording.json
      pub fn get(&self) -> RecordingConfig;
      pub fn subscribe(&self) -> watch::Receiver<RecordingConfig>;
      pub fn update(&self, f: impl FnOnce(&mut RecordingConfig)) -> io::Result<RecordingConfig>;
      pub fn toggle_mic(&self) -> io::Result<RecordingConfig>; // off ↔ last_mic_device, else None→"default"
  }
  ```
- `countdown_s` only accepts 0, 3 or 5. Any other value loads as 0.

- [ ] **Step 1: Write the failing tests**
  - `defaults_match_spec`: the defaults are as in the Global Constraints.
  - `bad_countdown_loads_as_off`: `countdown_s: 4` loads as 0.
  - `toggle_mic_restores_last_device`: device "AirPods" → toggle gives `None` with `last_mic_device` = "AirPods" → toggle gives "AirPods". With no last device, a toggle gives `Some("default")`.
  - `settings_are_separate_from_screenshots`: writing recording.json leaves screenshot.json byte-identical.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement**, following `screenshot/settings.rs`: write the file atomically, keep it in a watch channel, and fall back to defaults when the file is unreadable.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): recording settings`

### Task 3: Tap writer and motion

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/tap.rs`, `apps/desktop/src-tauri/src/recording/motion.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct TapFrame { pub t_ms: u64, pub width: u32, pub height: u32, pub stride: usize, pub bgra: Vec<u8>,
      pub cursor: Option<(u32, u32, u32, u32)> } // cursor box (x, y, w, h) in recording px, if known
  pub struct TapWriter; // writes dir/tap/<t_ms>.jpg and tap/index.json
  impl TapWriter {
      pub fn new(dir: &Path, source_size: (u32, u32)) -> io::Result<TapWriter>;
      pub fn push(&mut self, frame: &TapFrame) -> io::Result<bool>; // false = dropped (rate cap)
      pub fn finish(self) -> io::Result<TapIndex>;
  }
  pub struct TapIndex { pub scale: f64, pub frames: Vec<(u64, PathBuf)> } // scale = tap px / recording px
  pub fn read_index(dir: &Path) -> io::Result<TapIndex>;
  pub fn motion(index: &TapIndex) -> io::Result<Vec<Motion>>; // in recording pixels
  ```
- Motion compares each frame with the one before, in 16 × 16 px cells of the tap image. A cell changes when its mean absolute luma difference is above 6/255. Changes no more than 200 ms apart merge into one range. The box is the union of the changed cells, scaled to recording pixels by `1/scale`. The cursor alone doesn't count: any range whose box is under 24 × 24 recording px is dropped.

- [ ] **Step 1: Write the failing tests**, using synthetic frames:
  - `tap_caps_rate_and_size`: 60 frames of 3024 × 1964 over 1 s keep at most 15 files, each with a long edge of at most 960.
  - `motion_finds_a_moving_box`: a 100 × 100 square moves from t = 1.0 s to t = 1.3 s. That gives one `Motion` of about 1000 to 1300 ms (±70), whose rect contains the square's path.
  - `still_screen_has_no_motion`: an empty `Vec`.
  - `cursor_sized_change_is_ignored`: a 12 × 20 change gives no motion.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.** Keep the BGRA → RGB conversion and the JPEG encode in `tap.rs`, using `image`.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): tap frames and motion ranges`

### Task 4: Clicks, kept-range time and agent text

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/events.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn to_recording_px(global: Point, source_rect_points: Rect, scale: f64) -> Option<(u32, u32)>; // None outside
  pub fn kept(clicks: &[Click], motion: &[Motion], trim: Trim) -> (Vec<Click>, Vec<Motion>); // shifted to kept time, outside dropped, motion clipped
  pub fn fmt_time(ms: u64) -> String; // 2400 → "0:02.4", 65000 → "1:05.0"
  pub fn clicks_text(clicks: &[Click]) -> String;  // "0:02.4 click at (954, 342)\n…" or "no clicks"
  pub fn motion_text(motion: &[Motion]) -> String; // "0:06.1–0:06.5 motion in (880, 300, 160×80)\n…" or "no motion"
  pub fn write_events(dir: &Path, clicks: &[Click]) -> io::Result<()>; pub fn read_events(dir: &Path) -> io::Result<Vec<Click>>;
  ```

- [ ] **Step 1: Write the failing tests**
  - `clicks_map_to_recording_pixels_on_scaled_offset_display`: the source rect is `{x: -1512, y: 120, w: 800, h: 600}` at scale 2.0. A click at global `(-1112, 420)` maps to `(800, 600)`. A click outside the rect gives `None`.
  - `kept_shifts_and_drops`: trim 3100–18600. Clicks at 1200, 5500 and 19000 become `[2400]`. A motion range of 18000–19500 is clipped to 14900–15500.
  - `text_formats_match_spec`: `fmt_time(2400) == "0:02.4"`; `clicks_text` gives `"0:02.4 click at (954, 342)"`; `motion_text` gives `"0:06.1–0:06.5 motion in (880, 300, 160×80)"`.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): clicks and kept-range time`

### Task 5: Recorder trait and session state machine

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/recorder.rs`, `apps/desktop/src-tauri/src/recording/session.rs`
- Test: in `session.rs`, with a `FakeRecorder` and a `FakeDisk`

**Interfaces:**
- Produces, in `recorder.rs`:
  ```rust
  pub struct StartOptions { pub source: Source, pub fps: u32, pub mic_device: Option<String>,
      pub computer_audio: bool, pub show_clicks: bool, pub exclude_window_titles: Vec<String> }
  pub enum RecorderEvent { Frame(TapFrame), Click { at: Point }, SourceLost, MicLost, Failed(String) }
  pub trait Recorder: Send + Sync {
      fn supported(&self) -> bool;                                   // macOS ≥ 15
      fn mic_permission(&self) -> Permission; fn request_mic(&self);  // Permission = NotAsked | Allowed | Denied
      fn start(&self, dir: &Path, opts: StartOptions, events: Sender<RecorderEvent>) -> anyhow::Result<()>;
      fn pause(&self) -> anyhow::Result<()>; fn resume(&self) -> anyhow::Result<()>;
      fn stop(&self) -> anyhow::Result<TakeInfo>;                    // joins segments into dir/take.mov
      fn discard(&self);
      fn export_mp4(&self, take: &Path, trim: Trim, out: &Path, progress: &dyn Fn(u8)) -> anyhow::Result<()>;
  }
  pub struct TakeInfo { pub path: PathBuf, pub duration_ms: u64, pub width: u32, pub height: u32, pub fps: u32, pub audio: Audio }
  pub trait FreeSpace: Send + Sync { fn free_bytes(&self, dir: &Path) -> u64; }
  pub fn platform_recorder() -> Arc<dyn Recorder>; // macOS: Task 6; others: Unsupported
  ```
- Produces, in `session.rs`:
  ```rust
  pub enum Phase { Idle, Ready, Countdown, Recording, Paused, Editing, Exporting }
  pub enum Ask { None, ConfirmDiscard, ConfirmRestart, EscAgain }
  pub struct RecSession; // Arc-shared
  impl RecSession {
      pub fn new(store: Arc<Store>, settings: Arc<RecordingSettings>, recorder: Arc<dyn Recorder>,
                 disk: Arc<dyn FreeSpace>, latest: Arc<LatestCapture>, notifier: Arc<dyn Notifier>) -> Arc<Self>;
      pub fn phase(&self) -> Phase; pub fn elapsed_ms(&self) -> u64; pub fn disk_warning(&self) -> bool;
      pub fn can_start(&self) -> bool;           // false while not Idle or !supported
      pub fn ready(&self, source: Source) -> anyhow::Result<()>;
      pub fn record(&self) -> anyhow::Result<()>; // Countdown if countdown_s > 0
      pub fn pause(&self); pub fn resume(&self);
      pub fn stop(&self) -> anyhow::Result<EditorInit>;
      pub fn discard(&self) -> Ask; pub fn restart(&self) -> Ask; pub fn confirm(&self);
      pub fn on_event(&self, ev: RecorderEvent);
      pub fn set_trim(&self, trim: Trim) -> Trim;  // clamped
      pub fn esc(&self) -> Ask;                    // in Editing
      pub fn done(&self, format: Format, goes_to: GoesTo) -> anyhow::Result<()>; // → Exporting, returns at once
      pub fn reopen_last(&self) -> anyhow::Result<EditorInit>;
      pub fn cancel_export(&self);
  }
  pub struct EditorInit { pub id: String, pub take: PathBuf, pub duration_ms: u64, pub trim: Trim, pub reopened: bool, pub mic: bool }
  ```
- These rules come from the spec:
  - one recording at a time;
  - a disk check every second: under 2 GB sets `disk_warning`, and under 500 MB stops as `stop()`;
  - `SourceLost` and `Failed` stop and keep the take;
  - `MicLost` carries on, with `audio` no longer including the mic;
  - frames go to `TapWriter`, and clicks go through `events::to_recording_px`.

- [ ] **Step 1: Write the failing tests**
  - `discard_asks_only_after_ten_seconds`: at 9 s, `discard()` gives `Ask::None` and goes Idle, with the folder removed. At 42 s it gives `ConfirmDiscard`; `confirm()` then goes Idle.
  - `esc_rules_in_editor`: an 8 s untrimmed take gives `None` (discarded). An 8 s trimmed take gives `EscAgain`, then `None`. A 21 s take gives `EscAgain`. A reopened take gives `None`, and its folder stays.
  - `source_lost_stops_and_keeps_take`: the event goes to Editing, and `take.mov` exists.
  - `mic_lost_keeps_recording_without_audio`: the phase stays Recording, and the final `TakeInfo.audio` is `None` when only the mic was on.
  - `low_disk_warns_then_stops`: 1.5 GB free gives `disk_warning == true`; 400 MB gives Editing.
  - `done_exports_in_background_and_sets_latest`: `done()` returns while Exporting. After the fake export, `export == Ready`, `latest` holds the record, and the clipboard or folder hook was called once.
  - `failed_export_keeps_take_and_reopens`: a fake export error gives `export: Failed { reason }`, the notifier gets one failure, and `reopen_last()` opens with `reopened: true`.
  - `only_one_recording`: `ready()` while Recording is an error.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.**
  - Finishing (clipboard or folder) goes through the `Deliver` trait from Task 7 (`recording::deliver`), injected so it can be faked.
  - `done()` spawns the export on a thread. GIF goes through Task 7's `gif::encode`, and MP4 through `Recorder::export_mp4`.
  - Then Task 7's `contact::build` runs, then the record becomes `Ready`.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): recorder trait and session`

### Task 6: Mac recorder

**Files:**
- Create: `apps/desktop/src-tauri/crates/scap-screencapturekit/`, copied from Cap at a pinned commit with its `LICENSE-MIT`. Record the commit in its `README.md`.
- Create: `apps/desktop/src-tauri/src/recording/macos.rs`
- Modify: `apps/desktop/src-tauri/Cargo.toml`. Add the path dependency. Add `objc2-screen-capture-kit` features `SCRecordingOutput`, `SCStreamConfiguration` and `SCContentFilter`. Add `objc2-av-foundation` features for `AVAssetExportSession`, `AVMutableComposition` and `AVCaptureDevice`.
- Modify: `NOTICE` (a line for Cap's MIT crate) and `Info.plist` (`NSMicrophoneUsageDescription` = `SnapToCursor records your voice with a screen recording when you turn on Mic.`)

**Interfaces:**
- Consumes `Recorder`, `StartOptions`, `RecorderEvent` and `TakeInfo` (Task 5).
- Produces `MacRecorder: Recorder`, returned by `platform_recorder()` on macOS.

What it does:
- **Capture.** One `SCStream` per recording, from the scap crate where it covers what's needed, with `objc2` calls where it doesn't.
  - The content filter is the display, minus windows whose title is in `exclude_window_titles`.
  - A window source uses the desktop-independent window filter, so the recording follows the window.
  - An area uses `sourceRect`.
- **Stream settings.** `showsCursor = true`, `showMouseClicks = show_clicks`, `capturesAudio = computer_audio`, and `captureMicrophone` plus `microphoneCaptureDeviceID` set from `mic_device`.
- **The take.** `SCRecordingOutput` writes `segment_<n>.mov`. Pause ends the segment and resume starts a new one. Stop joins the segments with an `AVMutableComposition` passthrough export into `take.mov`.
- **The tap.** The stream's video output sends every 4th frame or so (≤15 fps) as `RecorderEvent::Frame`, scaled to a long edge of at most 960.
- **Cursor box.** Each `Frame` carries the cursor box in recording px: `NSEvent.mouseLocation` at frame time, sized to the current cursor image (`NSCursor.currentSystemCursor`) times the backing scale, falling back to 32 × 32 pt. Motion masks it out.
- **Clicks.** `NSEvent.addGlobalMonitorForEventsMatchingMask(LeftMouseDown)` sends `Click`. The app already holds Accessibility.
- **Lost sources.** Stream errors map to `SourceLost` (a window closed, a display removed, permission revoked) or `MicLost`.
- **Export.** `export_mp4` uses an `AVAssetExportSession` passthrough with `timeRange` = trim, and reports progress through a polled `progress`.
- **Supported** means `NSProcessInfo.isOperatingSystemAtLeastVersion(15,0,0)`.

- [ ] **Step 1: Write an `#[ignore]` integration test, `mac_records_two_seconds_of_main_display`.** It starts on the main display with the mic off, sleeps 2 s, and stops. It asserts that `take.mov` exists, that `duration_ms` is within 1700–2600, and that at least 20 `Frame` events arrived. A second, `mac_pause_joins_segments`, does 1 s, a pause of 1 s, then 1 s, and asserts a duration of about 2 s.
- [ ] **Step 2: Run** with `cargo test … recording::macos -- --ignored` on the owner's Mac (Screen Recording is granted). Expect FAIL.
- [ ] **Step 3: Implement** `MacRecorder`.
- [ ] **Step 4: Run** the ignored tests and expect PASS. The normal `cargo test` stays green.
- [ ] **Step 5: Commit** `feat(recording): mac recorder (ScreenCaptureKit, SCRecordingOutput)`

### Task 7: GIF, contact sheet and delivery

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/gif.rs`, `apps/desktop/src-tauri/src/recording/contact.rs`, `apps/desktop/src-tauri/src/recording/deliver.rs`
- Modify: `Cargo.toml` (`gif = "0.14"`, `color_quant = "1.1"`)
- Modify: `apps/desktop/src-tauri/src/delivery/macos.rs`, to add a file-URL clipboard writer if none fits

**Interfaces:**
- Produces:
  ```rust
  pub fn gif::encode(index: &TapIndex, trim: Trim, out: &Path, progress: &dyn Fn(u8)) -> anyhow::Result<()>; // ≤15 fps, loops, errors if trim > 30 s
  pub fn contact::pick(index: &TapIndex, motion: &[Motion], trim: Trim) -> Vec<u64>;  // ≤8 t_ms, first frame always, then largest-change frames, sorted
  pub fn contact::build(index: &TapIndex, picks: &[u64], trim: Trim, out: &Path) -> anyhow::Result<()>; // 4×2 grid, long edge ≤1568, kept-time stamps bottom-left
  pub trait Deliver: Send + Sync { fn clipboard_file(&self, path: &Path) -> anyhow::Result<()>; fn to_folder(&self, path: &Path) -> anyhow::Result<PathBuf>; }
  pub fn platform_deliver(settings: Arc<DeliverySettings>) -> Arc<dyn Deliver>;
  ```
- The time stamps on the sheet are drawn with the bitmap digits already used for picker labels, or a tiny built-in 5 × 7 font. No font crate.

- [ ] **Step 1: Write the failing tests**
  - `gif_refuses_over_thirty_seconds`.
  - `gif_is_15fps_and_loops`: decode the output with `gif` and check the frame delays of about 66 ms and a looping extension.
  - `contact_pick_includes_first_and_motion_frames`: given a motion range at 6.1 s, a frame within 100 ms of it is picked, and there are never more than 8 picks.
  - `contact_sheet_size`: the output is at most 1568 px on the long edge, in a 4 × 2 grid.
  - `folder_name_uses_timestamp_and_ext`: through the existing `copy_to_folder` with the ext `gif`.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.** On macOS, `clipboard_file` writes an `NSURL` file URL plus the path as text, which is what Finder, Slack and terminals accept.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): gif, contact sheet and delivery`

### Task 8: Decoding frames from the take (drill-down source)

**Files:**
- Modify: `apps/desktop/src-tauri/src/media/mod.rs` (the trait), `apps/desktop/src-tauri/src/media/macos.rs`, `apps/desktop/src-tauri/src/media/windows.rs`, `apps/desktop/src-tauri/src/media/linux.rs`
- Create: `apps/desktop/src-tauri/src/recording/frames.rs`

**Interfaces:**
- Produces, on `MediaBackend`:
  - `fn frames_between(&self, path: &Path, times_s: &[f64]) -> anyhow::Result<Vec<DynamicImage>>`;
  - on macOS it uses `AVAssetImageGenerator` with zero tolerance;
  - Windows and Linux return `Err(MissingCodec)` until their sessions.
- Produces:
  ```rust
  pub struct FramesQuery { pub from_ms: u64, pub to_ms: u64, pub fps: Option<u32>, pub crop: Option<(u32,u32,u32,u32)>, pub max: Option<u32> }
  pub struct FramesPlan { pub times_ms: Vec<u64>, pub thinned: bool } // in take time
  pub fn frames::plan(q: &FramesQuery, trim: Trim, take_fps: u32) -> FramesPlan; // kept-time in, take-time out; fps default 10, ≤ take_fps; ≤ min(max, 20)
  pub fn frames::render(media: &dyn MediaBackend, take: &Path, plan: &FramesPlan, crop: Option<(u32,u32,u32,u32)>) -> anyhow::Result<Vec<(u64, Vec<u8>)>>; // JPEGs via to_agent_jpeg
  ```

- [ ] **Step 1: Write the failing tests**
  - `plan_every_frame_of_a_short_range`: kept 0:06.0–0:06.6 at fps 30 on a 30 fps take gives 18 times, offset by trim.start, with `thinned` false.
  - `plan_thins_to_twenty`: 0–15 s at fps 30 gives 20 evenly spaced times, with `thinned` true.
  - `plan_clamps_to_kept_range`.
  - On macOS, the `#[ignore]` test `crop_reads_full_resolution`: a crop of 100 × 50 from a Retina take is 100 × 50 px, not upscaled.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): frames from the take for the drill-down`

### Task 9: Tauri wiring: shortcut, tray, overlays and commands

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/ui.rs`
- Modify: `apps/desktop/src-tauri/src/app.rs`:
  - the tray menu;
  - the setup that registers the shortcut and the commands.
  - Today's menu item `edit-last-screenshot` becomes `edit-last-capture`, with the label `Edit Last Capture`.

**Interfaces:**
- Consumes `RecSession` (Task 5) and the screenshot picker (`screenshot::ui`).
- Produces Tauri commands, as the web side will call them:
  - `recording_ready(source)`, `recording_record()`, `recording_stop()`, `recording_pause()`, `recording_resume()`;
  - `recording_discard() -> Ask`, `recording_restart() -> Ask`, `recording_confirm()`;
  - `recording_state() -> { phase, elapsed_ms, disk_warning, mic, computer_audio }`;
  - `recording_editor_init() -> EditorInit`, `recording_set_trim(start_ms, end_ms) -> Trim`, `recording_esc() -> Ask`, `recording_done(format, goes_to)`;
  - `recording_toggle_mic()`, `recording_toggle_clicks()`, `recording_open_mic_settings()`.
- Produces events: `recording://state`, sent every 250 ms while recording, and `recording://export {pct|done|failed}`.
- The picker opens with `?mode=video` (the record shortcut or menu) or `?mode=photo`. Its finish sends `recording_ready` in video mode.
- New windows:
  - `index.html#ready` and `index.html#recpill`, which are transparent, always on top, and titled `SnapToCursor Recording Controls` (that title goes into `exclude_window_titles`);
  - `index.html#outline`, a click-through window, titled the same way;
  - the editor opens as `index.html#editor?kind=video`.
- The tray, while recording:
  - its title is `● m:ss`, through `TrayIcon::set_title` on the Mac;
  - its menu: header `Recording · m:ss`, `Stop Recording ⌘⇧1`, `Pause` or `Resume`, `Restart`, `Discard`.
- The tray, while exporting:
  - the menu header reads `Exporting recording… n%`, with `Cancel`;
  - a progress ring icon variant.
  - After a failure: a red icon variant, and the toast.

- [ ] **Step 1: Write the failing tests** for the pure parts:
  - `menu_items_for_phase`: a function `menu_model(phase, supported, exporting_pct) -> Vec<MenuItem>`. Idle on 15 gives Record Screen enabled. Idle on 14 gives it disabled, with the accessory `Needs macOS 15`. Recording gives Stop, Pause, Restart, Discard and Take Screenshot. Exporting gives a header with the percentage and a Cancel item.
  - `trim_keeps_one_second_and_order`: `recording_set_trim(18000, 3000)` on a 21 s take gives 18000–19000 (when end < start + 1 s, end becomes start + 1 s, capped at the take length, and start then becomes end − 1 s). `recording_set_trim(20500, 3000)` gives 20000–21000. A trim of 5000–5200 gives 5000–6000.
  - `shortcut_stops_while_recording`: the record shortcut in Recording calls `stop`.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.** The overlays are created hidden ahead of time, like the picker's, so showing them is immediate.
- [ ] **Step 4: Run** them and expect PASS. Then run a debug build. Bring SnapToCursor forward by pid, press ⌘⇧1, pick an area, record 3 s and stop. The editor opens.
- [ ] **Step 5: Commit** `feat(recording): shortcut, tray and overlays`

### Task 10: Web: picker mode, ready control, pill and outline

**Files:**
- Modify: `apps/settings/src/screenshot/Picker.tsx` (mode and hint), `apps/settings/src/main.tsx` (routes)
- Create: `apps/settings/src/recording/Ready.tsx`, `apps/settings/src/recording/RecPill.tsx`, `apps/settings/src/recording/Outline.tsx`
- Test: `apps/settings/test/Picker.test.tsx`, `apps/settings/test/Recording.test.tsx`

**Interfaces:**
- Consumes Task 9's commands and events.
- The look follows the mock exactly. The dark controls use `#15171c` with radius 10 and `#3b3f48` hover, the same as the mark menu.

- [ ] **Step 1: Write the failing tests**
  - `hint_shows_photo_video_and_one_line`: in Full mode, `V` switches `aria-pressed`. The F, V and Esc hints show only when `firstUse`. Below 15 there's no Video segment.
  - `ready_window_pick_has_no_handles`: a window source has no corner handles; an area source has 4.
  - `ready_shows_audio_icon_only_when_on`.
  - `pill_asks_inline_past_ten_seconds`: the trash button with `Ask.ConfirmDiscard` shows `Discard 0:42?`.
  - `pill_shows_disk_warning`.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): picker video mode, ready control and pill`

### Task 11: Web: the editor's video mode

**Files:**
- Modify: `apps/settings/src/screenshot/Editor.tsx`. Branch on `kind=video` early. Video mode goes in a new file, so Editor.tsx doesn't grow.
- Create: `apps/settings/src/recording/VideoEditor.tsx` and `apps/settings/src/recording/trim.ts`
- Test: `apps/settings/test/VideoEditor.test.tsx`, `apps/settings/test/trim.test.ts`

**Interfaces:**
- Consumes `recording_editor_init`, `recording_set_trim`, `recording_esc` and `recording_done`. The take plays through the app's asset protocol in a `<video>`.
- `trim.ts`:
  - `clampTrim(start, end, total): {start, end}`, which keeps order with a 1000 ms minimum;
  - `estimateBytes(format, keptMs, w, h): number`, where MP4 is 6 Mbit/s × the kept length and GIF is 15 fps × frames × (w × h × 0.12 bytes);
  - `formatRange(start, end, total)`, which gives `"0:03.1 – 0:18.6 · 15.5 s"` and `"of 0:21.4"`.

- [ ] **Step 1: Write the failing tests**
  - `space_and_click_toggle_play`.
  - `gif_disabled_past_thirty_seconds_with_hint`.
  - `gif_with_mic_says_no_sound`.
  - `esc_again_on_long_take` and `reopened_esc_closes_quietly`.
  - `done_sends_format_and_goes_to_then_closes`.
  - `formatRange` and `clampTrim` cases, matching Task 9's.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.** The bar is today's frosted bar: `MP4 | GIF`, the size estimate, Goes to, then Done ↵. There's no second play button and no time pill on the video.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): video editor with trim and export choices`

### Task 12: Settings: the Screen recordings group and Microphone

**Files:**
- Modify: `apps/settings/src/App.tsx`, `apps/desktop/src-tauri/src/commands.rs` (the status gains `recording: { supported, config, mic_permission }`, plus `set_recording_*` setters)
- Test: `apps/settings/test/App.test.tsx`

- [ ] **Step 1: Write the failing tests**
  - `recordings_group_rows`: the rows are Shortcut, Goes to, Format, Countdown (Off · 3 s · 5 s), Record computer audio, Microphone (a dropdown: Off or a device), and Show clicks, with the help text `Draws a ring where you click into the video. Agents always get the clicks as text.`
  - `old_macos_shows_one_line`.
  - `microphone_permission_row_states`: Not asked yet, Allowed, and Off with Open Settings.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.** The microphone device list on the Mac comes from `AVCaptureDevice.devicesWithMediaType(audio)`.
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): settings group and microphone permission`

### Task 13: MCP: the overview and get_recording_frames

**Files:**
- Modify: `apps/desktop/src-tauri/src/mcp_server.rs`. Replace the temporary `Recording` arm in `render_capture`, add the new tool, and update the descriptions.
- Test: the existing MCP tests module, with a fixture recording folder (a short `take.mov` made by the test from tap JPEGs isn't possible without an encoder, so the tests use a `FakeMedia` backend)

**Interfaces:**
- Consumes `events::{kept, clicks_text, motion_text}`, `frames::{plan, render}` and `Media`.
- **The overview**, from `get_latest_capture` on a `Ready` recording:
  - one image, `contact.jpg`;
  - the text: `Screen recording saved at <video path> (15.5 s, 1120 × 840, 30 fps, audio: none). Untrimmed take: <take path>. The image is a contact sheet of the kept range. Times count from the start of the kept range; x, y are recording pixels.\nClicks:\n…\nMotion:\n…\nFor frames, call get_recording_frames.`
  - On `Pending`: `The screen recording is still being saved; try again in a few seconds.` On `Failed`: `The screen recording could not be saved: <reason>. Its take is at <path>.`
- **`get_recording_frames { from: "0:06.0", to: "0:06.6", fps?: u32, crop?: [x,y,w,h], max?: u32, id?: String }`**
  - It returns the images, then a text listing each image's time.
  - When `thinned`, it adds: `Thinned to 20 frames; narrow the range or lower fps for every frame.`
  - Times accept `m:ss.s` or seconds.

- [ ] **Step 1: Write the failing tests**
  - `latest_recording_overview_text_and_one_image`.
  - `pending_and_failed_texts`.
  - `frames_tool_returns_requested_times_and_crop`: the `FakeMedia` records the asked times and crops.
  - `frames_tool_says_when_thinned`.
  - `phone_video_unchanged`: the existing phone video tests still pass.
- [ ] **Step 2: Run** them and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): agent overview and frame drill-down`

### Task 14: Token test

**Files:**
- Create: `scripts/eval/recording-tokens/README.md`, `scripts/eval/recording-tokens/fixture/index.html` (a made-up page with the three bugs, switchable by `#jump`, `#double` and `#wrong`), `scripts/eval/recording-tokens/run.py`, and `scripts/eval/recording-tokens/frames_1fps.py` (arm B, which uses the app's own `frames_between` through a small `cargo run --example` rather than ffmpeg)
- Create: `apps/desktop/src-tauri/examples/frames_1fps.rs`
- Create: `docs/eval-results-<date>-recording-tokens.md`

**What it does**
- **The bugs** in the fixture page:
  - `#jump`: a panel that jumps from 0 to 240 px in one frame, at about 300 ms into a 600 ms "slide";
  - `#double`: a button that adds a row on each of two quick clicks;
  - `#wrong`: a total that shows `139.00` for 3 s, then `129.00`.
- **The recordings.** The owner, or synthetic input, records each with the app, which gives real store folders.
- **`run.py`** runs `claude -p --output-format json` 5 times for each arm (A, B, C) and each recording, all with the same prompt: `The user says something in this screen recording looks wrong. What is it, and when?`
  - A gets the path of `video.mp4` only. ffmpeg is installed on the test Mac.
  - B gets the 1 fps frame paths.
  - C has the SnapToCursor MCP server configured, and the record set as latest.
- **Grading.** It takes tokens in and out, cost, duration and tool calls from the JSON. A grader prompt then marks found or not found, and the time (within ±0.5 s).
- **The output** is a table, plus PASS or FAIL against the pass mark: C finds every bug at least as often as A and B, and uses at least 50% fewer tokens than the cheapest arm that found it.
- **If it fails,** recording doesn't ship: tune Tasks 3, 7 and 13, and rerun.

- [ ] **Step 1: Write the fixture page and `run.py`,** with a `--dry-run` that prints the 45 planned runs.
- [ ] **Step 2: Run** `python3 scripts/eval/recording-tokens/run.py --dry-run` and expect 45 lines.
- [ ] **Step 3: Record the three fixtures, then run it for real.** It's bounded with `perl -e 'alarm 3600'` and runs in the background.
- [ ] **Step 4: Write the table** into `docs/eval-results-<date>-recording-tokens.md`, with PASS or FAIL. FAIL means tune and rerun before Task 15.
- [ ] **Step 5: Commit** `test(recording): token test and results`

### Task 15: Mac checklist and docs

**Files:**
- Modify: `docs/manual-checklist.md` (a Screen recording section), `README.md` (a Screen recording section in Features, and Windows and Linux "coming"), `CHANGELOG.md`, `site/index.html`
- Create: `docs/checklist-results-<date>-mac-recording.md`

- [ ] **Step 1: Add the checklist rows.** Area, window and screen; pause, restart and discard (under and over 10 s); mic on, off and denied; computer audio; show clicks; countdown 3 s; trim; MP4 and GIF (over 30 s greyed out); GIF with mic; Clipboard pasted into Slack, Finder and Claude Code; folder; Esc rules; a reopened Edit Last Capture; a failed export (a full disk image mounted as the save folder); a second Retina display; the pill and outline not in the video; ⌘⇧2 during a recording; macOS 14 (in a VM, or by reading the check).
- [ ] **Step 2: Run them on the owner's Mac** with a debug build, then write the results file.
- [ ] **Step 3: Update the README, CHANGELOG and site.** Say `Mac now; Windows and Linux next`.
- [ ] **Step 4: Run the full tests:** cargo and web, both green.
- [ ] **Step 5: Commit** `docs(recording): mac checklist, readme and changelog`

---

## Later sessions: Windows and Linux

Start these only after this plan is merged to `main`, so the `Recorder` trait, `MediaBackend::frames_between` and the `Deliver` trait exist. Paste each prompt into a new Claude Code session on the Windows PC, in a fresh worktree from `main`.

### Windows prompt

```text
Add Windows support for screen recording (build order step 2).
Read first: docs/superpowers/specs/2026-12-05-screen-recording-design.md (approved),
and docs/superpowers/plans/2026-12-05-screen-recording.md (Mac and shared parts, done and merged).
The shared core is in apps/desktop/src-tauri/src/recording/. Windows implements:
- Recorder in src/recording/windows.rs: Windows.Graphics.Capture through Cap's MIT
  scap-direct3d crate (copy into crates/ with its LICENSE-MIT and a NOTICE line, as the Mac
  did with scap-screencapturekit), Media Foundation sink writer for the H.264 take,
  WASAPI for the mic and loopback (computer audio), WDA_EXCLUDEFROMCAPTURE on our
  "SnapToCursor Recording Controls" windows, a low-level mouse hook for clicks, pause by
  segments joined on stop, export_mp4 for the trim with Media Foundation;
- MediaBackend::frames_between in src/media/windows.rs (Media Foundation source reader);
- Deliver::clipboard_file as CF_HDROP;
- the shortcut Alt+Shift+1, the tray title fallback (tooltip, since Windows has no tray title).
No ffmpeg, no AGPL/GPL. Use superpowers:writing-plans to write
docs/superpowers/plans/<date>-screen-recording-windows.md first, then build it
subagent-driven, and finish with the spec's Acceptance checklist on Windows
(docs/checklist-results-<date>-windows-recording.md), including two displays at different scales.
```

### Linux prompt

```text
Add Linux support for screen recording (build order step 3), tested in the Linux VMs
(GNOME 46 and KDE Plasma 5.27, Wayland and X11).
Read first: docs/superpowers/specs/2026-12-05-screen-recording-design.md (approved; see
"Linux specifics"), docs/superpowers/plans/2026-12-05-screen-recording.md (Mac and shared, done),
and the Windows recording plan if it is merged.
Start with the spike the spec asks for, before planning: ScreenCast portal restore token on
GNOME 46 and KDE 5.27, which GStreamer H.264 encoders are present, multiple displays and
scale, and AppImage loading the system GStreamer/PipeWire libraries. Write the results to
docs/checklist-results-<date>-linux-recording-spike.md and show them to me.
Then use superpowers:writing-plans for docs/superpowers/plans/<date>-screen-recording-linux.md:
- Recorder in src/recording/linux.rs: ScreenCast portal (persist_mode + restore token, kept
  per launch context like the RemoteDesktop token), PipeWire stream into GStreamer; MP4 when an
  H.264 encoder exists, else WebM VP8 (the editor's MP4 becomes WebM); area = crop of the
  shared display; mic through PipeWire/Pulse; no computer audio in v1; no pill for full-screen
  recordings and the pill kept outside a recorded area, since our UI can't be excluded;
- MediaBackend::frames_between in src/media/linux.rs (GStreamer);
- Deliver::clipboard_file as text/uri-list (X11 and wl-clipboard);
- the shortcut Alt+Shift+1 through the existing Linux shortcut path; .deb recommends the
  H.264 GStreamer plugin packages.
No ffmpeg, no AGPL/GPL. Build it subagent-driven and finish with the spec's Acceptance
checklist on each desktop (docs/checklist-results-<date>-linux-recording.md).
```
