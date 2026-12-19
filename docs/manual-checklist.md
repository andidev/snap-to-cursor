# Manual checklist (phases 1 and 2)

`e2e/run.sh` already automates these on a real iPhone, in Chrome and Safari: pairing, photo, decline, cancel, video, liveness and unpair; and, for captures you send yourself (no agent request open), saving to a custom folder, copying in paste mode (dry-run: no keystroke), `get_latest_capture` and the "Goes to" toggle. Read [`e2e/README.md`](../e2e/README.md) for setup. Run it first:

```sh
E2E_BROWSERS="chrome safari" e2e/run.sh
```

This checklist covers only what that run can't check. Do it on the iPhone in Chrome first, then Safari where an item involves the phone page.

Before you start:
- The Mac and iPhone are on the same Wi-Fi.
- The phone is paired. Its page is bookmarked from the pairing QR code, so the bookmark uses `http://<LocalHostName>.local:47800/?t=…`.
- Only one SnapToCursor is running. Items 1–4 and 7–12 work with the debug build (`apps/desktop/src-tauri/target/debug/snaptocursor`) or the release install. Items 5 and 6 need the release install. A debug build run from a terminal asks for Files and Folders access as that terminal, so do items 9, 10 and 12 with the release install if you want to see SnapToCursor's own prompt. A debug build keeps its data in `~/Library/Application Support/SnapToCursor-dev` (the release app uses `SnapToCursor`), so it has its own pairing and its own internal copies of captures: pair the phone with it again, and switch back to the release pairing afterwards.
- An MCP client is set up: the Claude Code CLI with `snaptocursor` → `http://127.0.0.1:47801/mcp`, for example.

Mark each item `[x]` on pass. On fail, write what you saw under it.

---

## 1. A request while the phone page is closed shows a macOS notification

Steps:
1. On the iPhone, close the SnapToCursor tab, or quit the browser. Wait about 30 s, until Settings shows "No phone connected".
2. From the MCP client, ask: "Call the snaptocursor request_photo tool with prompt 'notification check' and timeout_seconds 60."

Expected:
- A macOS notification appears within a few seconds, titled "An agent is asking for a photo", with the body "notification check".
- The first time, macOS may ask to allow notifications for SnapToCursor. Allow it, then repeat. A debug build run from the terminal may not show notifications. If it doesn't, check with the release install.
- Opening the phone bookmark shows the request card. Decline it.
- Open Settings, close it, then ask for a photo from an agent with no phone connected: the banner shows.

- [ ] Chrome  - [ ] Safari (the notification is on the Mac, so the browser only matters for the card that follows)

## 2. Mac IP change, and the `.local` bookmark still works

Steps:
1. Open the phone page from the bookmark. The badge says "Connected".
2. On the Mac, note the IP: `ipconfig getifaddr en0`.
3. Renew the DHCP lease: System Settings → Wi-Fi → Details… → TCP/IP → Renew DHCP Lease. Or turn Wi-Fi off and on, if the router hands out a different address that way. To force a new address, give the Mac a different reserved IP in the router first.
4. Check the IP again.
5. Watch the phone page. Then send a request from the MCP client: `request_photo` with prompt "ip change check".

Expected:
- If the IP changed, the page shows "Reconnecting…" and then "Connected" again by itself within about 30 s. No reload is needed.
- The request card appears in under 2 s. Decline it.
- Closing the tab and opening the bookmark again loads the page and shows "Connected". The `.local` name resolves to the new IP.
- Write down whether the IP really changed. If it didn't, the item is inconclusive, not a pass.

- [ ] Chrome  - [ ] Safari

## 3. Quit the Mac app: stdio and HTTP clients

The stdio shim (`snaptocursor --mcp-stdio`) starts the app with `open -b dev.andidev.snaptocursor` when a stdio session begins and the app isn't running. So the not-running message shows when the app goes away **during** a session.

Steps (stdio):
1. Configure a stdio client with the "Copy stdio config" from Settings: `command` is the binary, `args` is `["--mcp-stdio"]`.
2. Start a session in it, and check that the tools are listed.
3. Quit SnapToCursor from the tray: Quit.
4. In the same session, call `request_photo` with prompt "quit check".

Expected (stdio):
- The call returns a tool error with the text "SnapToCursor isn't running. Open it from Applications, then try again."
- It does not hang. Expect an answer within about 5 s.
- Optional: with `SNAPTOCURSOR_NO_LAUNCH=1` set in the client's env, a fresh session started while the app is quit gets the same message instead of launching the app.

Steps (HTTP):
1. With the app quit, start an HTTP client (`snaptocursor` → `http://127.0.0.1:47801/mcp`), or check `/mcp` in Claude Code.

Expected (HTTP):
- The client shows the server as failed or disconnected. `curl -s -m 3 http://127.0.0.1:47801/mcp` fails with "connection refused".
- After you reopen the app, the client reconnects, or does after `/mcp` → reconnect.

- [ ] stdio  - [ ] HTTP

## 4. A second launch focuses Settings

Steps:
1. With SnapToCursor running and Settings closed, launch it again: `open -b dev.andidev.snaptocursor` (release), or run `target/debug/snaptocursor` a second time (debug).
2. Repeat with Settings open but behind other windows.

Expected:
- No second tray icon appears, and the second process exits.
- The Settings window opens or comes to the front.

- [ ] closed → opens  - [ ] behind → focused

## 5. Reboot: the app starts at login (release install only)

Debug builds never register a login item, so this needs the release install from item 6.

Steps:
1. Install the release app (item 6), launch it once from /Applications, and check that Settings shows "Open at login" on.
2. Check System Settings → General → Login Items & Extensions. SnapToCursor is listed.
3. Reboot and log in.

Expected:
- The SnapToCursor tray icon appears without a manual launch.
- There is no Dock icon.
- The MCP endpoint answers: `curl -s -o /dev/null -w '%{http_code}\n' -m 3 http://127.0.0.1:47801/mcp` prints an HTTP status, not a connection error.
- Turn "Open at login" off in Settings and reboot again. The app does not start.

- [ ] starts at login  - [ ] toggle off is respected

## 6. Install the release `.app` and re-point the MCP config

Steps:
1. Quit any running SnapToCursor (debug or release).
2. Build it: `scripts/build-mac.sh` from the repo root. It signs with the Apple Development certificate of team JY279B9GCP (override with `SNAPTOCURSOR_TEAM_ID`), so macOS keeps the Accessibility permission across updates. The first time, macOS asks whether `codesign` may use the key: click Always Allow. Without that certificate it signs ad-hoc, like `npx -y pnpm@12.26.0 build`; then every update needs Accessibility again: run `tccutil reset Accessibility dev.andidev.snaptocursor` and allow it once more.
3. Copy `apps/desktop/src-tauri/target/release/bundle/macos/SnapToCursor.app` to `/Applications`.
4. The build is not notarized, so Gatekeeper may block the first open of a downloaded copy (the release `_macOS.zip`). Right-click → Open, or System Settings → Privacy & Security → "Open Anyway". If it's quarantined, run `xattr -dr com.apple.quarantine /Applications/SnapToCursor.app` instead.
5. Launch it from /Applications.
6. MCP config:
   - HTTP clients: no change. The URL stays `http://127.0.0.1:47801/mcp`.
   - stdio clients: set `command` to `/Applications/SnapToCursor.app/Contents/MacOS/snaptocursor`, with `args` `["--mcp-stdio"]`. Settings → "Copy stdio config" shows this path when run from /Applications.
