# Windows screenshots checklist results, 2026-12-04

A debug build of branch `claude/screenshot-windows-impl-26856d`, run next to the installed 0.3.0
under its own identifier (`TAURI_CONFIG={"identifier":"dev.andidev.snaptocursor.wintest"}`) and
its own ports (`phone_port` 47810, `mcp_port` 47811 in the dev data folder's `settings.json`),
so the installed app kept running. Keys and mouse were synthesized with `SendInput`-style calls
(scan codes included); results were read from window state, the app log, screen captures and the
clipboard.

PC: HP OMEN, Windows 11 Home 10.0.26300, one 2560×1600 display at 150%.

`cargo test` (326 unit and every integration test), `pnpm test` in `apps/settings` (195) and
`cargo clippy --all-targets` (no new warnings in the new files) pass on this PC. The ignored
hardware tests pass by hand: `windows_grab` (grab and window list) and `windows_clipboard`
(PNG round trip and restore, on the real clipboard). A `cargo check --target aarch64-apple-darwin`
could not run here (no C compiler for `objc2-exception-helper`); macOS CI covers it.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | Ctrl+Shift+2 shows the picker | PASS | Overlay visible 14–38 ms after the key; frozen image ready ~210 ms (GDI grab of 2560×1600 ~190 ms). |
| 2 | The overlay covers the display and has the keyboard | PASS after a fix | 2560×1600 physical, topmost, `WDA_EXCLUDEFROMCAPTURE`. First build: Windows kept the keyboard with the previous app, so Esc did nothing; the overlay now takes the foreground. |
| 3 | Esc on the picker | PASS | Overlay hides; the keyboard goes back to the app in front before (Notepad). |
| 4 | Click a window | PASS | The Claude app window (2560×1528, taskbar left out) opens in the editor. |
| 5 | Drag an area | PASS | 1000×600 px drag → 999×600 image (mouse positions are whole CSS pixels at 150%). |
| 6 | Editor image | PASS after a fix | First build: "Failed to fetch": WebView2 serves `frozen://` as `http://frozen.localhost/`, which reaches the handler as `frozen://localhost/…`. |
| 7 | Editor fits the display | PASS after a fix | The title bar now comes out of the fitted size, so the window stays above the taskbar. |
| 8 | Arrow, Ctrl+Z, Ctrl+Shift+Z, Enter | PASS | The clipboard gets the marked-up PNG (+ `CF_DIB`); the arrow's red is in it. |
| 9 | Esc in the editor restores the clipboard | PASS | Text copied before Ctrl+Shift+2 is back after Esc; focus back to Notepad. |
| 10 | Clipboard history | PASS (by design, see below) | Every write carries `CanIncludeInClipboardHistory=0`, `CanUploadToCloudClipboard=0`. |
| 11 | Settings → Screenshots on Windows | PASS | Shows **Ctrl+Shift+2**, Goes to, Picker style; no Screen Recording row. |
| 12 | Record a new shortcut | PASS | Ctrl+Shift+3 saved as `CmdOrCtrl+Shift+3`; the old one stops working, the new one opens the picker; set back to Ctrl+Shift+2. |
| 13 | Open With (an image as an argument) | PASS | First launch with a PNG argument opens it in the editor. A second instance forwards it (same code path; not separately run). |

After the run, the owner chose **Alt+Shift+2** as the Windows default (Alt is where ⌘ is on a Mac
keyboard); the rows above were run with Ctrl+Shift+2, and Alt+Shift+2 was checked the same way.

Not checked (needs the owner or other hardware):

- How the picker looks: the overlay is excluded from every capture, mine included, so its
  highlight, hint and dimming were never seen. Look at both picker styles (Glow, Frosted).
- Two or more displays, and displays at different scales (the points mapping is unit-tested).
- The tray menu's Take Screenshot and Edit Last Screenshot.
- Done in Folder mode (shared code, unit-tested; not run here to keep the Downloads folder clean).
- Pasting the screenshot into Claude Code, Cursor, Slack, a browser chat box.
- Full-screen games, HDR displays, protected video (DRM content is black in GDI captures).
- The NSIS installer's "Open with" entry for PNG/JPEG.
