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

Not run yet. Before merge, on the Windows host and in the Linux VM:
- `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml -- --ignored win_` (Windows) / `-- --ignored lx_` (Linux).
- The same end-to-end steps as above, including that the Linux editor loads both lanes (the CORS fix).
