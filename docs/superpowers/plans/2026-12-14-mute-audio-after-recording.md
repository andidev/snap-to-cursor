# Mute mic or computer audio after recording Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** In the video editor, mute the mic or computer audio for the whole take; the export, the clipboard and the agent's answer leave a muted source out.

**Architecture:** A take that records both sources also writes each source alone beside the take (`mic.<ext>`, `computer.<ext>`, "sidecars"); the take itself is unchanged. The take's record gains `muted`. The export picks its sound from `muted`: the take's own (nothing muted), one sidecar (one muted), or none. On Windows and Linux the shared `Mixer` hands out each source beside the mix; on macOS the stream's `Audio` / `Microphone` sample buffers are written per segment and joined like the video. The editor plays the two sidecars through Web Audio, one gain each, and draws both lanes from the decoded sidecars.

**Tech Stack:** Rust (Tauri 2; AVFoundation/ScreenCaptureKit via objc2 on macOS, Media Foundation on Windows, GStreamer on Linux), React + TypeScript + Vitest in `apps/settings`. Commands per the dev-environment memory: prefix cargo with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`, run pnpm as `npx -y pnpm@12.29.0`, bound long runs with `perl -e 'alarm 900; exec @ARGV' …`.

**Spec:** `docs/superpowers/specs/2026-12-14-mute-audio-after-recording-design.md`

## Global Constraints

- Per source, whole take, mute only: no time ranges, no volume.
- **Nothing muted → exactly today's export path** (macOS passthrough unchanged; Windows/Linux re-encode unchanged).
- The delivered video has at most **one** sound track.
- Sidecars only for a take started with **both** sources (`Audio::Both`). Any other take, or a take whose sidecars are missing, has no mute buttons and looks as today.
- Sidecars follow the take clock: paused time left out; a source muted or lost during the take is silence in its sidecar.
- A sidecar is written beside as `<name>.part` and renamed when complete; a failed one is absent, never half-written. A failed sidecar never fails the take.
- macOS sidecars: AAC `.m4a`, same rate/channels as the take's audio, so export is a remux. Windows: AAC `.m4a`. Linux: Opus in audio-only `.webm`.
- Once a source is muted, the agent's answer names **no** untrimmed take path; its `audio:` text says what was muted. The clipboard path is unchanged.
- Lanes reuse existing strings: `rec-mic`, `picker-computer-audio`, `rec-mute`, `rec-unmute`, `rec-mute-computer-audio`, `rec-unmute-computer-audio`. Any new string goes into all eight `locales/*/settings.ftl`.
- Mutes are saved in the take's record and survive reopening (failed export, Redo).

## Review Focus

- **Mic unplugged mid-take** (`MicLost`) with both sources: the mic sidecar is silent from there on but as long as the take; muting computer audio still exports in sync. Tests in Tasks 2 and 5.
- **Pause, resume and in-take mutes before stop**: sidecars stay aligned with the video (no drift, no gaps shifted). Tests in Tasks 2 and 5, checked end to end in Task 9.
- **A sidecar that failed to write** (encoder error, disk full): the take records and exports as today, no mute buttons, `set_muted` refused. Tests in Tasks 1 and 6.
- **Trim plus one muted**: the sidecar is trimmed to the same range as the video. Tests in Tasks 3, 4, 5.
- **Reopen after a failed export**: the lanes come back with the same mutes, and Done exports with them. Test in Task 6.

---

### Task 1: The take's mutes, sidecar lookup and export choice

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/sidecar.rs`
- Modify: `apps/desktop/src-tauri/src/recording/model.rs`, `apps/desktop/src-tauri/src/recording/mod.rs`, `apps/desktop/src-tauri/src/recording/recorder.rs`, `apps/desktop/src-tauri/src/recording/session.rs`, `apps/desktop/src-tauri/src/recording/macos.rs`, `windows.rs`, `linux.rs` (signature only)

**Interfaces:**
- Produces:
  - `model::Muted { pub mic: bool, pub computer: bool }` (`Default`, serde; `Media.muted: Muted` with `#[serde(default, skip_serializing_if = "Muted::is_none")]`), `Muted::is_none(&self) -> bool`.
  - `sidecar::Track { Mic, Computer }`; `sidecar::stem(Track) -> &'static str` (`"mic"`, `"computer"`); `sidecar::path(dir: &Path, t: Track) -> Option<PathBuf>` (first existing of `<stem>.m4a`, `<stem>.webm`); `sidecar::both(dir: &Path) -> bool`.
  - `sidecar::ExportAudio { Take, Only(PathBuf), Silent }`; `sidecar::export_audio(dir: &Path, muted: Muted) -> anyhow::Result<ExportAudio>` — none → `Take`; both → `Silent`; one → `Only(other)`, error if that sidecar is missing.
  - `Recorder::export_mp4(&self, take: &Path, trim: Trim, audio: &ExportAudio, out: &Path, progress: &dyn Fn(u8))` (new `audio` parameter, every impl and fake).
  - `Session::set_muted(&self, m: Muted) -> anyhow::Result<Muted>`: only while editing, only when `sidecar::both(take dir)`; stored in `Media.muted`.

- [ ] **Step 1: Write failing tests** in `sidecar.rs` and `session.rs` tests:
  - `export_audio_picks_by_mutes`: dir with `mic.m4a` + `computer.m4a`; `{false,false}` → `Take`; `{true,false}` → `Only(dir/computer.m4a)`; `{false,true}` → `Only(dir/mic.m4a)`; `{true,true}` → `Silent`.
  - `export_audio_errors_without_the_kept_sidecar`: only `mic.m4a`; `{false,true}` ok, `{true,false}` is `Err`.
  - `path_finds_webm_too`: `computer.webm` → `Some`.
  - `media_without_muted_reads_as_none`: a `record.json` media JSON without `muted` deserializes to `Muted::default()`, and serializing it again has no `muted` key.
  - `set_muted_needs_both_sidecars`: editing a take without sidecars → `Err`; with both → `Ok`, and `done(Format::Mp4)` passes `Only(…/computer.m4a)` to the fake recorder's `export_mp4` (record the argument in `FakeRecorder`).
  - `set_muted_is_refused_when_not_editing`.
- [ ] **Step 2: Run** `export PATH=…; perl -e 'alarm 900; exec @ARGV' cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml sidecar set_muted media_without_muted` — Expected: FAIL (module/fields missing).
- [ ] **Step 3: Implement** the Produces list. `run_export` (`session.rs` ~1362) computes `sidecar::export_audio(dir, media.muted)?` and passes it on. Platform impls accept `audio` and, for now, `ensure!(matches!(audio, ExportAudio::Take), "muting isn't supported here yet")` — Tasks 3–5 replace that.
- [ ] **Step 4: Run** the same command, then the whole crate's tests — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): a take's mutes and the export's sound choice`.

### Task 2: The mixer hands out each source

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/capture_rules.rs`, `windows_audio.rs`, `linux_audio.rs`, `windows_writer.rs` (`MixSource`), `linux.rs` (its audio pull)

**Interfaces:**
- Produces: `capture_rules::Split { pub mix: Vec<i16>, pub mic: Vec<i16>, pub computer: Vec<i16> }`; `Mixer::take_split(&mut self, frames: usize, mic: usize) -> Split` — `mic` is that source alone, `computer` every other source summed, `mix` exactly what `take` returns today. `Mixer::take` stays (calls `take_split(..).mix`). `AudioCapture::pull` (both platforms) and `MixSource::pull` return `Split`; while paused, an empty `Split`.

- [ ] **Step 1: Write failing tests** in `capture_rules.rs`:
  - `split_mix_equals_take`: same pushes into two mixers; `take_split(n, 1).mix == take(n)`.
  - `split_keeps_sources_apart`: push 0.25 tone to source 0, 0.5 to source 1 (mic); `mic` is all 0.5, `computer` all 0.25 (as i16), lengths `2 * n`.
  - `split_silences_a_muted_source`: `set_muted(1, true)` → `mic` all 0, `computer` unchanged; `set_others_muted(1, true)` → `computer` all 0.
  - `split_short_source_zero_fills`: source 0 pushes fewer frames than asked; its tail in `computer` is 0 and lengths still `2 * n`.
- [ ] **Step 2: Run** `cargo test … split_` — Expected: FAIL.
- [ ] **Step 3: Implement** `take_split`; drain and keep-window rules exactly as `take`. Switch `AudioCapture::pull` and `MixSource::pull` to `Split`; callers in `windows_writer.rs` and `linux.rs` write `split.mix` to the take as today (sidecars come in Tasks 3–4). Update the writer tests' `FakeAudio`.
- [ ] **Step 4: Run** crate tests on macOS (`capture_rules` is shared); Windows/Linux writer tests run in CI — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): the mixer hands out the mic and computer audio apart`.

### Task 3: Windows sidecars and export

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/windows_encode.rs`, `windows_writer.rs`, `windows.rs`, `windows_tests.rs`

**Interfaces:**
- Consumes: `Split` (Task 2), `ExportAudio`, `sidecar::stem` (Task 1).
- Produces: `windows_encode::AudioFileWriter::create(path: &Path) -> anyhow::Result<Self>` (AAC, 48 kHz stereo, writes to `path.with_extension("m4a.part")`), `write(&mut self, start_ms: u64, pcm: &[i16]) -> anyhow::Result<()>`, `finish(self, end_ms: u64) -> anyhow::Result<()>` (renames to `path`). `export_range(take, trim, audio: &ExportAudio, out, progress)`.

- [ ] **Step 1: Write failing tests** in `windows_tests.rs` (`#[cfg(windows)]`):
  - `writer_writes_sidecars_for_both`: a `Writer` with `Opened { mic: true, computer: true }` and a fake split source → after finish, `mic.m4a` and `computer.m4a` exist; a take with only the mic writes neither.
  - `a_failed_sidecar_keeps_the_take`: a sidecar sink that errors on write → take finishes `Ok`, no `mic.m4a`/`computer.m4a`, no `.part` left.
  - `export_only_uses_the_sidecar`: a 2 s take whose mix is a 440 Hz tone and a `computer.m4a` of silence; `export_range(.., Only(computer.m4a))` over trim 500–1500 → output has one audio track, ~1.0 s, RMS below −50 dBFS.
  - `export_silent_has_no_audio_track`.
- [ ] **Step 2: Run** on Windows (CI or the Windows host): `cargo test … windows` — Expected: FAIL.
- [ ] **Step 3: Implement**: the writer keeps `Option<AudioFileWriter>` per source, only when both opened; each tick writes `split.mic`/`split.computer` at the same `start_ms` as the mix; a write error drops that source's sidecar (log, delete `.part`) and never breaks the take. `export_range` decodes video from the take and audio from `Take` = the take, `Only(p)` = `p` (same trim), `Silent` = no audio stream.
- [ ] **Step 4: Run** the Windows tests — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): Windows writes each source apart and exports without a muted one`.

### Task 4: Linux sidecars and export

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/linux_gst.rs`, `linux.rs`, `linux_tests.rs`

**Interfaces:**
- Consumes: as Task 3.
- Produces: `linux_gst::AudioFileWriter` with the same three methods as Task 3's (Opus, audio-only WebM, `.webm.part` → `.webm`). `export_range(take, trim, audio: &ExportAudio, out, progress)`.

- [ ] **Step 1: Write failing tests** mirroring Task 3's four, in `linux_tests.rs` / `linux.rs` `writer_tests` (sidecars named `mic.webm`, `computer.webm`).
- [ ] **Step 2: Run** on Linux (CI): `cargo test … linux` — Expected: FAIL.
- [ ] **Step 3: Implement** as Task 3, with `export_to` reading audio from the sidecar's own decode branch for `Only`, none for `Silent`.
- [ ] **Step 4: Run** — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): Linux writes each source apart and exports without a muted one`.

### Task 5: macOS sidecars and export

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/macos_stream.rs`, `macos.rs`, `macos_export.rs`, `macos_rules.rs`

**Interfaces:**
- Consumes: `ExportAudio`, `sidecar::stem` (Task 1).
- Produces:
  - `macos_stream::SegmentAudio` — per segment, one `AVAssetWriter` (AAC M4A) per source the take started with, files `mic_<n>.m4a` / `computer_<n>.m4a`; session started at the segment's first screen frame's presentation time; `finish(self) -> [Option<PathBuf>; 2]` (a writer that got no samples → `None`, its file removed).
  - `macos_rules::sidecar_join_plan(parts: &[(Option<PathBuf>, u64)]) -> Vec<JoinStep>` with `JoinStep::Insert(PathBuf, u64) | JoinStep::Empty(u64)` — one step per segment, in order, its duration from the joined video's segments.
  - `macos_export::join_sidecar(steps: &[JoinStep], out: &Path) -> anyhow::Result<()>` (composition; `Empty` inserts an empty range).
  - `macos_export::export_mp4(take, trim, audio: &ExportAudio, out, progress)`: `Take` → today's call unchanged; `Only(p)` → composition of the take's video track and `p`'s audio track over `trim`, passthrough preset; `Silent` → video track only.

- [ ] **Step 1: Write failing tests**:
  - `macos_rules`: `sidecar_join_plan_fills_missing_parts` — `[(Some(a),1000),(None,500),(Some(c),700)]` → `[Insert(a,1000), Empty(500), Insert(c,700)]`.
  - `macos_export` (macOS-only, with fixture files made by `afconvert`/AVFoundation in the test): `join_sidecar_lasts_the_take` — two 1 s parts and a 0.5 s empty → 2.5 s ± 30 ms; `export_only_takes_the_sidecar_sound` and `export_silent_has_no_audio_track` against a small fixture `.mov`.
- [ ] **Step 2: Run** `cargo test … sidecar_join export_only export_silent` — Expected: FAIL.
- [ ] **Step 3: Implement**: `stream_did_output` routes `Audio` / `Microphone` to `SegmentAudio` (only for `Audio::Both` takes; a sample before the segment's first frame is dropped). `Running::finish` finishes it. On stop, after `join_segments`, build each source's plan from the segments' durations and `join_sidecar` to `mic.m4a` / `computer.m4a` (via `.part` + rename); remove the per-segment parts. Any sidecar error: log, leave both sidecars out, the take stops `Ok`.
- [ ] **Step 4: Run** the macOS tests — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): macOS writes each source apart and exports without a muted one`.

### Task 6: The editor's backend

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs`, `serve.rs`, `apps/desktop/src-tauri/src/app.rs`

**Interfaces:**
- Consumes: `Muted`, `sidecar::path`, `Session::set_muted` (Task 1).
- Produces:
  - `EditorView.sidecars: Option<SidecarUrls>` with `SidecarUrls { mic: String, computer: String }` (both URLs, or `None`), and `EditorView.muted: Muted`.
  - Tauri command `recording_set_muted(mic: bool, computer: bool) -> Result<Muted, String>`, registered in `app.rs` beside `recording_set_trim`.
  - `serve::content_type`: `mic.webm` / `computer.webm` → `audio/webm`; `whole_ok` for every `audio/*`.

- [ ] **Step 1: Write failing tests** in `ui.rs` / `serve.rs`:
  - `editor_view_lists_both_sidecars` (both files present → `Some`, one missing → `None`).
  - `editor_view_keeps_the_mutes` — a record with `muted: {mic: true}` reopened (failed export) → `view.muted.mic`.
  - `audio_sidecars_are_served_whole` — a `rec_1/computer.webm` over `MAX_CHUNK` with no range → 200, whole body, `audio/webm`.
- [ ] **Step 2: Run** `cargo test … editor_view_ audio_sidecars` — Expected: FAIL.
- [ ] **Step 3: Implement** the Produces list.
- [ ] **Step 4: Run** — Expected: PASS.
- [ ] **Step 5: Commit** `feat(recording): the editor gets the sidecars and saves the mutes`.

### Task 7: The editor's lanes and sound

**Files:**
- Modify: `apps/settings/src/recording/sound.ts`, `apps/settings/src/recording/VideoEditor.tsx`
- Test: `apps/settings/test/sound.test.tsx`, `apps/settings/test/VideoEditor.test.tsx`

**Interfaces:**
- Consumes: `init.sidecars`, `init.muted`, `recording_set_muted` (Task 6).
- Produces:
  - `levelsOf(buffer: AudioBuffer, slotMs = 50): number[]` — per slot, the peak over channels in dBFS mapped −60…−6 dB → 0…255 (as Rust's `wave_level_of_db`).
  - `useSidecarSound(video, urls: {mic: string; computer: string} | null, muted: {mic: boolean; computer: boolean}): { ready: boolean; levels: { mic: number[]; computer: number[] } | null }` — fetches and decodes both, plays both from the video's time through one `GainNode` each (as `useSeparateSound` does with one), gain 0 for a muted source, applied at once while playing.

- [ ] **Step 1: Write failing tests**:
  - `sound.test.tsx`: `levelsOf` on a buffer of −6 dBFS then silence → `[255, …, 0, …]`; `useSidecarSound` starts two sources at the video's time and sets the computer gain to 0 when `muted.computer` flips while playing; it stays on `useSeparateSound` when `urls` is null; a sidecar that fails to fetch or decode → `ready: false`, the editor falls back to today's sound and the mute buttons still save.
  - `VideoEditor.test.tsx`: with `sidecars` → two lanes labelled with `rec-mic` and `picker-computer-audio`, each with its mute button (`rec-mute` / `rec-mute-computer-audio` labels); clicking the computer one calls `invoke("recording_set_muted", {mic: false, computer: true})` and the lane gets `data-muted="true"`; without `sidecars` → today's single mic lane, no mute buttons; `muted` from `init` shows on open.
- [ ] **Step 2: Run** `npx -y pnpm@12.29.0 --filter settings test -- sound VideoEditor` — Expected: FAIL.
- [ ] **Step 3: Implement**: `trackH` counts two `WAVE_H` lanes (plus gaps) when there are sidecars; each lane is the existing `Wave` with a `muted` prop that greys it (`opacity` of the disabled token) and a mute button at its left, with the pill's mic / speaker glyphs struck through when muted. The mute is optimistic: flip locally, `invoke`, revert on error.
- [ ] **Step 4: Run** — Expected: PASS, and the whole settings suite.
- [ ] **Step 5: Commit** `feat(editor): mic and computer audio lanes with their own mute`.

### Task 8: What the agent is told

**Files:**
- Modify: `apps/desktop/src-tauri/src/mcp_server.rs`

**Interfaces:**
- Consumes: `Media.muted` (Task 1).

- [ ] **Step 1: Write failing tests** in `mcp_server.rs` tests:
  - `muted_take_has_no_untrimmed_path` — media `Both`, `muted.computer` → the answer has no `"Untrimmed take:"` and its audio reads `microphone; computer audio muted after recording`.
  - `both_muted_reads_no_sound` → `audio: none (microphone and computer audio muted after recording)`.
  - `unmuted_take_answer_is_unchanged` — the existing expected text, byte for byte.
- [ ] **Step 2: Run** `cargo test … mcp_server::tests::muted` — Expected: FAIL.
- [ ] **Step 3: Implement**: `kept_audio_text` applies `muted` after the mic-lost rule; the summary at ~603 drops the `Untrimmed take: {}.` sentence when `!m.muted.is_none()`.
- [ ] **Step 4: Run** the crate's tests — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): a muted take's answer leaves the untrimmed take out`.

### Task 9: End to end, per platform

**Files:** none (verification); a short results file `docs/checklist-results-2026-12-XX-mute-after-recording.md`.

- [ ] **Step 1: macOS** — dev build, a take with mic + computer audio (`afplay` a tone for computer audio; the owner speaks for the mic, `say` isn't heard), with one pause and one in-take mute. Check `mic.m4a`, `computer.m4a` exist and last as long as `take.mov` ± 50 ms (`afinfo`).
- [ ] **Step 2:** In the editor, mute computer audio, trim, Done. Check the MP4 has one audio track (`AVURLAsset` tracks script from this session's scratchpad), no tone, the voice in sync; check the clipboard file is that MP4; ask `get_latest_capture` and check no `Untrimmed take` and the muted text.
- [ ] **Step 3:** Mute both, Done → no audio track. Unmute all, Done → the export is the same as before this change (same track count and duration).
- [ ] **Step 4: Windows and Linux** — the same three checks on the Windows host and in the Linux VM/CI e2e, or listed for the owner when not reachable.
- [ ] **Step 5: Commit** the results file.
