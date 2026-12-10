# Checklist results: Windows screen recording, 2026-12-06

Section 16 of [manual-checklist.md](manual-checklist.md), run on debug builds of branch `claude/windows-screen-recording-b3fbd4` (up to f39f23b) with the identifier `dev.andidev.snaptocursor.wintest`, so it could run next to the installed release app. The timing checks were repeated on an optimized build of the same code (`CARGO_PROFILE_DEV_OPT_LEVEL=3`). Windows 11 Home 10.0.26300, one laptop display: 2560 × 1600 at 150 % (1707 × 1067 pt), taskbar at the bottom.

Steps were run by Claude with scripted input:
- the app's own commands, called through WebView2's DevTools port;
- `keybd_event` and `mouse_event` from a small PowerShell driver;
- UI Automation, for the tray tooltip;
- the MCP tools, called over HTTP.

The test window was a small WinForms fixture with a running clock, a moving box and a click counter. Each clip was checked by decoding frames through `get_recording_frames`.

Halfway through, the Windows Defender Firewall prompt for the debug build ("Windows Security") took the foreground. It wasn't answered, because it is a security setting. After that, plain keys went to the picker through DevTools. Global shortcuts and mouse input still went through the driver.

Steps marked **owner** need a person: the tray menu, pasting into other apps, unplugging hardware, a second display, or looking at the screen.

| # | Step | Result |
|---|------|--------|
| 1 | Start | ✅ Alt+Shift+1 opens the picker on Video. The toolbar shows Photo Alt+Shift+2 · Video Alt+Shift+1 · F Full screen · Esc cancel, and its bottom edge (991 pt) sits above the taskbar's work area (1019 pt). V and P flip the mode. Alt+Shift+2 over Video switches to Photo, and Alt+Shift+2 again closes the picker; Alt+Shift+1 does the same the other way. F and Enter in the picker take the whole display. The tray's Record Screen item: **owner**. |
| 2 | Sources | ✅ An area of 560 × 340 pt records at 840 × 510 (150 %), and the whole screen at 2560 × 1600. A window records at 938 × 618 and follows it when it moves: the fixture's clock runs on through the move. With the whole screen picked, the ready control and the pill sit above the taskbar (inset 48 pt). The pill and the outline have display affinity 0x11 (`WDA_EXCLUDEFROMCAPTURE`) while recording. ❌→✅ The first window take's frames came out sheared (finding 1), fixed in 59d2494. |
| 3 | Mic | ✅ With Mic on, the clip's audio is "mic". With the Microphone privacy switch off (NonPackaged set to Deny) and Mic on, the popover offers **Open Settings**. The recording works, its audio is "none", and the pill shows no mic icon. The switch was set back to Allow afterwards. Speech in the clip: **owner**. |
| 4 | Mic device list, unplug | The device list is covered by `win_lists_mic_devices`, and a lost mic by `win_missing_mic_records_computer_audio`. Unplugging: **owner**. |
| 5 | Computer audio | ✅ Sound played from another app is in the clip: decoded to WAV, it has a real signal (peak and per-second RMS well above silence). |
| 6 | Show clicks | ✅ With it on, a red ring shows in the video at the click and fades over 400 ms. With it off, there's no ring, and `get_latest_capture` still lists the click. ❌→✅ A click that changes nothing on screen got no ring (finding 2), fixed in fd8fd48. How the toggle looks under the mouse: **owner**. |
| 7 | Countdown | ✅ It shows "2 · Any key cancels" inside the frame, and isn't in the video. |
| 8 | Pause | ✅ About 4.5 s of pause is left out of the clip, with no frozen stretch. |
| 9 | Restart, discard under 10 s | ✅ Both act at once. |
| 10 | Restart, discard over 10 s | ✅ Both ask in the pill first. |
| 11 | Tray while recording | ✅ The tray tooltip reads "SnapToCursor · ● 0:04", read through UI Automation. The menu items and the red dot on the icon: **owner**. |
| 12 | Editor | ✅ It plays `take.mp4`. Trimming is clamped, with the handles 1 s apart. ❌→✅ It first failed with MediaError 4, because the take was looked for as `take.mov` (finding 4), fixed in 9d8902e. |
| 13 | Filmstrip | ✅ Eight thumbnails across the take. |
| 14 | Format | GIF greyed out past 30 s and "GIF has no sound" are the editor's shared web code, covered by the web tests; not re-run by hand. |
| 15 | Clipboard | ✅ The clipboard holds the MP4 as CF_HDROP and its path as text. ❌→✅ The notification said "Press ⌘V" (finding 3), fixed in b05983c. Pasting into Slack, Explorer and Claude Code: **owner**. |
| 16 | Folder | ✅ MP4 and GIF go to the chosen folder as "SnapToCursor 2026-12-06 at 02.15.01.gif" and so on. A deleted folder falls back to Downloads. With no folder chosen, the file goes to Downloads. The "(2)" name is covered by the delivery unit tests: names carry seconds, so a clash needs two exports started in the same second. |
| 17 | Esc | ✅ Under 10 s, one Esc discards, and the take's folder is gone. Over 10 s, the first Esc returns "esc_again" and the second discards and removes the folder. The close button and the clipboard afterwards: **owner**. |
| 18 | Edit Last Capture | **owner** (tray menu) |
| 19 | Agent | ✅ `get_latest_capture` returns the contact sheet, the clicks and the motion as text, the duration, size, fps, audio and the paths. `get_recording_frames` thins to 8 frames by default with "Thinned to 8 frames…", caps a larger ask at 20, and crops (300 × 150). |
| 20 | Click times | ✅ Clicks sent at screen points (500, 400) and (700, 450) are reported at (240, 240) and (540, 315) recording pixels, which is right for the area's origin at 150 %. They are 2.8 s apart, as sent. The ring is in the frames from the click to 400 ms after it. |
| 21 | Failed export | ✅ With `video.mp4` blocked by a folder, the export fails. record.json reads `failed: Access is denied. (os error 5)`, the tray tooltip reads "SnapToCursor · ⚠︎", and `get_latest_capture` says "The screen recording could not be saved: Access is denied…" with the take's path. Try again and Open in editor: **owner** (tray menu). |
| 22 | Our UI out of the video | ✅ The pill, the outline, the countdown and the Alt+Shift+2 picker opened mid-recording are in none of the frames or the contact sheet. |
| 23 | Alt+Shift+2 during a recording | ✅ Alt+Shift+2 opens the photo picker while recording and during an export; its window has affinity 0x11, and Esc closes it. Alt+Shift+1 while recording stops it and opens the editor. Whether the menu items are greyed out: **owner**. |
| 24 | Transparent windows, pill drag | **owner** (needs eyes on the screen) |
| 25 | Two displays | **owner**: only one display is attached. On one display, F and Enter take that display. `picker_key_elsewhere` and `picker_current` are the shared screenshot code that fixed the Mac's findings 7 and 8. |
| 26 | Settings shortcut | ✅ Set to Alt+Shift+3, it works at once with no restart. The picker shows "Video Alt+Shift+3", and Alt+Shift+1 does nothing. Set back to Alt+Shift+1 afterwards. |
| 27 | Older Windows | Checked by reading the code: `os_supported()` needs build 19041 (version 2004) and `GraphicsCaptureSession::IsSupported`. Without it, the tray has no Record Screen item, and Settings shows "Screen recordings need Windows 10 version 2004 or later." (f551cf5). |

