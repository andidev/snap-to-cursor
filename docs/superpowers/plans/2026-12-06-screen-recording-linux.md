# Screen recording on Linux Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Screen recording works on Linux (GNOME 46 Wayland and Xorg, KDE Plasma 5.27) the way it does on the Mac and Windows: Alt+Shift+1, the picker's Video mode, ready control, pill, editor, video or GIF to the clipboard or a folder, and the agent tools.

**Architecture:**
- The shared core in `src/recording/` is done. Linux adds a `Recorder` (`recording/linux.rs`), GStreamer-based encoding and decoding, and a few platform hooks (clipboard file, tray, shortcut, pill rule, Settings).
- Video comes from the **ScreenCast portal** (ashpd 0.14, already a dependency) as a PipeWire stream, read by a GStreamer `pipewiresrc ! videoconvert ! videocrop ! appsink` (BGRx) pipeline. Frames go through Rust, as on Windows: ring, tap, then a writer.
- The writer is a GStreamer pipeline fed by `appsrc` with our own timestamps (the `TakeClock`), so pause leaves paused time out of **one** file, as on Windows. Audio is `pulsesrc` (PipeWire's Pulse server) for the mic and the default sink's monitor, pulled through `appsink` into the shared `Mixer`.
- **Take format:** always `take.webm` (VP8 + Opus): stock Ubuntu 24.04 has `vp8enc`, `opusenc`, `webmmux`, `vp8dec` (gst-plugins-good/base) but **no H.264 encoder or decoder at all** (spike, below). WebM always plays in the editor (WebKitGTK) and always decodes for the drill-down.
- **Export:** MP4 (H.264) when GStreamer has an H.264 encoder, else WebM, as the spec's encoder rule says. The editor's MP4 label becomes WebM then.

**Tech Stack:** Rust; `gstreamer`, `gstreamer-app`, `gstreamer-video`, `gstreamer-audio`, `gstreamer-pbutils` 0.25 (MIT OR Apache-2.0; they link the system's LGPL GStreamer dynamically); ashpd 0.14 ScreenCast; x11rb 0.14 (`xinput`) for clicks on X11; React settings app.

**Spec:** `docs/superpowers/specs/2026-12-05-screen-recording-design.md` (its "Linux specifics" section). Also read `docs/superpowers/plans/2026-12-06-screen-recording-windows.md`, whose structure this plan follows, and `docs/checklist-results-2026-12-06-windows-recording.md`.

## Spike results (2026-12-06, on the VM)

- Ubuntu 24.04.5, GStreamer 1.24.2, PipeWire 1.0.5. Present: `pipewiresrc` (gstreamer1.0-pipewire), `vp8enc`, `vp9enc`, `opusenc`, `vorbisenc`, `webmmux`, `mp4mux`, `matroskademux`, `qtdemux`, `vp8dec`, `pulsesrc`, `audiomixer`, `videocrop`, `appsrc`, `appsink`. Absent: `x264enc`, `openh264enc`, `vah264enc`, `vaapih264enc`, `h264parse`, `avdec_h264`, `openh264dec`, and every AAC encoder.
- `gstreamer1.0-plugins-bad` (Ubuntu universe, not installed) carries `openh264enc` (with `libopenh264-7`, BSD) and `va`: the `.deb` recommends it.
- **The AppImage bundles `libgstreamer-1.0.so.0` and friends but no plugins.** With the bundled libs, GStreamer finds **no plugins at all** (1 plugin, 2 features), so neither our pipelines nor WebKit video would work. With `GST_PLUGIN_SYSTEM_PATH=/usr/lib/x86_64-linux-gnu/gstreamer-1.0` it finds all 112 system plugins and encodes. Fix in Task 2. linuxdeploy has no exclude env var and Tauri passes no `--exclude-library`, so the bundle keeps `libgst*`. A core bundled from the 22.04 build (1.20) also refuses newer plugins (GStreamer rejects a plugin whose minor version is above the core's). So at startup inside an AppImage the app re-execs itself once with a private dir of symlinks to the system's `libgst*` first on `LD_LIBRARY_PATH` (linuxdeploy writes RUNPATH, which LD_LIBRARY_PATH overrides), plus the system plugin path and scanner. WebKit and our pipelines then use the system's GStreamer.
- No GStreamer dev files on the VM or in WSL, and no sudo: `~/gstdev/root` holds them, extracted from the `-dev` debs (`PKG_CONFIG_PATH=$HOME/gstdev/root/usr/lib/x86_64-linux-gnu/pkgconfig`).
- Restore tokens on GNOME 46 / KDE 5.27, the KDE dialog and two displays are checked in Task 8's checklist.

## GStreamer plugins used, and their licences

Nothing is bundled: these are the system's plugins, loaded at runtime. The app links only the LGPL-2.1+ GStreamer libraries (core, base, app, video, audio, pbutils), dynamically.

| Element | Package (Ubuntu) | Licence | Use |
|---|---|---|---|
| `pipewiresrc` | gstreamer1.0-pipewire | MIT (PipeWire) | screen frames |
| `pulsesrc` | gstreamer1.0-plugins-good | LGPL-2.1+ | mic, computer audio |
| `videoconvert`, `videocrop`, `videoscale`, `audioconvert`, `audioresample`, `appsrc`, `appsink`, `decodebin`, `opusenc`, `opusdec` | plugins-base (`videocrop`: good) | LGPL-2.1+ | conversion, crop, I/O, Opus |
| `vp8enc`, `vp8dec`, `webmmux`, `matroskademux`, `mp4mux`, `qtdemux` | gstreamer1.0-plugins-good | LGPL-2.1+ (libvpx BSD) | take and WebM export, MP4 mux |
| `openh264enc` | gstreamer1.0-plugins-bad + libopenh264-7 | LGPL-2.1+ / BSD-2 | MP4 export, when installed |
| `vah264enc`, `vaapih264enc`, `nvh264enc` | plugins-bad / gstreamer1.0-vaapi | LGPL-2.1+ | MP4 export on hardware, when installed |
| `fdkaacenc`, `voaacenc` | plugins-bad | LGPL-2.1+ (fdk-aac: FDK licence; vo-aacenc: Apache-2.0) | AAC in MP4, when installed; else Opus |

Never used, even when installed: `x264enc` (GPL), `avenc_*`/`avdec_*` (gst-libav, ffmpeg).

## Global Constraints

- No ffmpeg, no AGPL or GPL code linked or bundled. GStreamer and its plugins are the system's, loaded at runtime. Check the licence of every new crate (`cargo deny check licenses` in WSL).
- Never run `cargo fmt` (repo rule). Match the surrounding style by hand.
- pnpm is `npx -y pnpm@12.26.0`.
- GStreamer floor **1.20** (CI and release build on ubuntu-22.04): enable no `v1_22`+ crate features.
- Commands:
  - Linux unit tests and checks (WSL, synced from this worktree): `wsl.exe -e bash -lc '~/bin/lxcargo test'` (`lxcargo` = rsync the worktree to `~/wt/linux-rec`, then `cargo …` in `apps/desktop/src-tauri` with the GStreamer dev path).
  - Linux hardware tests (the VM's desktop session): `wsl.exe -e bash -lc '~/bin/lxvm cargo test -- --ignored lx_'` (`lxvm` = sync to the VM clone and run in the session env). They are `#[ignore]` and start with `lx_`, like Windows' `win_`.
  - Windows (this host) must stay green: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`.
  - Web tests: `npx -y pnpm@12.26.0 --filter @snaptocursor/settings test`.
- The VM: memory `snaptocursor-linux-vm`. The owner allows starting, stopping and restoring it freely. The first ScreenCast of a session shows the portal's dialog: answer it with VBox keyboard/mouse (`VBoxManage controlvm … keyboardputscancode` / screenshots), never ask the owner.
- Recording is supported on Linux when there is a desktop session (`linux_grab::os_supported()`), the ScreenCast portal answers, and GStreamer has `pipewiresrc`, `vp8enc`, `webmmux`. Otherwise `supported()` is false and the UI hides recording as before.
- No window pick on Linux (the window list is empty there, as for screenshots). `Source::Window` fails with "Window recording isn't available on Linux".
- Shortcut `Alt+Shift+1` (`DEFAULT_SHORTCUT` off the Mac). Take fps 30 (`session::FPS`). Tap limits as in `capture_rules`.
- Coordinates: `Rect`/`Point` are logical points. A display's ScreenCast frame is in physical px; `scale = frame_w / display.frame.w`. `RecorderEvent::Bounds.scale` is recording px per point.
- Video size: the crop's physical px, made even, within `recording_size`.
- Computer audio: in, on Linux too (the default sink's monitor). The spec listed it as a non-goal; the task brief asks for it, and it costs one `pulsesrc`.
- Copy: Settings off a working Linux setup reads `Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).`. The editor's format toggle reads `WebM` instead of `MP4` when there's no H.264 encoder. Agent text with no clicks seen: `clicks aren't recorded on Wayland`.

## Our UI and the video on Linux (decision)

The portal can't leave windows out, on Wayland or X11. So:
- The outline is drawn just outside the area (already so) and the countdown runs before the take starts: neither is captured.
- The pill sits **outside** the recorded area: under it, else above it, else beside it. When none fits (a whole screen, or an area that fills the display), **there is no pill**: stop, pause, restart and discard are in the tray menu, and the record shortcut stops.
- The tray (top bar) is in a whole-screen recording; the tray shows the elapsed time as its label (AppIndicator title; KDE shows it as the tooltip).
- The Alt+Shift+2 picker opened mid-recording **is** in the video on Linux. Accepted; documented in the checklist and README.

## Review Focus

1. **A display that isn't the one the portal shared.** With two displays and a restore token for display A, recording display B must not record A. Request `multiple: true`, match streams to displays by their position in the compositor layout; with no match, forget the token and ask once more; still none → `Failed("The screen you picked wasn't shared")`. → `pick_stream_by_layout_place` (Task 5), checklist step 25.
2. **No H.264 encoder (stock Ubuntu).** Export must still succeed, as WebM, named `video.webm`, with the bar saying WebM. → `encoder_choice_*` (Task 3), `lx_export_without_h264_is_webm` (Task 3).
3. **The portal dialog cancelled, or the portal missing** (KDE without xdg-desktop-portal-kde, a minimal WM). `start` returns an error the session already shows ("could not start the recording: …"); nothing is left recording or half-written; the next try asks again. → `lx_cancelled_portal_leaves_nothing` (Task 6, run with the dialog cancelled by Esc).
4. **The static screen.** Mutter sends frames only on damage, like WGC. A still take keeps its wall-clock length (the writer repeats the last frame at pause and stop). → `lx_still_screen_keeps_its_length` (Task 6).
5. **The AppImage on a newer distro.** Recording and editor playback must use the system's GStreamer and plugins. → `system_gst_*` (Task 2), checklist step 28 (AppImage on the VM: `/proc/<pid>/maps` shows the system's libgstreamer).

---

### Task 1: Shared pieces: move the pure rules, WebM takes, the recorder's video container

**Files:**
- Modify: `src/recording/capture_rules.rs`, `src/recording/windows_rules.rs` (move `fit_frame`, `RING_MS`, `draw_ring`, `Pacer`, `MIX_RATE`, `MIX_KEEP_FRAMES`, `Mixer`, `frames_due` and their tests to `capture_rules`; Windows imports them from there)
- Modify: `src/recording/mod.rs` (`take_path`: `take.mp4`, then `take.webm`, else `take.mov`; `take_mime`: `webm` → `video/webm`), `src/recording/serve.rs` (`webm` → `video/webm`)
- Modify: `src/recording/recorder.rs` (trait gains `fn video_ext(&self) -> &'static str { "mp4" }` and `fn sees_clicks(&self) -> bool { true }`)
- Modify: `src/recording/session.rs` (`produce` and `part_names` use `recorder.video_ext()` for the video file and its mime; `old` cleanup also removes `video.webm`; the test fake gains a `webm` switch like its `mp4` one), `src/recording/model.rs` (`Media` gains `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub clicks_unseen: bool`, set at start from `!recorder.sees_clicks()`), `src/recording/events.rs` or the MCP overview (with `clicks_unseen` and no clicks the text is `clicks aren't recorded on Wayland`)
- Modify: `src/recording/ui.rs` (the editor/ready models carry `video_label`: `"WebM"` when `video_ext() == "webm"`, else `"MP4"`; the ready model carries `clicks: sees_clicks()`), `apps/settings/src/…` editor bar and ready control (show `video_label`; hide Show clicks when `clicks` is false)

**Interfaces:**
- Produces: `capture_rules::{fit_frame, draw_ring, RING_MS, Pacer, Mixer, frames_due, MIX_RATE, MIX_KEEP_FRAMES}` (same signatures as today in `windows_rules`); `Recorder::video_ext`, `Recorder::sees_clicks`; `Media.clicks_unseen`.

- [ ] **Step 1: Write the failing tests**
  - `take_path_finds_webm`: only `take.webm` → that; `take.mp4` and `take.webm` → `take.mp4`; `take_mime(take.webm) == "video/webm"`.
  - serve: `rec_1/take.webm` is served as `video/webm`.
  - session: `webm_recorder_exports_video_webm`: the fake with `webm` on, `done(Format::Mp4, Folder)` → the record's path ends `video.webm`, mime `video/webm`.
  - `unseen_clicks_say_so`: overview text for `clicks_unseen: true` and no clicks is `clicks aren't recorded on Wayland`; `clicks_unseen: false` keeps `no clicks`.
  - web: the editor bar shows `WebM` when `video_label` is `WebM`; the ready control has no Show clicks when `clicks` is false.
  - The moved tests keep their names and now run on every OS.
- [ ] **Step 2: Run** (Windows `cargo test`, web tests) and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** Windows `cargo test`, `lxcargo test`, web tests: PASS.
- [ ] **Step 5: Commit** `feat(recording): share the frame and mix rules, webm takes, recorder container`

### Task 2: GStreamer in the build, CI and the AppImage

**Files:**
- Modify: `apps/desktop/src-tauri/Cargo.toml` (Linux deps: `gstreamer`, `gstreamer-app`, `gstreamer-video`, `gstreamer-audio`, `gstreamer-pbutils` 0.25, default features; x11rb gains `xinput`). Check `cargo tree -d` shows one `glib` (0.22, shared with gtk); if 0.25 pulls another glib, pick the gstreamer release that matches.
- Modify: `.github/workflows/test.yml`, `.github/workflows/release.yml` (apt: `libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev`); `tauri.linux.conf.json` (`deb.depends` adds `gstreamer1.0-pipewire`, `gstreamer1.0-plugins-good`; `deb.recommends` adds `gstreamer1.0-plugins-bad`)
- Create: `src/recording/linux_rules.rs` (pure, `#[cfg(target_os = "linux")]`), `src/recording/linux_gst.rs`
- Modify: `src/main.rs` (on Linux, first thing: `linux_gst::use_system_gstreamer()`, before any thread or WebKit starts)

**Interfaces:**
- Produces, in `linux_rules.rs`:
  ```rust
  pub struct GstPlan { pub links: Vec<(String, String)>, pub env: Vec<(&'static str, String)> }
  /// What to do inside an AppImage so GStreamer is the system's. None unless all hold: `appimage` ($APPIMAGE) is set,
  /// `marker` (SNAPTOCURSOR_SYSTEM_GST) is not, `bundled` (the libgst*.so.0 file names in $APPDIR/usr/lib) is non-empty,
  /// and each exists in the system lib dir (the first of /usr/lib/x86_64-linux-gnu, /usr/lib64, /usr/lib holding libgstreamer-1.0.so.0).
  /// links: (link path in `dir`, system target) per bundled lib. env: LD_LIBRARY_PATH = dir, then ":" + the old value if any;
  /// GST_PLUGIN_SYSTEM_PATH_1_0 = <libdir>/gstreamer-1.0 (unless set); GST_PLUGIN_SCANNER_1_0 = first existing of
  /// /usr/lib/x86_64-linux-gnu/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner, /usr/libexec/gstreamer-1.0/gst-plugin-scanner,
  /// /usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner (unless set); SNAPTOCURSOR_SYSTEM_GST = 1.
  pub fn system_gst_plan(appimage: Option<&str>, marker: Option<&str>, bundled: &[String], dir: &str,
      old_ld: Option<&str>, set: &dyn Fn(&str) -> bool, existing: &dyn Fn(&str) -> bool) -> Option<GstPlan>;
  ```
- Produces, in `linux_gst.rs`: `pub fn use_system_gstreamer()` (reads the environment and `$APPDIR/usr/lib`, applies `system_gst_plan` with `dir` = `$XDG_RUNTIME_DIR/snaptocursor-gst` (else a temp dir), makes the links, sets the env, `execv("/proc/self/exe", args)`; any failure logs and carries on unchanged), `pub fn init() -> anyhow::Result<()>` (`gst::init` once, `OnceLock`), `pub fn has(element: &str) -> bool` (registry lookup after `init`).

- [ ] **Step 1: Write the failing tests**: `system_gst_only_in_an_appimage` (no `$APPIMAGE` → None; marker set → None; no bundled libgst → None); `system_gst_needs_every_lib` (one bundled lib missing on the system → None); `system_gst_links_and_env` (bundled `libgstreamer-1.0.so.0` and `libgstvideo-1.0.so.0`, system dir `/usr/lib64` → two links to `/usr/lib64/…`, LD_LIBRARY_PATH `dir:old`, plugin path `/usr/lib64/gstreamer-1.0`, marker `1`); `system_gst_keeps_what_is_set` (`GST_PLUGIN_SYSTEM_PATH_1_0` set → not in env); `lx_gst_finds_the_recording_elements` (`#[ignore]`): after `init`, `has` is true for `pipewiresrc`, `vp8enc`, `opusenc`, `webmmux`, `vp8dec`, `matroskademux`, `pulsesrc`, `appsrc`, `appsink`, `videocrop`.
- [ ] **Step 2: Run** `lxcargo test system_gst` and expect FAIL.
- [ ] **Step 3: Implement**; `cargo deny check licenses` (WSL) passes.
- [ ] **Step 4: Run** `lxcargo test`, `lxvm cargo test -- --ignored lx_gst`, Windows `cargo test`: PASS.
- [ ] **Step 5: Commit** `build(linux): gstreamer for recording; the AppImage uses the system's gstreamer`

### Task 3: The take writer, trim export and `frames_between`

**Files:**
- Modify: `src/recording/linux_gst.rs`, `src/recording/linux_rules.rs`
- Modify: `src/media/linux.rs` (`frames_between` and `video_duration_secs` use GStreamer for `.webm` files; other files keep ffmpeg)

**Interfaces:**
- Produces, pure in `linux_rules.rs`:
  ```rust
  pub enum VideoEncoder { H264(&'static str), Vp8 }
  /// First present of: vah264enc, vaapih264enc, nvh264enc, openh264enc → H264(name); else Vp8.
  /// Never x264enc (GPL), even when installed.
  pub fn encoder_choice(has: &dyn Fn(&str) -> bool) -> VideoEncoder;
  /// For an MP4: first present of fdkaacenc, voaacenc, else opusenc (Opus in MP4). Not avenc_aac (gst-libav is ffmpeg).
  pub fn mp4_audio_encoder(has: &dyn Fn(&str) -> bool) -> &'static str;
  ```
- Produces, in `linux_gst.rs`:
  ```rust
  pub struct TakeWriter;
  impl TakeWriter {
      /// appsrc (BGRx w×h, format time) ! videoconvert ! vp8enc (deadline=1, cpu-used=8, threads=cores, end-usage=cbr, target-bitrate=6000000, keyframe-max-dist=60, lag-in-frames=0) ! webmmux ! filesink;
      /// with `audio`, appsrc (S16LE 48 kHz stereo) ! audioconvert ! opusenc (128 kbit/s) ! the same mux.
      pub fn create(path: &Path, width: u32, height: u32, fps: u32, audio: bool) -> anyhow::Result<TakeWriter>;
      pub fn video(&mut self, t_ms: u64, bgra: &[u8]) -> anyhow::Result<()>; // tightly packed w*4; duration = until the next frame
      pub fn audio(&mut self, t_ms: u64, pcm: &[i16]) -> anyhow::Result<()>;
      pub fn finish(self, end_ms: u64) -> anyhow::Result<()>; // last frame again at end_ms, EOS, wait for it (10 s cap)
  }
  /// "mp4" when encoder_choice is H264, else "webm"; probed once.
  pub fn video_ext() -> &'static str;
  /// Decodes take[trim] (accurate seek to start, drop before it, stop at end), re-encodes to `out`'s container
  /// (MP4: the H.264 encoder at 6 Mbit/s + mp4_audio_encoder + mp4mux; WebM: as TakeWriter), timestamps shifted by -start.
  /// Progress (t - start) * 100 / (end - start), ends at 100. Writes a temp file in out's folder, renamed at the end.
  pub fn export_range(take: &Path, trim: Trim, out: &Path, progress: &dyn Fn(u8)) -> anyhow::Result<()>;
  /// One decoded RGBA image per time (accurate seek each), one Result per time.
  pub fn frames_between(path: &Path, times_s: &[f64]) -> anyhow::Result<Vec<anyhow::Result<image::DynamicImage>>>;
  pub fn duration_secs(path: &Path) -> anyhow::Result<f64>; // gstreamer-pbutils Discoverer
  ```

- [ ] **Step 1: Write the failing tests**
  - pure: `encoder_choice_prefers_hardware` (vah264enc and openh264enc present → `H264("vah264enc")`), `encoder_choice_without_h264_is_vp8`, `encoder_choice_never_x264` (only x264enc present → `Vp8`), `mp4_audio_falls_back_to_opus` (only avenc_aac present → `opusenc`).
  - `#[ignore]` (`lx_`, run on the VM): `lx_writer_makes_a_playable_webm` (60 frames 320×240 at 30 fps, frame *i* grey `i*4`, 2 s of a 440 Hz tone, `finish(2000)` → `duration_secs` 2.0 ± 0.1); `lx_frames_between_finds_exact_frames` (`[0.5, 1.0, 1.9]` → centre grey `15*4`, `30*4`, `57*4` ± 8); `lx_still_stretch_keeps_length` (frames at 0 and 100 ms, `finish(3000)` → 3.0 ± 0.1, `frames_between([2.5])` Ok); `lx_export_range_cuts_exactly` (500–1500 ms → 1.0 ± 0.07, first frame grey `15*4` ± 8, progress ends at 100, has audio); `lx_export_without_h264_is_webm` (on the stock VM `video_ext() == "webm"` and the export to `video.webm` plays); `lx_export_to_a_blocked_path_fails_cleanly` (out is a directory → Err, no temp file left).
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.** A bus error or EOS timeout is an `Err` with GStreamer's message; pipelines are set to `Null` on every path.
- [ ] **Step 4: Run** `lxcargo test`, `lxvm cargo test -- --ignored lx_writer lx_frames lx_still_stretch lx_export`: PASS.
- [ ] **Step 5: Commit** `feat(recording): gstreamer take writer, trim export and frame stepping on linux`

### Task 4: Audio: mic devices, capture and mix

**Files:**
- Create: `src/recording/linux_audio.rs`

**Interfaces:**
- Consumes: `capture_rules::{Mixer, frames_due, MIX_RATE}` (Task 1), `linux_gst::init` (Task 2).
- Produces:
  ```rust
  /// (pulse source name, description) of Audio/Source devices from a gst DeviceMonitor, monitors (device.class = monitor) left out.
  pub fn mic_devices() -> Vec<(String, String)>;
  pub struct AudioCapture;
  impl AudioCapture {
      /// `mic`: None off, "default" the default source, else a source name. `computer`: the default sink's monitor (`@DEFAULT_MONITOR@`).
      /// Each source: pulsesrc ! audioconvert ! audioresample ! F32LE 48 kHz stereo ! appsink, pushed into the Mixer.
      /// A mic that can't open is not an error: `mic_ok()` is false and the rest records.
      pub fn start(mic: Option<&str>, computer: bool) -> anyhow::Result<AudioCapture>;
      pub fn mic_ok(&self) -> bool;
      pub fn pull(&mut self, t_ms: u64, paused: bool) -> Vec<i16>; // same contract as Windows' AudioCapture::pull
      pub fn mic_lost(&self) -> bool; // an error on the mic pipeline's bus after it ran
      pub fn drop_mic(&mut self);
  }
  ```
- Mic permission on Linux: `Permission::Allowed` (no prompt; PipeWire grants it); `request_mic` does nothing.

- [ ] **Step 1: Write the `#[ignore]` tests**: `lx_lists_mic_devices` (no panic; ids non-empty; no `.monitor` ids); `lx_computer_audio_runs` (`start(None, true)`, 500 ms, `pull(500, false)` gives 48 000 samples ± 2 400); `lx_missing_mic_is_not_fatal` (`start(Some("no-such-source"), true)` is Ok, `mic_ok()` false).
- [ ] **Step 2: Run** and expect FAIL. **Step 3: Implement.** **Step 4: Run** `lxvm cargo test -- --ignored lx_lists lx_computer lx_missing`: PASS.
- [ ] **Step 5: Commit** `feat(recording): pulse mic and computer audio on linux`

### Task 5: The ScreenCast portal and the frame pipeline

**Files:**
- Create: `src/recording/linux_capture.rs`
- Modify: `src/recording/linux_rules.rs`, `src/app.rs` (the token file path, next to the RemoteDesktop `portal-token`: `screencast-token`, mode 0600)

**Interfaces:**
- Produces, pure in `linux_rules.rs`:
  ```rust
  pub struct StreamInfo { pub node: u32, pub place: Option<(i32, i32)>, pub size: Option<(i32, i32)> }
  /// The stream whose layout position equals the display's `place` origin; a single stream with no position when there's one display.
  pub fn pick_stream(streams: &[StreamInfo], place: (i32, i32), displays: usize) -> Option<u32>;
  /// The area's crop inside its display's frame (frame px): (area - display.frame origin) * scale, left/top rounded down to even, size even, clamped. None outside.
  pub fn crop_box(area: Rect, display: Rect, frame_w: u32, frame_h: u32) -> Option<(u32, u32, u32, u32)>; // x, y, w, h
  ```
- Produces, in `linux_capture.rs`:
  ```rust
  pub struct Capture; // owns the portal session and the pipeline
  impl Capture {
      /// ScreenCast: Monitor sources, multiple = true, cursor Embedded, persist mode ExplicitlyRevoked, restore token from/to `token_file`.
      /// Picks the display's stream (pick_stream with the display's `place` from linux_grab's displays); no match → forget the token, ask once more; still none → Err("The screen you picked wasn't shared").
      /// Then pipewiresrc fd=… path=node ! videoconvert ! videocrop (crop_box, when an area) ! video/x-raw,format=BGRx ! appsink (max-buffers 2, drop).
      /// `on_frame(bgra, w, h, stride, arrival: Instant)` on the appsink thread; `on_lost()` once on EOS or a stream error.
      pub fn start(token_file: &Path, display: Display, area: Option<Rect>, on_frame: …, on_lost: …) -> anyhow::Result<Capture>;
      pub fn size(&self) -> (u32, u32); // after the first frame's caps
      pub fn stop(self); // pipeline to Null, portal session closed
  }
  /// Whether the ScreenCast portal is there (AvailableSourceTypes has Monitor); cached.
  pub fn portal_available() -> bool;
  ```
- Runs ashpd calls on the app's runtime through `platform::dbus_block_on`, as the paste code does.

- [ ] **Step 1: Write the failing tests**: `pick_stream_by_layout_place` (streams at (0,0) and (1280,0), place (1280,0) → the second; place (999,0) → None; one display, one stream with no position → it); `crop_box_scales_and_evens` (display (0,0,1280,800) pt, frame 2560×1600, area (101,51,300,201) → (202,102,600,402)); `crop_box_outside_is_none`; `lx_capture_gets_frames_of_the_display` (`#[ignore]`: the first display, an area 200×100 pt → frames arrive within 3 s, each `200*scale × 100*scale` even; the first run shows the portal dialog: answer it on the VM).
- [ ] **Step 2: Run** and expect FAIL. **Step 3: Implement.** **Step 4: Run** `lxcargo test linux_rules`, `lxvm cargo test -- --ignored lx_capture`: PASS.
- [ ] **Step 5: Commit** `feat(recording): screencast portal and pipewire frames on linux`

### Task 6: `LinuxRecorder`

**Files:**
- Create: `src/recording/linux.rs`, `src/recording/linux_clicks.rs`, `src/recording/linux_tests.rs` (the `lx_` integration tests, like `windows_tests.rs`)
- Modify: `src/recording/mod.rs` (Linux modules; `capture_rules` used on Linux too), `src/recording/recorder.rs` (`platform_recorder`, `mic_devices` on Linux), `src/recording/frames.rs` (`lx_crop_reads_full_resolution`, the Windows test's twin)

**Interfaces:**
- Consumes: Tasks 1–5; `linux_grab::{displays, session}`.
- Produces: `LinuxRecorder::new(token_file: PathBuf) -> LinuxRecorder`, `impl Recorder` with `video_ext() = linux_gst::video_ext()`, `sees_clicks() = session() == X11`; `pub fn os_supported() -> bool` (desktop session, `portal_available()`, and `has` for `pipewiresrc`, `vp8enc`, `webmmux`, `vp8dec`).
- `linux_clicks.rs`: `pub struct ClickHook; impl ClickHook { pub fn start(on_click: impl Fn(Point, Instant) + Send + 'static) -> Option<ClickHook>; }` — X11 only: XInput2 `XI_RawButtonPress` (buttons 1–3) on the root window, position from `QueryPointer` (physical px) → points through GDK's scale; `None` on Wayland. Dropping it ends its thread.

What it does (mirrors `WinRecorder`):
- **Start:** `Source::Display`/`Area` → its display, `Capture::start`; `Source::Window` → the error in Global Constraints. Take size = the first frame's size (even). `Bounds { rect: area or display frame, scale }` once. A writer thread owns `TakeWriter` (`take.webm`, audio when mic or computer audio) and `AudioCapture`.
- **Frames:** skip while paused; take time from `TakeClock::frame_time(arrival − start)`; `fit_frame` to the take size; rings for clicks younger than `RING_MS` when `show_clicks`; to the writer over a bounded channel (capacity 4, keep the newest); `should_send` frames also `downscale_bgra` → `RecorderEvent::Frame` with `cursor_box`. The writer repaints the last frame while a ring fades and at pause (as Windows' fd8fd48).
- **Clicks:** `ClickHook` → `RecorderEvent::Click` with `TakeClock::event_time`, none while paused.
- **Lost:** `on_lost` → `SourceLost`; `mic_lost()` → `MicLost`; writer errors → `Failed`. Mic not ok at start → `MicLost` once.
- **pause/resume/drop_mic/stop/discard/export_mp4** as the trait says; `export_mp4` is `export_range`; `discard` removes `take.webm`. Stop and discard close the portal session.

- [ ] **Step 1: Write the `#[ignore]` integration tests** (`linux_tests.rs`): `lx_records_two_seconds_of_main_display` (1700–2600 ms, `take.webm` exists, ≥ 10 `Frame` events, one `Bounds`); `lx_pause_leaves_out_the_pause`; `lx_still_screen_keeps_its_length` (≥ 1700 ms); `lx_area_records_at_physical_size`; `lx_window_source_is_refused`; `lx_click_is_reported_in_take_time` (X11 session only, else skips with a message: an XTEST click at ~1 s → one `Click`, `t_ms` 800–1400); `lx_cancelled_portal_leaves_nothing` (run by hand with the token removed and the dialog cancelled: `start` is Err, no `take.webm`); `lx_crop_reads_full_resolution` in `frames.rs`.
- [ ] **Step 2: Run** and expect FAIL. **Step 3: Implement.** **Step 4: Run** `lxvm cargo test -- --ignored lx_` on GNOME Wayland, and `lx_click` on GNOME Xorg: PASS; `lxcargo test` and Windows `cargo test` green.
- [ ] **Step 5: Commit** `feat(recording): linux recorder (screencast portal, gstreamer, pulse)`

### Task 7: Platform hooks: clipboard file, tray, shortcut, pill, Settings

**Files:**
- Modify: `src/recording/deliver.rs` + `src/delivery/linux.rs` or `linux_clipboard.rs` (`pub fn write_file_clipboard(path) -> anyhow::Result<()>` on the existing `ClipboardOwner`: `text/uri-list` (`file://…\r\n`), `x-special/gnome-copied-files` (`copy\nfile://…`), and the plain path as `text/plain;charset=utf-8`/`UTF8_STRING`)
- Modify: `src/recording/ui.rs` (`model()` keeps `RECORD_SCREEN` on Linux when supported; `refresh_tray` on Linux sets the tray title to the elapsed text (`set_title`) and the red-dot icon, sharing Windows' `tray_icon`; `pill_frame` → `pill_frame(frame, display, dock, outside_only: bool) -> Option<Rect>`: with `outside_only` (Linux) try under, above, right, left of the area, each fully on the display and not overlapping the area; none → `None`, no pill window)
- Modify: `src/screenshot/linux_shortcut.rs`, `src/screenshot/linux_rules.rs`, `src/app.rs` (`RECORD_ARG = "--record"`: a second GNOME custom shortcut entry for the record shortcut running `snaptocursor --record` through the single-instance D-Bus call, as `--screenshot` does; X11 non-GNOME via the global-shortcut plugin as today; the arg starts the picker in Video mode)
- Modify: `apps/settings/src/App.tsx` (the Screen recordings group shows on `linux` too, with Record computer audio, no Microphone permission row; the shortcut row on non-GNOME Wayland says to bind `snaptocursor --record`; unsupported copy per Global Constraints), `apps/settings/test/App.test.tsx`

- [ ] **Step 1: Write the failing tests**
  - `pill_outside_the_area_on_linux`: area (100,100,400,300) on display (0,0,1280,800) → a pill under it, not overlapping; area at the display's bottom → above it; whole display → `None`; `outside_only: false` keeps today's results (`pill_sits_under_the_area_or_at_the_bottom_centre` unchanged).
  - `gnome_record_binding_runs_record_arg` (pure, `linux_rules`): the command string contains `--record` and the D-Bus fallback, as the screenshot one does.
  - `file_clipboard_targets` (pure): for `/tmp/a b.webm` the uri-list is `file:///tmp/a%20b.webm\r\n` and the gnome list `copy\nfile:///tmp/a%20b.webm`.
  - `lx_clipboard_file_is_uri_list` (`#[ignore]`): after `write_file_clipboard`, `wl-paste -l` (Wayland) or `xclip -o -t TARGETS` lists `text/uri-list`.
  - web: `recordings_group_shows_on_linux`, `linux_unsupported_shows_one_line`.
- [ ] **Step 2: Run** and expect FAIL. **Step 3: Implement.** **Step 4: Run** Windows `cargo test`, `lxcargo test`, web tests, `lxvm … --ignored lx_clipboard`: PASS.
- [ ] **Step 5: Commit** `feat(recording): linux clipboard file, tray, record shortcut, pill and settings`

### Task 8: Checklist on the VM, docs

**Files:**
- Modify: `docs/manual-checklist.md` (section 17, "Linux screen recording": section 16's steps with Linux places: the top bar tray, Files instead of Explorer, the portal dialog on the first recording, no pill on a whole screen, the Alt+Shift+2 picker visible in the video (expected), WebM without plugins-bad and MP4 with it, step 28: the AppImage)
- Create: `docs/checklist-results-2026-12-06-linux-recording.md` (date of the run)
- Modify: `README.md`, `CHANGELOG.md`, `site/index.html` (Mac, Windows and Linux)

- [ ] **Step 1: Build on the VM** (`cargo build --features tauri/custom-protocol`, CARGO_INCREMENTAL=0; free disk first if needed) and run it with `~/bin/autostartlike`. Alt+Shift+1, record an area 3 s, stop: the editor opens and plays the WebM.
- [ ] **Step 2: Run section 17 on GNOME Wayland**, driving input with VBox keyboard/mouse, `ydotool`-free scripted D-Bus calls and the MCP tools over HTTP.
- [ ] **Step 3: Switch to GNOME Xorg, then KDE Plasma** (memory: session switching) and run the steps that differ: portal dialog and restore token, clicks and rings (Xorg), tray label, clipboard paste, two displays (`--monitor-count 2`, then restore the snapshot).
- [ ] **Step 4: AppImage**: build one on the VM (`tauri build --bundles appimage`); check that the running app maps the system's `libgstreamer-1.0.so.0` (`/proc/<pid>/maps`), and that recording and editor playback work from it.
- [ ] **Step 5: Fix what fails** (each fix with its test, its own commit), re-run the step.
- [ ] **Step 6: Write the results file** in the Windows results' format; full tests green; **commit** `docs(recording): linux checklist, readme and changelog`
