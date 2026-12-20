<p align="center">
  <img width="128" height="128" src="apps/desktop/src-tauri/icons/128x128@2x.png" alt="SnapToCursor icon">
</p>

<h1 align="center">SnapToCursor</h1>

<p align="center">
  <b>Snap it on your phone. It lands where you're typing.</b><br>
  Photos, videos and files from your phone, pasted at your cursor or saved to a folder.<br>
  Over your own Wi-Fi. No cloud, no account, no app to install on the phone.
</p>

<p align="center">
  <a href="https://github.com/andidev/snap-to-cursor/releases/latest"><b>Download for macOS</b></a>
  &nbsp;·&nbsp; <a href="https://github.com/andidev/snap-to-cursor/releases/latest"><b>Download for Windows</b></a>
  &nbsp;·&nbsp; <a href="https://github.com/andidev/snap-to-cursor/releases/latest"><b>Download for Linux</b></a>
  &nbsp;·&nbsp; <a href="https://andidev.github.io/snap-to-cursor/">Website</a>
  &nbsp;·&nbsp; <a href="LICENSE">Apache-2.0 licensed</a>
  &nbsp;·&nbsp; <a href="https://github.com/sponsors/andidev">❤️ Sponsor</a>
</p>

<p align="center">
  <a href="https://github.com/andidev/snap-to-cursor/actions/workflows/test.yml"><img src="https://img.shields.io/github/actions/workflow/status/andidev/snap-to-cursor/test.yml?branch=main&label=tests%3A%20macOS%20%C2%B7%20Windows%20%C2%B7%20Linux" alt="Tests on macOS, Windows and Linux"></a>
  <a href="https://github.com/andidev/snap-to-cursor/actions/workflows/security.yml"><img src="https://github.com/andidev/snap-to-cursor/actions/workflows/security.yml/badge.svg?branch=main" alt="Security checks"></a>
  <a href="https://github.com/andidev/snap-to-cursor/actions/workflows/codeql.yml"><img src="https://github.com/andidev/snap-to-cursor/actions/workflows/codeql.yml/badge.svg?branch=main" alt="CodeQL"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/andidev/snap-to-cursor"><img src="https://api.scorecard.dev/projects/github.com/andidev/snap-to-cursor/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/18008"><img src="https://www.bestpractices.dev/projects/18008/badge" alt="OpenSSF Best Practices"></a>
  <a href="docs/translating.md"><img src="https://img.shields.io/badge/languages-8-blue" alt="Languages: 8"></a>
</p>

<p align="center">
  <sub>Built with ❤️ using
  <a href="https://claude.com/claude-code"><img src="site/media/built-with/claude.svg" width="14" height="14" alt=""> Claude Code</a>
  and
  <a href="https://github.com/obra/superpowers"><picture><source media="(prefers-color-scheme: dark)" srcset="site/media/built-with/superpowers-dark.svg"><img src="site/media/built-with/superpowers-light.svg" width="18" height="14" alt=""></picture> Superpowers</a>.
  See <a href="CONTRIBUTING.md#code">how it's built</a>.</sub>
</p>

<p align="center">
  <img src="site/media/demo-paste.gif" width="960" alt="A photo of a printer label, taken on the phone, is pasted into a Claude chat on the computer, and Claude answers which paper rolls fit.">
</p>

