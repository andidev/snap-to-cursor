# Turn On Sound Mid-Take Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** During a take, the pill shows the Mic and Speaker buttons for a source that's off, and pressing one turns that source on from that moment, on macOS, Windows and Linux.

**Architecture:** The session asks the recorder to open a source mid-take (`Recorder::add_mic` / `add_computer_audio`), records when each source first came on in `Media`, and reports every source the take has had. Windows and Linux always run the audio capture and always give the take its audio track, opening a source onto the running mixer when it is turned on (approach A); macOS turns a source on by starting a new segment, as unmute does. The pill renders off sources crossed out, shows a 4 s start hint, and shows the session's failure notes in its tip slot.

**Tech Stack:** Rust (Tauri 2 app, `apps/desktop/src-tauri`), ScreenCaptureKit (macOS), WASAPI + Media Foundation (Windows), GStreamer + PipeWire/Pulse (Linux), React + Vitest (`apps/settings`), Fluent (`locales/`).

**Spec:** `docs/superpowers/specs/2026-12-15-turn-on-sound-mid-take-design.md`

**Base:** a new branch from `main` after #132 (`fix/macos-window-computer-audio`) is merged. Every path below is as on `main` @ ac245bc + 6b0174f.

**Commands:** Rust unit tests: `cargo test -p snaptocursor --lib <filter>` (from `apps/desktop/src-tauri`, or with `--manifest-path apps/desktop/src-tauri/Cargo.toml`). Real-take tests are `#[ignore]`: macOS `-- --ignored mac_`, Windows `-- --ignored win_`, Linux on the test VM `lxvm cargo test -- --ignored lx_`. Front end: `pnpm --filter @snaptocursor/settings test`; locale completeness: `pnpm -r --if-present test`.

## Global Constraints

