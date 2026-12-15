# Checklist results: mute mic or computer audio after recording (2026-12-14)

Branch `claude/mute-audio-post-recording-2d1c79`, PR #126. macOS (MacBook, Darwin 27.2), dev build
(`target/debug/snaptocursor`, settings in `SnapToCursor-dev`), driven by a CGEvent script.
Computer audio: a 660 Hz tone played with `afplay`, 3 s on / 2 s off, so it starts and stops mid-segment.
Mic: the owner's voice for part of the takes.

## macOS

| Step | Result | Evidence |
|------|--------|----------|
| Take with mic + computer audio writes both sidecars | Pass | `mic.m4a`, `computer.m4a` beside `take.mov`, present within 1 s of stop |
| Sidecars last as long as the take | Pass (63 ms over, within 50 ms of the audio content) | take 21.292 s, sidecars 21.355 s (AAC tail padding); 36.840 vs 36.885 s with a pause |
| Sidecars line up with the take | Pass | tone onsets: take 3.308 / 8.308 s vs computer.m4a 3.295 / 8.295 s (13 ms) |
| Alignment holds across a pause | Pass | after a 5 s pause, onsets take 25.878 / 35.878 s vs computer.m4a 25.880 / 35.880 s |
| Stop time | Pass | sidecars ready 0.74 s after stop on a 37 s take with two segments (joins run in parallel) |
| Editor shows two lanes | Pass | mic lane and computer lane; the computer lane draws the tone's on/off pattern |
| Mute greys the lane and crosses the icon | Pass | screenshot |
| Mute computer audio → Done | Pass | `video.mp4` has one audio track; peak −38 dB = `mic.m4a`; no non-silent span (tone gone); `muted: {mic: false, computer: true}` saved |
| Clipboard | Pass | clipboard holds `…/video.mp4` |
| What the agent is told | Pass | `get_latest_capture`: "audio: microphone; computer audio muted after recording", no "Untrimmed take" |
| Mute both → Done | Pass | `video.mp4` has no audio track |
| Nothing muted → Done | Pass | one audio track, no `muted` field saved (today's path) |
| Export time | Same as before | 13.1 s for a 24 s take with nothing muted (today's path); 19 s for 37 s with both muted |

Not checked here:
- Hearing the preview (mute during playback silences at once): covered by the editor's Vitest tests only.
- Trim + one source muted: covered by `macos_export` tests, not by hand.
- A 10 min take's stop time: measured on 21 s and 37 s takes only.

## Windows and Linux

Run on the owner's test machine on 2026-12-14 (head `10d353a`); full tables are in the PR #126 comments.

- **Windows 11:** unit and integration tests pass. `--ignored win_` passes once #127's loopback heap-corruption fix is in, which is now merged here. End to end: the per-source files last as long as the take; a headless pause keeps computer audio aligned; mute computer audio, then mute both, export as on the Mac; a portrait phone video stays upright.
- **Ubuntu 24.04 VM:** unit tests and `--ignored lx_` (32/32) pass. The per-source files line up with the take to within 1 ms across a pause, both lanes load (the CORS fix), and both exports are right. The editor's preview let muted computer audio come back partway through playback (WebKitGTK unmuting the `<video>`); fixed in `5516887` and checked in 8 of 8 playbacks. The phone-video export was not run by hand; `lx_export_keeps_a_phone_video_upright` passes.
- **Not checked on any system:** the mic staying in sync across a pause with a person speaking. Computer audio was checked across a pause on all three.
