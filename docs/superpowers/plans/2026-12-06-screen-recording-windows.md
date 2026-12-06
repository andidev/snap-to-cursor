# Screen recording on Windows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Screen recording works on Windows the way it does on the Mac: Alt+Shift+1, the picker's Video mode, ready control, pill, editor, MP4 and GIF to the clipboard or a folder, and the agent tools.

**Architecture:**
- The shared core in `src/recording/` (session, tap, motion, GIF, contact sheet, MCP, web UI) is done. Windows adds a `Recorder` (`recording/windows.rs`) and `MediaBackend::frames_between`, plus a few platform hooks (clipboard file, taskbar insets, tray).
- Capture is Windows.Graphics.Capture through Cap's MIT `scap-direct3d`, copied into `crates/` and patched. Frames are read back to BGRA on the CPU; one copy goes to a Media Foundation sink writer (H.264 + AAC, `take.mp4`), a smaller one to the tap.
- Audio is WASAPI: the mic (capture endpoint) and computer audio (loopback on the default render endpoint), mixed into one AAC track.
- Pause keeps **one** sink writer open and leaves paused time out of the timestamps (the take clock). The Mac needed segments only because `SCRecordingOutput` can't pause; our own writer can, so there is nothing to join. `stop` returns `take.mp4` directly.
- Trim export decodes the kept range with a source reader and re-encodes it with a sink writer, so the cut is frame-accurate.

