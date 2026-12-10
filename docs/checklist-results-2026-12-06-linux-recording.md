# Checklist results: Linux screen recording, 2026-12-06

Section 17 of [manual-checklist.md](manual-checklist.md), run on debug builds of branch `claude/linux-screen-recording` on the VirtualBox VM (Ubuntu 24.04.5, GNOME 46, one 1280 × 800 display at 100 %, Ubuntu's dock on the left, top bar 29 pt). The app ran as `SnapToCursor-dev`, started from the build tree in an autostart-like scope.

Steps were run by Claude with scripted input, as for the [Linux screenshots](checklist-results-2026-12-04-linux-screenshots.md):
- keys through VirtualBox's `keyboardputscancode`, the mouse through its absolute pointer, and the screen through `screenshotpng`;
- the session's tools over SSH (`pw-link`, `wl-paste`, `xclip`, `gsettings`, `ffprobe`, `ffmpeg`);
- the MCP tools, called over HTTP.

The test window was a small GTK fixture with a running clock, a moving box and a click counter. A virtual PipeWire source (`vmic`) stood in for a microphone.

Two displays were run with a second VirtualBox display of 2400 × 1350 to the right of the first. The AppImage (step 28) was built in WSL and run on the VM from the home folder. KDE Plasma on Wayland was run after the final review's fixes, from an AppImage built in WSL at 7c81d3a, on the VM's older snapshot that has Plasma's Wayland session (Plasma 5.27.11, xdg-desktop-portal-kde 5.27.11, GStreamer 1.24.2, one 1280 × 800 display, the panel at the bottom): see that section.

## GNOME on Wayland

| # | Step | Result |
|---|------|--------|
| 1 | Start | ✅ Alt+Shift+1 opens the picker on Video, with the toolbar at the bottom centre. F takes the whole screen. ❌→✅ The tray's Record Screen item put the closing menu into the picker's frozen frame; it now waits out the menu's fade, as Take Screenshot does (finding 10). |
| 2 | Sources | ✅ An area of 500 × 300 records at 500 × 300, and the whole screen at 1280 × 800, with no pill and no outline. Window recording isn't offered on Linux. The portal: the first recording shows GNOME's "Share Screen" (Remember this selection ticked). Cancel shows "Couldn't start the recording: the screen share was refused (Cancelled)" and leaves no folder. Share saves the token, and later takes skip the dialog. ❌→✅ The first frames held the dialog fading out (finding 5). GNOME's own Stop sharing button in the top bar ends the take within 0.3 s, and the editor opens. |
| 3 | Mic | ✅ With `vmic` present, Mic on records it (links `vmic:capture_*`), next to computer audio. ❌→✅ With no capture device, Mic on recorded the speakers' monitor, so computer audio came in twice (finding 7). Now the mic doesn't open, the log says why, and the take has computer audio only. |
| 4 | Mic device list, unplug | Not run (no hardware). |
| 5 | Computer audio | ✅ An 880 Hz tone at half volume played during the take peaks at −5.9 dB in the clip. |
| 6 | Show clicks | ✅ Not offered on Wayland. `get_latest_capture` says clicks aren't recorded on Wayland. |
| 7 | Countdown | ✅ "3 · Any key cancels" inside the frame, and the take starts after it. |
| 8 | Pause | ✅ The outline turns grey, the pill shows play, and the time stops. |
| 9 | Restart, discard under 10 s | ✅ Restart at 0:08 starts a new take at once (0:01). |
| 10 | Restart, discard over 10 s | ✅ In the pill: "Discard 0:19?" with Discard and Keep recording. Keep recording goes on, Discard leaves no folder. Without a pill (whole screen), the tray's Discard asks in a dialog, "Discard 0:30?". Restart while it shows opens no second dialog (finding 1 of the Task 7 review). On Cancel the dialog is in the kept clip (0:32–0:52), as expected on Wayland. |
| 11 | Tray while recording | ✅ GNOME's top bar shows "● 0:02" next to the icon, which gets a red dot. The menu reads "Recording · 0:21" with Stop Recording, Pause, Restart and Discard. |
| 12 | Editor | ✅ It plays the take, with a WebM label. Trimming 1.9–5.3 s exports 3.398 s. ❌→✅ First there was no video and no filmstrip (finding 4). |
| 13 | Filmstrip | ✅ Eight thumbnails across the take. |
| 14 | Format | ✅ WebM and GIF without plugins-bad; GIF greys out past 30 s with a hint, and says "GIF has no sound" with audio. With openh264 and plugins-bad's parsers on the plugin path: MP4, written as H.264 with Opus (no AAC encoder was present). Settings reads WebM without an H.264 encoder (Task 7 review, 9558227). |
| 15 | Clipboard | ✅ `text/uri-list`, `x-special/gnome-copied-files` and the path as text. The notification reads "Copied. Press Ctrl+V where you want it." Ctrl+V in Files pastes `video.webm`. Slack and Claude Code: **owner**. |
| 16 | Folder | ✅ GIF and WebM go to Downloads. With Downloads deleted, the notification reads "Couldn't save the recording: The folder Downloads is gone. Choose…", and the tray offers Try again and Open in editor; Try again after restoring the folder saves it. |
| 17 | Esc | ✅ Under 10 s and untrimmed, one Esc discards. Over 10 s, the first Esc shows "Press Esc again to discard this recording" and the second discards. The clipboard keeps what it had before. |
| 18 | Edit Last Capture | ✅ It reopens the last take. |
| 19 | Agent | ✅ `get_latest_capture` returns the contact sheet, "clicks aren't recorded on Wayland" and the motion list. `get_recording_frames` returns frames for a range. |
| 20 | Click times | See GNOME on Xorg. |
| 21 | Failed export | ✅ Via the deleted folder (step 16), and with `mkdir video.webm/block` in the take's folder: the export fails, the notification and the tray say so with ⚠, and Try again after removing the block saves it. |
| 22 | Our UI out of the video | ✅ The outline sits outside the area, the pill beside it, and none on a whole screen. ❌→✅ The ready control was in a whole-screen take's first frame (finding 6). |
| 23 | Alt+Shift+2 during a recording | ✅ The screenshot picker opens; it and its fade-out are in the clip, as expected. Alt+Shift+1 stops a take. |
| 24 | Pill placement | ✅ Under the area, with its 12 pt gap. An area just under the top bar (400,35–900,745) puts the pill to its right, centred. An area reaching towards the dock (350,40–1270,790) has no pill, because the left place would sit on the dock. ❌→✅ The pill couldn't be placed at all (finding 3). |
| 25 | Two displays | ✅ An area on either display records there, and the pill stays on the area's display; in the ready state an area stops at its display's edge. ❌→✅ F and Enter took the display whose overlay had the keyboard, not the one under the pointer (finding 9). A share remembered for one display asks again for the other. With two identical VirtualBox displays (same make, no serial), GNOME restores both tokens onto the first, so the second display asks each time. |
| 26 | Settings shortcut | ✅ Alt+Shift+3 rewrites GNOME's custom shortcut (`<Shift><Alt>3`, `--record`), and the picker shows "Video Alt+Shift+3". Set back to Alt+Shift+1. |
| 27 | Unsupported | ✅ With no GStreamer plugins, the tray has no Record Screen, the record shortcut isn't set, and Settings shows the Linux line (0aad556). |
| 28 | AppImage | ❌→✅ Built in WSL (Ubuntu 24.04), 87 MiB. At first it had no Record Screen (it couldn't find the system's GStreamer plugins, finding 11) and ran as `exe` (finding 12). Now it runs as `snaptocursor` with the system's libgstreamer and plugins; the tray has Record Screen, the record shortcut points at the AppImage, the portal dialog shows, a 560 × 350 take plays in the editor, and Done puts it on the clipboard. GNOME's screen-sharing indicator goes when the app quits. |
| 28 | AppImage built on Ubuntu 22.04 (GStreamer 1.20), the release CI's output, on 24.04 | Not run: there is no 22.04 build environment here without installing one. **Before release**: run the release workflow's AppImage on the VM as in step 28 (`/proc/<pid>/maps` shows the system's libgstreamer, Record Screen is there, a take plays in the editor). |
| 28 | AppImage after a self-update | Not run as an update (nothing was published). The re-exec's marker is now the AppImage's mount (`SNAPTOCURSOR_SYSTEM_GST=/tmp/.mount_…`, seen on Plasma), so the new AppImage the updater starts re-execs too (fix F1, unit-tested). |
| – | No AppIndicator | ✅ Settings opens and says the icon can't show. A whole-screen take has no pill and no tray; Alt+Shift+1 stops it. |
| – | Cold start | ✅ With the app quit, Alt+Shift+1 starts it with `--record` and the picker opens on Video. |
| – | VP8 threads | Can't be tested in a VM: the encoder runs one thread under a hypervisor. |

## GNOME on Xorg

| Step | Result |
|------|--------|
| Portal | ✅ With the Wayland session's token, no dialog. Without one, GNOME's Share Screen dialog opens at the top left; Share saves the token, and the first frame is clean. |
| Clicks and rings | ✅ The ready control has Show clicks. Clicks go through to the app below; `record.json` lists them at area pixels (180, 160 …), and the export draws the ring there at 3.2 s. |
| Tray | ✅ "● 0:03" and the red dot, the same menu. |
| Editor | ✅ It opens centred. GNOME showed "“SnapToCursor Recording” is ready" (X11 focus-stealing prevention), but the editor was on top and took clicks. |
| Clipboard | ✅ The same targets through `xclip`; Ctrl+V in Files pastes `video.webm`. |

## KDE Plasma

| Step | Result |
|------|--------|
| Plasma X11 | ❌→✅ Record fails: KDE's portal shares the screen only on Wayland (`zkde_screencast_unstable_v1 does not seem to be available`), and the message said "Portal request didn't succeed with no information". It now says to use a Wayland session (d1183c9; seen live with F8 from the picker). The picker and the ready control sit above Plasma's panel. |
| Plasma X11, unsupported up front | Not run live. Since the final review, recording is off on Plasma X11 from the start (no Record Screen, no record shortcut), and Settings shows "KDE Plasma shares the screen only in a Wayland session: log in to Plasma (Wayland)" (7834c35; unit and web tests). |

Plasma on Wayland, run from the AppImage:

| Step | Result |
|------|--------|
| Start | ✅ The portal answered after the app's start, and Record Screen joined the tray menu then (log: "the ScreenCast portal answered; recording is on"). Plasma Wayland gives apps no global shortcuts, so the tray's Record Screen opened the picker on Video, with its toolbar above the panel. The AppImage maps the system's libgstreamer, and its marker is its mount (`SNAPTOCURSOR_SYSTEM_GST=/tmp/.mount_SnapToFPPjnh`). |
| Portal dialog | ✅ The first take shows KDE's "Screen Sharing — Portal" dialog, with one tile per output ("New Virtual Output" and "Virtual-1-unknown") and "Allow restoring on future sessions" ticked. Picking Virtual-1-unknown and Share starts the take; the next take starts without the dialog. KDE's own screen-casting icon shows in the panel while recording and goes after. |
| Area | ✅ A 500 × 270 area at (300, 450) records at 500 × 270; the clip's frames hold the area only, with the cursor, and neither the outline nor the pill. |
| Pill above the panel | ✅ With room under the area, the pill sits under it, above the panel (pill at y 736, panel from 757). With the area reaching to 720, it sits above the area. The outline sits just outside the area. |
| Work-area windows | ✅ With the session's environment (`XAUTHORITY` set, as for an autostarted app), the ready control, the outline and the pill line up with the area. See the open observation on an app started without `XAUTHORITY`. |
| Tray | ❌ The icon gets the red dot, and the menu is the same. The time isn't shown: Plasma ignores the AppIndicator label (`XAyatanaLabel` reads "● 0:31"), and the tooltip stays "snaptocursor" (finding 13). The time is in the pill. |
| Editor | ✅ It plays the take (WebM), with the filmstrip. |
| Clipboard | ✅ Done: `text/uri-list` with `video.webm`, `x-special/gnome-copied-files` and the path as text (`wl-paste`), and the notification "Recording copied. Copied. Press Ctrl+V where you want it." |
| Record command while the dialog is up | ✅ `--record` while KDE's dialog was up, then Share: no take and no editor, and the take's folder is gone (fix m1). |
| Not run on Plasma | Mic, computer audio, countdown, pause, restart and discard, GIF and folder export, Esc rules, Edit Last Capture, agent tools, failed export, two displays, the Alt+Shift+2 picker during a take: the same code as on GNOME, not repeated on Plasma. |

## Findings

1. tao panicked on the first take: click-through was set before the GTK window existed. Fixed in b078cf6.
2. GNOME places a Wayland window as big as the work area at the work area's corner, so the ready control and the outline sat 66 × 29 pt off, and the outline ran into the recorded area. The windows now cover the work area, and the pages draw in it. Fixed in b078cf6.
3. The pill couldn't be placed on Wayland. Its window now covers the work area, and the page draws the pill where Rust puts it, clear of the top bar and the dock; an input region passes clicks around it. It can't be dragged on Linux. Fixed in b078cf6 and cec6b5d.
4. WebKitGTK's `<video>` can't play a custom scheme (`rec://`). The editor now plays the take over HTTP on 127.0.0.1, with a random port and a secret path. Fixed in 78d0250.
5. The first frames after the portal dialog showed it fading out. Fixed in 788247e.
6. A whole-screen take's first frame showed the ready control. Fixed in aef60c1.
7. With no capture device, the "default" mic is the speakers' monitor, so computer audio was recorded twice. Fixed in a38c863.
8. Plasma X11 can't share the screen, and said so badly. Fixed in d1183c9.
9. With two displays, F and Enter went to the overlay that had the keyboard, so they could take the display the pointer wasn't on. They now take the display under the pointer, through GDK's pointer surface. Fixed in 2324f6c.
10. The tray's Record Screen opened the picker while the menu was still fading, so the menu was in the frozen frame. It now waits out the fade, like Take Screenshot. Fixed in 21701ea.
11. The AppImage couldn't record: its AppRun put only the bundle's plugin folder on GStreamer's path, so the system's plugins weren't found. The re-exec now adds the system's folder. Fixed in 7cd557f.
12. The AppImage's re-exec ran `/proc/self/exe`, so the process was named `exe`. It now runs its own path. Fixed in 594d478.
13. Plasma shows no recording time in the tray: it ignores the AppIndicator label that GNOME shows next to the icon, and the tooltip is the app's name. Only the red dot shows that it records. Not fixed; the README and the checklist now say so.

The final review's fixes: the AppImage re-execs after a self-update (5085f40); the portal is asked off the main thread and again until it answers, and a take's start waits for its answer (820d594, 2e55df7); the record shortcut or Stop while a take starts cancels it (a1b65fa); Plasma X11 is unsupported up front (7834c35); a stale record shortcut says why recording is off (5595cea); unseen clicks say "Wayland" only on Wayland (a53c55c).

The Task 7 review's minors: two tray dialogs (6a5276a), the pill gap above the bottom (eb593f1), the work area (cec6b5d), the unsupported copy (0aad556), and the WebM label in Settings (9558227).

## Open observations

- Twice, early on, a take came out at 13.87 s with the stop seemingly 6–8 s late. Four timed runs later stopped within 0.3 s.
- Once, Enter right after dragging an area didn't start the take; clicking Record did.
- Enter on a focused button (Mic, WebM) presses that button rather than Record or Done. This is by design (`Ready.tsx`, `VideoEditor.tsx`) and the same on every platform.
- A GNOME record shortcut left from an earlier run did nothing, without a word, when recording was unsupported. It now shows a notification saying why (5595cea).
- On Plasma Wayland, an app started without `XAUTHORITY` (from an SSH shell, not from the session) can't read the work area through Xwayland. Its control windows are then as big as the screen, Plasma moves them up by half the panel's height, and the outline sat 22 pt above the area, so its bottom edge was in the clip. Started from the session (autostart, the menu), `XAUTHORITY` is set and they line up.
- The VM had kernel RCU stalls twice (logind's watchdog ended the session once, and Plasma locked once). They are the VM's, not the app's.
- Exporting a 60 s whole-screen take took 20–25 s on the debug build in the VM.
- Alt+Shift+1 pressed while the portal dialog was up stopped the take as soon as it started, leaving a clip of about 0.2 s. It now cancels the starting take (a1b65fa; seen on Plasma).
- A whole-screen take across both displays started 4–5 s after Share on the debug build in the VM.
- The AppImage uses the data folder `SnapToCursor` (not `SnapToCursor-dev`) and rewrites GNOME's shortcuts to its own path.
