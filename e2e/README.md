# Phone end-to-end checks

These checks drive the real phone page on a real iPhone, in Chrome (required) and Safari, or on a real Android phone in Chrome (see [Android](#android)), against a debug build of SnapToCursor on this Mac.

```sh
e2e/run.sh                                  # Chrome, every scenario
E2E_BROWSERS="chrome safari" e2e/run.sh     # both browsers
e2e/run.sh photo video                      # some scenarios (pair always runs first)
```

`run.sh` does the following:
1. Builds the phone page and `cargo build`.
2. Starts `target/debug/snaptocursor` with `SNAPTOCURSOR_LANG=en`, unless a debug app already answers on `127.0.0.1:47801/debug/status`. The checks match English text, so an app you start yourself needs `SNAPTOCURSOR_LANG=en` too. The phone page is opened with `?lang=en`, so the phone itself can be set to any language.
3. Builds the UI tests with `xcodebuild build-for-testing -allowProvisioningUpdates`.
4. Runs the scenarios, prints a summary, and stops the app.

Every external command is bounded with `perl -e 'alarm N; exec …'`. Output goes to `e2e/out/`, which is gitignored:
- per-test logs (redacted)
- `summary-<browser>.json`
- on failure, `<browser>-<test>-attachments/`: a screenshot plus the browser's element tree

## Scenarios

| name | phone (XCUITest) | Mac (orchestrator) checks |
|---|---|---|
| pair | opens the pairing URL; badge "Connected" | `/debug/status` gives `phone_connected: true` |
| photo | card shows; Take photo → shutter → Use Photo; sending starts at once (no Send button) | `request_photo` returns 1 JPEG, long edge ≤ 1568, and "Photo saved at" |
| decline | types a reason, then Decline | result is `The person declined: <reason>` |
| cancel | Take photo → shutter → Use Photo → Cancel while sending; card is back at Take photo; then Decline | capture bodies are stalled (`/debug/capture-stall`) so Cancel lands mid-upload; after Cancel the call hasn't returned, the request is still pending and no `.part` file is left; result is `The person declined: <reason>` |
| video | Record video → about 3 s → stop → Use Video; sending starts at once | `request_video` returns 6 JPEG frames and "Video saved at … (n s)" |
| liveness | badge goes "Reconnecting…", then "Connected" again | SSE writes are paused for 25 s; presence goes false, then true |
| freefolder | "Take photo" with no request open → shutter → Use Photo; shows exactly "Saved to e2e-out-folder and copied" | creates `<dev data>/e2e-out-folder`, sets it with `/debug/delivery-folder` and `PUT /debug/delivery` mode `folder` (and checks both took before the phone sends); a file named `SnapToCursor YYYY-MM-DD at HH.MM.SS.<ext>` is there; cleanup removes the folder, sets the folder to null and restores the mode |
| latest | none (runs after freefolder) | MCP `get_latest_capture` returns 1 JPEG image block |
| freepaste | as freefolder; shows exactly "Copied on your Mac. Press ⌘V to paste." | `/debug/delivery-dry-run` on, mode `paste`; the clipboard is set to text first, then `osascript -e 'clipboard info'` lists JPEG or TIFF (only the type list is read); cleanup turns dry-run off and restores the mode |
| picker | "Paste at cursor" is on; one tap turns it off | sets mode `paste` first; `GET /debug/delivery` gives mode `folder`; restores the previous mode. Nothing is sent |
| unpair | "This phone isn't paired anymore." is shown, badge "Not paired"; taps "Ask your Mac to pair", reports the 4-digit code, and is "Connected" again after Allow | revoke (Settings' **Unpair all…** path: a new pairing secret, no phones left); message within 5 s; presence drops; `/debug/status` shows the same `pair_code`; `/debug/pair-answer` allows it; presence comes back |

Default order: pair, photo, decline, cancel, video, liveness, freefolder, latest, freepaste, picker, unpair.

The free-capture scenarios use the same "Take photo" button as requests: with no request open it sends a free capture, so the orchestrator checks no request is pending first. They never send a capture to a folder without first setting `e2e-out-folder`, so your real `~/Downloads` is never written. Paste mode runs only in dry-run: the Mac copies to the clipboard (overwriting it) but never posts a keystroke and never asks for Accessibility. The real paste is item 8 of [`docs/manual-checklist.md`](../docs/manual-checklist.md).

The freefolder cleanup resets the debug delivery folder to null (`/debug/delivery-folder` `{"path": null}`), removes `e2e-out-folder` and restores the previous mode, even when the scenario fails.

Each scenario is its own UI test, `E2EUITests/test<Name>`, so it can run alone. The tests print `E2E-MARK …` lines; the orchestrator reacts to them, e.g. by pausing or revoking once the page is connected.

## Layout

- `ios/E2E.xcodeproj` holds one UI-test bundle, `dev.snaptocursor.e2e.uitests`. It has no host app; the tests drive the browser by bundle id.
  - Signing is automatic with the Personal Team `JY279B9GCP` (override it with `E2E_TEAM`).
  - Chrome opens the URL through `googlechrome://`. Safari has no http scheme, and the phone's default browser is Chrome, so the URL is typed into Safari's address bar.
- `mac/orchestrator.mjs` is Node with built-ins only, and runs on Node 22 and 24. It talks to the app over:
  - MCP at `http://127.0.0.1:47801/mcp`
  - the debug hooks (see below)

  It never calls the phone API (`/api/*`): that answers only sealed requests from a paired phone. What it used to read and set there (pending requests, the delivery mode, declining a leftover request) goes through debug hooks that answer the same JSON.

  It reads the pairing secret from `~/Library/Application Support/SnapToCursor-dev/pairing-secret`. Debug builds use `SnapToCursor-dev`; only the release app uses `SnapToCursor`, so a run never touches the owner's pairing or captures. A phone paired with the release app has to pair again with the debug app. Failure screenshots can show the secret. It builds the URL the way the app does: `http://<LocalHostName>.local:47800/#p=…`. Set `E2E_PAIRING_HOST` to use an IP instead.

  Each browser pairs as its own phone, with its own key, so the debug app's **Phones** list grows by one per browser. The unpair scenario ends with Unpair all and a fresh pairing by Ask your Mac.
- Debug hooks live in `apps/desktop/src-tauri/src/debug_hooks.rs` and exist only under `cfg(debug_assertions)`. They're served on the loopback MCP listener, never on the phone port. Any request with an `Origin` header is refused.
  - `POST /debug/sse-pause?secs=N`
  - `POST /debug/capture-stall?secs=N` (0 ends it)
  - `POST /debug/revoke`
  - `POST /debug/phone-start`: start the phone server (it no longer binds at launch until a phone is paired); the orchestrator calls it first
  - `GET /debug/status`: `phone_connected`, and `pair_code` while a phone asks to pair
  - `POST /debug/pair-answer` `{"code": string, "allow": bool}`: Settings' Allow/Deny
  - `POST /debug/delivery-folder` `{"path": string|null}`: set or clear the custom folder
  - `POST /debug/delivery-dry-run` `{"on": bool}`: paste mode copies but never posts a keystroke
  - `GET /debug/delivery`, `PUT /debug/delivery` `{"mode": "paste"|"folder"}`: the "Paste at cursor" switch (on = paste, off = folder), `{"mode", "folder_name"}`, as a phone sees it
  - `GET /debug/state`: `{"pending": [...]}`, the agents' open requests
  - `POST /debug/decline/{id}` `{"reason"?}`: decline a request, as the phone's Decline does

## The pairing secret

The orchestrator never prints the pairing secret. Every line it prints or writes passes through a redactor (`#p=…redacted`, and `t=…redacted` for an old token).

XCUITest itself logs the URL it opens for Chrome, secret included, in the xcresult bundle. It truncates typed text, so the URL typed into Safari isn't logged in full. The orchestrator deletes each xcresult after exporting the failure attachments, and drops screen recordings from the export. Set `E2E_KEEP_XCRESULT=1` to keep them for debugging. Treat kept bundles as secret, and unpair afterwards.

## Moving over from an old build (by hand)

Phones paired before per-phone keys carry the old shared token (`?t=` in the URL, or saved in the page). They move over to their own key by themselves, without scanning. Check it once per release that changes pairing, by hand:

0. Start from a dev data folder that has never run this build: quit SnapToCursor and delete `legacy.json`, `pairing-secret` and `phones.json` from `~/Library/Application Support/SnapToCursor-dev` (or choose **Unpair all…** in this build first). Otherwise the old token may never move over, and the check fails falsely.
1. Build and run the previous release's debug build in its own worktree, leaving this one as it is: `git worktree add ../stc-prev v0.5.0`, then in `../stc-prev` run `e2e/run.sh pair` (or start `../stc-prev/apps/desktop/src-tauri/target/debug/snaptocursor` with `SNAPTOCURSOR_LANG=en` and scan its QR code). The phone pairs the old way (`?t=` URL).
2. Quit it. In this worktree, build and start this build: `cargo build` in `apps/desktop/src-tauri`, then `SNAPTOCURSOR_LANG=en apps/desktop/src-tauri/target/debug/snaptocursor`. Afterwards, `git worktree remove ../stc-prev`.
3. On the phone, go back to the open page (or reopen the saved link). Without scanning, it shows "Connected"; a "New phone paired" notification names it, and it is in Settings' **Phones** list.
4. Take a photo from the page: it arrives.

Record the result (phone, browser, both builds) in the pull request.

## Other env vars

`E2E_DEVICE` (UDID; defaults to the owner's iPhone 15 Pro), `E2E_BROWSER` (orchestrator) / `E2E_BROWSERS` (run.sh), `E2E_PHONE_PORT`, `E2E_MCP_PORT`, `E2E_OUT`.

## One-time setup (owner, on the phone)

1. **Developer Mode** on: Settings → Privacy & Security → Developer Mode. The phone restarts.
2. The phone is paired with this Mac in Xcode, over USB or the same Wi-Fi. `xcrun devicectl list devices` shows it as `available (paired)`.
3. **UI automation** allowed: Settings → Developer → Enable UI Automation.
4. **Trust the developer certificate** after the first install. The first run fails with "Developer App Certificate is not trusted". Go to Settings → General → VPN & Device Management → "Apple Development: …" → Trust.
5. **Camera access** granted to Chrome, and to Safari for Safari runs. Take one photo from the phone page by hand once, so the permission prompt doesn't appear during a run.
6. Mac and iPhone are on the same Wi-Fi, and the owner's release or dev SnapToCursor isn't running. Ports 47800 and 47801 must be free, or held by a debug build.

The camera takes real pictures of whatever is in front of it. Keep the phone unlocked, and set Auto-Lock to Never during a run.

## Android

```sh
E2E_PHONE=android e2e/run.sh                # every scenario on the Android phone
E2E_PHONE=android e2e/run.sh photo cancel   # some scenarios (pair always runs first)
```

The same scenarios and the same Mac-side checks run, in Chrome on the Android phone. Only the phone step differs: instead of an XCUITest, the orchestrator runs `android/driver.mjs <testName>`, which mirrors that XCUITest step for step and prints the same `E2E-MARK` lines.

- The driver controls Chrome through the DevTools protocol, over `adb forward tcp:9223 localabstract:chrome_devtools_remote` (`android/cdp.mjs`). It reads the page's own DOM only, never Chrome's UI, so the phone's language doesn't matter.
- Taps are real touch events (`Input.dispatchTouchEvent`), as a finger sends them. A shutter tap opens the file chooser; the driver catches it and answers with a fixture from `apps/desktop/src-tauri/tests/fixtures` (`sample.jpg`, `sample.mov`). The camera app never opens, so the real camera is a manual check (`docs/manual-checklist.md`).
- Typing (the decline reason) sets the focused field's value and fires an `input` event, as the browser does when a keyboard commits text. `Input.insertText` leaves the field empty on Android, and `adb shell input text` goes through the keyboard app, which capitalises and corrects it. Decline reasons start with a capital so a person's keyboard would leave them as they are.
- The pairing URL is the `.local` one, opened with an Android VIEW intent, the way a scanned QR code opens it. It's in the `adb` command line on the phone, and never in a log.
- On failure, `out/android-<test>-attachments/` holds a screenshot and the page's text.

Env: `E2E_ANDROID_SERIAL` (defaults to the owner's Moto g60, `ZD2225QCD9`), `E2E_CDP_PORT` (9223), `ADB` (path to adb).

One-time setup on the phone: Developer options → USB debugging on, allow this Mac when asked, and no lock screen (or keep it unlocked). The driver wakes the screen before and during each step.

## Limits

- Liveness is faked by pausing the app's SSE writes. Real Wi-Fi loss can't be tested here, because the device tunnel itself runs over Wi-Fi. So the Mac-side TCP drop (`TCP_RXT_CONNDROPTIME` 15 s) isn't exercised.
- Videos from `<input capture>` are 360×480, iOS's quality; the page can't raise it.
- Free Personal Team provisioning profiles expire after 7 days. `-allowProvisioningUpdates` renews them on the next build.
