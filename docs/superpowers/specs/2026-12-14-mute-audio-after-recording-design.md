# Mute mic or computer audio after recording — design

Date: 2026-12-14 · Status: draft for approval

## Intent

A take sometimes ends up with sound the owner doesn't want: the mic was left on, or a call (or
its echo) played into computer audio. Today the only fix is muting *during* the take (the pill's
Mic and Speaker buttons, PRs #119/#120), so a take that already has the sound has to be redone.
This adds the fix after the fact: in the video editor, mute the mic or computer audio for the
whole take, and the delivered video leaves that source out.

## What the owner decided

- **Per source, whole take.** A mute for the mic and one for computer audio, each covering the
  whole take. No time ranges.
- **Mute only.** No volume sliders. A slider would mean mixing the sound again on every export;
  it can come later.
- **Two lanes.** The editor shows a mic waveform lane and a computer-audio waveform lane under
  the frames, each with its own mute.
- **Approach A** (below): a file per source beside the take, the take itself unchanged.

## Prior art (quick research, 2026-12-14)

Light recorders (Tella, FocuSee, Canvid, CleanShot X, Cap) offer per-source mute or volume for the
whole take; only multitrack editors (Camtasia, probably ScreenFlow) silence one source over a time
range. No recorder documents a two-colour wave; separate lanes follow the multitrack editors.

## Goals

- Mute the mic, computer audio, or both, after a take, in the editor.
- The export (MP4/WebM file, clipboard, the agent's `request_video`) leaves a muted source out.
- The editor previews it: a muted lane goes quiet while playing, at once.
- Works on macOS, Windows and Linux.

## Non-goals

- Muting part of a take (time ranges), volume, noise removal.
- Unmixing takes recorded before this ships.
- GIF export (it has no sound).

## Anti-goals

- **An untouched take must export exactly as today.** Nothing muted → the same file the same way
  (passthrough on macOS). This feature must not put the normal case at risk.
- The delivered video never carries two sound tracks: browsers and Slack play only the first.
- No slower stop: the per-source files are ready when the editor opens, like the take.

## How it works today

- **macOS:** `SCRecordingOutput` writes the take (`take.mov`, segments joined after pause/mute).
  The stream also delivers the `Audio` and `Microphone` sample buffers to our handler
  (`macos_stream.rs`). The editor plays `audio.m4a`, made from the take after stop
  (`macos_export::audio_m4a`), beside the muted `<video>` (`sound.ts`). Export is a passthrough
  trim (`macos_export::export_mp4`). Whether the take has one mixed or two audio tracks is
  unconfirmed — this design doesn't depend on it.
- **Windows and Linux:** WASAPI / PulseAudio sources feed the shared `Mixer`
  (`capture_rules.rs`), which mixes them by the take clock into one 16-bit PCM stream for the take
  writer (`windows_writer.rs`, `linux_gst.rs`). Windows and Linux export re-encode or remux per
  their recorder.
- **Waveform:** `levels.bin`, one byte per `LEVEL_SLOT_MS` of take time, mic only, from the meter
  during the take (`session.rs::note_level`); zero while paused or muted.

## Approaches considered

- **A. A file per source beside the take (picked).** The take keeps its mixed track. While
  recording, each source is also written to its own file in the take's folder. Nothing muted →
  export as today. One muted → the export takes the other source's file as its sound track. Both
  muted → no sound. Costs a little disk and one more audio writer per source while recording. On
  macOS it uses the sample buffers the stream already delivers, so it doesn't depend on the
  take's track layout. Picked: the only one where an untouched take exports exactly as today.
- **B. Two tracks in the take instead of one mix.** No extra files, but every export that keeps
  both sources must mix them into one track again (players play only the first), and on macOS it
  depends on the unconfirmed track layout.
- **C. The mixed track plus both sources as extra tracks in the take.** Exports like A, but a more
  complex take file that players handle unevenly; nothing over A.

## Design

### Recording

- A take with **both** sources writes, beside the take, `mic.<ext>` and `computer.<ext>`: each
  that source alone, on the take's clock (paused time left out, as in the take). Its own mute
  during the take is silence in its file, as in the take. A take with one source or none writes
  none: muting its only source is muting the whole sound, which the take's own track already
  gives.
  - *Builder's call, flagged:* whether to also write the single-source case so the editor shows
    a mute there too. Default: not needed for the owner's cases; skip.
- On macOS, the same codec, rate and channel count as the take's audio track (AAC), so the
  export can drop a file in without re-encoding. On Windows and Linux, any format their export's
  decoder and Web Audio both read (see Export).
- Written beside and renamed when complete, like `audio.m4a`; a sidecar that failed is absent,
  not half-written. A missing sidecar means that take has no mute buttons (as an old take).
- **macOS:** an `AVAssetWriter` per source fed from the stream's `Audio` / `Microphone` sample
  buffers, retimed to take time across segments (paused gaps removed, as the join does).
- **Windows / Linux:** the `Mixer` also hands out each source alone, by the same take clock as
  the mix, to a per-source audio encoder.
- A lost mic (`MicLost`) ends the mic file there; the rest of the take is silence in it.

### Levels for the second lane

- `levels.bin` stays the mic. Add `computer_levels.bin` the same way: one byte per
  `LEVEL_SLOT_MS`, peak per slot, from computer audio while it's recorded and unmuted, zero
  otherwise.
- *Builder's call:* computing it from the sidecar after stop instead of metering live, if that's
  simpler on a platform. Either way it's ready when the editor opens.

### Editor

- Under the frames, two lanes when the take has both sidecars: **Mic** on top, **Computer audio**
  below, each a waveform with a mute button at its start (the same mic / speaker glyphs as the
  pill, struck through when muted). A muted lane's waveform greys out but stays visible.
- Takes without sidecars (one source, none, or recorded before this) look as today: the mic lane
  alone when it has `levels.bin`, no mute buttons.
- Playback: the editor plays the two sidecars through Web Audio, each through its own gain node,
  started together at the video's time (as `sound.ts` does now with one buffer). A mute sets its
  gain to 0 at once, while playing or not. When the sidecars can't be played, the editor falls
  back to today's sound and the mutes still apply to the export.
- The mutes are part of the take's edit, with the trim: they survive reopening the take (failed
  export, Redo) and are saved in its record.
- Done with both muted: allowed; the export has no sound. *No confirmation* — the lanes show it.

### Export

- Nothing muted → exactly today's path.
- One muted → the video, trimmed as today, with the other source's sidecar (trimmed the same)
  as its only sound track.
  - **macOS:** remux, no audio re-encode (today's export is a passthrough; keep it one).
  - **Windows / Linux:** today's export already decodes the take and encodes it again
    (`windows_encode.rs::export_range`, `linux_gst.rs::export_to`). It decodes the sidecar's sound
    instead of the take's; no new remux path. *(Planner's call.)* So on these platforms the
    sidecar only needs a format the export's decoder and the editor's Web Audio both read; "same
    codec as the take" is a macOS requirement.
- Both muted → the video with no sound track.
- Applies everywhere the export goes: the saved file, the clipboard, and the agent's video.
- GIF: unchanged.

### What the agent is told (owner's decision)

The MCP answer for a recording (`request_video` / `get_latest_capture`, `mcp_server.rs` ~603)
today names the untrimmed take's path, and that take still has the mixed sound. **Once a source
is muted, the answer no longer names the untrimmed take**: the agent gets the exported video
only. Its `audio:` text (`kept_audio_text`) says what was muted (e.g. "computer audio; mic muted
after recording"). Nothing muted → the answer is as today. The clipboard already gets only the
exported file; it needs no change.

### Housekeeping

- Sidecars and `computer_levels.bin` live in the take's folder and go wherever the take goes
  (cleanup, history, delete).

## Constraints

- macOS 15+ path (`SCRecordingOutput`), Windows 10/11, Linux (PipeWire/Pulse, GStreamer).
- Short takes (seconds to minutes): two extra audio files are small next to the video.
- Existing mute-during-take, pause, mic-lost and echo-warning behaviour must not change.

## Left to the builder

- Exact file names and extensions; mono vs stereo for the mic sidecar (match the take unless a
  reason not to).
- How the per-source writers hook into each recorder, and the retiming on macOS.
- Where the mutes sit in the take's record (`record.json`) and the editor state.
- Lane height and the exact frame-strip layout within the existing `VideoEditor` sizing.
- Tests: per-source mixer output (Rust, by the take clock), export selection (nothing / one /
  both muted), editor lanes and mute (Vitest), and one e2e take per platform with both sources,
  checking the exported file's sound track count and that a muted source is gone.
