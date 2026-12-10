# Screen recording: design

Date: 2026-12-05 · Status: written, waiting for the owner's approval

Origin: the feature study of 2026-12-05. It looked at 12 recorders and their platform APIs.
- Report: https://claude.ai/artifact/XyGnn2fnZG4ygAzsCu8pUV
- Mock: https://claude.ai/artifact/KrAuVju8MjowDCFtocFiVb (it went through two review rounds)

The study's model and v1 were proposals. This document holds what the owner decided.

## Why

SnapToCursor already sends phone photos, phone videos, files and screenshots to the cursor and to agents. A screenshot can't show a flicker, a broken animation or a five-step repro. Today the owner reaches for QuickTime or Loom for those, then attaches a file.

The owner wants screen recording inside SnapToCursor:
- with the same minimal look as the screenshot tool;
- with the basic features people expect from a screencast tool;
- useful to people (Slack, tickets) and to AI agents, about equally.

For agents, the bar is concrete: an agent must be able to see problems in animations, not only what a few stills show, and do it for far fewer tokens than handing it a video.

## Goals

- **Start.** ⌘⇧1 (Alt+Shift+1 on Windows and Linux) opens the picker in Video mode. ⌘⇧2 opens it in Photo mode, and V switches between the two. The same gestures as screenshots pick a window, an area or a screen.
- **Before recording.** A small dark ready control: Mic, Show clicks, ● Record ↵, ✕. An optional countdown (off by default).
- **While recording.** A dark 4-button pill (stop with the timer, pause, restart, discard), never captured. The menu-bar or tray icon shows that a recording is running. The record shortcut stops it.
- **After recording.** The editor window opens on the clip: play it, trim both ends, pick MP4 or GIF, pick Goes to (Clipboard | folder), Done.
- **For agents.** A cheap overview by default, and frame-by-frame detail on request, both through MCP.
- **Platforms.** Mac, Windows and Linux, all in this design. Mac is built first, in this repo on the owner's Mac. Windows and Linux are each built later in their own session on the owner's Windows PC and its Linux VMs, the way screenshots were. Only the per-OS backend differs.
- **Proof.** A token test shows the agent tools actually save tokens without missing bugs (see Acceptance).

## Non-goals (v1)

- A camera bubble, keystroke overlays, auto-zoom, backgrounds, a timeline editor, or drawing on video. A blur box over the whole clip is a possible follow-up.
- Cloud links, accounts, uploads or transcripts.
- A recording answering an agent's open `request_photo` or `request_video`. That's the same rule as for screenshots.
- Agents starting a recording on their own.
- Recording on macOS 14 or older. The rest of the app keeps working there.
- Computer (system) audio on Linux. Mac and Windows have it.

## Anti-goals (a failure even if it works)

- Bundling ffmpeg, or any AGPL or GPL code. The app stays Apache-2.0, and that includes gifski (AGPL-3.0) and Cap's AGPL crates.
- Our own controls showing up in the recording: the pill, the outline, the countdown or the picker.
- One stray key losing a long recording.
- An agent missing a visible animation bug because it only got a few stills.
- Recording the microphone, or computer audio, without that being visible before and during the recording.
- Anything that changes how phone captures or screenshots behave.

## Decisions (owner, 2026-12-05)

- **GIF and microphone are in v1.**
- **Pipeline: approach 1.** Each OS records with its own encoder, plus a shared frame tap; see Approaches.
- **Cap's MIT crates for capture** on Mac and Windows: `scap-screencapturekit`, `scap-direct3d`, `scap-targets` and `scap-cpal`. Cap's LICENSE puts the `scap-*` and `cap-camera*` crates under MIT and everything else under AGPLv3. These crates aren't on crates.io: pin them as a git dependency at a fixed commit, or copy them into `crates/` with their MIT licence and a NOTICE entry. Never take anything else from Cap.
- **GIF encoder:** the `gif` (MIT or Apache-2.0) and `color_quant` (MIT) crates. gifski's commercial licence is the fallback if the quality isn't good enough. GIFs are capped at 30 s. When the mic was on and GIF is chosen, the bar says "GIF has no sound" and Done still works.
- **Shortcuts:** Record Screen is ⌘⇧1 (Alt+Shift+1). V switches modes inside the picker.
- **Recording control:** the floating pill, plus Stop, Pause and Discard in the menu-bar or tray menu.
- **Countdown:** a setting with Off, 3 s and 5 s. Off is the default.
- **Size estimate:** "≈ 4.2 MB" stays in the bar.
- **macOS:** recording needs macOS 15. Below that, Record Screen is greyed out with "Needs macOS 15", the picker has no Video segment, and Settings says why.
- **Pass mark** for the token test: see Acceptance. If it fails, recording doesn't ship: we tune the overview and drill-down, and rerun.
- **The ready control's Mic and Show clicks stick**, like Goes to and Format. They change the saved setting. Mic on with no device chosen uses the last device, or the system default.

