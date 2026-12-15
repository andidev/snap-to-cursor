# Turn the mic or computer audio on during a take — design

Date: 2026-12-15 · Status: draft for approval

## Intent

A take started with the mic or computer audio off can't get it back. The pill shows no button
for a source the take started without, the session refuses to turn one on (`toggle_mic_mute`:
"The recording has no microphone"), and the editor's mute (#126) can only take a recorded
source out, never put a missing one in. If the owner forgot to switch a source on before a long
meeting, the take is lost: it can't be redone.

This makes a source that's off visible on the pill during the take and lets the owner turn it
on from that moment. The time before stays silent. A short hint at the start of a take says
which source is off.

## What the owner decided

- **Off means nothing is captured.** A source that's off is not opened, not recorded and thrown
  away, not kept "just in case". (Recording everything and choosing afterwards was considered and
  dropped: a mic that records while the app says it's off breaks trust, and the mic light shows
  it. No competitor found does it either.)
- **Turn it on during the take.** The pill's Mic and Speaker buttons are there for a source
  that's off, and pressing one turns that source on from now.
- **Make "off" impossible to miss.** An off source looks off (crossed out, warning colour) on
  the pill, and a short hint at the start of the take names what's off.
- **Approach A** (below) on Windows and Linux: every take has an audio track, and a source joins
  the running mix when turned on.

## Prior art (quick, from memory, 2026-12-14)

Screen Studio, Cap and Tella record each source on its own track and let you mute or set volume
afterwards, but only for sources on at the start. Loom and CleanShot X decide before the take.
Zoom, Meet and OBS connect sources up front and mute/unmute freely. No light recorder found
records a source the owner turned off.

## Goals

- During a take (recording or paused), the pill shows the Mic and the Speaker button whether the
  source is on, muted or off.
- Pressing an off source's button (or the mic hotkey) turns it on from that moment, on macOS,
  Windows and Linux. From then on the button is the usual mute/unmute.
- The take keeps the sound from the moment it was turned on, in sync with the picture; before
  that, silence.