7. Repeat the Task 7 manual check: from each client, call `request_photo` and take the photo on the phone; then `request_video`; then a decline.

Expected:
- The app runs from /Applications, with a tray icon and no Dock icon.
- Both the HTTP and stdio configs list the four tools and return captures.

- [ ] installed and opens  - [ ] HTTP works  - [ ] stdio works

## 7. A real Mac Wi-Fi outage

The e2e liveness check only fakes this, by pausing SSE writes. The device tunnel runs over Wi-Fi, so a real Mac outage can't be automated. You can do it with the iPhone on USB, or by toggling the iPhone's Wi-Fi.

Steps:
1. Open the phone page. The badge says "Connected".
2. Turn the Mac's Wi-Fi off from the menu-bar Wi-Fi control. Wait 30 s.
3. Note what the phone page shows.
4. Turn the Mac's Wi-Fi back on.
5. Send `request_photo` with prompt "wifi outage check".

Expected:
- Within about 15–20 s of the outage, the page shows "Reconnecting…". Settings shows "No phone connected"; the Mac drops the TCP connection after about 15 s.
- After Wi-Fi is back, the page returns to "Connected" by itself, without a reload.
- The new request's card appears in under 2 s. Take the photo, and the call returns it.
- Also try an outage while a request is already pending. The card is still listed after the reconnect.

- [ ] Chrome  - [ ] Safari

## 8. Paste at cursor into a real app

e2e runs paste mode in dry-run, so it never posts a keystroke. This item checks the real paste, with the release install or a debug build. Use your own apps, and keep a scratch window in front.

Before you start:
- SnapToCursor's Settings → "Captures you send" has "Paste at cursor" selected; the phone's "Goes to" shows the same.
- Settings → "Permissions" shows Accessibility allowed. If it isn't, the first paste copies only and the phone says "Copied on your Mac. Press ⌘V to paste. To paste automatically, allow Accessibility in SnapToCursor's Settings." Allow it, then repeat.
- **After updating SnapToCursor you may need to allow it again.** macOS ties the Accessibility grant to the app's signature. An unsigned or ad-hoc build that changed keeps its row in System Settings → Privacy & Security → Accessibility, switched on, but it no longer works. Remove the row with "−", then allow SnapToCursor again.