**Tech Stack:** Rust, `windows` crate (the app's existing version), Media Foundation, WASAPI, Direct3D 11, WGC; `scap-direct3d` (MIT, Cap commit `c3e6e5e5c7014631a153b46e49f2678a99e04fa0`); React settings app.

**Spec:** `docs/superpowers/specs/2026-12-05-screen-recording-design.md`. Also read `docs/superpowers/plans/2026-12-05-screen-recording.md` (the Mac and shared plan, whose Global Constraints still hold) and `docs/checklist-results-2026-12-05-mac-recording.md`.

## Global Constraints

- No ffmpeg, no AGPL or GPL code. From Cap only `scap-direct3d` (MIT). Its dependency `cap-d3d-adapter` is **not** a `scap-*` crate, so it is AGPL: remove it, never copy it. Drop `workspace-hack` too.
- Never run `cargo fmt` (repo rule). Match the surrounding style by hand.
- Commands (Git Bash, from the worktree root):
  - Rust tests: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`
  - Windows hardware tests: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml -- --ignored win_` (they need a desktop session, so they are `#[ignore]`, like the Mac's).
  - Web tests: `npx -y pnpm@10.29.3 --filter @snaptocursor/settings test`
- Recording needs Windows 10 2004 (build 19041) or later, for `WDA_EXCLUDEFROMCAPTURE`, and `GraphicsCaptureSession::IsSupported()`. Below that `supported()` is false and the UI hides recording as it does today off the Mac.
- Shortcut `Alt+Shift+1` (already `DEFAULT_SHORTCUT` off the Mac). Take fps 30 (`session::FPS`). Tap limits as in the Mac plan (`macos_rules::TAP_FPS`, long edge 960).
- The take is `rec_<id>/take.mp4` on Windows (`take.mov` stays on the Mac). Video size: physical pixels of the source, made even, within `recording_size`'s H.264 limits.
- Coordinates: `Rect`/`Point` in `screenshot` are logical points of the virtual desktop; `windows_grab::to_physical` converts to physical px. `RecorderEvent::Bounds.scale` is recording px per point (the monitor's scale for a display or area).
- Copy: the tray tooltip is `SnapToCursor` when idle, and `SnapToCursor · <tray_title>` otherwise (`● 0:42`, `62%`, `⚠`).

## Review Focus

1. **Mic blocked in Windows privacy settings** (Settings → Privacy → Microphone off for desktop apps). Recording with Mic on must still record, without sound; `mic_permission()` says `Denied`, so the ready control shows the Open Settings popover (it opens `ms-settings:privacy-microphone`). → `consent_value_maps_to_permission` (Task 4) and `win_mic_denied_records_without_audio` (Task 6, run by hand with the setting off).
2. **The static screen.** WGC sends frames only when something changes. A take of a still screen, or a pause on one, must still have the wall-clock length (the last frame is written again at pause and stop), and the drill-down must find frames anywhere in it. → `clock_keeps_still_stretches` (Task 2) and `win_still_screen_keeps_its_length` (Task 6).
3. **Window recording when the window resizes, minimises or closes.** Resize: frames are drawn top-left onto the take's fixed size, cropped or padded black, never a failed write. Minimise: no frames, the take goes on. Close: `SourceLost`, the take is kept and the editor opens. → `fit_frame_crops_and_pads` (Task 2), `win_closed_window_is_source_lost` (Task 6).
4. **An area on a monitor at another scale or a negative origin.** The crop box, the take's size and click positions must all be in that monitor's physical px. → `area_box_on_scaled_offset_monitor` (Task 2); checklist step 25.
5. **Loopback with nothing playing.** WASAPI loopback delivers no packets during silence; the mix must fill silence by the clock, so audio stays in sync with video after a quiet stretch. → `mixer_fills_silence_by_clock` (Task 4).

---

### Task 1: Vendor `scap-direct3d`, share the platform-neutral capture rules

**Files:**
- Create: `apps/desktop/src-tauri/crates/scap-direct3d/` (`Cargo.toml`, `src/lib.rs`, `src/windows_version.rs`, `src/adapter_facts.rs` if still used, `LICENSE-MIT` from Cap's `licenses/LICENSE-MIT`, `README.md` naming the source commit and listing the patches). The clone is at `C:/Users/Anders/AppData/Local/Temp/claude/s/057966051440/scratchpad/cap/repo/crates/scap-direct3d` (re-clone `https://github.com/CapSoftware/Cap` at the commit above if it's gone). Leave out `examples/` and `tests/` (they use other Cap crates).
- Modify: `apps/desktop/src-tauri/Cargo.toml` (Windows-only path dependency `scap-direct3d`; add `windows` features it needs: `Graphics_Capture`, `Graphics_DirectX_Direct3D11`, `Foundation_Metadata`, `Win32_Graphics_Direct3D`, `Win32_Graphics_Direct3D11`, `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`, `Win32_System_WinRT_Direct3D11`, `Win32_System_WinRT_Graphics_Capture`, `Win32_Media_Audio`, `Win32_Devices_FunctionDiscovery`, `Win32_UI_Shell_PropertiesSystem`, `Win32_System_Registry`, plus whatever the port needs), `NOTICE` (one line: `crates/scap-direct3d: from Cap (https://github.com/CapSoftware/Cap), MIT License, Copyright (c) 2023 Cap Software, Inc.`), `deny.toml` if it rejects anything.
- Move: from `recording/macos_rules.rs` to a new `recording/capture_rules.rs` (no `cfg`): `TAP_FPS`, `TAP_EDGE`, `CURSOR_FALLBACK_PT`, `TakeClock`, `downscale_bgra`, `cursor_box`, `recording_size`, `windows_to_exclude`, with their tests. `macos_rules` re-exports or imports them; Mac code keeps compiling unchanged in meaning.

**Patches to the crate** (list each in its README):
- `edition = "2021"`; use the app's `windows` crate version (one version in the tree, so `ID3D11Texture2D` etc. are the same types in the app).
- Device creation: delete `create_d3d_device_on_pinned_adapter`; hardware device, then WARP on `DXGI_ERROR_UNSUPPORTED`.
- `tracing::*!` → `eprintln!` with a `scap-direct3d:` prefix (debug-level ones removed). Keep `thiserror`.

**Interfaces:**
- Produces: `scap_direct3d::{Capturer, Settings, Frame, PixelFormat, is_supported}` as in Cap (`Capturer::new(item, settings, on_frame, on_closed, None)`, `Frame::as_buffer() -> FrameBuffer { width, height, stride, data }`, `Settings { is_border_required, is_cursor_capture_enabled, min_update_interval, pixel_format, crop: Option<D3D11_BOX>, fps, even_dimensions, follow_item_size }`).
- Produces: `crate::recording::capture_rules::*` (the moved items, same signatures).

- [ ] **Step 1: Write `win_capturer_gets_frames_of_the_primary_monitor`** (`#[ignore]`, in `recording/windows.rs` behind `#[cfg(all(test, target_os = "windows"))]`, or a `tests` module in the crate): a `GraphicsCaptureItem` for the primary monitor (`IGraphicsCaptureItemInterop::CreateForMonitor`), `Settings { is_border_required: Some(false), is_cursor_capture_enabled: Some(true), crop: Some(box 0,0..200,100), pixel_format: Bgra8, .. }`; within 2 s at least one frame arrives and `as_buffer()` is 200 × 100.
- [ ] **Step 2: Run it** with `-- --ignored win_capturer` and expect FAIL (no crate).
- [ ] **Step 3: Copy, patch, wire up; move the shared rules.**
- [ ] **Step 4: Run it** and expect PASS. Full `cargo test` stays green (the moved tests run on every OS now). `cargo deny check licenses` if `cargo-deny` is installed.
- [ ] **Step 5: Commit** `feat(recording): vendor Cap's scap-direct3d (MIT) and share capture rules`

### Task 2: Windows recording rules (pure)

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/windows_rules.rs` (`#[cfg(target_os = "windows")]` in `mod.rs`, pure Rust, no Win32 calls)

**Interfaces:**
- Produces:
  ```rust
  pub struct PhysBox { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
  /// The area's crop box inside its monitor's capture (monitor-relative physical px), made even, clamped to the monitor.
  pub fn area_box(area_phys: PhysBox, monitor_phys: PhysBox) -> Option<PhysBox>;
  /// Copies a frame of any size top-left onto a `w`×`h` BGRA canvas (stride w*4): cropped when larger, black where smaller.
  pub fn fit_frame(src: &[u8], src_w: u32, src_h: u32, src_stride: usize, w: u32, h: u32, out: &mut Vec<u8>);
  /// Draws the click ring (Show clicks) into a BGRA frame: a ring of radius 18 px × scale, 3 px × scale wide, around (x, y), fading out over 400 ms of `age_ms`. Colour: `#ff3b30` at 85 % alpha, blended.
  pub fn draw_ring(bgra: &mut [u8], w: u32, h: u32, stride: usize, x: i32, y: i32, scale: f64, age_ms: u64);
  /// Video pacing: which frames the sink writer gets (at most `fps` a second) and the repeats that keep still stretches.
  pub struct Pacer; impl Pacer { pub fn new(fps: u32) -> Pacer; pub fn admit(&mut self, t_ms: u64) -> bool; }
  /// Physical px → logical points, given the monitors as (physical box, logical rect, scale).
  pub fn to_points(x: i32, y: i32, monitors: &[(PhysBox, Rect, f64)]) -> Option<Point>;
  ```
- `TakeClock` (moved in Task 1) is the take clock: frame pts and click times are QPC seconds (WGC's `SystemRelativeTime` is QPC in 100 ns), pause passes the real segment length through `set_segment_length(Some(ms))`.

- [ ] **Step 1: Write the failing tests**
  - `area_box_on_scaled_offset_monitor`: monitor `{-2560, 0, 0, 1440}` (150 %), area `{-1999, 301, -1000, 800}` → box `{560, 300, 1560, 800}` relative to the monitor (left and top rounded down to even, width and height even). An area outside the monitor gives `None`.
  - `fit_frame_crops_and_pads`: a 4×2 white frame onto 2×3 gives white in the 2×2 top-left and black in row 3; a 1×1 frame onto 2×2 gives one white and three black pixels; a padded stride (src_stride 32 for width 4) reads only the pixels.
  - `ring_is_drawn_then_fades`: at age 0 a pixel 18 px right of the centre is reddened; at age 450 nothing changes; pixels off the frame never panic (centre at (-5, -5)).
  - `pacer_caps_rate`: admitting t = 0, 10, 33, 34, 67 at 30 fps keeps 0, 34, 67.
  - `clock_keeps_still_stretches`: `TakeClock` with frames at pts 0.0 and 0.1, pause with `set_segment_length(Some(5000))`, resume, a frame at pts 20.0 → take time 5000.
  - `points_from_physical_on_two_scales`: monitors `[(0,0,2560,1600) at 1.5 → (0,0,1706.67,1066.67)]`, `[(2560,0,4480,1080) at 1.0 → (1706.67,0,1920,1080)]`; `(1500, 900)` → `(1000, 600)`; `(2660, 100)` → `(1806.67, 100)`; outside → `None`.
- [ ] **Step 2: Run** `cargo test … windows_rules` and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): windows recording rules`

### Task 3: Media Foundation take writer, trim export and `frames_between`

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/windows_encode.rs`
- Modify: `apps/desktop/src-tauri/src/media/windows.rs` (`frames_between`)

**Interfaces:**
- Produces:
  ```rust
  pub struct TakeWriter;
  impl TakeWriter {
      /// H.264 (`MFVideoFormat_H264`, 6 Mbit/s, `eAVEncH264VProfile_High`) from RGB32 input, `fps` nominal; with `audio`, AAC 48 kHz stereo 160 kbit/s from 16-bit PCM. MP4 by the `.mp4` extension. Hardware MFTs allowed (`MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS`).
      pub fn create(path: &Path, width: u32, height: u32, fps: u32, audio: bool) -> anyhow::Result<TakeWriter>;
      pub fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()>; // tightly packed w*4; duration = until the next frame
      pub fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()>; // interleaved stereo
      pub fn finish(self, end_ms: u64) -> anyhow::Result<()>; // writes the last frame again at end_ms, then Finalize
  }
  pub fn export_range(take: &Path, trim: Trim, out: &Path, progress: &dyn Fn(u8)) -> anyhow::Result<()>;
  ```
- `export_range` opens a source reader on the take (video as NV12 or RGB32, audio as PCM 16-bit), seeks to `trim.start_ms`, drops samples before it, writes the rest shifted by `-start` into a new `TakeWriter`-style sink writer until `trim.end_ms`, and reports `(t - start) * 100 / (end - start)`. It writes to `out` only through a temp file in the same folder, renamed at the end (a failed export leaves no half file).
- `WinMedia::frames_between` reuses `Video::open` once and `Video::frame_at` per time, collecting one `Result` per time.
- All three share `media::windows::mf_started()` (make it `pub(crate)`).

- [ ] **Step 1: Write the failing tests** (`#[ignore]`, names start `win_`, in `windows_encode.rs`):
  - `win_writer_makes_a_playable_mp4`: 60 frames of 320 × 240 at 30 fps, frame *i* filled with grey level `i * 4`, plus 2 s of a 440 Hz tone; `finish(2000)`. `WinMedia::video_duration_secs` is 2.0 ± 0.1.
  - `win_frames_between_finds_exact_frames`: on that file, `frames_between([0.5, 1.0, 1.9])` gives three 320 × 240 images whose centre grey is `15*4`, `30*4`, `57*4` (± 6 for compression).
  - `win_still_stretch_keeps_length`: frames only at 0 and 100 ms, `finish(3000)`: duration 3.0 ± 0.1, and `frames_between([2.5])` is `Ok`.
  - `win_export_range_cuts_exactly`: export 500–1500 ms of the first file: duration 1.0 ± 0.07, first frame grey `15*4` ± 6, progress was called and ended at 100, has an audio stream.
  - `win_export_to_a_blocked_path_fails_cleanly`: `out` is an existing directory → `Err`, and no temp file is left.
- [ ] **Step 2: Run** with `-- --ignored win_writer win_frames win_still win_export` and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS; full `cargo test` green.
- [ ] **Step 5: Commit** `feat(recording): media foundation take writer, trim export and frame stepping`

### Task 4: WASAPI audio: devices, consent, capture and mix

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/windows_audio.rs`
- Modify: `apps/desktop/src-tauri/src/recording/windows_rules.rs` (the pure mixer and consent mapping)

**Interfaces:**
- Produces, pure in `windows_rules.rs`:
  ```rust
  /// Mixes queued float stereo 48 kHz from each source into `n` frames, zero-filling a source that is short, and clamps to i16.
  pub struct Mixer; impl Mixer { pub fn new(sources: usize) -> Mixer; pub fn push(&mut self, source: usize, samples: &[f32]); pub fn take(&mut self, frames: usize) -> Vec<i16>; }
  /// The frames due by take time `t_ms` at 48 kHz, minus those already emitted.
  pub fn frames_due(t_ms: u64, emitted: u64) -> usize;
  /// `CapabilityAccessManager\ConsentStore\microphone` (`Value`) and its `NonPackaged` subkey → permission. Either "Deny" → Denied; otherwise Allowed.
  pub fn consent(global: Option<&str>, non_packaged: Option<&str>) -> Permission;
  ```
- Produces, in `windows_audio.rs`:
  ```rust
  pub fn mic_devices() -> Vec<(String, String)>; // (endpoint id, friendly name), capture endpoints, active only
  pub fn mic_permission() -> Permission;         // reads HKCU consent store through `consent`
  pub struct AudioCapture;
  impl AudioCapture {
      /// `mic`: None off, "default" the default capture endpoint, else an endpoint id. Shared mode with AUTOCONVERTPCM to float 48 kHz stereo; loopback on the default render endpoint.
      /// A mic that can't open (E_ACCESSDENIED from privacy settings, a missing id) is not an error: `mic_ok()` is false and the rest records.
      pub fn start(mic: Option<&str>, loopback: bool) -> anyhow::Result<AudioCapture>;
      pub fn mic_ok(&self) -> bool;
      pub fn pull(&mut self, t_ms: u64, paused: bool) -> Vec<i16>; // mixed PCM due by t_ms; while paused, drains and drops
      pub fn mic_lost(&self) -> bool;              // AUDCLNT_E_DEVICE_INVALIDATED on the mic
      pub fn drop_mic(&mut self);
  }
  ```
- Capture runs on its own thread (COM MTA), polling every 10 ms; `pull` is called by the recorder's writer loop.

- [ ] **Step 1: Write the failing tests**
  - `mixer_fills_silence_by_clock` (pure): source 0 has 480 frames, source 1 none; `take(960)` gives 1920 samples, the first 960 from source 0, the rest 0.
  - `mixer_adds_and_clamps` (pure): 0.75 + 0.75 → `i16::MAX`.
  - `frames_due_counts_48k`: `frames_due(1000, 0) == 48000`, `frames_due(1000, 47000) == 1000`.
  - `consent_value_maps_to_permission`: `("Allow", Some("Allow"))` → Allowed, `("Deny", _)` → Denied, `("Allow", Some("Deny"))` → Denied, `(None, None)` → Allowed.
  - `win_lists_mic_devices` (`#[ignore]`): returns without panicking; every id is non-empty.
  - `win_loopback_runs` (`#[ignore]`): `start(None, true)`, wait 500 ms, `pull(500, false)` gives 48 000 samples ± 2 400 (silence or not).
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** (with `--ignored win_lists win_loopback` too) and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): wasapi mic and loopback with a clocked mix`

### Task 5: `WinRecorder`

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/windows.rs`
- Modify: `recording/mod.rs`, `recording/recorder.rs` (`platform_recorder`, `mic_devices`, `free_space` via `GetDiskFreeSpaceExW`), `recording/frames.rs` (the Windows twin of `crop_reads_full_resolution`)

**Interfaces:**
- Consumes: Tasks 1–4; `Recorder`, `StartOptions`, `RecorderEvent`, `TakeInfo`, `RECORDING_CONTROLS_TITLE`; `windows_grab::{monitors, to_physical, display_scale}`.
- Produces: `WinRecorder::new() -> WinRecorder`, `impl Recorder for WinRecorder`; `pub fn os_supported() -> bool` (`scap_direct3d::is_supported()` and build ≥ 19041).

What it does:
- **Source → capture item.** Display: `CreateForMonitor` of the monitor whose logical frame is `id`. Area: the monitor holding the area, with `Settings.crop = area_box`. Window: `CreateForWindow(HWND(id))`, `follow_item_size: true`; take size = the window's first frame, even.
- **Settings:** `is_border_required: Some(false)` where supported, `is_cursor_capture_enabled: Some(true)`, `min_update_interval` 1/30 s where supported, BGRA.
- **Frame callback** (WGC thread): skip while paused; `TakeClock::frame_time(pts)`; copy to CPU (`as_buffer`), `fit_frame` to the take size, `draw_ring` for clicks younger than 400 ms when `show_clicks`; send to the writer thread over a bounded channel (capacity 4, drop the newest when full); every `should_send` frame also `downscale_bgra` → `RecorderEvent::Frame` with `cursor_box`.
- **Writer thread:** owns `TakeWriter` and `AudioCapture`; on each video frame, `Pacer::admit` then `video()`; every 20 ms `audio(pull(now))`; on pause writes the last frame again at the pause's take time; `finish(end)` on stop.
- **Clicks:** a `WH_MOUSE_LL` hook on its own thread with a message loop; `WM_LBUTTONDOWN` (and right/middle) → `to_points` → `RecorderEvent::Click { at, t_ms }` stamped with `TakeClock::event_time(QPC now)`, none while paused. The hook thread is ended by posting `WM_QUIT` on stop or discard.
- **Bounds:** sent on start; for a window, a 250 ms poll of `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` sends a new `Bounds` when it changes.
- **Exclusion:** on start and on each 250 ms poll, `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on this process's top-level windows whose title is in `exclude_window_titles` (`windows_to_exclude`); stop and discard set them back to `WDA_NONE` (so the owner's own screen shares see the picker again).
- **Lost sources:** the closed callback → `SourceLost`; `AudioCapture::mic_lost()` → `MicLost`; a writer error → `Failed(msg)`.
- **Mic denied at start:** start records anyway; when `mic_ok()` is false send `MicLost` once, so the pill drops the mic icon and the take's audio says so.
- **pause/resume/drop_mic/stop/discard/export_mp4** as the trait says; `export_mp4` is `export_range`; `discard` removes `take.mp4`.
- `mic_permission()` is `windows_audio::mic_permission()`; `request_mic()` does nothing (Windows has no prompt).

- [ ] **Step 1: Write the `#[ignore]` integration tests** (as the Mac's, in `windows.rs`):
  - `win_records_two_seconds_of_main_display`: duration 1700–2600 ms, `take.mp4` exists, ≥ 20 `Frame` events, one `Bounds`.
  - `win_pause_leaves_out_the_pause`: 1 s, pause 1 s, 1 s → 1700–2600 ms.
  - `win_still_screen_keeps_its_length`: record 2 s of the primary monitor (whatever is on it) → ≥ 1700 ms.
  - `win_area_records_at_physical_size`: an area of 400 × 300 points on the primary monitor → `TakeInfo` width and height = 400 × 300 × the monitor's scale (even).
  - `win_excluded_window_is_not_in_frames`: a top-level window of this process titled `SnapToCursor Recording Controls`, filled `#ff00ff`, over the area; no tap frame has a magenta pixel.
  - `win_closed_window_is_source_lost`: record a window this test creates, destroy it after 1 s → a `SourceLost` arrives, `stop()` still gives a take.
  - `win_click_is_reported_in_take_time`: `SendInput` a left click inside the recorded display at ~1 s → one `Click` with `t_ms` 800–1400.
  - `win_mic_denied_records_without_audio`: only meaningful with the microphone privacy switch off; skips with a message otherwise.
  - In `frames.rs`: `win_crop_reads_full_resolution` (the Mac test's twin with `PlatformMedia`).
- [ ] **Step 2: Run** `-- --ignored win_` and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** them and expect PASS; full `cargo test` green.
- [ ] **Step 5: Commit** `feat(recording): windows recorder (WGC, media foundation, wasapi)`

### Task 6: Platform hooks: clipboard file, taskbar insets, tray, take path, Settings

**Files:**
- Modify: `recording/deliver.rs` (`clipboard_file` on Windows), `delivery/windows.rs` (a `pub fn write_file_clipboard(path) -> anyhow::Result<()>`: `CF_HDROP` via `win_rules::hdrop` plus the absolute path as `CF_UNICODETEXT`)
- Modify: `screenshot/ui.rs` (`dock_insets` on Windows: `MONITORINFO.rcMonitor.bottom - rcWork.bottom` in physical px, divided by the monitor's scale; per display id), plus a pure helper and test in `screenshot/windows_rules.rs`
- Modify: `recording/ui.rs` (`model()` drops `RECORD_SCREEN` only on Linux; `refresh_tray` on Windows sets the tooltip per the Global Constraints, and swaps the tray icon to a recording variant while Recording or Paused: `icons/32x32.png` with a red dot (`#ff3b30`, radius 7 px) drawn in the bottom-right at runtime, back to the normal icon after)
- Modify: `mcp_server.rs` (a `recording::take_path(dir) -> PathBuf`: `take.mp4` if it exists, else `take.mov`; used for the three `take.mov` joins)
- Modify: `apps/settings/src/App.tsx` (the Screen recordings group shows for `mac || windows` when `rec` is present; the Microphone permission row stays Mac-only; on Windows the `supported === false` line reads `Screen recordings need Windows 10 version 2004 or later.`)
- Test: `apps/settings/test/App.test.tsx`

- [ ] **Step 1: Write the failing tests**
  - `taskbar_inset_in_points` (pure, `screenshot/windows_rules.rs`): monitor bottom 1600, work bottom 1528, scale 1.5 → 48.0; a taskbar on the left (work bottom = monitor bottom) → 0.
  - `win_clipboard_file_is_hdrop_and_path` (`#[ignore]`): after `write_file_clipboard`, `CF_HDROP` is available and the text is the absolute path.
  - `take_path_prefers_mp4`: with both files, `take.mp4`; with only `take.mov`, that.
  - `tray_tooltip_text`: `tooltip(None) == "SnapToCursor"`, `tooltip(Some("● 0:42")) == "SnapToCursor · ● 0:42"`.
  - Web: `recordings_group_shows_on_windows` (platform `windows`, `rec.supported` true → the group's rows, with Record computer audio and no Microphone permission row); `old_windows_shows_one_line`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** Rust and web tests and expect PASS.
- [ ] **Step 5: Commit** `feat(recording): windows clipboard, taskbar insets, tray and settings`

### Task 7: Run it, checklist on Windows, docs

**Files:**
- Modify: `docs/manual-checklist.md` (section 16, "Windows screen recording": section 15's steps with Windows keys and places: Alt+Shift+1 / Alt+Shift+2, the taskbar, the tray tooltip, Explorer instead of Finder, Settings → Privacy → Microphone for "denied"; step 21's blocking folder under `%APPDATA%\SnapToCursor-dev\captures`; step 27 becomes "older than 2004: by reading the check")
- Create: `docs/checklist-results-2026-12-06-windows-recording.md`
- Modify: `README.md`, `CHANGELOG.md`, `site/index.html` (Mac and Windows now; Linux next)

- [ ] **Step 1: Build and launch a debug build** (`npx -y pnpm@10.29.3 --filter @snaptocursor/desktop tauri dev` or the repo's script), Alt+Shift+1, record an area for 3 s, stop: the editor opens and plays.
- [ ] **Step 2: Run every step of section 16**, driving input with computer use and `SendInput`, MCP over HTTP for step 19. Check the two Mac lessons explicitly: F and Enter with the mouse on the other display (`picker_key_elsewhere`), and the first picker after connecting a display (`picker_current`). Two displays at different scales need a second monitor; if none is attached, mark the step **owner**.
- [ ] **Step 3: Fix what fails** (each fix with its test, as its own commit), re-run the step.
- [ ] **Step 4: Write the results file** in the Mac results' format (table of steps, findings, re-test).
- [ ] **Step 5: Full tests** (cargo, `--ignored win_`, web) green; **commit** `docs(recording): windows checklist, readme and changelog`