- Off means nothing is captured: no mic stream or loopback is opened for a source that's off.
- A take that never changes sources records and exports exactly as today, except that Windows/Linux takes now always carry an audio track (silent when no source was on).
- No slower stop; exports keep one audio track (#131).
- A failed turn-on never stops or spoils the take: the source stays off, the take goes on.
- The pill never changes the saved settings; the next take starts as the settings say. Restart is not a next take: a source turned on during the take stays on in the take Restart starts.
- The mic turned on is the one the settings would use: `mic_device`, else `last_mic_device`, else `"default"`.
- `TakeInfo.audio` / `Media.audio` = every source that was on at any point in the take.
- Start hint: about 4 s, once per take, a hover tip replaces it at once. Failure tips: a few seconds (this plan: 4 s).
- New strings go in every `locales/<lang>/settings.ftl` (en, de, es, fr, ja, pt-BR, sv, zh-Hans), translated per `docs/translating.md` (keep `{ $platform }` selects and keys).
- Commit message bodies end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Builder's calls decided here

- **macOS sidecars:** every segment with any sound writes each source apart (`SegmentAudio`); at stop they're kept when the take has had both sources, else removed. ("Only once a second source is possible" is always true now, since both buttons always show.)
- **Windows/Linux sidecars:** both sidecars are opened with the take's audio track at the start and dropped unfinished at stop unless both sources were on at some point. (Opening the second one late would leave the first source's earlier sound out of its own sidecar, which the mix alone can't give back.)
- **Windows capture thread commands:** an `mpsc` channel of `AudioCmd` that the capture thread drains on every 10 ms poll; each command carries the reply `Sender`, which the capture thread answers directly, so the writer thread never waits on a device opening.
- **Tip slot order:** hover tip > audio note (failure/denied) > start hint > Esc note. The start hint takes the Esc note's place in a take that starts with a source off.

## Known gaps (accepted)

- On Windows/Linux, the clipboard copy made at stop is the raw take, which now carries a silent audio track for a take with no sound (the spec's anti-goal allows the silent track; the exported file leaves it out).
- macOS: a source turned on while paused whose resume then fails has no event to tell the session; the resume error is what surfaces.

## Review Focus

1. A mic lost, turned on again, then lost again: the second loss is reported (`MicLost`) and the pill shows it off again, with `mic_stopped_ms` the second loss (Tasks 1, 3, 4).
2. Pressing Mic again (or the hotkey) while the macOS permission prompt is up asks once, not twice, and turns the mic on once (Task 2).
3. A source turned on while paused and the take stopped without resuming: the take still stops and exports, and the MCP text doesn't claim sound that isn't in the kept range (Tasks 1, 7).
4. Restart after a mid-take turn-on when the device is gone now: the restarted take records without it and the start hint names the mic (Task 2).
5. The new tips in German (the longest) fit the 320 pt pill window's tip room without cutting off (Task 8, German pass).

---

### Task 1: Session turns an off source on (any platform; run in WSL/Linux)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/model.rs`
- Modify: `apps/desktop/src-tauri/src/recording/recorder.rs`
- Modify: `apps/desktop/src-tauri/src/recording/settings.rs`
- Modify: `apps/desktop/src-tauri/src/recording/session.rs` (incl. `FakeRecorder` and tests)
- Modify: every `Media { .. }` literal: `session.rs` (~1893), `store.rs` (263, 799), `mcp_server.rs` tests (918), `model.rs` tests (147)

**Interfaces:**
- Produces (model.rs):
  - `Media.mic_started_ms: Option<u64>` and `Media.computer_started_ms: Option<u64>`, `#[serde(default, skip_serializing_if = "Option::is_none")]`, beside `mic_stopped_ms`. Take time the source first came on during the take; `None` = from the start (or never: `audio` says which). Old records read as from the start.
  - `impl Audio { pub fn of(mic: bool, computer: bool) -> Audio; pub fn has_mic(self) -> bool; pub fn has_computer(self) -> bool; pub fn without_computer(self) -> Audio }`
- Produces (recorder.rs):
  - `#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)] pub struct Opened { pub mic: bool, pub computer: bool }`
  - `trait Recorder`: `fn add_mic(&self, device: &str) -> anyhow::Result<()>` (default bails "turning the mic on during a recording isn't supported here"); `fn add_computer_audio(&self) -> anyhow::Result<()>` (default bails likewise); `fn opened(&self) -> Option<Opened> { None }` — which sources asked for at start opened, read right after `start`; `None` = all of them.
- Produces (settings.rs): `impl RecordingConfig { pub fn mic_for_take(&self) -> String }` (`mic_device`, else `last_mic_device`, else `"default"`; `toggle_mic` uses it).
- Produces (session.rs):
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all = "snake_case")] pub enum Pressed { On, Muted, Unmuted, Opening, Asking }` (`Opening`: a turn-on of that source is already under way, the press does nothing; `Asking` is used in Task 2)
  - `pub fn toggle_mic(&self) -> anyhow::Result<Pressed>` and `pub fn toggle_computer_audio(&self) -> anyhow::Result<Pressed>`, replacing `toggle_mic_mute` / `toggle_computer_audio_mute`. Callers in `ui.rs`: `recording_toggle_mic_mute` / `recording_toggle_computer_audio_mute` keep their names and return `Result<Pressed, String>`; `Key::Mic` calls `toggle_mic`.

- [ ] **Step 1: Write the failing model and settings tests**

```rust
// model.rs muted_tests
#[test] fn media_without_started_times_reads_as_from_the_start() {
    let json = serde_json::to_value(media()).unwrap();
    assert!(json.get("mic_started_ms").is_none() && json.get("computer_started_ms").is_none());
    let mut m = media(); m.mic_started_ms = Some(2_000);
    let back: Media = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
    assert_eq!(back.mic_started_ms, Some(2_000));
}
#[test] fn audio_of_names_both_sources() {
    assert_eq!(Audio::of(true, true), Audio::Both); assert_eq!(Audio::of(false, true), Audio::Computer);
    assert!(Audio::Both.has_mic() && !Audio::Computer.has_mic());
    assert_eq!(Audio::Both.without_computer(), Audio::Mic);
}
// settings.rs
#[test] fn mic_for_take_follows_the_settings() {
    // (None, None) -> "default"; (None, Some("AirPods")) -> "AirPods"; (Some("usb-1"), Some("AirPods")) -> "usb-1"
}
```

- [ ] **Step 2: Write the failing session tests**

`FakeRecorder` gains `added_mic: Mutex<Vec<String>>`, `added_computer: AtomicUsize`, `fail_add: Mutex<Option<String>>`, `opened: Mutex<Option<Opened>>`; its `stop` reports `Audio::of(opts.mic_device.is_some() || !added_mic.is_empty(), opts.computer_audio || added_computer > 0)`.

```rust
#[test] fn an_off_mic_turns_on_then_mutes_and_unmutes() {
    // settings: mic_device None, last_mic_device Some("usb-1"); start
    assert_eq!(r.s.recording_mic(), Some(false));
    r.clock.advance(2_000);
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::On);
    assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["usb-1".to_string()]);
    assert_eq!(r.s.recording_mic(), Some(true));
    assert_eq!(r.s.metered_mic().as_deref(), Some("usb-1"));
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Muted);
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Unmuted);
    assert_eq!(*r.rec.muted.lock().unwrap(), vec![true, false]);
    let init = r.s.stop().unwrap().editing();
    assert!(init.mic);
    let m = record(&dir).media.unwrap();
    assert_eq!((m.audio, m.mic_started_ms), (Audio::Mic, Some(2_000)));
    assert_eq!(r.settings.get().mic_device, None); // the settings are untouched
}
#[test] fn an_off_computer_audio_turns_on_beside_the_mic() {
    // mic_device Some("usb-1"), computer off; advance 4_000; toggle_computer_audio() == On;
    // added_computer == 1; toggle_computer_audio() == Muted; computer_muted == [true];
    // stop: audio Both, computer_started_ms Some(4_000), mic_started_ms None
}
#[test] fn a_failed_turn_on_leaves_the_source_off_and_the_take_going() {
    // fail_add Some("no such device"): toggle_mic() is_err, toggle_computer_audio() is_err;
    // recording_mic Some(false), recording_computer_audio Some(false), phase Recording;
    // stop: audio None, both started_ms None
}
#[test] fn a_lost_mic_turns_on_again_and_is_lost_again() {
    // mic "default" on; advance 1_000; MicLost; advance 1_000; toggle_mic() == On;
    // added_mic == ["default"]; recording_mic Some(true); advance 1_000; MicLost;
    // dropped_mic == 2; stop: mic_started_ms None, mic_stopped_ms Some(3_000)
}
#[test] fn the_session_is_not_held_while_a_source_opens() {
    // FakeRecorder gains `add_gate: Mutex<Option<mpsc::Receiver<()>>>`: add_mic / add_computer_audio
    // block on it when set. Set it; toggle_mic() on a thread; while it waits:
    assert_eq!(r.s.recording_mic(), Some(false));      // state reads don't wait on the device
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Opening); // a second press does nothing
    // release the gate: the first call returns Ok(On); added_mic has one entry
}
#[test] fn a_take_that_ended_while_a_source_opened_is_left_alone() {
    // gate as above; toggle_mic() on a thread; discard the take; release: the call returns Err,
    // nothing is written to a take (no panic, no media change)
}
#[test] fn turning_on_while_paused_counts_from_the_pause() {
    // advance 3_000; pause; advance 5_000; toggle_computer_audio() == On; resume; stop:
    // computer_started_ms Some(3_000)
}
#[test] fn what_did_not_open_at_start_is_off() {
    // settings mic "usb-1" + computer on; fake opened Some(Opened { mic: false, computer: false })
    assert_eq!(r.s.recording_mic(), Some(false));
    assert_eq!(r.s.recording_computer_audio(), Some(false));
    // stop: mic_stopped_ms None; turning on works as for an off source (added_mic == ["usb-1"])
}
```

Update the existing tests that pinned the old refusal: `the_mic_mutes_and_unmutes_while_recording_and_the_meter_follows` (after `MicLost`, `toggle_mic()` turns it on: `Ok(Pressed::On)`), `computer_audio_mutes_and_unmutes_while_recording` (the plain take turns computer audio on instead of refusing), `a_take_without_the_mic_has_nothing_to_mute` (rename `a_take_without_the_mic_turns_it_on`), and every `toggle_mic_mute` / `toggle_computer_audio_mute` call.

- [ ] **Step 3: Run the tests to see them fail**

Run: `cargo test -p snaptocursor --lib recording::`
Expected: FAIL to compile (`Pressed`, `toggle_mic`, `Opened`, `mic_started_ms`, `Audio::of` not defined).

- [ ] **Step 4: Implement model, recorder trait and settings helper** as in Interfaces. Replace the three recorders' `audio_of` only in their own tasks; nothing outside `model.rs`, `recorder.rs`, `settings.rs`, the `Media` literals and `session.rs` changes here.

- [ ] **Step 5: Implement the session turn-on**

- `Take` doc for `mic` / `computer_audio` becomes "on now (on, allowed, opened, not lost)"; `Take` gains `had_mic: bool` / `had_computer: bool` (the take has had the source), set to the start values. `start_take`, after `recorder.start` succeeds: `mic &= opened.mic`, `computer_audio &= opened.computer` where `opened = recorder.opened()` (`None` = as asked).
- `toggle_mic`: live check as today; if `t.mic` → mute/unmute as `toggle_mic_mute` did (`Muted` / `Unmuted`); else (Task 1: permission `Allowed`) `recorder.add_mic(&cfg.mic_for_take())?`, then `mic = true`, `mic_device = Some(device)`, `mic_muted = false`, `media.mic_stopped_ms = None`; when `!had_mic`, `media.mic_started_ms = Some(elapsed)`; then `had_mic = true`. Returns `On`.
- `toggle_computer_audio`: the same with `add_computer_audio()` and `computer_started_ms`.
- **The session lock is not held while a source opens** (Windows can take up to `ADD_TIMEOUT` = 7 s; the pill's state, the meter and the ticker must keep going). `Take` gains `mic_opening: bool` / `computer_opening: bool`. A turn-on: under the lock, check live and not already opening (else `Ok(Opening)`), set `*_opening`, note the take (the session's take generation, as `tick_gen` uses) and the elapsed time; drop the lock; call `recorder.add_*`; re-lock; clear `*_opening`; if the same take is still live, apply the result (on `Ok`, the fields above, `*_started_ms` = the elapsed time noted at the press). If the take ended meanwhile, return `Err("The recording ended")` and touch nothing. Mute/unmute stays under the lock, as today. Task 2's permission path uses the same helper.

- [ ] **Step 6: Run the tests to see them pass**

Run: `cargo test -p snaptocursor --lib recording::`
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add apps/desktop/src-tauri/src/recording/{model,recorder,settings,session,ui}.rs apps/desktop/src-tauri/src/store.rs apps/desktop/src-tauri/src/mcp_server.rs
git commit -m "recording: the session turns an off mic or computer audio on mid-take"
```

