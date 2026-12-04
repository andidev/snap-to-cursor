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
2. Build it: `scripts/build-mac.sh` from the repo root. It signs with the Apple Development certificate of team JY279B9GCP (override with `SNAPTOCURSOR_TEAM_ID`), so macOS keeps the Accessibility permission across updates. The first time, macOS asks whether `codesign` may use the key: click Always Allow. Without that certificate it signs ad-hoc, like `npx -y pnpm@10.29.3 build`; then every update needs Accessibility again: run `tccutil reset Accessibility dev.andidev.snaptocursor` and allow it once more.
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
1. **Two displays.** With the second display left of the main one, then above it: ⌘⇧2, take each display whole (click its outer edge), an area on each, and drag an area from one display across onto the other.
2. **Retina and 1×.** Check the sizes of the images from step 1.
3. **Settings open.** With Settings open, take the whole screen.
4. **Full screen.** Put an app in full screen, then take the first screenshot on that Space.
5. **Marks.** Draw marks in every colour on a dark area and on a red one.
6. **Paste.** Take a screenshot to the clipboard, press Done, and ⌘V into Claude Code in a terminal, Cursor, Slack, Mail and a browser chat box.
7. **Folder.** Switch the editor to a custom folder and press Done. Delete that folder, then take another one and press Done.
8. **Esc.** Copy some text, take a screenshot, press Esc. Take another one, copy different text while the editor is open, press Esc.
9. **Shortcut again.** With the editor open, press ⌘⇧2.
10. **Agent.** After Done, ask an agent to call `get_latest_capture`.
11. **Display added.** Connect a display while SnapToCursor runs, then ⌘⇧2.
12. **Quit.** With the editor open, choose Quit from the menu bar icon.
13. **No permission.** Turn Screen Recording off for SnapToCursor, quit and reopen it, then press ⌘⇧2. Then use Settings' **Open Settings** button.
14. **Small swatches.** On a 1× display, select a mark and look at its menu.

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
- 13: ⌘⇧2 shows SnapToCursor's own message about the permission, not a broken picker; Settings warns that Screen Recording is off; Open Settings opens the right pane, with SnapToCursor listed.
- 14: Each colour dot sits in the middle of its ring.

- [ ] two displays  - [ ] Retina and 1×  - [ ] Settings in the image  - [ ] full screen  - [ ] colours  - [ ] paste in each app  - [ ] folder and fallback  - [ ] Esc  - [ ] shortcut again  - [ ] agent  - [ ] display added  - [ ] quit  - [ ] no permission  - [ ] swatches