## Constraints

- Tauri v2 + Rust, with the web UI in `apps/settings` (hash routes), as for screenshots.
- Local only: no network use beyond the existing phone server.
- The capture store, `state.latest`, the MCP server and per-feature settings exist today. A recording is a new kind in the same store.
- Permissions:
  - Mac: Screen Recording, which the app already asks for, and Microphone, asked the first time Mic is turned on.
  - Windows: none.
  - Linux: the ScreenCast portal's own dialog.
- Linux setups already tested, which recording must also cover: Ubuntu 24.04 with GNOME 46 on Wayland and on Xorg, and KDE Plasma 5.27 on Wayland and on X11. Both as AppImage and as `.deb`.

## Approaches

1. **Each OS's own encoder, plus a shared frame tap (picked).**
   - Each OS backend captures the screen and writes the MP4 with that OS's encoder.
   - While recording, the backend also hands small frames to shared Rust code. That code builds the GIF, the contact sheet, the motion list and the drill-down frames.
   - No extra download and nothing new to license. The per-OS part is small: capture and MP4 writing.
2. **Bundle ffmpeg** for MP4, GIF and frame extraction everywhere. Less per-OS code, but every install grows by 30–80 MB, we'd sign a codec binary on three OSes, and H.264 licensing comes with it. Rejected for size and licensing.
3. **Relicense to AGPL** to use Cap's encoders and gifski. It would save a few days, but company AGPL bans would block the target audience, and it rules out any closed edition and is hard to undo. Rejected.

## How it works

### 1. Starting

- The picker is the screenshot picker with a mode:
  - the hint pill shows **Photo | Video** and one line saying what a click or drag takes;
  - the F, V and Esc key hints show only the first time the picker opens.
- A record shortcut opens the picker in Video mode. The menu has a **Record Screen ⌘⇧1** item, and its **Edit Last Screenshot** item becomes **Edit Last Capture**.
- Pressing the record shortcut while a recording runs stops it.
- Linux: the shortcut is registered the same way as the screenshot shortcut (a GNOME custom shortcut, the X11 plugin, or none on other Wayland desktops), with a `--record` argument.

### 2. Ready

In Video mode a pick doesn't start recording. It shows the ready state:

- **Area pick.** Today's white viewfinder corners stay, and they are the resize handles. A label shows the size.
- **Window pick.** A plain outline with no handles, labelled "follows the window": the recording follows that window. On Wayland there's no window pick, the same as for screenshots.
- **Screen pick.** A plain outline around the whole display.
- **The dark control**, under the frame:
  - **Mic** (shows "off" or the device);
  - an **audio icon**, only when computer audio is on in Settings;
  - **Show clicks**;
  - **● Record ↵**;
  - **✕** (Esc).
- **The first Mic turn-on** asks for microphone permission. If it's denied, a small popover beside the control offers to open System Settings, and recording still works without the mic.
- **Enter records.** If the countdown is set, it counts in the frame, and any key cancels it.

### 3. Recording

- A dashed outline just outside the recorded area (grey while paused), never captured.
- **The pill** sits under the area, or at the bottom centre for a whole screen. It can be dragged, and it is never captured.
  - It holds: ■ stop with the timer, ❚❚ pause or ▶ resume, ↺ restart, 🗑 discard.
  - Mic and computer-audio icons show when they're on.
  - Discard and Restart ask once, inline ("Discard 0:42? ✓"), only past 10 s.