## Findings

1. A window take 938 × 618 decoded with sheared rows in `frames_between`. The source reader pads those frames to 944 × 624, and it announces the new stride only with the first sample. Fixed in 59d2494 (`win_odd_width_take_decodes_straight`).
2. The click ring was drawn only into frames that Windows.Graphics.Capture delivers, and it sends none while the screen is still. So a click that changed nothing on screen had no ring. The writer now draws the rings and repaints the last frame while one fades. Fixed in fd8fd48 (`win_click_ring_shows_on_a_still_window`).
3. "Copied. Press ⌘V where you want it." showed on Windows. Fixed in b05983c.
4. The take was looked for as `take.mov` in the session and store, but on Windows it is `take.mp4`. The editor couldn't play it and exports failed. Fixed in 9d8902e.
5. Debug build only: when a recorded window closed, the take ended about 7 s later, and the take ran on to that point. Tap frames are JPEG-encoded on the event thread, and the unoptimized build falls behind, so the "source lost" event waits in the queue. On the optimized build the editor opened 0.2 s after the window closed, and the take ended at the close (3.5 s). The recorder test now checks that it is under a second (f39f23b).
6. Once, in the first window take, the fixture's clock stood still in the clip from 1.0 to 4.2 s. It didn't happen in three later window takes. The cause is unknown, and the fixture's own UI thread may have stalled.
7. Export speed. In the debug build, 6 s took 8–10 s. On the optimized build, a 10 s area exported in 1.7 s as MP4 and 4.6 s as GIF.

## Re-test after the fixes

- Finding 1: a new window take decodes straight, and follows the window as it moves.
- Finding 2: in the app, the click's ring shows in the clip from the click to 400 ms after it.
- Findings 3 and 4 are covered by unit tests, and the editor plays `take.mp4`.
- All tests pass:
  - 492 cargo unit tests;
  - the 23 hardware tests (`cargo test -- --ignored win_`);
  - 278 Settings tests and 135 phone tests.

## After the final review

A whole-branch review found three more problems, now fixed. Each fix has a test:
- Audio could lag the video by up to 150 ms (6040578).
- The recorder paced at about 20 fps instead of 30, and a frame it skipped could leave a stale picture (9f1db27).
- A window wider than 4096 px couldn't be recorded (ee685b1).

Afterwards, 499 unit tests and 24 hardware tests pass. The new sync test plays a faint hum on the speakers.
