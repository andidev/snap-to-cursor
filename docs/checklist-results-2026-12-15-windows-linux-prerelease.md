# Checklist results: Windows and Linux before 0.6.0, 2026-12-15

What changed since v0.5.0 was built and tested on Mac first. This run covers it on Windows and
Linux: phone pairing and sealed traffic, the capture card, the screenshot and video editors, the
new recording flow, translations, Windows file names, Edit from the card, the upgrade from v0.5.0,
and the full automated suites.

Builds: debug builds of `origin/main` at 59bf815 (with `tauri/custom-protocol` and
`rust-embed/debug-embed`, so the pages are embedded as in a release), plus the fixes below.

- **Windows**: Windows 11 Home 26300, one 2560 × 1600 display at 150 %, WebView2.
- **Linux**: the VirtualBox VM (Ubuntu 24.04, GNOME 46 on Wayland, one 1278 × 798 display at 100 %).
- **Phone**: moto g60 (Android, Chrome) over USB, with `adb reverse` to the app's port.

Steps were run by Claude with scripted input and no help from a person:
- Windows: `SendInput` from PowerShell, the app's windows through WebView2's DevTools port
  (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`), window styles through
  Win32, clips through `ffprobe`/`ffmpeg`. A topmost test window with a clock and a moving box was
  the thing captured.
- Linux: input through the RemoteDesktop portal (`vminput.py`), the screen through VirtualBox's
  `screenshotpng`, the app's shortcuts through its single-instance D-Bus name (GNOME still had
  custom shortcuts from earlier test builds on Alt+Shift+1 and 2).
- Phone: the page through Chrome's DevTools over `adb forward`, and `e2e/mac/orchestrator.mjs`,
  which now also runs against Windows and Linux (d3b960e).

## Found and fixed

1. **Phone: a phone that had a key the computer forgot couldn't pair with a new QR code.** After
   Unpair all (or Remove) while the page was closed, scanning the new QR code opened the page
   with the new `#p=`, but the page tried its old key first, got "unknown phone", and showed
   "This phone isn't paired anymore". Seen on Linux and Windows. The page now pairs with the
   `#p=` it was opened with, once, before giving up. Fixed in 8f7a858, with tests; checked on the
   phone against the VM.
2. **Windows, Linux: Enter after clicking a button clicked the button again instead of Done.**
   WebView2 and WebKitGTK focus a button a mouse click lands on (WebKit on the Mac doesn't). In
   the video editor, muting a lane by its icon and then pressing Enter unmuted it and nothing was
   exported; after clicking GIF, Enter did nothing. The picker and the recording's ready control
   had the same trap. A mouse press on a button in those windows no longer takes the keyboard; a
   button reached with Tab still takes Enter and Space. Fixed in f768a9e, with tests; checked on
   Windows (mute a lane, Enter → MP4 with one audio track) and Linux (GIF, Enter → GIF exported).
3. **Settings said nothing when another app held the record shortcut.** When Alt+Shift+2 was
   taken as SnapToCursor started, the shortcut did nothing and only the log said why; the
   screenshot shortcut already showed "That shortcut is in use by another app." The record
   shortcut now shows it too. Fixed in 2b3ee46, with a test; checked on the VM in Japanese.

## Not fixed: the changelog

`CHANGELOG.md`'s Unreleased section covers translations, Request a feature, the editor bar
labels, ⌘ to skip the editor, the lazy phone port, Edit for rotated phone videos and the file
name changes. These, merged since v0.5.0, are not in it:

- The default shortcuts swap on Windows and Linux too: screenshots on Alt+Shift+1 (⌘⇧1), video
  on Alt+Shift+2 (⌘⇧2). A shortcut still on its old default moves (checked below). Users will
  notice this first.
- Per-phone keys: each phone pairs for its own key (QR code secret, the old token for a year, or
  Ask to pair), every request and answer is sealed, uploads go in resumable 4 MiB pieces, and
  Settings lists paired phones with Remove and Unpair all. That belongs under Security as well.
- The Step tool (numbered or lettered badges) and the Marker tool in the screenshot editor;
  rectangles can be tinted.
- Mute computer audio from the pill; mute the mic or computer audio after recording, in the video
  editor; one Mic / Computer audio toggle everywhere, with the echo warning in words.
- Edit from the card: Alt skips the editor; phone photos and videos get Edit.
- The card fades, stays a second after the pointer leaves, and a new capture drops finished ones.
- Windows: computer-audio capture no longer corrupts the heap; every window has a
  Content-Security-Policy.
- The recorder: double-click keeps the whole clip; smoother range drag.

## Automated suites

| Where | Result |
|---|---|
| Windows, frontend (`vitest`: i18n, settings, phone) | ✅ 42 + 538 + 199 pass (the settings and phone counts include the new tests). |
| Windows, `cargo test` | ✅ 973 pass (810 in the library), after the fixes. `--ignored win_`: ✅ 29 of 29. |
| Linux VM, `cargo test` | ✅ about 1,024 pass (861 in the library). `--ignored lx_`: ✅ 32 of 32. OpenH264 prints harmless log lines. |

## Phone

| Step | Windows | Linux (GNOME Wayland) |
|---|---|---|
| No port until a phone connects | ✅ A fresh data folder listens only on 127.0.0.1:47801; no firewall prompt. With `phone-seen` from an earlier phone, 47800 opens at launch. | ✅ Same. |
| `orchestrator.mjs` checks | ✅ All 11: pair, photo, decline, cancel, video, liveness, freefolder, latest, freepaste ("Copied on your PC. Press Ctrl+V to paste.", image on the clipboard), picker, unpair. | ✅ pair, photo, decline, cancel, video, liveness, picker, unpair. freefolder, latest and freepaste need the harness on the same machine as the app; not run. |
| Pair again after Unpair all while the page was closed | ❌→✅ Finding 1. | ❌→✅ Finding 1. |
| Risky file names | ✅ `Invoice (final).pdf` → `Invoice -final-.pdf`; `. .zshrc` → `zshrc`; `CON` → `_CON`; `NUL.txt` → `_NUL.txt`; `com1.log` → `_com1.log`; `a$(whoami);b\|c&d.txt` → `a--whoami--b-c-d.txt`; `` back`tick`.txt `` → `back-tick-.txt`; `trailing dots. . ` → `trailing dots`; `Rapport ünïcødé 日本 😀.txt` kept. | Not run (the Windows rules are the ones that differ). |

## Windows

| Step | Result |
|---|---|
| Screenshot picker and editor | ✅ The toolbar sits above the taskbar. Arrow, Rectangle, Text, Step (badges 1, 2), Pencil, Marker (translucent), Hide, Undo and Redo work; Ctrl+Z and Ctrl+Shift+Z too. Done saves a PNG to Downloads and puts PNG, DIB and Bitmap on the clipboard. Marks outside the image grow the export with a transparent edge, as `draw.ts` intends. |
| Card | ✅ "Screenshot copied · Downloads · … · Click to show in File Explorer", 21 px in from the work area's bottom right corner, and it never takes the keyboard (`WS_EX_NOACTIVATE`; typing into another window went on undisturbed). Clicking it selects the file in Explorer. In a brand-new folder ("My Shots, 2026") the very first click opened the folder without selecting the file; every later click selected it, and Explorer's own `/select` does the same in a new folder, so it's Explorer, not our quoting. |
| Card hidden while recording | ✅ During a take the card, pill and outline are excluded from capture (display affinity 0x11), and frames at 1, 4, 8 and 12 s show no card. |
| Recording flow | ✅ Alt+Shift+2 opens the picker on Video with Mic (M), Computer audio (A), Show clicks (C) and Start (T), which goes Right away → 3 s → On a key. The countdown says "Any key starts · Esc cancels", and a key starts it. On a key waits; Esc then leaves no take. The pill has Stop, Mute microphone, Mute computer audio, Pause, Restart and Discard; Pause ↔ Resume and the mutes toggle. Alt+Shift+2 during a take stops it and opens the editor. |
| Sound | ✅ A 26.7 s take had H.264 at 2560 × 1600 and AAC, with `mic.m4a` and `computer.m4a` beside it. The computer track holds the test tone (loopback works with the speakers muted), silent for the 3.4 s it was muted from the pill; the mic track holds room sound. |
| Video editor | ✅ Two lanes (mic, computer audio), trim handles, MP4 and GIF with a size estimate, Discard (asks first). ❌→✅ Enter after clicking a lane's mute (finding 2). A window take, computer audio muted, Enter: "Making MP4… · Cancel Export", then "MP4 copied", an 18.0 s 782 × 550 MP4 with one audio track, the file on the clipboard. |
| Alt skips the editor; Edit from the card | ✅ Alt+Enter in the picker takes the whole display with no editor, and the card offers Edit, which opens the screenshot editor. A phone photo's card has Edit too. |
| Translations | ✅ Japanese: Settings, its tabs and the window title (`SnapToCursor 設定`) render. German: nothing is clipped and the page is no wider than the window. `SNAPTOCURSOR_LANG` overrides the saved language, as intended. |

## Linux (GNOME on Wayland)

| Step | Result |
|---|---|
| Screenshot editor in WebKitGTK | ✅ The picker shows the hint and toolbar; Enter opens the editor. Arrow, Step 1 and 2, Marker and Hide (with its Blur / Erase / Box menu) draw, and the saved 1278 × 798 PNG matches the editor. |
| Card | ✅ "Screenshot copied · Downloads · … · Click to show in Files" at the bottom right on Wayland. |
| Recording | ✅ The picker on Video shows Mic, Computer audio, Show clicks and Start. The first take asked through GNOME's Share Screen (Remember ticked), later ones didn't. A whole-screen take has no pill (as on 2026-12-06); GNOME's indicator shows the time. The editor shows the filmstrip, trim, MP4 and GIF. ❌→✅ Enter after clicking GIF (finding 2); after the fix, "Making GIF…" and a 960 × 599, 3.9 s GIF. |
| Japanese | ✅ The VM has Noto CJK; Settings, the window title and the shortcut notes render. ❌→✅ Only the screenshot shortcut said it was taken (finding 3). |

## Upgrade from v0.5.0 (Windows)

A data folder shaped like v0.5.0's (its `recording.json` from this PC, `phone-seen`, and a
`pairing-token` made for the test), opened by the new build:

| Step | Result |
|---|---|
| Settings | ✅ `recording.json` kept every value; its shortcut, Alt+Shift+1 (v0.5.0's video default), moved to Alt+Shift+2, once (`.shortcuts-swapped`). |
| Old pairing | ✅ `pairing-token` became `legacy.json` (kept a year) and a new `pairing-secret`. Port 47800 opened at launch. |
| An old phone | ✅ A phone page holding only v0.5.0's `stc.token` reconnected by itself, moved over to its own key (`phones.json`: one phone with `moved_over_ms`), and its storage moved to `snaptocursor.phone`. |

## Not run

- **Installers.** NSIS, `.deb` and AppImage weren't built here: the release workflow's dry run
  builds them on every pull request and checks that they and their updater signatures exist
  (the last one passed today). Installing over v0.5.0 with a real installer, and the updater
  (debug builds never check), are left for the release itself.
- **Mic meter.** The picker's meter didn't move: the speakers were muted, so the test tone
  never reached the mic. The mic records (above). Speak into it once to see the meter.
- Two displays (one display here); KDE Plasma and GNOME on Xorg; Linux phone file names;
  light and dark appearance.