- **The menu-bar or tray icon:**
  - On the Mac it shows a red dot and the elapsed time. On Windows and Linux it switches to a recording icon (the tray can't show text there).
  - Its menu has Stop Recording, Pause or Resume, Restart and Discard.
- **Show clicks** only draws a ring into the video. Clicks are always recorded for agents, with their time and position.
- **Leaving our UI out of the capture:**
  - Mac: ScreenCaptureKit's excluded windows.
  - Windows: `WDA_EXCLUDEFROMCAPTURE` on our overlay windows.
  - Linux: the portal can't exclude windows, so on Linux the pill sits outside the recorded area when there's room. For a whole screen there's no pill, and stop and pause live in the tray and on the shortcut.

### 4. Editor

- The editor window from screenshots, in video mode:
  - the stage plays the clip (click it or press Space);
  - under the clip, a filmstrip with two blue trim handles, and a label like "0:03.1 – 0:18.6 · 15.5 s of 0:21.4";
  - no drawing tools.
- **The bar:** **MP4 | GIF**, the size estimate, **Goes to** (Clipboard | folder name) and **Done ↵**.
  - GIF is disabled past 30 s of kept range, with a hint saying to trim.
  - With GIF chosen and the mic on, the bar says "GIF has no sound".
- **Done** closes the window at once, and the export runs in the background.
  - A small progress ring shows next to the tray icon.
  - The tray menu shows "Exporting recording… 62%" with Cancel.
  - When it finishes, a toast: "Copied. Press ⌘V where you want it." or "Saved to Downloads: SnapToCursor 2026-12-05 at 10.41.mp4".
- **A failed export:**
  - the ring turns red and a toast names the cause, with **Try again** and **Open in editor**;
  - Open in editor reopens the editor with today's red pill above the bar.
- **Esc on a fresh take:**
  - under 10 s and untrimmed, one Esc discards it;
  - otherwise the first Esc shows "Press Esc again to discard this recording".
  - The window's close button does the same as Esc.
- **Esc on a reopened recording** (Edit Last Capture) closes the editor and deletes nothing.
- **Clipboard** puts the exported file on the clipboard as a file. It pastes into Slack, Finder or Explorer, mail and chat boxes. A terminal agent gets the path. The file stays in the store until cleanup, unlike screenshots, whose clipboard copy is pixels.
- **Folder** saves `SnapToCursor <date> at <time>.<ext>` and never overwrites. Same folder rule as screenshots.
- **Edit Last Capture** reopens the untrimmed take with its trim. Done again re-exports and remakes what the agents get.
- Goes to and format change the saved recording setting, the way the screenshot editor's toggle does.

### 5. What agents get

`get_latest_capture` on a recording returns the **overview**:

- `contact.jpg`: one image of up to 8 tiles, picked where the screen changed in the kept range, each stamped with its time;
- **clicks**, as text: `0:02.4 click at (954, 342)`;
- **motion**, as text: time ranges where the screen moved and where. For example, `0:06.1–0:06.5 motion in (880, 300, 160×80)`;
- the duration, the size and fps, and the audio (none, mic, computer or both);
- the paths: `video.mp4` or `video.gif`, and `take.mov` or `take.mp4`.

Rules for the overview:
- times count from the start of the kept range;
- clicks and motion outside the kept range are dropped;
- x and y are in recording pixels.

A new tool **`get_recording_frames(from, to, fps?, crop?, max?)`** is the drill-down:
- it returns frames of the latest or a named recording, at up to the recording's own fps;
- it can crop to a rectangle;
- at most 20 images per call, and it says when it had to thin them.

This is how an agent checks an animation frame by frame. The overview's motion list tells it where to look.

During an export, both tools say the recording is still being saved. After a failed export they say it failed.

The existing tool descriptions change to mention recordings. Phone videos keep today's still frames.

### 6. Settings

- **A new "Screen recordings" group:**
  - Shortcut;
  - Goes to;
  - Format (MP4 | GIF);
  - Countdown (Off · 3 s · 5 s);
  - Record computer audio: off by default; Mac and Windows only;
  - Microphone: one dropdown, Off or a device;
  - Show clicks: on by default, with the help text "Draws a ring where you click into the video. Agents always get the clicks as text."
- **Permissions** gains Microphone on the Mac: Not asked yet, Allowed, or Off with Open Settings.
- **On macOS 14 and older** the group shows one line saying recordings need macOS 15.

## Data model

```
capture  cap_7f2  kind recording  origin owner           ◄── state.latest
  folder  rec_7f2/
    take.mov       untrimmed take, kept until store cleanup
    video.mp4      the kept range (video.gif when GIF)
    contact.jpg    up to 8 tiles from the kept range
    tap/           small frames sampled while recording
    events.json    clicks + motion, in take time
  media.source   window win_311 (follows it) │ area rect │ display
  media.trim     3.1 s → 18.6 s
  media.export   pending → ready │ failed(disk_full)
  media.clicks   t=5.5 s (954, 342) ──► "0:02.4 click at (954, 342)"
capture  cap_6e1  kind video  origin agent   phone, unchanged
```

- `CaptureKind::Recording`: a new variant. Phone videos stay `Video`.
- `CaptureRecord` gains an optional `media` block, set only for recordings:
  - `source`;
  - `duration_ms`, `width`, `height`, `fps`;
  - `audio`: none, mic, computer or both;
  - `format`: mp4 or gif;
  - `trim {start_ms, end_ms}`;
  - `export`: pending, ready or failed, with a reason;
  - `clicks [{t_ms, x, y}]`;
  - `motion [{start_ms, end_ms, rect}]`.
- Times are stored in take time. The MCP results convert them to kept-range time.
- `path` points at the exported file. The take and the tap stay beside it.
- Cleanup deletes the whole folder, on the store's existing schedule.
- `RecordingSettings` is stored apart from `DeliveryConfig` and the screenshot settings. It holds:
  - `shortcut`, `goes_to`, `format`, `countdown_s` (0, 3 or 5);
  - `mic_device` (null means off);
  - `computer_audio`, `show_clicks`.

## Code organisation

Rust, in `apps/desktop/src-tauri/src/recording/`:

- **`mod.rs`, platform-neutral:**
  - the session state machine: idle → picking → ready → countdown → recording ⇄ paused → editing → exporting → done, failed or discarded;
  - the settings, and the store record;
  - the MCP results.
- **`trait Recorder`**, one implementation per OS. It does six things:
  - checks and requests permissions;
  - starts on a source (display, area or window) with options (fps, mic device, computer audio, show clicks);
  - pauses, resumes, stops and discards, and stop returns the take's path;
  - delivers **tap frames**: small BGRA frames with timestamps, at up to 30 fps, long edge 1280 px at most;
  - writes the MP4 for a range of the take, for export;
  - decodes frames of the take for a time range, at the take's full resolution, for the drill-down. It uses the OS decoders: AVAssetImageGenerator on Mac, a Media Foundation source reader on Windows, GStreamer on Linux. *(My call: the tap is too small for crops of small text on Retina.)*
- **Shared, fed by the tap:**
  - `gif.rs`: `gif` + `color_quant`, up to 15 fps;
  - `contact.rs`: tile choice by frame difference, and the sheet;
  - `motion.rs`: frame difference into time ranges and boxes;
  - `frames.rs`: the drill-down's ranges, crops and thinning, over the decoded frames from the take;
  - `clicks.rs`: the global mouse-down hook. On Mac and Windows it uses the APIs the app already holds. On Linux, clicks come from the portal's cursor metadata where it's offered; otherwise there are no clicks, and the result says so.
- **Per OS:**
  - `macos.rs`: `scap-screencapturekit` (MIT) for capture, `SCRecordingOutput` (macOS 15) for the take, AVFoundation passthrough export for the trim, and ScreenCaptureKit's own microphone and audio capture.
  - `windows.rs`: `scap-direct3d` (MIT) for capture, a Media Foundation sink writer for H.264, and WASAPI for the mic and loopback (or `scap-cpal`).
  - `linux.rs`: the ScreenCast portal with `persist_mode` and its restore token, PipeWire frames, and GStreamer for encoding. The encoder rule is below.

Web, in `apps/settings`:
- the picker gains its mode;
- new `#ready` and `#recpill` overlay routes;
- the editor gains a video mode (player, filmstrip, bar variant).

The UI follows the mock and today's tokens exactly.

### Calls made after the builder check

- **Screenshots and recordings at the same time** *(my call)*:
  - Recording has its own session, separate from the screenshot session, which doesn't change.
  - ⌘⇧2 works during a recording and during an export, and takes a normal screenshot. On Mac and Windows our recording controls are left out of it.
  - Record Screen and Edit Last Capture are greyed out while a recording or its editor is open.
  - One recording at a time.
- **Disk space** *(my call)*:
  - There's no length cap.
  - Below 2 GB free, the pill warns. Below 500 MB, the recording stops on its own and keeps what it has, then opens the editor as if stopped.
  - The tap is stored as JPEG frames at up to 15 fps with a long edge of at most 960 px, which is about 45 MB a minute.
  - Cleanup learns to delete whole `rec_*` folders on its existing schedule. With cleanup off, nothing is deleted, as for other captures.
- **OS APIs** *(my call)*:
  - Where the scap crates fall short, call the OS directly through `objc2-*` or the `windows` crate (both MIT or Apache): `SCRecordingOutput`, microphone capture, Media Foundation.
  - Patch the scap crates only when that's the smaller change.
  - Pause records the take in segments, which the export joins.
- **Token test arms** *(my call)*:
  - Every arm runs Claude Code with its default tools.
  - Arm A gets only the MP4's path. ffmpeg is installed on the test Mac, so it has a fair chance.
  - Arm B gets the 1-per-second frames, pre-extracted by the script, as image paths.
  - Arm C gets our MCP tools.
  - The question is open-ended: "The user says something in this recording looks wrong. What is it, and when?"
  - The three recordings are made with the app itself, from a fixture page with the bugs planted, so arm C has real clicks and motion data.

## Linux specifics

- **One code path for every tested desktop.** The ScreenCast portal and PipeWire work the same on GNOME and KDE, on Wayland and X11.
- **Choosing the screen.** The portal's dialog asks once. The restore token, kept per launch context as the RemoteDesktop token is today, makes later recordings silent.
  - The picker's area is then cropped from the shared display.
  - If a desktop gives no restore token, as KDE 5.27 didn't for RemoteDesktop, its dialog shows on each recording. Accepted.
- **The encoder rule.** MP4 when GStreamer has an H.264 encoder (`x264enc`, `openh264enc` or a VA-API one). Otherwise WebM (VP8, from `gst-plugins-good`, which Ubuntu installs by default) and the bar's MP4 becomes WebM. GIF is unaffected, since it comes from the tap. The `.deb` recommends the H.264 plugin packages.
- **The AppImage** uses the system's GStreamer and PipeWire libraries. It doesn't bundle them.
- **The Linux session starts with a spike on the VM.** It checks the restore token on GNOME 46 and KDE 5.27, which encoders are present, multiple displays and scale, and the AppImage library loading. The results go in `docs/checklist-results-<date>-linux-recording-spike.md`.

## Acceptance

1. **A checklist on each OS,** as for screenshots:
   - area, window and screen recordings;
   - pause, restart and discard;
   - the mic, and the mic permission denied;
   - trim, MP4 and GIF to the clipboard and to the folder;
   - Esc rules, and a failed export (a full disk);
   - multiple displays and Retina;
   - our UI not in the video;
   - agent results.
2. **The token test** (`scripts/eval/recording-tokens/`):
   - **Recordings:** three, each with a planted bug:
     - a 300 ms animation that jumps instead of easing;
     - a double click that adds an item twice;
     - a wrong number shown for a few seconds.
   - **Arms,** each asked the same question:
     - (A) only the MP4's path;
     - (B) one full-size frame per second;
     - (C) our tools.
   - **Runs:** each arm × recording runs 5 times through `claude -p --output-format json`. The test records tokens in and out, cost, time, tool calls, and whether the bug was found at the right time. A script prints the table.
   - **Pass:** C finds every bug at least as often as A and B, and uses at least 50% fewer tokens than the cheapest arm that also found it.

## Build order

1. **Shared work and the Mac** (this repo, on the Mac):
   - the model and settings;
   - the Mac recorder;
   - the picker's mode, ready and pill;
   - the editor's video mode and the background export;
   - the tap-fed GIF, contact sheet, motion, clicks and drill-down;
   - MCP;
   - Settings;
   - the token test;
   - the checklist on the Mac.
2. **Windows** (on the Windows PC): `windows.rs` and its checklist.
3. **Linux** (Windows PC VMs): the spike, then `linux.rs`, the shortcut and its checklist.

## Left to the builder

- Tap frame sizes and rates within the limits above, and the frame-difference thresholds.
- The fps of the drill-down when none is asked.
- The colours of the click ring and the outline, within today's tokens.
- The exact MCP wording.
- How the size estimate is worked out (bitrate × kept length, or GIF frames × an average size).
- Whether a crate is pinned as a git dependency or copied into `crates/`.