- Everything after the take treats the source as recorded: the editor plays it, its waveform
  lane and mute (#126) work, the export has it, the MCP text says it.
- A short hint when a take starts with a source off.

## Non-goals

- Recording a source while it's off (see above).
- Changing the saved settings from the pill: turning the mic on mid-take is for this take; the
  next take starts as the settings say. *(My call: the Ready screen is where defaults change.)*
  **Restart is not a next take** (owner's decision): a source turned on during the take stays on
  in the take Restart starts. The session carries the take's sources into `start_take` on
  Restart instead of reading them from the settings again.
- Choosing a mic device on the pill. The mic turned on is the one the settings would use.
- Splitting Windows/Linux takes into segments.
- Volume, noise removal, time ranges.

## Anti-goals

- **A take that never changes sources records and exports exactly as today**, except that
  Windows/Linux takes now always carry an audio track (silent when no source was on; see Export).
- **Off is never captured.** No mic stream or loopback is opened for a source that's off.
- **No slower stop**, and exports keep one audio track (#131).
- A failed turn-on never stops or spoils the take: the source stays off, the take goes on.

## How it works today

- **Pill** (`apps/settings/src/recording/RecPill.tsx:272-297`): the Mic button renders only when
  `s.mic`, the Speaker only when `s.computer_audio`. Muted shows `I.micOff` / `I.speakerOff` in
  `text-hud-warn`. Clicks call `recording_toggle_mic_mute` / `recording_toggle_computer_audio_mute`
  (`recording/ui.rs`). Tips come from `data-tip`; an unprompted note already shows in the tip slot
  (`escGoesBack`, `rec-esc-goes-back`). Pill strings: `locales/<lang>/settings.ftl`.
- **Session** (`recording/session.rs`): `Take.mic` / `computer_audio` are fixed at start
  (`start_take`); the toggles `ensure!` the source exists. `MicLost` sets `mic = false`,
  `Media.mic_stopped_ms`, and calls `recorder.drop_mic()`. At stop `Media.audio = TakeInfo.audio`,
  which every later step uses (editor `init.mic`, sidecars, export, MCP `audio_text`).
- **Mic device**: `settings.rs` `toggle_mic` uses `last_mic_device`, else `"default"`.
- **macOS** (`macos.rs`): a source goes in or out by changing the stream config and starting a new
  segment (`next_segment`), joined at stop with silence where it was out. #131 mixes multi-track
  takes into one track on export. #132 (open) gives window takes a second, sound-only stream
  for computer audio, created only if computer audio was on at start.
- **Windows** (`windows_writer.rs`, `windows_audio.rs`): the writer thread opens `AudioCapture`
  once at start; the take file is created with an AAC track only if a source opened
  (`TakeWriter::create(.., audio)`); per-source sidecars only if both opened. The capture thread
  opens the mic and loopback once; the `Mixer` pads silence for a source with no data.
- **Linux** (`linux.rs`, `linux_audio.rs`, `linux_gst.rs`): same shape. The Opus branch exists
  only if `audio`; `AudioCapture` holds `mic: Option<Source>` and `_computer: Option<Computer>`
  on a shared mixer, so a source can be opened later onto it.
- **Mic permission**: `Recorder::mic_permission()` / `request_mic()`. macOS asks with
  `requestAccessForMediaType` (async); Windows reads the consent store, can't prompt; Linux is
  always Allowed. Today only the Ready screen and settings ask.

## Approaches considered

- **A. Every take has an audio track; a source joins the running mix (picked).** On Windows and
  Linux the take file always gets its audio track and the mixer always runs, silent until a
  source is on. Turning a source on opens it onto the existing mixer, which already lines sources
  up by take time. macOS reuses the mute path (new segment with the source in). Costs a few kB of
  silence in takes that stay silent, and a way to open a source mid-take on each platform.
- **B. Start a new file at the switch and join at stop (as macOS).** One model everywhere, but a
  lot of new join code on Windows/Linux, a slower stop, and the multi-track problem of #131.
- **C. Always open computer audio at start, muted, and open only the mic later.** Guarantees a
  track, but captures computer audio while it's off (against the owner's rule) and still has no
  track if computer audio fails to open.

## Design

### The pill during a take

Each source button has three states. Off and muted look the same (crossed icon, warning colour)
because both mean "not being recorded now" and pressing either makes it record; the tip says
which. *(My call.)*

```
on      [ mic level ]   tip: "Mute mic"                      (as today)
muted   [ mic ⃠  ]warn  tip: "Unmute mic"                    (as today)
off     [ mic ⃠  ]warn  tip: "Mic off · click to turn on"
```

Same for the Speaker: "Computer audio off · click to turn on".

- Both buttons always show during a take (see "No capability check" below).
- A mic that was lost (`MicLost`) shows as off and can be turned on again through the same path.
  *(My call: it's the same code, and it fixes an unplugged headset mid-meeting.)*
- The mic hotkey (`Key::Mic`) does what the Mic button does.
- While turning on, the button shows its off state until the recorder confirms; then it switches
  to on. A failure leaves it off and shows "Couldn't turn on the mic" / "…computer audio" as the
  tip for a few seconds; the take goes on.
- **Mic permission** when pressing Mic:
  - Allowed: turn on.
  - Not asked (macOS): ask (`request_mic`), and turn on if allowed. The take keeps recording while
    the system prompt is up. If denied, it stays off with the denied tip.
  - Denied: stays off; tip "Mic access is off in System Settings" (Windows: "…in Windows
    Settings"), reusing the Ready screen's denied wording where it exists.
- Paused: the buttons work while paused. The source comes on with the resume (on macOS the next
  segment has it; on Windows/Linux the mixer drops paused audio anyway).

### The start hint

When a take starts recording (after the countdown) with the mic or computer audio off, the pill's
tip slot shows a note for about 4 s, then it goes away on its own: "Mic off · click to turn on",
"Computer audio off · click to turn on", or "Mic and computer audio off". It points at the
button(s) like a tip. It isn't shown again during that take, and a hover tip replaces it at once.
A source counts as off if it was off in the settings or didn't open. *(My call: every take, no "don't show again" —
4 s is cheap, and a silent take on purpose is rarer than a forgotten source. Easy to add later.)*

### Session and recorder

- `Recorder` gets `add_mic(device)` and `add_computer_audio()`; the default bails
  ("not supported"), like the mute methods.
- `Take` records what the take has had, not only what it started with: `mic` / `computer_audio`
  become "on now" (on, allowed, not lost), plus the start time of each source's first stretch
  (`mic_started_ms`, `computer_started_ms`, take time; 0 when on from the start).
- The toggles (`toggle_mic_mute` → `toggle_mic`, same for computer audio) turn an off source on
  (with the device the settings would use: `mic_device`, else `last_mic_device`, else
  `"default"`) and otherwise mute/unmute as today.
- `TakeInfo.audio` / `Media.audio` = every source that was on at any point in the take. The
  recorders must report this, not the start value (today macOS and Windows/Linux report the start
  value).
- `Media` gets `mic_started_ms` and `computer_started_ms` beside `mic_stopped_ms`, so the MCP text
  can say "microphone from 0:12" (and "from 0:12 until 0:40"). Old takes have none: they read as
  from the start. *(My call: single values, not a list of stretches.)* `*_started_ms` is the
  first time the source came on; turning a lost mic back on clears `mic_stopped_ms`, so it's the
  last loss that wasn't followed by a turn-on. An on/lost/on/lost mic reads "from first on until
  last loss", which is close enough for a text summary.
- A source asked for at start that didn't open counts as off from the start: on Windows/Linux
  the writer's `Opened` already says which opened, and the session uses that (no `MicLost`, no
  `mic_stopped_ms ≈ 0`). Computer audio that didn't open now reaches the session the same way
  (today it's silently dropped and the pill shows it as on). The start hint is worked out from
  what opened, after the recorder started. *(My call.)*
- **No capability check for computer audio.** *(My call.)* The Speaker always shows during a take;
  on a system where it can't open, pressing it gives the "Couldn't turn on computer audio" tip.
  Probing each platform up front is more recorder work for a rare case. The start hint names
  computer audio only when it was off in the settings or didn't open.
- The level meter follows `metered_mic()`, so it picks up a mic turned on mid-take; the mic
  waveform (`levels.bin`) is zero until then, as for a muted stretch.

### macOS

- Turning the mic on sets `opts.mic_device`, sets `setMicrophoneCaptureDeviceID` for a non-default
  device, `setCaptureMicrophone(true)`, and starts a new segment, as unmute does.
- Turning computer audio on: for a display or area, `setCapturesAudio(true)` and a new segment.
  For a window (#132), the sound-only stream's capture is created on demand when computer audio
  is first turned on, and started with the next segment.
- Per-source sound files (`SegmentAudio`) are written for every segment that has any sound, so a
  take that ends up with both sources has whole-take sidecars. At stop they're kept if the take
  has had both sources and removed otherwise, as #132 already does for window takes.
  *(Builder's call: write them for every sounding segment, or only once a second source is
  possible; the result must be sidecars covering the whole take.)*
- The ~250 ms segment switch is left out of the take, as for mute.
- `set_computer_audio_muted`'s early return for a take started without computer audio goes, as
  turning on replaces it.

### Windows and Linux

- The writer always runs `AudioCapture` (with no source open when both are off) and always
  creates the take with its audio track. The mixer pads silence until a source is on.
- Turning a source on sends a writer message (`AddMic(device)` / `AddComputer`), which opens it on
  the capture side and updates what the writer counts as opened:
  - **Windows:** the capture thread gets a command to open the mic (`"default"` or an endpoint
    id) or the loopback (process loopback, with today's per-device fallback), with today's
    open-failure handling.
  - **Linux:** `Source::open(.., MIC)` / `Computer::start(&mixer)` onto the existing mixer.
- Each source's samples line up by take time, because the mixer and `emitted` count from the
  take's start.
- Sidecars: a take that ends up with both sources has whole-take `mic.*` and `computer.*`, silence
  before each source came on. *(Builder's call: open both sidecars at the start and drop them at
  stop unless both sources were on, or open the second one late with silence filled up to now.)*
- A mic that fails to open sends `MicLost` today; when turning on, the failure is returned to the
  session instead, which shows the failure tip.

### Export and silent takes

- A Windows/Linux take with no source ever on has a silent track. `Media.audio` is `None`, so
  everything after the take treats it as silent, and the export leaves the sound out (the
  `Silent` path), as a take without sound does today. Builder: check every export path
  (file, clipboard, `request_video`, editor playback) leaves out the track for `Audio::None`
  rather than trusting the file's track.
- On macOS a take that switched sources has several audio tracks, mixed into one on export
  (#131).

### Strings

New keys in `locales/<lang>/settings.ftl` for all locales (en, de, es, fr, ja, pt-BR, sv,
zh-Hans, plus `pseudo.json`): the two off tips, the three start hints, the two failure tips, and
the denied tips where the Ready screen has none to reuse.

## Testing

- **Session unit tests:** an off source turns on and then mutes/unmutes; device choice; a refused
  or failed turn-on leaves it off; `Media.audio` is the union; start times recorded; turning on
  while paused; Restart keeps a source turned on mid-take, and a new take after stop follows the
  settings again.
- **Real-take `#[ignore]` tests per platform:** start with no sound, turn the mic on at ~2 s and
  computer audio at ~4 s with a tone playing; at stop the take's sound starts silent and the tone
  is there after 4 s; sidecars exist and cover the whole take; the export has one audio track.
  On Windows/Linux, a take with no source ever on exports without sound.
- **Real app, each platform:** the pill shows off sources, the start hint shows and goes away,
  turning on mid-take works and is heard in the export. On macOS, the mic permission prompt while
  recording, with permission reset for the app bundle (not a test binary). On Windows, the denied
  tip.

## Dependencies

Builds on `main` after #132 (window takes' computer audio) is merged, since macOS window takes
need its sound stream created on demand.

## Left to the builder

- Where exactly the start hint and failure tips sit in the pill (reuse the tip slot).
- The two sidecar strategies marked above.
- How the Windows capture thread receives its open commands.