Steps:
1. **Claude Code CLI in Terminal, photo.** Put the cursor in a Claude Code prompt in Terminal. On the phone, tap the camera button → Use Photo.
2. **A chat app, photo.** Put the cursor in a message field in a chat app (Messages, Slack, or similar; don't send). Send a photo from the phone.
3. **A video into Terminal.** Put the cursor in a Claude Code prompt in Terminal. On the phone, tap the video button, a few seconds, Use Video.
4. **Locked Mac.** Put the cursor in a scratch window, then lock the Mac (Ctrl-⌘-Q). Send a photo from the phone. Unlock the Mac and press ⌘V in the scratch window.

Expected:
- 1: The phone shows "Pasted into Terminal". Claude Code shows an attached image. SnapToCursor posted Ctrl+V, which is how Terminal apps paste an image.
- 2: The phone shows "Pasted into <app>". The image appears in the message field. SnapToCursor posted ⌘V.
- 3: The phone shows "Pasted into Terminal". The video's file path is pasted as text (a video always gets ⌘V).
- 4: The phone shows "Copied on your Mac. Unlock it and press ⌘V to paste.", not "Pasted into …". No keystroke reaches the lock screen. After unlocking, ⌘V pastes the photo.
- [ ] Terminal photo (Ctrl+V)  - [ ] chat app photo (⌘V)  - [ ] Terminal video (path)  - [ ] locked Mac (copy only)

## 9. Save to folder, default Downloads, end to end

e2e never sends a capture to Downloads, so your real ~/Downloads is only written here.

Steps:
1. In Settings → "Captures you send", click **Use Downloads** if it's there, so no custom folder is set. On the phone, tap the **Downloads** side of "Goes to" once. Settings shows "Save to folder", with Folder: Downloads.
2. With no agent request open, tap the camera button and send a photo.
3. The first write to ~/Downloads may show the macOS "Files and Folders" privacy prompt ("SnapToCursor would like to access files in your Downloads folder"). While it's open, the phone stays at "Sending… 100%". Wait a few seconds before you answer, and check that it does.
4. Click Allow.
5. Send a video.
6. Optional, to see the Deny path: in System Settings → Privacy & Security → Files and Folders, turn off Downloads Folder for SnapToCursor (or reset it with `tccutil reset SystemPolicyDownloadsFolder dev.andidev.snaptocursor` for the release install, and click Don't Allow on the next prompt). Send a photo. Turn it back on afterwards.

Expected:
- 3: The phone waits at "Sending… 100%" until the prompt is answered, then shows the result. It doesn't time out or show an error while the prompt is open.
- 4–5: The phone shows "Saved to Downloads". ~/Downloads holds `SnapToCursor YYYY-MM-DD at HH.MM.SS.jpg` and `….mov`, in local time.
- 6: The phone shows "SnapToCursor can't write to Downloads." with a **Try again** button. After you turn access back on, Try again saves it.
- Ad-hoc signed rebuilds look like a new app to macOS, so the prompt may come back after an update. That's expected; allow it again.

- [ ] waits at "Sending…" during the prompt  - [ ] saved photo and video  - [ ] Deny message

## 10. Custom folder in ~/Documents or ~/Desktop

Steps:
1. In Settings → "Captures you send", choose **Save to folder**, click **Change…** and pick a new folder inside ~/Documents (or ~/Desktop), for example `~/Documents/SnapToCursor test`.
2. Settings shows the folder's name. On the phone, the folder side of "Goes to" now shows the same name in place of Downloads, and is selected.
3. Send a photo from the phone. If macOS shows the "Files and Folders" prompt for Documents (or Desktop), click Allow.
4. Click **Show in Finder** on the Folder row, and the menu bar's **Open save folder**. Both open `SnapToCursor test`.
5. Delete the folder in Finder, then send another photo.
6. Click **Use Downloads** in Settings.

Expected:
- 3: The phone shows "Saved to SnapToCursor test", and the file is in that folder.
- 5: The phone shows "The folder SnapToCursor test is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings." The photo is in ~/Downloads.
- 6: The phone's folder side shows "Downloads" again, and the mode stays on "Save to folder".

- [ ] saved into the chosen folder  - [ ] Show in Finder and Open save folder  - [ ] gone folder falls back to Downloads  - [ ] Use Downloads

## 11. Both Open System Settings buttons

Steps:
1. In Settings → "Permissions", click **Open System Settings** on the Accessibility row.
2. Back in Settings, click **Open System Settings** on the Notifications row.

Expected:
- 1: System Settings opens at Privacy & Security → Accessibility, with SnapToCursor in the list.
- 2: System Settings opens at Notifications. SnapToCursor is listed once it has shown a notification (item 1).
- The Notifications row says "Not asked yet" or "Allowed" with no warning above it. Only "Denied" shows the "Notifications are off" warning.

- [ ] Accessibility pane  - [ ] Notifications pane

## 12. File button: screenshots and other files

e2e can't drive the iOS file picker, so the File button is only checked here. Use the release install or a debug build, with Cursor open and a scratch prompt in front.

Before you start:
- Settings → "Captures you send" has "Paste at cursor" selected (Accessibility allowed, as in item 8); the phone's "Goes to" shows the same.
- A PDF named `report.pdf` is in Downloads on the iPhone (Files app), and the newest item in Photos is a screenshot.

Steps:
1. **Screenshot.** Put the cursor in a Cursor chat prompt. On the phone, tap **File** → Photo Library, pick the newest screenshot.
2. **PDF, Paste.** With "Goes to" on Paste, tap **File** → Choose File, pick `report.pdf` from Downloads. Write down what Cursor did: took the file as an attachment, or pasted its path as text.
3. **PDF, Folder.** Set "Goes to" to the save folder (it shows the folder's name, e.g. Downloads). Send `report.pdf` again the same way, then send it a second time.
4. **Progress.** While a File send is in flight (a large file helps), watch the File button.

Expected:
- 1: The phone shows "Pasted into Cursor". The screenshot appears in the prompt as an image.
- 2: The phone shows "Pasted into Cursor". Result to record: Cursor attaches the file / Cursor pastes the path (circle one): ______
- 3: The phone shows "Saved to <folder>". The save folder holds `report.pdf` under its own name, and after the second send also `report (2).pdf`. Neither is named like a `SnapToCursor YYYY-MM-DD …` capture.
- 4: The progress ring around the File button is clearly visible and fills as the file goes.

- [ ] screenshot as image  - [ ] PDF with Paste (recorded: file / path)  - [ ] `report.pdf` and `report (2).pdf` in the folder  - [ ] File progress ring visible

## 13. Known limit: video quality

Videos from the phone page are 360×480. That is the quality iOS gives `<input capture>` video, and the page can't raise it. The frames an agent gets from `request_video` or `get_latest_capture` are that size, and blurry when there's motion. This isn't a failure; note it only if it gets worse.

## 14. Mac screenshots

The picker and editor are unit-tested, but capturing the real screen, the displays and the permissions are only checked here. Use the release install. Run the dev build from a terminal for the log lines in steps 3 and 12. Results from the first run: [checklist-results-2026-12-04-screenshots.md](checklist-results-2026-12-04-screenshots.md).

Before you start:
- macOS 14 or later, Screen Recording allowed (except in step 10).
- For steps 1–2 and 11: a second display. A 1× display next to the built-in Retina one covers step 2 too.

Steps:
1. **Two displays.** With the second display left of the main one, then above it: ⌘⇧1, take each display whole (click its outer edge), an area on each, and drag an area from one display across onto the other.
2. **Retina and 1×.** Check the sizes of the images from step 1.
3. **Settings open.** With Settings open, take the whole screen.
4. **Full screen.** Put an app in full screen, then take the first screenshot on that Space.
5. **Marks.** Draw marks in every colour on a dark area and on a red one.
6. **Paste.** Take a screenshot to the clipboard, press Done, and ⌘V into Claude Code in a terminal, Cursor, Slack, Mail and a browser chat box.
7. **Folder.** Switch the editor to a custom folder and press Done. Delete that folder, then take another one and press Done.
8. **Esc.** Copy some text, take a screenshot, press Esc. Take another one, copy different text while the editor is open, press Esc.
9. **Shortcut again.** With the editor open, press ⌘⇧1.
10. **Agent.** After Done, ask an agent to call `get_latest_capture`.
11. **Display added.** Connect a display while SnapToCursor runs, then ⌘⇧1.
12. **Quit.** With the editor open, choose Quit from the menu bar icon.
13. **No permission.** Turn Screen Recording off for SnapToCursor, quit and reopen it, then press ⌘⇧1. Then use Settings' **Open Settings** button.
14. **Small swatches.** On a 1× display, select a mark and look at its menu.
15. **Text and the cursor.** On a Retina and on a 1× display, take a screenshot bigger than half the screen. Draw an arrow. Type a long line of text at each size, then one that runs past the right edge, then press Enter until the lines go past the bottom. Draw another arrow.
16. **Windows that hide when they lose focus.** Open iTerm2's hotkey window (or Spotlight, or a menu bar popover), then press ⌘⇧1 and take the whole screen. Then press ⌘⇧1, and Esc as soon as the picker shows.

Expected:
- 1: A picker on each display. Each pick opens the editor on its own display. A drag across stops at the edge of the display it started on, and still opens the editor.
- 2: Retina images have twice the pixels of the points picked; 1× images have the same.
- 3: Settings is in the screenshot; the log has no "grab: no picker overlay listed yet".
- 4: The picker and editor show on the full-screen Space, and the image has no picker corner brackets in it.
- 5: Every colour reads on both.
- 6: Each app gets the marked-up image (Claude Code shows `[Image #1]`).
- 7: The first is saved in the custom folder; the second goes to Downloads, and a notification says the folder is gone.
- 8: The first Esc puts the copied text back; the second keeps the different text.
- 9: The open screenshot is finished (copied or saved) and a new picker shows.
- 10: The agent gets the marked-up image.
- 11: The new display gets a picker, and its picks work.
- 12: The app quits, the screenshot being edited is deleted, and the clipboard holds what it did before.
- 13: ⌘⇧1 shows SnapToCursor's own message about the permission, not a broken picker; Settings warns that Screen Recording is off; Open Settings opens the right pane, with SnapToCursor listed.
- 14: Each colour dot sits in the middle of its ring.
- 15: Each arrow starts and ends where the pointer went down and up. While typing, the caret sits right after the last letter; text past an edge is cut off, and nothing else moves: the caret stays off with the text, the mark's menu stays by it, and the arrow after lands under the pointer.
- 16: The window is in the image whole, not half faded or slid away; the log has "shortcut→overlay focused" after "shortcut→frozen ready". Esc closes the picker.

- [ ] two displays  - [ ] Retina and 1×  - [ ] Settings in the image  - [ ] full screen  - [ ] colours  - [ ] paste in each app  - [ ] folder and fallback  - [ ] Esc  - [ ] shortcut again  - [ ] agent  - [ ] display added  - [ ] quit  - [ ] no permission  - [ ] swatches  - [ ] text and the cursor  - [ ] windows that hide

## 15. Mac screen recording

Recording is built and unit-tested, but capture, the permissions, the transparent controls, video playback in the editor and the real exports are only checked here. Do this with a debug build run from a terminal (log lines show there), and the release install for the permission prompts. Results go in `checklist-results-<date>-mac-recording.md`, written in the same way as [checklist-results-2026-12-04-screenshots.md](checklist-results-2026-12-04-screenshots.md).

Before you start:
- macOS 15 or later, Screen Recording allowed. Microphone not asked yet (reset it with `tccutil reset Microphone dev.andidev.snaptocursor`) for step 3.
- Steps 18 and 25 need a second Retina display, and a 1× one if you have it.
- Settings → Screen recordings: Goes to Clipboard, Format MP4, Countdown Off, Record computer audio off, Microphone Off, Show clicks on.
- A page with something moving and clickable (the token test's fixture, `scripts/eval/recording-tokens/fixture/index.html`, will do), and a few seconds of speech or music for the audio steps.

Steps:
1. **Start.** Press ⌘⇧2. In the picker press V, then V again, then P, then P again, then click Photo and Video in the toolbar, and move the mouse over the toolbar. Click the toolbar's Esc; open the picker again and click its F. Press ⌘⇧1, then ⌘⇧1 again. Press ⌘⇧1, then ⌘⇧2, then ⌘⇧2 again. Change the screenshot shortcut in Settings and open the picker again; set it back. Open the menu bar icon and choose **Record Screen**, then press Esc.
2. **Sources.** Record, in turn: a window (click it), an area (drag one), and a whole screen (click its outer edge). Move the window while you record it. Stop each with ■ in the pill.
3. **Mic.** In the ready control, click Mic the first time (permission not asked yet) and allow it; record a few seconds of speech. Then repeat with the permission denied in System Settings (turn Mic off for SnapToCursor) and click Mic. Then with Mic off.
4. **Mic device list.** Settings → Screen recordings → Microphone: open the list with a USB or Bluetooth mic connected, pick it, then record. Unplug the mic mid-recording.
5. **Computer audio.** Turn on Settings → Record computer audio, play a sound from another app, record, and play the result.
6. **Show clicks.** In the ready control, click Show clicks a few times without moving the mouse away, then move it away; look at Record before and while hovering it. Record with Show clicks on, click three times, play the clip. Repeat with it off. Change Settings → Show clicks while the ready control is open.
7. **Countdown.** Set Countdown to 3 s, press Record. Press a key during the count. Press Record again and let it run.
8. **Pause.** Record, pause for about 5 s with something moving on screen, resume, stop.
9. **Restart and discard, under 10 s.** Record for under 10 s, then press ↺ and then 🗑 in the pill.
10. **Restart and discard, over 10 s.** The same, after 15 s. Answer the question with its tick once, and with Keep recording once.
11. **Tray menu while recording.** Open the menu bar icon, choose Pause, Resume, Restart, Discard and Stop Recording (one per recording).
12. **Editor.** Stop a 20 s recording. Click the stage and press Space to play. Drag each trim handle, watch the label, press Space again.
13. **Filmstrip.** Look at the strip under the clip with a moving page, and at its thumbnails after you trim.
14. **Format.** Pick MP4, then GIF. Trim to over 30 s kept, and then to under. Turn the mic on before recording and pick GIF.
15. **To the clipboard.** MP4 and then GIF with Goes to Clipboard, Done. ⌘V into Slack, a Finder window, and Claude Code in a terminal.
16. **To a folder.** Switch Goes to to a folder, Done, twice in the same minute. Delete the folder and do it again.
17. **Esc.** Stop a recording under 10 s and press Esc. Stop one over 10 s, or trim a short one, and press Esc, then Esc again. Press the window's close button on another. Copy some text first, and check the clipboard afterwards.
18. **Edit Last Capture.** After Done, choose **Edit Last Capture** from the menu bar icon. Change the trim, press Done, press Esc on another reopen.
19. **Agent.** After Done on a clip with clicks and a change on screen, ask an agent to call `get_latest_capture`, then `get_recording_frames` for a time range and a crop.
20. **Click times.** Record three clicks you time against the clock on screen. Read the clicks in `get_latest_capture` and watch the video at those times.
21. **Failed export.** Record 20 s and stop. With the editor open, block the export's file name in the recording's folder: `d=$(ls -td ~/Library/Application\ Support/SnapToCursor/captures/rec_* | head -1); mkdir -p "$d/video.mp4/block" "$d/video.gif/block"` (use `SnapToCursor-dev` for a debug build). Press Done. The export is written in the app's data folder and moved to `video.mp4` (or `.gif`) there, and a folder of that name makes the move fail. A full disk or a full save folder doesn't work for this: the export isn't written to the save folder, and a save folder that can't be written falls back to Downloads. Afterwards, `rm -r "$d/video.mp4" "$d/video.gif"` and press Try again.
22. **Our UI out of the video.** Record with the pill and the outline visible, with the countdown on, and press ⌘⇧1 during the recording. Play the clip.
23. **⌘⇧1 during a recording.** Take a screenshot while recording, and again while an export runs. Press ⌘⇧2 while recording.
24. **Transparent windows and the pill.** While Ready and Recording, look at the ready control, the outline and the pill over a busy desktop. Drag the pill. Click through the area around it.
25. **Two displays.** Record an area on each display, and a whole screen on each. Drag the area from one display to the other in the ready state.
26. **Settings.** Change the shortcut in Settings → Screen recordings, then press the new keys, and the old ones. Change Goes to, Format and Countdown and open the picker again. On macOS 14, read the Settings group.
27. **macOS 14.** In a VM, or by reading the check: the menu item, the picker and Settings.

Expected:
- 1: The picker opens with Video chosen. A small dark toolbar sits at the bottom centre of the display under the mouse, just above the Dock (like ⌘⇧5's bar), every time: Photo ⌘⇧1 | Video ⌘⇧2 (each mode's shortcut from Settings), F Full screen, Esc cancel; it moves to the other display with the mouse. Over the toolbar no window is highlighted and the cursor hint hides. Its Esc cancels and its F takes the whole screen. P and V each flip the mode (V, V gives Video then Photo; so does P, P; holding one flips once), and the cursor hint says "Click: full screen" over the desktop, and clicking a segment switches without taking anything. A changed shortcut shows in the segment the next time the picker opens. ⌘⇧1 over Video switches to Photo, and ⌘⇧1 again closes the picker; ⌘⇧2 over Photo switches to Video, and ⌘⇧2 again closes it. The menu item does the same as the shortcut.
- 2: The window outline is plain, labelled "follows the window", and the recording follows the window when it moves. The area has the white corners, and the label shows its size. The screen has a plain outline. The pill sits under the area, or near the bottom centre for a whole screen.
- 3: The first click asks for microphone permission, and the clip has the voice. When denied, the popover shows as soon as the ready control opens with Mic on (and after clicking Mic), offers **Open Settings**, and recording still works without sound; no permission prompt appears mid-recording. With Mic off the clip is silent, and the pill shows no mic icon (it does when on).
- 4: The list holds the real devices, with Off at the top; the choice sticks (the ready control shows the name). Unplugging keeps the recording going without the mic (a tiny gap at the unplug is fine): the pill's mic icon goes, the clip has the voice up to the unplug, and the agent overview's audio reads `microphone until m:ss.s`.
- 5: The clip has the other app's sound; the pill shows the speaker icon while it records.
- 6: Each click on Show clicks changes it at once, under the mouse too: Off reads "Show clicks off", On has a grey background. Record is red all the time and a darker red under the mouse. With it on, a ring appears in the video at each click. With it off, no ring, but the agent still gets the clicks as text. The open ready control follows Settings at once.
- 7: The count shows 3, 2, 1 inside the frame, and is not in the video. A key cancels it and goes back to ready. Without one, the recording starts at 0.
- 8: The timer stops during the pause, the outline turns grey, and the video has no gap or frozen stretch where you paused.
- 9: Under 10 s, both act at once and ask nothing. Restart starts a new take; Discard returns to idle and the editor doesn't open.
- 10: A question like "Discard 0:15? ✓" shows inline in the pill; ✓ confirms, and Keep recording leaves the recording running.
- 11: Each item does what it says; Restart and Discard past 10 s ask in the pill first. The menu bar shows `● m:ss`, and the menu names the time.
- 12: The editor opens on the clip at its own size, on the source's display. Click or Space plays and pauses; playback stops at the kept end. Dragging a handle scrubs the video and the label shows "0:03.1 – 0:18.6 · 15.5 s of 0:21.4". The handles stop 1 s short of each other.
- 13: The strip shows frames across the whole take, and still does after a trim.
- 14: GIF greys out past 30 s of kept range, with a hint to trim. With the mic on and GIF, the bar says "GIF has no sound" and Done still works. The estimate in the bar follows the choice (≈ 4.2 MB style).
- 15: Done closes the editor at once. The menu shows "Exporting recording… n%" with Cancel, then a notification: "Copied. Press ⌘V where you want it." It pastes as a video or a GIF in Slack, as a file in Finder, and as the file's path in Claude Code.
- 16: A notification says "Saved to <folder>: SnapToCursor <date> at <time>.mp4"; the second file doesn't overwrite the first (it has "(2)"). The deleted folder falls back to Downloads, and a notification says so.
- 17: Under 10 s and untrimmed, one Esc discards. Otherwise the first Esc shows "Press Esc again to discard this recording", and the second discards. The close button does the same. The clipboard holds what it did before.
- 18: The editor reopens on the untrimmed take, with the earlier trim. Done again re-exports. Esc on a reopened clip closes the editor and deletes nothing.
- 19: `get_latest_capture` returns `contact.jpg` (up to 8 stamped tiles), the clicks as text (`0:02.4 click at (954, 342)`), the motion list, the duration, size, fps and audio, and the file paths. `get_recording_frames` returns at most 20 images, says when it thinned them, and crops. Times count from the kept start.
- 20: The clicks in the overview match the video at those times, within a frame or two.
- 21: The export fails. The tray shows `⚠︎`, and its menu has "Couldn't save the recording" with **Try again** and **Open in editor** (the actions are in the tray menu, not in the notification). The cause reads "Is a directory". Try again after removing the folders works. Open in editor reopens the clip. While it's failed, the agent tools say it failed.
- 22: The pill, the outline, the countdown, the ready control and the picker are in none of the clip, including the ⌘⇧1 picker.
- 23: ⌘⇧1 works and gives a normal screenshot, with no recording controls in it. ⌘⇧2 during a recording stops it. Record Screen and Edit Last Capture are greyed out while recording or editing.
- 24: The windows are transparent, with no grey or black box around the control, outline or pill. The pill drags by its background, and clicks outside it reach the app below. The recorded app keeps the keyboard after Record.
- 25: Each display records at its own scale: Retina clips have twice the pixels of the points picked. The picker and ready control show on the right display.
- 26: The shortcut changes at once, with no restart; the old keys do nothing and the menu bar item shows the new ones. The picker uses the new settings.
- 27: On macOS 14 the menu item reads "Record Screen — Needs macOS 15" and is greyed out, the picker's toolbar has no Photo | Video segment (only F and Esc) and V does nothing, and Settings shows one line saying recordings need macOS 15.

- [ ] start  - [ ] window, area, screen  - [ ] mic on, off, denied  - [ ] mic device list  - [ ] computer audio  - [ ] show clicks  - [ ] countdown  - [ ] pause  - [ ] restart and discard under 10 s  - [ ] restart and discard over 10 s  - [ ] tray menu  - [ ] editor plays `rec://` video and trims  - [ ] filmstrip  - [ ] MP4 and GIF (over 30 s greyed out)  - [ ] GIF with mic  - [ ] clipboard in Slack, Finder, Claude Code  - [ ] folder  - [ ] Esc rules  - [ ] Edit Last Capture  - [ ] agent results  - [ ] click times  - [ ] failed export  - [ ] our UI not in the video  - [ ] ⌘⇧1 during a recording  - [ ] transparent windows and pill drag  - [ ] two displays, Retina  - [ ] Settings shortcut  - [ ] macOS 14

## 16. Windows screen recording

Section 15 again on Windows 10 version 2004 or later, where capture is Windows.Graphics.Capture, the take is written with Media Foundation (`take.mp4`), and audio comes through WASAPI. The steps and their expected results are section 15's, with the changes below. Do this with a debug build run from a terminal (log lines show there), and the release install for the tray. Results go in `checklist-results-<date>-windows-recording.md`.

Before you start:
- Settings → Privacy & security → Microphone: "Let desktop apps access your microphone" on, for step 3 (turn it off for the "denied" part, and back on afterwards).
- Steps 18 and 25 need a second display at another scale (150 % and 100 %, say).
- Settings → Screen recordings as in section 15.
- Something moving and clickable on screen, and a few seconds of speech or music.

What changes:
- **Keys.** Alt+Shift+2 records and Alt+Shift+1 takes a screenshot (⌘⇧2 and ⌘⇧1 on the Mac). F, Enter, P, V and Esc are the same.
- **The taskbar, not the Dock.** In steps 1 and 2 the picker's toolbar, the ready control and the pill sit just above the taskbar, on whichever edge the taskbar is.
- **Tray, not the menu bar.** The tray icon has no title: while recording its tooltip reads "SnapToCursor · ● 0:20" and the icon gets a red dot; a failed export reads "SnapToCursor · ⚠︎". Steps 11, 18 and 21 use the tray icon's menu (right-click).
- **Step 3.** No permission prompt appears on Windows. "Denied" is the Microphone privacy switch above: with it off and Mic on, the popover shows with **Open Settings** (it opens Settings → Privacy → Microphone), and the recording works without sound.
- **Step 5.** Computer audio is the whole system's sound (WASAPI loopback), for every source, including a window.
- **Step 15.** The clipboard holds the file (CF_HDROP) and its path as text. Paste into Slack, an Explorer window (instead of Finder), and Claude Code in Windows Terminal. The notification reads "Copied. Press Ctrl+V where you want it."
- **Step 21.** The recording's folder is under `%LOCALAPPDATA%\dev.andidev.snaptocursor\captures` (`dev.andidev.snaptocursor-dev` for a debug build). In PowerShell: `$d = (Get-ChildItem "$env:LOCALAPPDATA\dev.andidev.snaptocursor-dev\captures" -Directory | Sort-Object LastWriteTime | Select-Object -Last 1).FullName; New-Item -ItemType Directory "$d\video.mp4\block", "$d\video.gif\block"`. The cause reads "Access is denied. (os error 5)". Afterwards, `Remove-Item -Recurse "$d\video.mp4", "$d\video.gif"` and press Try again.
- **Step 22.** Our windows are kept out with `WDA_EXCLUDEFROMCAPTURE`; they show in other apps' screen shares only while a recording runs.
- **Step 25.** Also: with the mouse on the other display, F and Enter pick the display under the mouse, and the first picker after connecting a display draws on it.
- **Step 27.** On Windows older than 10 version 2004 (by reading the check, `recording/recorder.rs`): the tray has no Record Screen item, the shortcut does nothing, and Settings shows one line: "Screen recordings need Windows 10 version 2004 or later."

- [ ] start  - [ ] window, area, screen  - [ ] mic on, off, denied  - [ ] mic device list  - [ ] computer audio  - [ ] show clicks  - [ ] countdown  - [ ] pause  - [ ] restart and discard under 10 s  - [ ] restart and discard over 10 s  - [ ] tray menu and tooltip  - [ ] editor plays `take.mp4` and trims  - [ ] filmstrip  - [ ] MP4 and GIF (over 30 s greyed out)  - [ ] GIF with mic  - [ ] clipboard in Slack, Explorer, Claude Code  - [ ] folder  - [ ] Esc rules  - [ ] Edit Last Capture  - [ ] agent results  - [ ] click times  - [ ] failed export  - [ ] our UI not in the video  - [ ] Alt+Shift+1 during a recording  - [ ] transparent windows and pill drag  - [ ] two displays at two scales  - [ ] Settings shortcut  - [ ] older Windows

## 17. Linux screen recording

Section 15 again on Linux, where capture is the xdg ScreenCast portal (PipeWire, read by GStreamer's `pipewiresrc`), the take is VP8 and Opus in WebM (`take.webm`), and audio comes from PipeWire's Pulse server (`pulsesrc`). Run it on Ubuntu 24.04 in three sessions: GNOME on Wayland (all steps), GNOME on Xorg, and KDE Plasma on Wayland (the steps that differ, below). KDE's portal shares the screen only on Wayland: on Plasma X11 recording is off (no Record Screen), and Settings says "KDE Plasma shares the screen only in a Wayland session: log in to Plasma (Wayland)". Use a debug build started from a terminal (log lines show there), and an AppImage for step 28. Results go in `checklist-results-<date>-linux-recording.md`.

Before you start:
- GStreamer's `gstreamer1.0-pipewire` and `gstreamer1.0-plugins-good` (Ubuntu's defaults). For the MP4 half of step 14 add `gstreamer1.0-plugins-bad` with `libopenh264-7` (openh264enc), or a hardware H.264 encoder (VA-API's `vah264enc`, NVIDIA's `nvh264enc`). x264enc (GPL) is never used, even when installed.
- GNOME with Ubuntu's AppIndicator extension on, for the tray.
- Forget the screen share first, for step 2's portal dialog: delete `screencast-token` in `~/.local/share/SnapToCursor` (`SnapToCursor-dev` for a debug build).
- Step 25 needs a second display. Steps 3 and 4 need a capture device: a USB mic, or a virtual one (`pw-cli create-node adapter factory.name=support.null-audio-sink media.class=Audio/Source/Virtual node.name=vmic node.description=VirtualMic object.linger=true audio.position=[FL,FR]`).
- Settings → Screen recordings as in section 15. Format reads WebM when GStreamer has no H.264 encoder.
- Something moving and clickable on screen, and a few seconds of speech or music.

What changes:
- **Keys.** Alt+Shift+2 records and Alt+Shift+1 takes a screenshot. On GNOME (Wayland and Xorg) these are GNOME custom shortcuts the app writes (Settings → Keyboard → Custom Shortcuts: "SnapToCursor: Record Screen") that run `snaptocursor --record`; on Plasma X11 the app grabs the keys itself. F, Enter, P, V and Esc are the same.
- **The top bar, not the menu bar.** The tray icon sits in GNOME's top bar (Plasma: the panel's system tray). While recording, GNOME shows its title `● 0:20` next to the icon, which gets a red dot; Plasma shows the red dot only (its tooltip stays "snaptocursor": Plasma ignores the AppIndicator label), so the time is in the pill. A failed export shows `⚠︎`. Steps 11, 18 and 21 use the icon's menu.
- **Step 1.** The picker's toolbar sits at the bottom centre of the work area (above Plasma's panel; GNOME's dock is on the left).
- **Step 2.** The first recording shows the desktop's screen-share dialog (GNOME: "Share Screen" with "Remember this selection"; on Xorg it opens at the top left). Cancel shows "Couldn't start the recording: the screen share was refused" and leaves no recording behind. Share, and later recordings start without the dialog; the dialog's fade-out is not in the clip. A whole screen has no pill and no outline: Linux gives our windows no way to stay out of the recording, so they would be in it. Stop it with Alt+Shift+2 or the tray. Window recording is not offered: the picker records areas and screens. GNOME's own "Stop sharing" button in the top bar ends the recording too (the editor opens on what was recorded). The pill can't be dragged on Linux: it sits next to the area (below, right, left or above, in the work area clear of the top bar and the dock), and when there's no room it isn't shown.
- **Step 3.** No permission prompt. Mic on with no capture device records nothing from the mic, and the pill shows no mic icon (the default Pulse source would otherwise be the speakers' monitor, doubling the computer audio).
- **Step 6.** On Wayland clicks aren't seen: the ready control has no Show clicks, and `get_latest_capture` says clicks aren't recorded on Wayland. On Xorg it works as on the Mac.
- **Step 10 without a pill.** Restart and Discard past 10 s from the tray on a whole screen ask in a dialog ("Discard 0:30?"). It is a window on the recorded screen, so it is in the clip while it shows. Opening the menu again while it shows opens no second dialog.
- **Step 14.** WebM and GIF without plugins-bad, MP4 and GIF with it (H.264 with AAC when GStreamer has an AAC encoder, else Opus). Opus in an MP4 plays in browsers and VLC, but QuickTime, older Safari and some chat apps play it without sound: expected, and in the README.
- **Step 15.** The clipboard holds the file (`text/uri-list` and `x-special/gnome-copied-files`) and its path as text. Paste into Slack, a Files window (instead of Finder), and Claude Code in a terminal. The notification reads "Copied. Press Ctrl+V where you want it."
- **Step 21.** The recording's folder is under `~/.local/share/SnapToCursor/captures` (`SnapToCursor-dev` for a debug build): `d=$(ls -td ~/.local/share/SnapToCursor-dev/captures/rec_* | head -1); mkdir -p "$d/video.webm/block" "$d/video.gif/block"`. Afterwards, `rm -r "$d/video.webm" "$d/video.gif"` and press Try again.
- **Step 22.** On Linux our windows can't be kept out of the clip: they are kept off the recorded area instead (the outline sits just outside it, the pill beside it, none on a whole screen), and the ready control hides before the first frame. The Alt+Shift+1 picker opened during a recording is in the clip, and so is its fade-out: that is expected.
- **Step 25.** Also: an area on each display, and the pill stays on the area's display. F and Enter take the display under the pointer, whichever overlay has the keyboard, and the ready control shows there. In the ready state an area stops at its display's edge. A share remembered for one display asks again for the other (with two displays of the same make and no serial, as in a VM, GNOME can restore both onto the first: then it asks each time).
- **Step 27.** Without the portal or GStreamer's PipeWire or VP8 plugins (start the app with `GST_PLUGIN_SYSTEM_PATH_1_0=/nonexistent GST_REGISTRY_1_0=/tmp/empty.bin`): the tray has no Record Screen item, the record shortcut isn't set, and Settings shows one line: "Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good)." A record shortcut still bound in GNOME from an earlier run shows a notification with that line. Started just after login, while the portal is still starting, recording turns on once the portal answers (the log says "the ScreenCast portal answered; recording is on").
- **Step 28 (Linux only): the AppImage.** Build one (`pnpm --filter @snaptocursor/desktop tauri build --bundles appimage`) and run it. While it runs, `grep libgstreamer /proc/$(pgrep -x snaptocursor)/maps` shows the system's `/usr/lib/x86_64-linux-gnu/libgstreamer-1.0.so.0`, not a copy inside the AppImage, and the process is named `snaptocursor`. The tray has Record Screen and the record shortcut is set (GStreamer finds the system's plugins). Record an area, play it in the editor, and press Done.
- **Also on Linux.**
  - **Stock GNOME without the AppIndicator extension** (`gnome-extensions disable ubuntu-appindicators@ubuntu.com`): Settings opens and says the icon can't show. Record a whole screen: there is no pill and no tray, so only Alt+Shift+2 (or GNOME's own "Stop sharing" button) stops it. Turn the extension back on afterwards.
  - **Cold start.** Quit the app and press Alt+Shift+2: GNOME's shortcut starts the app with `--record`, and the picker opens in Video mode.
  - **VP8 threads on bare metal.** The encoder runs one thread under a hypervisor (libvpx's multithreaded VP8 hung a VirtualBox guest) and up to 4 on real hardware (`SNAPTOCURSOR_VP8_THREADS` overrides it). A VM can't test the multithreaded path: on a real PC, record a whole screen for a minute and check the clip has no frozen stretches and the app stays responsive.

- [ ] start  - [ ] area, screen  - [ ] portal dialog, Cancel, Share, no dialog later  - [ ] GNOME's Stop sharing  - [ ] mic on, off, no capture device  - [ ] mic device list  - [ ] computer audio  - [ ] show clicks (Xorg), none on Wayland  - [ ] countdown  - [ ] pause  - [ ] restart and discard under 10 s  - [ ] restart and discard over 10 s, pill and dialog  - [ ] tray menu, title and red dot (GNOME, Plasma)  - [ ] editor plays `take.webm` and trims  - [ ] filmstrip  - [ ] WebM and GIF; MP4 with plugins-bad  - [ ] GIF with mic  - [ ] clipboard in Slack, Files, Claude Code  - [ ] folder  - [ ] Esc rules  - [ ] Edit Last Capture  - [ ] agent results  - [ ] click times (Xorg)  - [ ] failed export  - [ ] our UI off the recorded area  - [ ] Alt+Shift+1 during a recording  - [ ] pill placement in the work area  - [ ] two displays  - [ ] Settings shortcut  - [ ] unsupported  - [ ] AppImage  - [ ] no AppIndicator  - [ ] cold start

## 18. Pseudo-locale pass

Every string should come from `locales/`, so a fake language shows any text that doesn't. Pseudo (en-XA) accents each letter, makes the text about a third longer, and wraps each message in `⟦…⟧`. Use a debug build (Pseudo is offered only there) run from a terminal. Results go in `checklist-results-<date>-translations.md`.

Steps:
1. **Switch.** Settings → General → Language: Pseudo (en-XA). Settings changes at once, with no restart, and keeps the scroll position.
2. **Every window.** Open, in turn: Settings (scroll to the end, open "Cursor and other apps"), Connect a phone…, the screenshot picker (⌘⇧1; move over a window, press V, hover each toolbar button), the screenshot editor (draw each tool, select a mark, select two, hover every menu button), the recording ready control (Mic, Show clicks, countdown and on a key), the pill (hover each button, press Discard, Restart), and the recording editor (hover the trim handles, choose GIF on a long clip). Every visible text and tooltip shows `⟦…⟧`. Look for plain English, and for text that is cut off, overlaps, or pushes a button out of its bar.
3. **Tray and notifications.** Open the tray menu, during a recording too, and send a test request: the menu items and the notification are pseudo-localized. Check for updates from the tray: the dialog is too.
4. **The agent stays English.** From Claude Code, call `request_photo` and answer it from the phone, then `get_latest_capture`. The tool results, and the error when you decline, are plain English.
5. **The phone.** Open the phone page with `?lang=en-XA` added to the address: it is pseudo-localized. Without it, an English phone shows English.
6. **Back to System.** Set Language back to System (English): every open window and the tray menu go back to English without a restart.
7. **`SNAPTOCURSOR_LANG`.** Quit, start the app with `SNAPTOCURSOR_LANG=en-XA`: it starts in Pseudo whatever Settings says.

- [ ] switch  - [ ] Settings  - [ ] Connect a phone  - [ ] picker  - [ ] screenshot editor  - [ ] ready control  - [ ] pill  - [ ] recording editor  - [ ] tray  - [ ] notifications and dialogs  - [ ] agent English  - [ ] phone `?lang=en-XA`  - [ ] back to System  - [ ] `SNAPTOCURSOR_LANG`

## 19. German pass, and the shipped languages

German is the longest of the shipped languages: it finds real text that doesn't fit, where Pseudo finds padding. Results go in `checklist-results-<date>-translations.md`.

Steps:
1. **German.** Settings → General → Language: Deutsch. Repeat step 2 of section 18 (every window), then the tray menu and a notification. Look for text that is cut off, overlaps, or pushes a button out of its bar. Prefer a shorter German line to a layout change.
2. **The OS's language.** Set Language back to System. Move Deutsch (macOS: System Settings → General → Language & Region; Windows: Settings → Time & language → Language & region) to the top and restart SnapToCursor: it starts in German, and Language reads "System (Deutsch)".
3. **The mic prompt (Mac).** With macOS in German, reset the mic permission (`tccutil reset Microphone dev.andidev.snaptocursor`) and turn on Mic for a recording: the prompt's text is German.
4. **The phone.** On a phone set to Swedish (or `?lang=sv`), the phone page is in Swedish.
5. **Each language once.** Switch through Español, Português (Brasil), Français, 日本語, 简体中文 and Svenska with Settings open: each one changes Settings and the tray menu at once, and Japanese and Chinese show no missing-glyph boxes.

- [ ] German windows  - [ ] German tray and notification  - [ ] System (Deutsch) from the OS  - [ ] German mic prompt  - [ ] phone in Swedish  - [ ] every language switches

## 20. Turning sound on during a take

A take can start with the mic or computer audio off and turn either on while it runs. The pill shows what is off, and a click on the button turns the source on from that moment. The editor and the agent tools know when each source began. Results go in `checklist-results-<date>-sound-mid-take.md`. Do this with a debug build run from a terminal (log lines show there), and on macOS also the release install for step 9.

Before you start:
- Settings → Screen recordings: Microphone Off, Record computer audio off, Format MP4 (WebM on Linux), Countdown Off.
- Something that plays sound on demand (a music or video page), and a few seconds of speech.
- Steps 3 and 7 need a mic. Step 7 needs a USB or Bluetooth one.
- Windows and Linux: `ffprobe` on the path, for step 8.

Steps:
1. **Off on the pill.** Record a screen. The Mic and Speaker buttons show crossed out, in the warning colour. Their tips read "Mic off · click to turn on" and "Computer audio off · click to turn on".
2. **Start hint, after the Esc note.** With the default settings (both off), the tip slot reads "Esc back to picking the area" for about 3 s, then "Mic and computer audio off" for about 4 s, then nothing. Hover a button: its tip replaces either at once. Pause and resume: the hint doesn't come back. With only one source off, the hint (after the Esc note) names that one ("Mic off · click to turn on" or "Computer audio off · click to turn on"). With both on, only the Esc note shows. Turn a source on while the hint shows: the hint changes to the other one, or goes.
3. **Turn on mid-take.** At about 5 s click Mic and speak. At about 10 s click Speaker with sound playing. Each button switches to on (the mic level fills) only once it records. Mute and unmute each once. Stop. In the editor the clip plays silence, then your voice, then the sound; the mic waveform starts at about 5 s. Muting one source in the editor works. The exported file has one audio track and the sound. `get_latest_capture` says "microphone from 0:05…, and computer from 0:10…" (or the times as kept after a trim).
4. **Hotkey.** With the mic off, press the mic hotkey shown on the Mic button's key cap. The mic turns on.
5. **Paused.** Pause, click Speaker, resume. The sound comes in with the resume, not before.
6. **Restart.** Turn the mic on mid-take and press Restart. The new take has the mic on. Stop, then Record again: Mic is off again (the setting in Settings is untouched).
7. **Unplug.** With a USB or Bluetooth mic on, unplug it. The Mic button shows off. Plug it back in and click Mic: it records again.
8. **A take with no sound.** Record with both off and never turn either on. The export has no audio track. On Windows and Linux check with `ffprobe`.
9. **macOS: permission.** With the release install, run `tccutil reset Microphone dev.andidev.snaptocursor`. Start with Mic off and click Mic. The system prompt shows while the time keeps running. Allow: the mic comes on within a second. Repeat with Don't Allow: the tip reads "Mic access is off in System Settings" for a few seconds and the take goes on. Also record a window, click Speaker with another app playing: its sound is in the take.
10. **Windows: denied.** Turn the Microphone privacy switch off and click Mic. The tip reads "Mic access is off in Windows Settings" and the take goes on. With no mic connected, the tip reads "Couldn't turn on the mic".
11. **German.** In Deutsch, the off tips, the three start hints and the three notes ("Couldn't turn on the mic", "Couldn't turn on computer audio", "Mic access is off in …") fit the pill's tip room and aren't cut off.
12. **macOS: paused turn-on that can't start.** Pick a USB mic in Settings, unplug it, start with Mic off. Pause, click Mic, resume. The tip reads "Couldn't turn on the mic" (at the click or at the resume), the Mic button is off, and the take goes on recording. Plug the mic back in, pause, click Mic, resume: the resume works and the mic records from it. In the editor and in `get_latest_capture` the mic starts at that second resume, not at the first pause.
13. **Windows: no dropout.** With the mic on, keep talking and click Speaker (computer audio on) mid-sentence. Listen to the export at that moment: the voice has no gap or click. Then the reverse: computer audio on with sound playing, click Mic: the sound has no gap.
14. **Windows: time to the first frame.** Press Record (Countdown Off): the pill's time starts and the take's first frame shows what was on screen at the press, at once. Note it in the results if it takes over 1 s.
15. **Windows: denied mic, real run.** Turn the Microphone privacy switch off, then run `cargo test -j 4 --lib -- --ignored win_mic_denied_records_without_audio --test-threads=1`. It runs (not skipped) and passes. Turn the switch back on.

- macOS: [ ] off on the pill  - [ ] start hint  - [ ] turn on mid-take  - [ ] hotkey  - [ ] paused  - [ ] restart  - [ ] unplug  - [ ] no sound, no track  - [ ] permission  - [ ] German  - [ ] paused turn-on that can't start
- Windows: [ ] off on the pill  - [ ] start hint  - [ ] turn on mid-take  - [ ] hotkey  - [ ] paused  - [ ] restart  - [ ] unplug  - [ ] no sound, no track  - [ ] denied  - [ ] German  - [ ] no dropout  - [ ] time to the first frame  - [ ] denied mic, real run
- Linux (GNOME Wayland): [ ] off on the pill  - [ ] start hint  - [ ] turn on mid-take  - [ ] hotkey  - [ ] paused  - [ ] restart  - [ ] unplug  - [ ] no sound, no track  - [ ] German

## 21. "Updated to X" after an update

Release installs only. Results go in `checklist-results-<date>-updates.md`.

Steps:
1. **macOS.** Install the previous release and launch it once. Let it update by itself while idle (or click "Restart to Update to X" in the menu bar menu). After the restart, one notification says "Updated to X", "See what's new". Click it: the release page `…/releases/tag/vX` opens in the browser. Quit and launch again: no second notification.
2. **macOS: in front.** With Settings open and in front, post a notification (send a test request with no phone connected): the banner still shows.
3. **Windows.** Same as step 1: the notification says "Updated to X" and points to the menu. The tray menu shows "What's New in X" after "Check for Updates…"; clicking it opens the release page. Quit and start the app again, then restart Windows: the item is still there (no second notification). It goes away once the next update is downloading or ready, and doesn't come back when the app starts again.
4. **First install.** On a machine that never ran SnapToCursor, install the release: no "Updated to" notification.

- [ ] macOS notification and link  - [ ] macOS banner while in front  - [ ] Windows notification and What's New item  - [ ] What's New survives a restart  - [ ] first install quiet

## 22. Silent updates wait for a quiet moment

Release installs only, with **Install updates automatically** on (Settings → General) unless a step says otherwise. Start from the previous release, or point `SNAPTOCURSOR_UPDATE_URL` at a draft's `latest.json`, so a newer version is found and fetched: the menu bar menu then reads "Restart to Update to X". "Restarts" below means the app quits and comes back on X (Windows: the installer runs and the app comes back). Results go in `checklist-results-<date>-updates.md`.

Steps:
1. **Editor open.** With the update ready, take a screenshot and leave its editor open. Don't touch the keyboard or mouse for 10 minutes: no restart. Close the editor without touching anything else, then wait 10 more idle minutes: it restarts, once.
2. **Recording.** Start a video recording (or pause one) and leave it 10 idle minutes: no restart, and the take is intact. Stop it, close the editor, wait 10 idle minutes: it restarts, once.
3. **Settings open.** Open Settings and leave it in front: no restart at launch or wake (steps 4 and 5). After 10 idle minutes it restarts.
4. **Launch, untouched.** With the update ready, quit the app (or log out) and log in, then don't touch anything: within about a minute of the app starting it restarts.
5. **Launch, typing.** Same, but start typing in another app right after logging in and keep using the computer for 5 minutes: no restart. It waits for 10 idle minutes or the next wake.
6. **Wake, untouched.** With the update ready, sleep the computer for over a minute, wake it (open the lid or press a key), then don't touch anything: it restarts within about 2 minutes.
7. **Wake, typing.** Sleep and wake again, and type at once: no restart. Note whether input on the lock screen (typing the password) counts as input on macOS and on Windows: write what you saw.
8. **Clock change.** With the update ready and the computer in use, turn off automatic time and move the clock a few minutes forward, keep your hands off for 10 seconds, then move it back and do the same: no restart either time. Turn automatic time on again.
9. **Mac, unwritable install.** As a standard user, put the previous release in a folder that user can't write (for example `/Applications` owned by an admin) and launch it: a "SnapToCursor X is available" notification shows and the app doesn't restart by itself. Click the menu item: it installs as before (asking for an administrator).
10. **Setting off.** Turn **Install updates automatically** off and start from the previous release again: a "new version" notification shows once, nothing downloads or restarts by itself, and the menu item installs on click as before.
11. **Windows installer.** Let a quiet moment run the installer (step 4 or 6). Note whether the installer window shows (passive `installMode`, today's default) and whether the app reopens by itself after it. Then try with `"plugins": { "updater": { "windows": { "installMode": "quiet" } } }` in a test build: if the app reopens by itself in quiet mode, write that down, since quiet mode is preferred.

- macOS: [ ] editor blocks  - [ ] recording blocks  - [ ] Settings blocks until idle  - [ ] launch untouched  - [ ] launch typing  - [ ] wake untouched  - [ ] wake typing (lock screen: ___)  - [ ] clock change  - [ ] unwritable install  - [ ] setting off
- Windows: [ ] editor blocks  - [ ] recording blocks  - [ ] Settings blocks until idle  - [ ] launch untouched  - [ ] launch typing  - [ ] wake untouched  - [ ] wake typing (lock screen: ___)  - [ ] clock change  - [ ] setting off  - [ ] installer: passive ___ / quiet ___, reopens ___
