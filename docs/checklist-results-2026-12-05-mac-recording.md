# Checklist results: Mac screen recording, 2026-12-05

Section 15 of [manual-checklist.md](manual-checklist.md), run on the release build installed in /Applications (branch `claude/screen-cost-recording-a21a38` at a6ad64f), signed with the andidev certificate. MacBook Air, built-in Retina display (1680 × 1050 pt), macOS 27.2; for step 25 an external 3440 × 1440 display at 1×.

Most steps were run by Claude with scripted input: CGEvent keys and clicks from a small driver, window captures with `screencapture -l`, and the MCP tools called over HTTP. Key presses were sent only after checking that SnapToCursor was the front app. The test page was the token test's fixture, opened in its own Chrome profile. Steps marked **owner** need a person: a human click on the tray menu, unplugging hardware, a second display, Slack, or a voice.

| # | Step | Result |
|---|------|--------|
| 1 | Start | ✅ ⌘⇧1 opens the picker on Video. The toolbar sits above the Dock and shows Photo ⌘⇧2 · Video ⌘⇧1 · F Full screen · Esc cancel. P and V flip the mode each time. Clicking a segment switches without taking anything. ⌘⇧2 over Video switches to Photo, and ⌘⇧2 again closes the picker; ⌘⇧1 over Photo switches to Video, and ⌘⇧1 again closes it. The Esc and F buttons work. The tray's Record Screen item: **owner**. |
| 2 | Sources | ✅ Window: plain outline, "Larkspur Goods - Checkout · follows the window"; the clip is the window at 2× (1920 × 1320 for 960 × 660 pt). Area: white corners, "500 × 350 · drag a corner to resize", the pill under the area. Whole screen (F): records at 3360 × 2100. ⚠️ For a whole-screen pick, the ready control and the pill sit on top of the Dock and cover its icons (finding 1). Moving the window during a recording: **owner**. |
| 3 | Mic | ✅ The permission prompt appeared once the mic entitlement was added (d4c02ae). Before that, macOS denied the mic silently and never listed SnapToCursor under Microphone. The owner allowed it, and the grant survived a reinstall. Speech in the clip: **owner** (synthetic speech from the speakers didn't show up in the mic). |
| 4 | Mic device list, unplug | **owner** |
| 5 | Computer audio | ✅ Whole screen: speech played with `say` is in the clip at −15 dB. ℹ️ A window recording captures only that app's own sound (ScreenCaptureKit's window filter), so speech from another app was missing there. |
| 6 | Show clicks | ✅ Every click toggles it at once, also under the mouse: Off reads "Show clicks off", On has the grey background. Record is red at all times, and darker under the mouse. A ring shows in the video at the click. ⚠️ The pill's width changes with "off", so the buttons shift by about 10 pt under the mouse (finding 4). |
| 7 | Countdown | ✅ 3, 2 show inside the frame with "Any key cancels"; a key goes back to ready. Left to run, the take starts at 0, and the countdown isn't in the video or the GIF. |
| 8 | Pause | ✅ The timer stops and the outline turns grey; the clip is 26.2 s with the pause left out. |
| 9 | Restart, discard under 10 s | ✅ Both act at once. Restart resets the timer to 0:01; Discard returns to idle with no editor, and the take's folder is gone. |
| 10 | Restart, discard over 10 s | ✅ "Discard 0:13? ✓ Discard \| Keep recording" and "Restart 0:24? ✓ Restart \| Keep recording" show inline. Keep recording continues; ✓ restarts at 0:01. |
| 11 | Tray menu while recording | The menu bar shows "● 0:20". The menu items: **owner** (synthetic clicks don't open the tray menu in this session). |
| 12 | Editor | ✅ Clicking the stage plays and Space pauses. Dragging the right handle scrubs: "0:00.0 – 0:19.6 · 19.7 s"; the left: "0:04.9 – 0:26.2 · 21.3 s". The handles stop 1.0 s apart. ⚠️ The label rounds the end and the length differently, e.g. "0:00.0 – 0:47.8 · 47.9 s" (finding 3). ⚠️ Once, right after Stop in the pill, the first two clicks on the editor bar did nothing until SnapToCursor was activated; it didn't happen again (finding 5). |
| 13 | Filmstrip | ✅ It covers the whole take, before and after a trim. |
| 14 | Format | ✅ GIF is greyed out at 47.9 s kept. With the mic on, GIF shows "GIF has no sound", and Done still works. ⚠️ The size estimate is far off: MP4 ≈ 19.7 MB → 0.9 MB actual, GIF ≈ 118 MB → 25 MB actual (≈ 6.6 → 6.2 MB on a small area) (finding 2). |
| 15 | Clipboard | ✅ MP4: Done closes the editor; the clipboard holds the file (furl) and its path; the file is 21.3 s with an audio track. Pasting into Slack, Finder and Claude Code: **owner**. |
| 16 | Folder | ✅ GIF to Downloads: the tray counts 10% → 98%, then "SnapToCursor 2026-12-05 at 16.11.41.gif" (960 × 672, 15 fps, 79 frames). The same-minute "(2)" case and a deleted folder: **owner**. |
| 17 | Esc | ✅ Under 10 s, one Esc discards. Over 10 s, the first Esc shows "Press Esc again to discard this recording", and the second discards. The clipboard keeps what it had, and the agent's latest capture stays the previous clip. The close button: **owner**. |
| 18 | Edit Last Capture | **owner** (tray menu) |
| 19 | Agent | ✅ `get_latest_capture`: the contact sheet, 4 clicks at the right pixels, 6 motion ranges, duration, size, fps, audio, the paths. `get_recording_frames`: 8 frames by default with "Thinned to 8 frames…", crop works, max 40 is capped at 20, and a time past the end says how long the clip is. |
| 20 | Click times | ✅ The clicks are 2.3 s apart, as sent; the ring is in the frame at the stamped time. |
| 21 | Failed export | Not reproducible as written. A full save folder falls back to Downloads, and the export itself is written to the app's data folder, so the full disk image never makes it fail. The checklist step needs another way (finding 6). |
| 22 | Our UI out of the video | ✅ The pill, outline, countdown and the ⌘⇧2 picker opened mid-recording are in none of the frames. |
| 23 | ⌘⇧2 during a recording | ✅ ⌘⇧2 opens the photo picker while recording; ⌘⇧1 stops the recording. During an export: **owner**. |
| 24 | Transparent windows, pill drag | ✅ Transparent, with no box around the controls. Clicks outside the pill reach the app below, and Chrome keeps the menu bar after Record. ⚠️ A synthetic drag on the pill didn't move it (twice): **owner** to check by hand. |
| 25 | Two displays | ✅ With an external 3440 × 1440 display at 1× above the built-in one: the picker and its toolbar follow the mouse to the external display. An area there records at 600 × 400 for 600 × 400 pt (1×), and the whole external display at 3440 × 1440; the editor opens on that display. Dragging a ready area towards the other display stops it at its own display's edge. ⚠️ With the mouse on the external display, the F key picked the built-in display; the toolbar's Full screen button picked the right one (finding 7). ⚠️ The first picker after connecting the display drew nothing on it, not even the toolbar; the second try was fine (finding 8). |
| 26 | Settings shortcut | **owner** |
| 27 | macOS 14 | Not run (no macOS 14 machine). |

## Findings

1. The ready control and pill for a whole-screen pick overlap the Dock. They should sit above it, as the picker toolbar does (`visibleFrame`).
2. The editor's size estimate is 4–20× too high for MP4 and full-screen GIF.
3. The trim label rounds the end time and the length differently.
4. The ready control changes width when Show clicks turns off and on, which moves the buttons under the mouse.
5. Once, the editor's first clicks after Stop were ignored. Not reproduced since.
6. Checklist step 21 can't produce a failed export as written.
7. With the mouse on another display, the F key takes the display of the focused picker window instead of the one under the mouse.
8. The first picker after a display is connected draws nothing on that display.

## Re-test after the fixes (cffb6c1)

- Finding 1 fixed: for a whole-screen pick on the built-in display, the ready control and the pill sit just above the Dock.
- Finding 7 fixed: F takes the display under the mouse. With the mouse on the external monitor it picked the monitor (3440 × 1440); on the built-in display it picked that one.
- Finding 8 fixed: after the monitor was reconnected, the first picker drew its toolbar on it.
- Findings 2–4 and 6 are covered by unit tests; they weren't re-checked by hand.