---

### Task 2: Permission, notes, Restart, silent export and the pill's state (any platform; WSL/Linux)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/session.rs`
- Modify: `apps/desktop/src-tauri/src/recording/sidecar.rs`
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs`

**Interfaces:**
- Consumes: Task 1's `Pressed`, `toggle_mic`, `toggle_computer_audio`, `Opened`, `Media.*_started_ms`, `RecordingConfig::mic_for_take`.
- Produces (session.rs):
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all = "snake_case")] pub enum AudioNote { MicFailed, ComputerFailed, MicDenied }`
  - `pub const AUDIO_NOTE_MS: u64 = 4_000;` and `pub fn audio_note(&self) -> Option<AudioNote>` (the take's latest note while younger than `AUDIO_NOTE_MS` by the session clock; `None` with no take live).
  - `struct StartAudio { mic_device: Option<String>, computer_audio: bool }`; `fn start_take(&self, st: &mut State, source: Source, carry: Option<StartAudio>)`.
- Produces (sidecar.rs): `pub fn export_audio(dir: &Path, audio: Audio, muted: Muted) -> anyhow::Result<ExportAudio>` — `Audio::None` → `Silent`; otherwise as today with `muted`.
- Produces (ui.rs): `StatePayload.audio_note: Option<AudioNote>` (from `session.audio_note()`); `recording_toggle_mic_mute` / `recording_toggle_computer_audio_mute` (Task 1's) now emit the state on failure too, so the note shows at once.

- [ ] **Step 1: Write the failing tests**

`FakeRecorder` gains `requested: AtomicUsize` (counted by `request_mic`).

```rust
#[test] fn an_unasked_mic_asks_and_turns_on_once_allowed() {
    // mic off, permission NotAsked; start
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Asking);
    assert_eq!(r.s.toggle_mic().unwrap(), Pressed::Asking); // a second press asks once
    assert_eq!(r.rec.requested.load(Ordering::SeqCst), 1);
    r.s.tick(); assert_eq!(r.s.recording_mic(), Some(false));
    *r.rec.mic.lock().unwrap() = Some(Permission::Allowed);
    r.s.tick();
    assert_eq!(r.s.recording_mic(), Some(true));
    assert_eq!(*r.rec.added_mic.lock().unwrap(), vec!["default".to_string()]);
}
#[test] fn a_denied_answer_leaves_the_mic_off_with_its_note() {
    // NotAsked → Asking; set Denied; tick: recording_mic Some(false), audio_note Some(MicDenied);
    // advance AUDIO_NOTE_MS: audio_note None
}
#[test] fn a_denied_mic_says_so_and_asks_nothing() {
    // Denied: toggle_mic() is_err; audio_note Some(MicDenied); requested 0; added_mic empty
}
#[test] fn a_failed_turn_on_shows_its_note_for_four_seconds() {
    // fail_add: toggle_mic() is_err → Some(MicFailed); advance 3_999 → Some; advance 1 → None;
    // toggle_computer_audio() is_err → Some(ComputerFailed); stop → audio_note None
}
#[test] fn restart_keeps_a_source_turned_on_mid_take() {
    // settings: mic None (last "usb-1"), computer off; start; toggle_mic; toggle_computer_audio;
    // restart() under 10 s → Ask::None
    let opts = r.rec.opts.lock().unwrap().clone().unwrap();
    assert_eq!((opts.mic_device.as_deref(), opts.computer_audio), (Some("usb-1"), true));
    // stop; ready + record: opts.mic_device None, computer_audio false (a next take follows the settings)
}
#[test] fn restart_without_the_device_any_more_records_without_it() {
    // as above, then before the restart set fake opened Some(Opened { mic: false, computer: true }):
    // after restart recording_mic Some(false), recording_computer_audio Some(true)
}
#[test] fn a_take_without_sound_exports_silent() {
    // a take with no source on: done(Format::Mp4), wait_export:
    assert_eq!(*r.rec.exported_audio.lock().unwrap(), Some(ExportAudio::Silent));
}
// sidecar.rs
#[test] fn export_audio_of_a_take_without_sound_is_silent() {
    // export_audio(p, Audio::None, m(false, false)) == Silent; Audio::Both with no mutes == Take
}
// ui.rs: add "audio_note" to the StatePayload literal and the serialized-keys test (~4088/4116)
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p snaptocursor --lib recording::`
Expected: FAIL (`AudioNote`, `audio_note`, `requested`, `export_audio` arity).

- [ ] **Step 3: Implement**

- `Take` gains `mic_asking: bool` and `note: Option<(AudioNote, u64)>` (clock ms).
- `toggle_mic` on an off mic, by `recorder.mic_permission()`: `Allowed` → turn on (Task 1); `NotAsked` → `request_mic()` once (`mic_asking = true`), `Ok(Asking)`; while asking, `Ok(Asking)`; `Denied` → note `MicDenied`, `Err("Microphone access is off")`. A failed `add_mic` / `add_computer_audio` sets `MicFailed` / `ComputerFailed` and returns the error.
- `tick_gen`: while `mic_asking`, `Allowed` → turn on as a press would (failure → `MicFailed`), `Denied` → `MicDenied`; either clears `mic_asking`. The app's ticker runs every second, paused too.
- `apply(ConfirmRestart)`: `carry = StartAudio { mic_device: cfg.mic_device.or(take's mic_device if mic_started_ms is Some), computer_audio: cfg.computer_audio || computer_started_ms.is_some() }`; every other caller passes `None` (settings). The permission filter in `start_take` applies to a carried mic too. Back (`ConfirmBack`) follows the settings.
- `run_export` calls `sidecar::export_audio(dir, media.audio, media.muted)`.
- ui.rs: the commands and `Key::Mic` call `toggle_mic` / `toggle_computer_audio`, kick the meter, and emit the state (and refresh the tray for the key) whether it worked or not.

- [ ] **Step 4: Run them to see them pass**

Run: `cargo test -p snaptocursor --lib`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/recording/{session,sidecar,ui}.rs
git commit -m "recording: ask for the mic mid-take, say why a source stayed off, keep it on through Restart"
```

---

### Task 3: Linux recorder opens a source mid-take (Linux: unit tests in WSL, `lx_` on the test VM)

**Files:**
- Create: `apps/desktop/src-tauri/src/recording/test_tone.rs` (`#[cfg(test)]`, registered in `recording/mod.rs`)
- Modify: `apps/desktop/src-tauri/src/recording/linux_audio.rs`
- Modify: `apps/desktop/src-tauri/src/recording/linux.rs`
- Test: `apps/desktop/src-tauri/src/recording/linux_tests.rs`, `linux.rs` tests, `linux_audio.rs` tests

**Interfaces:**
- Consumes: `recorder::Opened` (replaces `linux.rs`'s own `Opened`), `Audio::of` (replaces `audio_of`), `Recorder::{add_mic, add_computer_audio, opened}`.
- Produces (test_tone.rs): `pub(crate) fn tone_wav(path: &Path, secs: u32)` (48 kHz stereo 16-bit, 440 Hz at −12 dBFS); `pub(crate) fn rms_by_second(pcm: &[i16], rate: u32, channels: u16) -> Vec<f32>` (0.0–1.0). Task 4 uses both.
- Produces (linux_audio.rs `AudioCapture`): `start(mic, computer)` fails only when GStreamer can't start (a source that can't open is logged and left closed); `pub fn add_mic(&mut self, id: &str) -> anyhow::Result<()>` (resolves `id` with `mic_source`, opens onto the mixer at `MIC`, clears `mic_lost` and the mic's mute); `pub fn add_computer(&mut self) -> anyhow::Result<()>` (`Computer::start(&self.mixer)`); `pub fn opened(&self) -> Opened` (each source opened at any point).
- Produces (linux.rs): `MixSource` gains `add_mic(&mut self, id: &str) -> anyhow::Result<()>`, `add_computer(&mut self) -> anyhow::Result<()>`, `opened(&self) -> Opened`; `WriterMsg::AddMic(String, Sender<anyhow::Result<()>>)`, `WriterMsg::AddComputer(Sender<anyhow::Result<()>>)`; `Written.opened: Opened`; `const ADD_TIMEOUT: Duration = Duration::from_secs(5)`.

- [ ] **Step 1: Write the failing writer tests** (fake `MixSource` in `linux.rs` tests: records adds, can fail one, `opened` from what it was given and added)

```rust
#[test] fn a_take_with_no_source_still_has_its_audio_track() {
    // writer_with(Some(fake), Opened::default(), ..): finish → the FakeTake was made with audio = true;
    // written.audio == true; written.opened == Opened::default(); no sidecar files left
}
#[test] fn writer_turns_a_source_on_mid_take() {
    // w.add_mic("vmic") is_ok, w.add_computer() is_ok; finish → written.opened == Opened { mic: true, computer: true };
    // both sidecars kept, each lasting as the take
}
#[test] fn sidecars_are_kept_only_when_both_sources_were_on() {
    // only add_mic: no sidecar files after finish, no `.part` left
}
#[test] fn a_failed_turn_on_answers_with_the_error_and_sends_no_mic_lost() {
    // fake add_mic fails: w.add_mic(..) is_err; tick; no RecorderEvent::MicLost on the channel
}
#[test] fn a_mic_turned_on_again_is_reported_lost_again() {
    // fake mic_lost → tick → MicLost; w.drop_mic(); w.add_mic(..) ok; fake mic_lost again → tick → a second MicLost
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p snaptocursor --lib recording::linux`
Expected: FAIL to compile (`add_mic`, `Written.opened`).

- [ ] **Step 3: Implement**

- `open_audio` returns `Some(AudioCapture)` whenever it starts, with `a.opened()`; the retry without computer audio goes (a source that fails no longer fails the start). `Writer::ensure` makes the take with its audio track and opens both sidecars whenever `audio` is `Some`; `finish` finishes them only when `audio.opened()` has both, else drops them unfinished.
- `Writer::add_mic(&mut self, id: &str) -> anyhow::Result<()>` / `add_computer`: `Err("this take has no audio track")` without `audio`; on `Ok` for the mic, `mic_reported = false`. The spawn loop answers `AddMic` / `AddComputer` on their `Sender`.
- `LinuxRecorder`: `add_mic` pushes `AddMic(device, tx)` and waits `rx.recv_timeout(ADD_TIMEOUT)` (a timeout or a closed writer is an error); `add_computer_audio` likewise; `opened()` → the `Opened` from `spawn_writer`. The `MicLost` sent at start for a mic that didn't open goes (the session reads `opened()`). `TakeInfo.audio` = `Audio::of(written.opened)` when `written.audio`, else `None`; `Active.audio` goes.

- [ ] **Step 4: Run them to see them pass**

Run: `cargo test -p snaptocursor --lib recording::`
Expected: PASS.

- [ ] **Step 5: Write the real-take tests** (`linux_audio.rs`, `linux_tests.rs`, `#[ignore]`, VM's VirtualMic)

```rust
fn lx_mic_opens_after_the_start()          // start(None, false); add_mic(vmic) ok; after 500 ms captured().1 > 0; opened().mic
fn lx_missing_mic_turned_on_is_an_error()  // add_mic("no such source") is_err; opened().mic == false
fn lx_sources_turned_on_mid_take_are_in_the_take() {
    // paplay a 9 s tone_wav; start main_display() with no sound; 2 s add_mic(vmic); 4 s add_computer_audio(); stop at 7 s
    // no events but Bounds; info.audio == Both; has_audio_stream(take)
    // rms_by_second of the take's decoded sound: seconds 0 and 1 < 0.001, seconds 5 and 6 > 0.01
    // both sidecars, each sound_ms within 100 of info.duration_ms; the export (ExportAudio::Take) has one audio stream
}
fn lx_take_without_sound_exports_silent() {
    // no source on: info.audio == None, has_audio_stream(take) (approach A);
    // export with ExportAudio::Silent: !has_audio_stream(out); no sidecar files
}
```

Decode the take's sound for `rms_by_second` with `filesrc ! decodebin ! audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate=48000,channels=2 ! appsink`. Update `lx_records_the_mic` / `lx_both_sources_write_sidecars` only where they pinned the old start-up `MicLost`.

- [ ] **Step 6: Run them on the VM**

Run: `lxvm cargo test -- --ignored lx_`
Expected: PASS (all `lx_`, old and new).

- [ ] **Step 7: Commit**

```bash
git add apps/desktop/src-tauri/src/recording/{mod,test_tone,linux,linux_audio,linux_tests}.rs
git commit -m "recording(linux): every take has its audio track; a source opens onto the mix mid-take"
```

---

### Task 4: Windows recorder opens a source mid-take (Windows)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/windows_audio.rs`
- Modify: `apps/desktop/src-tauri/src/recording/windows_writer.rs`
- Modify: `apps/desktop/src-tauri/src/recording/windows.rs`
- Test: `windows_writer.rs` tests, `windows_audio.rs` tests, `windows_tests.rs`

**Interfaces:**
- Consumes: `recorder::Opened` (replaces `windows_writer::Opened`), `Audio::of` (replaces `audio_of`), `test_tone::{tone_wav, rms_by_second}`.
- Produces (windows_audio.rs): `enum AudioCmd { OpenMic(String, Sender<anyhow::Result<()>>), OpenComputer(Sender<anyhow::Result<()>>) }`; `AudioCapture::start(mic, loopback)` reports which opened and fails only when the capture thread can't run (COM, the enumerator) — no output device to loop back is "computer audio didn't open", not an error; `pub fn add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>)` and `pub fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>)` (send the command, don't wait); `pub fn opened(&self) -> Opened` (any point; replaces `mic_ok`).
- Produces (windows_writer.rs): `MixSource` gains `add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>)`, `add_computer(&mut self, reply: Sender<anyhow::Result<()>>)`, `opened(&self) -> Opened`; `Writer::add_mic(&mut self, id: String, reply: Sender<anyhow::Result<()>>)` and `Writer::add_computer(&mut self, reply: Sender<anyhow::Result<()>>)`; `WriterMsg::AddMic(String, Sender<anyhow::Result<()>>)`, `WriterMsg::AddComputer(Sender<anyhow::Result<()>>)`; `Written.opened: Opened`. (Unlike Linux, these pass the reply through instead of returning it: the writer never waits on a device.)
- Produces (windows.rs): `const ADD_TIMEOUT: Duration = Duration::from_secs(7)` (process-loopback activation's 5 s, then the device fallback).

- [ ] **Step 1: Write the failing writer tests** (the test `MixSource` answers adds at once)

```rust
#[test] fn a_take_with_no_source_still_has_its_audio_track()   // as Task 3, with FakeTake / FakeSidecar
#[test] fn writer_forwards_a_turn_on_and_reports_a_later_loss() {
    // Writer::add_mic(..) → the fake got it, reply Ok; fake mic_lost → tick → one MicLost;
    // drop_mic; add_mic again; mic_lost again → tick → a second MicLost
}
#[test] fn sidecars_are_kept_only_when_both_sources_were_on() {
    // opened becomes both via add_computer → 2 sidecars finished; only the mic → none, no `.part` left
}
```

Update `writer_writes_sidecars_for_both` and the `Opened`-per-case test for sidecars opened at the start.

- [ ] **Step 2: Run them to see them fail**

Run (Windows): `cargo test -p snaptocursor --lib recording::windows_writer`
Expected: FAIL to compile.

- [ ] **Step 3: Implement the capture thread commands**

- `Shared` gains `had_mic: AtomicBool`, `had_computer: AtomicBool`; `AudioCapture` holds the `Sender<AudioCmd>`, the thread its `Receiver`, drained with `try_recv` at the top of each poll.
- Pull the mic open (`"default"` → `GetDefaultAudioEndpoint(eCapture, eConsole)`, else `GetDevice(id)`, then `Stream::open(.., false)`) and the computer open (`open_apps`, else `follow_devices`; `Some` only with a stream) into functions used at start and by the commands. `OpenMic`: clear `drop_mic`, `mic_lost`, `mic_failures` and the mixer's mute on `MIC` before setting `mic`; reply `Err` with the open error (no `mic_lost`). `OpenComputer`: set `want_loopback` so the once-a-second follow/re-open runs; reply `Err` when nothing opened.

- [ ] **Step 4: Implement the writer and the recorder**

- `open_audio` returns `Some(AudioCapture)` whenever it starts, with `a.opened()`; the retry without loopback goes. Take always made with its audio track; sidecars as Task 3. `AddMic` / `AddComputer` are forwarded with their reply `Sender`, never waited on; `AddMic` sets `mic_reported = false`; without `audio`, answer `Err("this take has no audio track")`.
- `WinRecorder::add_mic` sends `AddMic(device, tx)` and waits `rx.recv_timeout(ADD_TIMEOUT)`; `add_computer_audio` likewise; `opened()` returns the start's `Opened`. The start-up `MicLost` goes. `TakeInfo.audio` = `Audio::of(written.opened)` when `written.audio`; `Active.audio` goes.

- [ ] **Step 5: Run the unit tests**

Run (Windows): `cargo test -p snaptocursor --lib recording::`
Expected: PASS.

- [ ] **Step 6: Write and update the real-take tests** (`#[ignore]`)

```rust
fn win_mic_opens_after_the_start()     // AudioCapture::start(None, false); add_mic("default", tx) → Ok, or SKIPPED without a mic; opened().mic
fn win_sources_turned_on_mid_take_are_in_the_take() {
    // a 9 s tone_wav played by a child `powershell -c (New-Object Media.SoundPlayer '<wav>').PlaySync()`
    // (process loopback leaves the test's own sound out); start with no sound; 2 s add_mic("default");
    // 4 s add_computer_audio(); stop at 7 s; info.audio == Both (SKIPPED without a mic);
    // rms_by_second of the take's sound (IMFSourceReader to 48 kHz PCM, as windows_encode reads takes):
    // seconds 0 and 1 < 0.001, seconds 5 and 6 > 0.01; both sidecars within 100 ms of the take; export has one audio stream
}
fn win_take_without_sound_exports_silent()  // info.audio == None; the take has an audio stream; Silent export has none; no sidecars
```

Update `win_missing_mic_records_computer_audio` (no `MicLost`: `seen.other` empty; `r.opened() == Some(Opened { mic: false, computer: true })`; `info.audio == Computer`) and `win_mic_denied_records_without_audio` (no `MicLost`; the take has an audio track; `info.audio == None`).

- [ ] **Step 7: Run them**

Run (Windows): `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml -- --ignored win_`
Expected: PASS.

- [ ] **Step 8: Commit**

```bash
git add apps/desktop/src-tauri/src/recording/{windows,windows_writer,windows_audio,windows_tests}.rs
git commit -m "recording(windows): every take has its audio track; a source opens onto the mix mid-take"
```

---

### Task 5: macOS recorder turns a source on with a new segment (macOS)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/macos.rs`
- Modify: `apps/desktop/src-tauri/src/recording/macos_stream.rs`

**Interfaces:**
- Consumes: `Recorder::{add_mic, add_computer_audio}`, `Audio::of`.
- Produces (macos_stream.rs): `pub(super) fn sound_capture(content: &SCShareableContent, near: Rect, exclude: &[String]) -> anyhow::Result<SoundCapture>` (was private).

- [ ] **Step 1: Write the failing real-take tests** (`#[ignore]`, in `macos.rs` tests, with `tone_wav`, `afplay`, `export::audio_track_spans`, `bytes_per_second`, `export::audio_tracks`)

```rust
fn mac_sources_turned_on_mid_take_are_in_the_take() {
    // afplay a 9 s tone; start main_display() with no sound; 2 s add_mic("default"); 4 s add_computer_audio(); stop at 7 s
    assert_eq!(info.audio, Audio::Both);
    // every audio_track_spans start >= 1_800 ms (silence before the mic came on);
    // bytes_per_second: the last two seconds > 2000; mic.m4a and computer.m4a exist, each
    // export::duration_ms within 200 of info.duration_ms; no segment files left;
    // export_mp4(.., ExportAudio::Take, ..): export::audio_tracks(&out) == 1
}
fn mac_window_turns_computer_audio_on_mid_take() {
    // other_window(), no sound; afplay tone; 2 s add_computer_audio(); stop at 5 s
    // info.audio == Computer; one audio track starting >= 1_800 ms with sound; no sidecars, no segment files left
}
fn mac_mic_turned_on_while_paused_comes_on_with_the_resume() {
    // 1 s; pause; add_mic("default"); resume; 2 s; stop: info.audio == Mic
}
```

- [ ] **Step 2: Run them to see them fail**

Run (macOS): `cargo test -p snaptocursor --lib -- --ignored mac_sources_turned_on mac_window_turns mac_mic_turned_on`
Expected: FAIL (the trait defaults bail "isn't supported here").

- [ ] **Step 3: Implement**

- `Active.audio` doc: what the take has had; `add_*` union into it (`Audio::of`). `writes_sources_apart(a)` = `a.opts.mic_device.is_some() || a.opts.computer_audio` (this segment has any sound). `wants_sidecars(a.audio, ..)` then keeps them only when the take has had both; `stop` keeps its window rule (`a.capture.sound.is_some()`: computer audio joined into the take as its own track).
- `add_mic(device)`: no-op when the mic is on or muted; else `opts.mic_device = Some(device)`, `setMicrophoneCaptureDeviceID(Some(device))` for a non-`"default"` device (`None` for `"default"`), `setCaptureMicrophone(true)`, `next_segment(a, "the mic was turned on")`.
- `add_computer_audio()`: no-op when on or muted; a display or area: `setCapturesAudio(true)`; a window without `capture.sound`: `capture.sound = Some(sound_capture(&shareable_content()?, a.capture.geometry.rect, &a.opts.exclude_window_titles)?)`; then `opts.computer_audio = true` and `next_segment`. The sound stream starts with that segment (`start_sound`).
- A failed `next_segment` reverts what the call set (opts, config, `capture.sound`, `audio`) and runs `next_segment` once more, so the take goes on without the source; the first error is returned.
- `set_computer_audio_muted`: the guard reads "nothing to mute or unmute" (`muted == a.muted_computer`, or unmuting a source that isn't muted); its "a take without computer audio never has it" meaning and the matching comment in `capture_for` go.

- [ ] **Step 4: Run them, and the existing `mac_` takes**

Run (macOS): `cargo test -p snaptocursor --lib -- --ignored mac_`
Expected: PASS, including `mac_window_keeps_other_apps_sound` and `mac_export_mixes_a_switched_take_into_one_track`.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/recording/{macos,macos_stream}.rs
git commit -m "recording(macos): turn the mic or computer audio on mid-take with a new segment"
```

---

### Task 6: The pill shows off sources, the start hint and the notes (any platform)

**Files:**
- Modify: `apps/settings/src/recording/RecPill.tsx`
- Modify: `apps/settings/src/recording/state.tsx`
- Modify: `locales/{en,de,es,fr,ja,pt-BR,sv,zh-Hans}/settings.ftl`
- Test: `apps/settings/test/Recording.test.tsx`

**Interfaces:**
- Consumes: Task 2's `StatePayload.audio_note` and the two commands (names unchanged).
- Produces (state.tsx): `audio_note?: "mic_failed" | "computer_failed" | "mic_denied" | null` on `StatePayload`; `export const START_HINT_MS = 4000;`.
- Produces (strings, en):

```ftl
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Mic off · click to turn on
rec-computer-audio-off = Computer audio off · click to turn on
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Mic off · click to turn on
rec-start-hint-computer-audio = Computer audio off · click to turn on
rec-start-hint-both = Mic and computer audio off
rec-mic-failed = Couldn't turn on the mic
rec-computer-audio-failed = Couldn't turn on computer audio
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = Mic access is off in { $platform ->
        [mac] System Settings
       *[pc] Windows Settings
    }
```

(The Ready screen's `rec-mic-denied` is a full rich sentence, too long for a tip, so the denied tip is its own key. `locales/pseudo.json` is a letter map with no keys: nothing to add there.)

- [ ] **Step 1: Write the failing tests** (replace `pill_without_computer_audio_has_no_speaker_button` and `pill_without_the_mic_has_no_mic_button`)

```tsx
it("pill_shows_an_off_mic_crossed_out_and_turns_it_on", async () => {
  current = state({ phase: "recording", elapsed_ms: 5000, mic: false, mic_wanted: false });
  await mount(<RecPill />);
  const off = screen.getByRole("button", { name: "Mic off · click to turn on" });
  expect(off.className).toContain("!text-hud-warn");
  expect(screen.queryByTestId("mic-level")).toBeNull();
  fireEvent.click(off);
  expect(calls("recording_toggle_mic_mute")).toHaveLength(1);
  await push(state({ phase: "recording", elapsed_ms: 5000, mic: true }));
  expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
});
it("pill_shows_off_computer_audio_and_turns_it_on", ...) // "Computer audio off · click to turn on" → recording_toggle_computer_audio_mute
it("pill_start_hint_names_what_is_off", async () => {
  // pill_tip "below": mic off only → getByTestId("start-hint") text "Mic off · click to turn on", role tooltip;
  // computer off only → "Computer audio off · click to turn on"; both → "Mic and computer audio off";
  // both on → no start-hint, esc-note shows (elapsed 1_200)
});
it("pill_start_hint_goes_on_its_own_and_yields_to_a_hover_tip", async () => {
  // elapsed 1_200, mic off: start-hint shown, no esc-note; mouseOver Pause → tooltip "Pause", no start-hint;
  // mouseLeave → start-hint back; elapsed 4_000 → gone; paused at 1_000 → gone
});
it("pill_shows_the_audio_note_in_the_tip_slot", async () => {
  // audio_note "mic_failed" → getByTestId("audio-note") "Couldn't turn on the mic" (over the start hint);
  // "computer_failed" → "Couldn't turn on computer audio"; "mic_denied" → "Mic access is off in System Settings",
  // and with isPc() mocked true → "Mic access is off in Windows Settings"; null → none
});
```

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm --filter @snaptocursor/settings test`
Expected: FAIL (no off buttons, no hint, no note).

- [ ] **Step 3: Implement**

- Both source buttons render whenever the take is live. Off (`!s.mic`) looks as muted (`I.micOff` / `I.speakerOff`, `!text-hud-warn`, `aria-pressed` true) with the off text as its `aria-label` and tip; the Mic button keeps its hotkey cap.
- The tip slot shows, first that applies: the hover tip; `s.audio_note` (`data-testid="audio-note"`); the start hint (`data-testid="start-hint"`) while `phase === "recording"`, `elapsed_ms < START_HINT_MS` and a source is off; the Esc note.
- Add the eight keys to all eight `settings.ftl`, translated (machine translation, per `docs/translating.md`), keeping the `$platform` select and its keys.

- [ ] **Step 4: Run them to see them pass, and the locale check**

Run: `pnpm --filter @snaptocursor/settings test && pnpm -r --if-present test`
Expected: PASS (every shipped language has the new keys).

- [ ] **Step 5: Commit**

```bash
git add apps/settings/src/recording/{RecPill,state}.tsx apps/settings/test/Recording.test.tsx locales/*/settings.ftl
git commit -m "pill: show an off mic or computer audio, a start hint, and why turning on failed"
```

---

### Task 7: MCP text says when a source came on (any platform)

**Files:**
- Modify: `apps/desktop/src-tauri/src/mcp_server.rs`

**Interfaces:**
- Consumes: `Media.{mic_started_ms, computer_started_ms, mic_stopped_ms}`, `Audio::{has_mic, has_computer, without_mic, without_computer}`.
- Produces: `fn sources_text(m: &Media, audio: Audio) -> String` replacing `mic_lost_text` (called by `kept_audio_text` where `mic_lost_text` was).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn a_source_turned_on_mid_take_says_from_when() {
    // Mic, mic_started 2_000 → "microphone from 0:02.0"
    // trim.start 1_000 → "microphone from 0:01.0"; trim.start 3_000 → "microphone"
    // started at or after trim.end (turned on while paused, then stopped) → "none"
    // Both, computer_started 4_000 → "microphone, and computer from 0:04.0"
    // Mic, started 2_000, stopped 8_000 → "microphone from 0:02.0 until 0:08.0"
    // Both, mic_started 2_000, computer_started 4_000 → "microphone from 0:02.0, and computer from 0:04.0"
    // Both, computer_started 4_000, MIC muted → "computer from 0:04.0; microphone muted after recording"
}
```

The existing `kept_audio_text` tests stay as they are.

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p snaptocursor --lib mcp_server`
Expected: FAIL (no "from").

- [ ] **Step 3: Implement `sources_text`**

Each kept source gets " from X" when it started inside the kept range and " until Y" when the mic stopped inside it (kept-range times, `fmt_time`); a source that started at or after the range's end, or a mic that stopped at or before its start, is left out. Joining: none qualified → `audio_text` as today; one qualified → "<plain>, and <qualified>" (today's "computer, and microphone until …"); both → "microphone <q>, and computer <q>".

- [ ] **Step 4: Run to see it pass**

Run: `cargo test -p snaptocursor --lib mcp_server`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/mcp_server.rs
git commit -m "mcp: say when a source turned on mid-take came on"
```

---

### Task 8: Real-app checks (macOS, Windows, Linux)

**Files:**
- Modify: `docs/manual-checklist.md` (new section 20, in the format of sections 15–17)
- Create: `docs/checklist-results-<date>-sound-mid-take.md` (results, as earlier results files)

**Interfaces:**
- Consumes: Tasks 1–7 built into a debug build and, on macOS, the release install.

- [ ] **Step 1: Add section 20, "Turning sound on during a take"**, with Before you start (Settings: Mic Off, Record computer audio off; something playing sound), steps, expected results and one checkbox row per platform:
  1. **Off on the pill.** Record: the Mic and Speaker buttons show crossed out in the warning colour; their tips read "Mic off · click to turn on" / "Computer audio off · click to turn on".
  2. **Start hint.** The tip slot shows "Mic and computer audio off" for about 4 s, then goes; hovering a button replaces it at once; it doesn't come back after a pause. With only one source off, it names that one. With both on, the Esc note shows as before.
  3. **Turn on mid-take.** At ~5 s click Mic and speak; at ~10 s click Speaker with sound playing. Each button switches to on (mic level fills) only once it records. Mute and unmute each once. Stop: the editor plays silence, then the voice, then the sound; the mic waveform starts at ~5 s; muting one source in the editor works; the MP4 has one audio track and the sound; `get_latest_capture` says "microphone from 0:05…, and computer from 0:10…" (or as kept).
  4. **Hotkey.** The mic hotkey (as shown on the Mic button's key cap) on an off mic turns it on.
  5. **Paused.** Pause, click Speaker, resume: the sound comes in with the resume.
  6. **Restart.** Turn the mic on mid-take, Restart: the new take has the mic on; Stop, then Record again: Mic is off again (the setting is untouched).
  7. **Unplug.** With a USB/Bluetooth mic on, unplug it: the Mic button shows off; plug it back, click Mic: it records again.
  8. **A take with no sound** exports an MP4/WebM without an audio track (Windows/Linux: check with `ffprobe`).
  9. **macOS, permission.** With the release install and `tccutil reset Microphone dev.andidev.snaptocursor`: start with Mic off, click Mic: the system prompt shows while the time keeps running; Allow → the mic comes on within a second; repeat with Don't Allow → "Mic access is off in System Settings" for a few seconds, the take goes on. Also a window take: click Speaker with another app playing: its sound is in the take.
  10. **Windows, denied.** Microphone privacy switch off: click Mic → "Mic access is off in Windows Settings"; the take goes on. A failure (no mic connected): "Couldn't turn on the mic".
  11. **German.** In Deutsch, the off tips, the three start hints and the three notes fit the pill's tip room, not cut off.

- [ ] **Step 2: Run section 20 on macOS, Windows and Linux (GNOME Wayland)**, and the `mac_`, `win_`, `lx_` ignored tests once more on the final branch.

Expected: every item passes; write the results file, with what was seen under any failure.

- [ ] **Step 3: Commit**

```bash
git add docs/manual-checklist.md docs/checklist-results-*-sound-mid-take.md
git commit -m "checklist: turning sound on during a take"
```