* [Features](#features)
* [Install](#install)
* [Connect your phone](#connect-your-phone)
* [Let your AI agent ask for photos](#let-your-ai-agent-ask-for-photos)
* [Privacy](#privacy)
* [FAQ](#faq)
* [Build from source](#build-from-source)
* [Ideas and contributing](#ideas-and-contributing)
* [Support the project](#support-the-project)
* [License](#license)

## Features

### Take a photo, it's already pasted

Click into any text field on your computer (a chat, an email, a doc, your coding agent) and tap the shutter on your phone. The photo is **pasted right at your cursor**. No AirDrop, no messaging yourself, no hunting through Downloads.

### Videos and files too

Record a **video** or send **any file** from your phone the same way. Prefer files on disk? Switch to **Save to folder** and everything goes to Downloads or a folder you choose, with one tap on the phone.

### Your agent can ask for proof

Coding agents increasingly need to see the real world: *is the LED green now? what does the label on the router say?* SnapToCursor gives any MCP-capable agent (Claude Code, Cursor, Codex CLI, Gemini CLI, VS Code, Zed and more) a tool to **ask you for a photo or video**. The request shows up on your phone, you tap, the agent gets it. Answer with whatever fits: a photo, a video, or a screenshot or file you already have; the agent is told when it got something other than what it asked for. Agents can't watch video, so they receive **still frames** plus the path to the file.

### Screenshots (Mac, Windows and Linux)

<p align="center">
  <img src="site/media/demo-screenshot.gif" width="960" alt="On a Mac, ⌘⇧2 picks an area of a web page with a misaligned Send invite button; in the editor an arrow points at the button, a note says Button overflows and the email address is blurred; the marked-up screenshot is then pasted into an agent's chat box with Can you fix this?">
</p>

Press **⌘⇧1** on the Mac or **Alt+Shift+1** on Windows and Linux (changeable in Settings) and pick what to capture on any display:

- hover a window and click it (not on Linux with Wayland, which doesn't tell apps where windows are: there a click takes the whole screen),
- drag an area (hold Space while dragging to move it),
- or click the empty desktop (or press F or Enter) for the whole screen. Esc cancels.

A hint next to the pointer says what a click or a drag will take. Hold **⌘** on the Mac, or **Alt** on Windows and Linux, as you let go to skip the editor: the same key as in the shortcut, so you can keep it down from the shortcut through the pick.

A small editor opens to mark it up (going to the clipboard, the screenshot is already on it):

- pick a tool in the bar or by its letter: **A**rrow (or L, as in Figma), **R**ectangle, **T**ext, Step (**N**, numbered or lettered badges: 1, 2, 3… or A, B, C…), **P**encil (to draw freehand), **M**arker (a highlighter that keeps text readable; ⇧ for a straight line), **H**ide (covers something for good: nothing under it is kept);
- the keys work as in Figma: ⇧ keeps arrows at 45° and rectangles square (and keeps proportions while resizing, or one direction while moving), ⌥ draws or resizes from the center, ⌥-drag moves a copy, ⌘D duplicates, the arrow keys nudge (⇧ for 10 pixels);
- double-click anywhere adds text; with Text, click to start or drag to set a width it wraps to. Enter starts a new line, Esc ends the text and ⌘Enter is Done; drag a selected text's side to change its width (double-click the side to go back);
- drag the dot in the middle of a selected arrow to bend it; its menu can drop the heads for a plain line;
- draw past the screenshot's edges too: the finished image grows to fit, transparent outside the capture;
- a mark's menu has its colour and size (small, medium, large: letters for text, thickness for lines), also while you type; ⌘⇧> and ⌘⇧< step the size, as in Figma; the next mark, and the next screenshot's, gets the last colour and size;
- click a mark to move or resize it; ⇧-click adds or removes marks and ⌘A selects them all: they move, nudge, duplicate and delete together, and the menu changes whatever they have (colour, size, arrowheads); a rectangle's menu can tint it with its colour or fill it solid; ⌘Z undoes.

**Done** (Enter) replaces the clipboard's screenshot with the marked-up one, or saves it to your save folder: the editor's own toggle (**Clipboard** or the folder's name) chooses, and Settings has the same choice. It never pastes by itself, and Esc deletes the screenshot and puts back what the clipboard held before (with a mark selected, Esc first lets go of it; with marks drawn, it asks for a second Esc). Your agent gets it from `get_latest_capture`. On Windows and Linux, Ctrl stands for ⌘ (Ctrl+Z, Ctrl+D, Ctrl+V). Needs macOS 14 Sonoma or later and Screen Recording permission on the Mac; any Windows 10 or 11 (no permission needed); on Linux, a desktop with the screenshot portal (GNOME and KDE have it): GNOME asks once to **Allow** screenshots.

### Screen recording (Mac, Windows and Linux)

Press **⌘⇧2** (**Alt+Shift+2** on Windows and Linux), or choose **Record Screen** in the menu bar or tray, and pick a window, an area or a whole screen, the way you do for a screenshot. Press **V** in the picker to switch between photo and video. In video mode the picker's toolbar turns the microphone (**M**), **Show clicks** (**C**) and the countdown (**T**) on or off, and recording starts as soon as you pick: after a 3 s countdown, which any key cancels. Settings sets the countdown's length (3, 5 or 10 s) and computer audio. A click on a window records the area it covers, so whatever comes up on top of it is in the video; ⇧-click records the window alone.

- While it records, a small pill under the area holds stop (with the timer), pause, restart and discard; the menu bar icon (on Windows, the tray icon's tooltip and red dot; on Linux, the icon's title and red dot in GNOME's top bar, the red dot alone in KDE Plasma's panel) shows the time and has the same actions. The pill, the outline and the countdown are never in the video. Pressing ⌘⇧2 again stops it. Restart and discard ask first once the recording is past 10 s. After Stop the pill says **Saving…** until the editor opens. The pill's Mic and Computer audio buttons mute and unmute while recording, and turn on a source that was off at the start.
- The editor plays the clip and has a filmstrip with two trim handles; drag across the filmstrip to pick the part to keep, and double-click a cut-off part to keep the whole clip again. Pick **MP4** (**WebM** on Linux without an H.264 encoder) or **GIF** (GIF up to 30 s, and without sound), and **Clipboard** or a folder as in the screenshot editor. With the mic and computer audio both on, each has its own lane under the filmstrip: mute one to leave it out of the export. On the Mac the lanes appear a moment after the editor opens; until then you hear the take as recorded. **Done** closes the editor and exports in the background; the menu bar shows the progress. If the export fails, the menu bar menu offers **Try again** and **Open in editor**.
- The clipboard gets the file, so ⌘V (Ctrl+V) pastes it into Slack, Finder, Explorer or Files, or a mail; a terminal agent gets its path. **Edit Last Capture** reopens the last recording, untrimmed, to change the trim.
- Agents can't watch video, so they get a cheap overview from `get_latest_capture`: one contact sheet of up to 8 time-stamped frames from where the screen changed, plus the clicks (`0:02.4 click at (954, 342)`) and where the screen moved, as text. The tool `get_recording_frames` returns the frames of a time range, cropped if needed (up to 20 images a call), so an agent can check an animation frame by frame.

Needs macOS 15 Sequoia or later and Screen Recording permission, and Microphone permission if you turn the mic on. On older macOS, **Record Screen** is greyed out and the rest of SnapToCursor works as before. On Windows it needs Windows 10 version 2004 or later and no permission; for the mic, **Settings → Privacy & security → Microphone → Let desktop apps access your microphone** must be on (if it isn't, the picker's Mic says so). Computer audio on Windows is the whole system's sound. On Linux it needs the ScreenCast portal (GNOME on Wayland and Xorg, and KDE Plasma in a Wayland session: Plasma on X11 can't share the screen; GNOME asks once to **Share** the screen, Plasma asks which screen and remembers it) and GStreamer's PipeWire and VP8 plugins (Ubuntu has them); it records an area or a whole screen, not a window, as WebM (MP4 with gstreamer1.0-plugins-bad and openh264 or a hardware H.264 encoder) or GIF. An MP4 has AAC sound when GStreamer has an AAC encoder, else Opus, which QuickTime, older Safari and some chat apps play without sound: if that matters, add a GStreamer AAC encoder (voaacenc or fdkaacenc). Wayland gives apps no way to keep their windows out of a recording, so on Linux the outline sits just outside the area, the pill beside it (it can't be dragged), and a whole screen has neither: stop it with **Alt+Shift+2** or the tray, or GNOME's own **Stop sharing**. Clicks are shown only on X11.

### Pair once

Scan a QR code from the menu bar (or the Windows or Linux system tray) and you're connected, across reboots and Wi-Fi reconnects. Add the page to your Home Screen and it opens like an app. One phone can be paired with several computers, each with its own name.

### Stays up to date

When a new version is out, SnapToCursor downloads it in the background and restarts into it at a quiet moment: after you log in or when the computer wakes (before you touch the keyboard or mouse), or after 10 minutes away. Never while you record, have an editor or picker open, export, wait on a phone, agent or pairing request, or have Settings or Connect a Phone open (then it waits for 10 idle minutes). The menu shows **Restart to Update to X** if you want it now. **Settings → Install updates automatically** turns this off. The Linux `.deb` opens the download page (**Get**) instead.

### Works with the phone you have

iPhone (Safari or Chrome) and Android (Chrome). Nothing to install from an app store. On the computer: macOS, Windows 10 and 11, or Linux (tested on Ubuntu 24.04 with GNOME on Wayland and on Xorg, and with KDE Plasma 5.27 on Wayland and X11).

## Install

### macOS

1. Download `SnapToCursor_…_macOS.zip` from the [latest release](https://github.com/andidev/snap-to-cursor/releases/latest). Your browser or Finder unzips it into **SnapToCursor**.
2. Drag **SnapToCursor** into **Applications** and open it from there. macOS stops it the first time (see below).
3. Once it's running, SnapToCursor lives in the **menu bar**.
4. Allow **Accessibility** when asked. It's needed to paste into other apps. Without it, captures are only copied to the clipboard.
5. The first time you press **⌘⇧1**, allow **Screen Recording**. It's needed for screenshots and screen recordings.

### "Apple could not verify SnapToCursor is free of malware"

SnapToCursor is free and open source, and it isn't notarized by Apple yet (notarization requires a paid Apple developer account). So macOS shows this warning the first time you open the app:

1. Click **Done** in the warning (not **Move to Trash**).
2. Open **System Settings → Privacy & Security** and scroll down to **Security**.
3. Next to *was blocked to protect your Mac*, click **Open Anyway**, then confirm with your password or Touch ID.

After that, SnapToCursor opens normally, and updates don't ask again.

<details>
<summary>Prefer the Terminal?</summary>

After moving the app to **Applications**, remove its "downloaded from the internet" mark. Then macOS doesn't ask:

```sh
xattr -dr com.apple.quarantine /Applications/SnapToCursor.app
```

</details>

### Windows

1. Download `SnapToCursor_…_x64-setup.exe` from the [latest release](https://github.com/andidev/snap-to-cursor/releases/latest) and open it. Windows stops it the first time (see below).
2. The installer sets SnapToCursor up for your user account. It needs no administrator rights, and starts SnapToCursor when it's done.
3. SnapToCursor lives in the **system tray**, next to the clock. If you don't see it, click **^** to show hidden icons.
4. The first time you connect a phone (**Connect a phone…** in the tray menu), Windows Firewall asks whether SnapToCursor may use your networks. Leave **Private networks** ticked and click **Allow**, so your phone can reach it.

### "Windows protected your PC"

SnapToCursor isn't code-signed yet (a code-signing certificate costs money every year), so Microsoft Defender SmartScreen doesn't recognise it and stops the installer. You only have to get past it once:

1. Click **More info**.
2. Click **Run anyway**.

Updates install without this warning.

You can check what you're running: every release is built from this repository's source by GitHub Actions, and the build log is public.

### Linux

1. Download `SnapToCursor_…_amd64.AppImage` or `SnapToCursor_…_amd64.deb` from the [latest release](https://github.com/andidev/snap-to-cursor/releases/latest).
   * **AppImage:** run `chmod +x SnapToCursor_*.AppImage`, then run it. It updates itself. On Ubuntu 24.04 it needs `sudo apt install libfuse2t64` first (22.04: `libfuse2`); without it, it won't start.
   * **.deb:** run `sudo apt install ./SnapToCursor_*.deb`. For a new version its menu shows **Get …**, which opens the releases page: it can't install updates by itself. If apt notes that the file couldn't be accessed by user `_apt`, that's harmless: it installs anyway.
2. SnapToCursor lives in the **system tray**. Stock GNOME (not Ubuntu) shows no tray icons: install the *AppIndicator and KStatusNotifierItem Support* extension. Ubuntu has it built in. Settings shows a note when it can't find a tray.
3. Optional, for video thumbnails and HEIC photos: `sudo apt install ffmpeg libheif-examples`. The `.deb` recommends them.
4. On Wayland, allow **keyboard access** the first time a capture should paste (see below). On X11 there's nothing to allow.
5. The first time you press **Alt+Shift+1**, GNOME asks to allow applications to take screenshots: click **Allow** (KDE Plasma doesn't ask). On GNOME, on Wayland and Xorg alike, the shortcut is a custom keyboard shortcut that SnapToCursor adds for you (**Settings → Keyboard → Custom Shortcuts**, "SnapToCursor: Take Screenshot"); change it in SnapToCursor's Settings, not there.

SnapToCursor never needs root.

## Connect your phone

<p align="center">
  <img src="site/media/pairing.png" width="720" alt="The Connect a Phone window on the Mac shows a QR code and Phone connected; the phone next to it shows the SnapToCursor page with Connected.">
</p>

1. Make sure your phone and computer are on the **same Wi-Fi**.
2. In SnapToCursor's menu (the menu bar on a Mac, the system tray on Windows and Linux), choose **Connect a phone…** and scan the QR code with your phone's camera.
3. Optional: **Add to Home Screen** from the browser's share menu, so it opens like an app.

On the phone, **Goes to** chooses where captures end up: **Paste** at your cursor, or a folder (Downloads unless you pick another in Settings).

## Let your AI agent ask for photos

<p align="center">
  <img src="site/media/demo-agent.gif" width="960" alt="Claude Code prints a receipt on a receipt printer, asks for a photo of it, the photo is taken on the phone, and Claude reports that the printed total of 139.00 doesn't match the items, which add up to 129.00.">
</p>

SnapToCursor runs a local MCP server. Settings shows the exact commands for your machine. For Claude Code:

```sh
claude mcp add --transport http --scope user snaptocursor http://127.0.0.1:47801/mcp
```

For other clients, add it as an HTTP server:

```json
{ "mcpServers": { "snaptocursor": { "url": "http://127.0.0.1:47801/mcp" } } }
```

Clients that can only launch a command can run the app binary with `--mcp-stdio` instead. Settings shows the full path.

| Tool | What it does |
| --- | --- |
| `request_photo` | Asks you for a photo, with a prompt like *"Photo of the label on the back of the router"*, and waits for it. You can send a video or a file instead, and the agent is told. |
| `request_video` | Asks for a short video and returns still frames plus the video's path. A photo or file works as an answer too. |
| `wait_for_capture` | Waits for the next thing you send. |
| `get_latest_capture` | Returns the most recent capture. |

If you ignore or decline a request, the agent is told so. It never hangs.

## Languages

SnapToCursor follows your computer's language, and the phone page follows your phone's. You can pick another one in Settings → General → Language.

* English
* Español
* Português (Brasil)
* Deutsch
* Français
* 日本語
* 简体中文
* Svenska

The translations other than English are machine-made. If a line reads wrong, [report it as a bug](https://github.com/andidev/snap-to-cursor/issues/new?template=bug_report.yml). To help translate, see [docs/translating.md](docs/translating.md).

## Privacy

* **Local only.** Your phone talks straight to your computer over your own network. Nothing goes through a server, and there's no account.
* **Paired phones only.** Each phone pairs with its own key, from the QR code or by being allowed on the computer. Settings lists the paired phones; remove any of them there.
* **The agent connection stays on your computer.** The MCP server only listens on `127.0.0.1` and can't be reached from the network.
* **Encrypted between phone and computer.** Everything sent is encrypted with the phone's own key (X25519 and XChaCha20-Poly1305), so someone on the same network can't read or change it. The page itself loads over plain HTTP, so prefer networks you trust (home, office) to public Wi-Fi.
* **Screenshots stay on your computer.** SnapToCursor captures the screen only when you press the screenshot shortcut or choose **Take Screenshot**, never in the background. Screenshots are kept with your other captures.
* **Agents on your computer can read your latest capture.** Any program on your computer can ask the agent connection for the latest capture, a screenshot included, from up to the last 24 hours (15 minutes unless it asks for longer).
* **Clean up automatically.** Settings can delete old captures after a number of days, screenshots included.

## FAQ

### Why doesn't it paste?

On a Mac, check that **Accessibility** is on for SnapToCursor in **System Settings → Privacy & Security → Accessibility**. Settings shows a warning with an **Open Settings** button when it's off. Also make sure a text field has focus on the computer.

On Windows, SnapToCursor can't press keys in an app that runs as administrator: Windows doesn't allow it. The capture is still copied, and the phone says so: press **Ctrl+V** in that app yourself.

On Linux with Wayland, the desktop has to allow SnapToCursor to press keys. The first time a capture should paste, it is copied and the desktop asks to allow remote interaction or keyboard. Click **Allow** (or **Share**). If you allow within 10 seconds, that capture pastes; after that, captures paste directly. GNOME remembers it across restarts and logins, however you start SnapToCursor. KDE Plasma 5.27 shows a notification instead of asking, and doesn't remember it: after each start of SnapToCursor, the first capture is copied and pastes a moment later. **Settings → Keyboard access** shows the state and can ask again. If you refused, press **Ctrl+V** yourself after each capture.

Wayland can't tell which window is in front, so SnapToCursor always presses **Ctrl+V**. In a plain terminal (not Claude Code), press **Ctrl+Shift+V** yourself to paste a file path. A paste goes into whatever window has focus: a file manager window would get a copy of the file. On X11, SnapToCursor reads the window in front and uses **Ctrl+Shift+V** in terminals by itself.

### How do I paste a photo into Claude Code on Windows?

Claude Code in a Windows terminal reads an image from the clipboard on **Alt+V**, so SnapToCursor presses Alt+V for photos in Windows Terminal, PowerShell and the Command Prompt, and Ctrl+V everywhere else. To change it for one app, add its exe name to `paste-keys.json` in `%LOCALAPPDATA%\dev.andidev.snaptocursor`, for example `{"Cursor.exe": "alt"}`.

### Windows can't read my iPhone's HEIC photos.

Windows needs Microsoft's **HEIF Image Extensions** and **HEVC Video Extensions** from the Microsoft Store to read HEIC photos and HEVC videos. Without them, SnapToCursor still pastes or saves the file, but can't show it as an image, and an agent gets only the file's path.

### ⌘⇧1 doesn't take a screenshot.

On Windows, another app may hold Alt+Shift+1: Settings → Screenshots then says so; pick a different shortcut there.

On Linux with Wayland, apps can't grab keys. On GNOME, on Wayland and Xorg alike, SnapToCursor adds its shortcut to GNOME's custom keyboard shortcuts; it also starts SnapToCursor when it isn't running. On other X11 desktops (KDE Plasma on X11) SnapToCursor grabs the keys itself, so the shortcut works while it runs. Pick keys no other GNOME shortcut uses: GNOME takes those keys before SnapToCursor's Settings sees them, so recording them does nothing, and if another custom shortcut takes SnapToCursor's keys later, Settings → Screenshots says they're in use. Other Wayland desktops, KDE Plasma on Wayland among them, get no shortcut (Settings says so): use **Take Screenshot** in the tray menu, or add a shortcut in your desktop's keyboard settings that runs `snaptocursor --screenshot`. If you clicked **Deny** when GNOME asked about screenshots, SnapToCursor says so and asks again the next time you press the shortcut.

GNOME keeps the screenshot answer per app, and knows an app by the systemd unit it was started in (from the app grid or at login: `SnapToCursor`). It asks only while a window of that app is in front, never from a shortcut pressed in another app. So SnapToCursor moves itself into a unit of its own when it starts, and GNOME then knows it the way it knows an app started from a terminal and asks from anywhere. If that move fails (SnapToCursor's log says "could not leave the scope"), screenshots fail with "GNOME didn't let SnapToCursor ask to take screenshots". Then allow them yourself in a terminal (`SnapToCursor` is the app id the log names):

```sh
gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot SnapToCursor "['yes']"
```

Screenshots need **Screen Recording** permission: turn SnapToCursor on in **System Settings → Privacy & Security → Screen & System Audio Recording** (on macOS 14: **Screen Recording**). Settings shows a warning with an **Open Settings** button when it's off. If the screenshot shows the desktop without your windows, the permission is missing too. If another app uses ⌘⇧1, pick a different shortcut in **Settings → Screenshots**. Screenshots need macOS 14 Sonoma or later.

After an update, macOS can forget the permission even though the switch still looks on: select SnapToCursor in that list, remove it with **−**, then press the shortcut again and allow it.

### Pasting stopped working after an update.

macOS sometimes forgets the Accessibility permission when an app that isn't notarized is updated, even though the switch still looks on. Open **System Settings → Privacy & Security → Accessibility**, select SnapToCursor, remove it with **−**, then open SnapToCursor again and allow it.

### The phone can't connect.

* Both devices must be on the same network. Guest networks and some office Wi-Fi block devices from talking to each other.
* Allow incoming connections if macOS asks.
* On Windows, allow SnapToCursor when Windows Firewall asks the first time you connect a phone, with **Private networks** ticked. If your Wi-Fi is set to **Public**, the firewall still keeps phones out: Settings warns about it, and **Settings → Network & internet** switches it to **Private**. Missed the prompt? Allow SnapToCursor under **Windows Security → Firewall & network protection → Allow an app through firewall**.
* On Linux, a firewall can keep phones out. Ubuntu's `ufw` is off by default; if you turned it on: `sudo ufw allow 47800/tcp`. On Fedora: `sudo firewall-cmd --add-port=47800/tcp --permanent && sudo firewall-cmd --reload`. Without Avahi, the `.local` name also needs UDP 5353 (`sudo ufw allow 5353/udp`). Port 47801 is for agents on this computer only and needs no rule.
* The `.local` name works when Avahi runs (most desktops). Otherwise SnapToCursor answers mDNS itself. The IP address link always works.
* SnapToCursor uses ports **47800** (phone) and **47801** (agents). If another program holds one, Settings says which.

### How do I update?

Nothing to do. A new version downloads in the background and SnapToCursor restarts into it at a quiet moment: right after you log in, after 10 minutes with no keyboard or mouse, or just after the computer wakes. It never restarts while you record, with an editor or picker open, during an export, while an agent waits for a capture, while a phone is sending, or while a pairing request waits (including the countdown and pauses of a recording). With Settings or Connect a Phone open it waits for 10 idle minutes. Want it now? The menu shows **Restart to Update to …**. Afterwards you get one "Updated to …" notification (on the Mac, click it for the release notes; on Windows and Linux the menu shows **What's New in …**).

To stay in control, turn off **Settings → Install updates automatically**: you then get a notification and **Update to …** in the menu, and it installs when you click. The Linux `.deb` can't update itself: its menu shows **Get …**, which opens the releases page. If SnapToCursor can't write to where it's installed (the Mac app or its folder), it tells you about the update and you click to install, as before. Updating from 0.6.0 or earlier needs one click on the menu item; after that, updates install themselves. Settings shows which version you have.

### Does it work away from home?

Not yet. Phone and computer need to be on the same network.

### Why "Cursor"?

It's the cursor where you type: SnapToCursor pastes into any app. (Yes, that includes the Cursor editor.)

## Build from source

Requires Node 24+, pnpm and Rust. On Windows, also the Visual Studio Build Tools with **Desktop development with C++** (WebView2 is part of Windows 11). On Linux, the packages CI installs: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev pkg-config file`.

```sh
pnpm install
pnpm build      # builds the phone page, settings and the app (.app on macOS, setup .exe on Windows, AppImage and .deb on Linux)
pnpm test
pnpm dev        # runs the app in development
```

On the Mac, `pnpm dev` runs a bare program that macOS doesn't give its own Screen Recording permission, so screenshots don't work there. To try a branch for real next to an installed SnapToCursor, run `scripts/build-mac-dev.sh`: it builds **SnapToCursor Dev**, a copy with its own app id, permissions and settings, installs it in `~/Applications` and opens it. Signed with your Apple Development certificate, it keeps its permissions across rebuilds. The first time, add it under System Settings › Privacy & Security › Screen & System Audio Recording with **+**, then open it again. Run one of the two apps at a time: they share the shortcuts.

## Ideas and contributing

SnapToCursor grows from what its users need, while keeping a minimal interface and quick flows. [Ask for a feature](https://github.com/andidev/snap-to-cursor/issues/new?template=feature_request.yml) or [report a bug](https://github.com/andidev/snap-to-cursor/issues/new?template=bug_report.yml): those decide what gets built next. See [CONTRIBUTING.md](CONTRIBUTING.md) for how pull requests work.

## Support the project

SnapToCursor is free and open source. Shipping it still costs money every year:

* **macOS:** the Apple Developer Program ($99 a year) signs and notarizes the Mac app, so it opens without Gatekeeper getting in the way.
* **Windows:** a code signing certificate signs the installer, so Windows SmartScreen stops warning about it. Today it isn't signed yet.

If SnapToCursor saves you time, [sponsor it on GitHub](https://github.com/sponsors/andidev). A one-time beer helps as much as a monthly sponsorship.

## Security

See [SECURITY.md](SECURITY.md) for what SnapToCursor exposes on your network and how to report a problem.

## License

[Apache-2.0](LICENSE) © Anders Steiner
