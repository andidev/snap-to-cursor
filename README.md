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
  &nbsp;·&nbsp; <a href="https://andidev.github.io/snap-to-cursor/">Website</a>
  &nbsp;·&nbsp; <a href="LICENSE">Apache-2.0 licensed</a>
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
* [License](#license)

## Features

### Take a photo, it's already pasted

Click into any text field on your computer (a chat, an email, a doc, your coding agent) and tap the shutter on your phone. The photo is **pasted right at your cursor**. No AirDrop, no messaging yourself, no hunting through Downloads.

### Videos and files too

Record a **video** or send **any file** from your phone the same way. Prefer files on disk? Switch to **Save to folder** and everything goes to Downloads or a folder you choose, with one tap on the phone.

### Your agent can ask for proof

Coding agents increasingly need to see the real world: *is the LED green now? what does the label on the router say?* SnapToCursor gives any MCP-capable agent (Claude Code, Cursor, Codex CLI, Gemini CLI, VS Code, Zed and more) a tool to **ask you for a photo or video**. The request shows up on your phone, you tap, the agent gets it. Answer with whatever fits: a photo, a video, or a screenshot or file you already have; the agent is told when it got something other than what it asked for. Agents can't watch video, so they receive **still frames** plus the path to the file.

### Screenshots (Mac)

Press **⌘⇧2** (changeable in Settings) and pick what to capture on any display: hover a window and click, drag an area, or click the empty desktop (or press Enter) for the whole screen. Esc cancels. A small editor opens: drag to draw an arrow, ⇧-drag for a box, double-click to add text, or use Blur to hide something. Click a mark to move or resize it, and ⌘Z undoes. **Done** (Enter) puts the screenshot on the clipboard, or saves it to your save folder, as you choose in Settings. It never pastes by itself, and Esc leaves no trace. Your agent gets it from `get_latest_capture`. Needs macOS 14 Sonoma or later and Screen Recording permission. Windows and Linux: not yet.

### Pair once

Scan a QR code from the menu bar (or the Windows system tray) and you're connected, across reboots and Wi-Fi reconnects. Add the page to your Home Screen and it opens like an app. One phone can be paired with several computers, each with its own name.

### Stays up to date

When a new version is out, SnapToCursor tells you once and adds **Update** to its menu. Nothing installs until you click it.

### Works with the phone you have

iPhone (Safari or Chrome) and Android (Chrome). Nothing to install from an app store. On the computer: macOS, or Windows 10 and 11.

## Install

### macOS

1. Download `SnapToCursor_…_macOS.zip` from the [latest release](https://github.com/andidev/snap-to-cursor/releases/latest). Your browser or Finder unzips it into **SnapToCursor**.
2. Drag **SnapToCursor** into **Applications** and open it from there. macOS stops it the first time (see below).
3. Once it's running, SnapToCursor lives in the **menu bar**.
4. Allow **Accessibility** when asked. It's needed to paste into other apps. Without it, captures are only copied to the clipboard.

### "Apple could not verify SnapToCursor is free of malware"

SnapToCursor is free and open source, and it isn't notarized by Apple yet (notarization requires a paid Apple developer account). So macOS shows this warning the first time you open the app:

1. Click **Done** in the warning (not **Move to Trash**).
2. Open **System Settings → Privacy & Security** and scroll down to **Security**.
3. Next to *was blocked to protect your Mac*, click **Open Anyway**, then confirm with your password or Touch ID.

After that, SnapToCursor opens normally, and updates from the menu bar don't ask again.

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
4. Windows Firewall asks whether SnapToCursor may use your networks. Leave **Private networks** ticked and click **Allow**, so your phone can reach it.

### "Windows protected your PC"

SnapToCursor isn't code-signed yet (a code-signing certificate costs money every year), so Microsoft Defender SmartScreen doesn't recognise it and stops the installer. You only have to get past it once:

1. Click **More info**.
2. Click **Run anyway**.

Updates install without this warning.

You can check what you're running: every release is built from this repository's source by GitHub Actions, and the build log is public.

## Connect your phone

<p align="center">
  <img src="site/media/pairing.png" width="720" alt="The Connect a Phone window on the Mac shows a QR code and Phone connected; the phone next to it shows the SnapToCursor page with Connected.">
</p>

1. Make sure your phone and computer are on the **same Wi-Fi**.
2. In SnapToCursor's menu (the menu bar on a Mac, the system tray on Windows), choose **Connect a phone…** and scan the QR code with your phone's camera.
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

## Privacy

* **Local only.** Your phone talks straight to your computer over your own network. Nothing goes through a server, and there's no account.
* **Paired phones only.** The phone page needs the pairing token from the QR code. A phone without it has to be allowed on the computer first.
* **The agent connection stays on your computer.** The MCP server only listens on `127.0.0.1` and can't be reached from the network.
* **Plain HTTP on your LAN.** Traffic between phone and computer isn't encrypted, so use SnapToCursor on networks you trust (home, office), not on public Wi-Fi.
* **Clean up automatically.** Settings can delete old captures after a number of days.

## FAQ

### Why doesn't it paste?

On a Mac, check that **Accessibility** is on for SnapToCursor in **System Settings → Privacy & Security → Accessibility**. Settings shows a warning with an **Open Settings** button when it's off. Also make sure a text field has focus on the computer.

On Windows, SnapToCursor can't press keys in an app that runs as administrator: Windows doesn't allow it. The capture is still copied, and the phone says so: press **Ctrl+V** in that app yourself.

### How do I paste a photo into Claude Code on Windows?

Claude Code in a Windows terminal reads an image from the clipboard on **Alt+V**, so SnapToCursor presses Alt+V for photos in Windows Terminal, PowerShell and the Command Prompt, and Ctrl+V everywhere else. To change it for one app, add its exe name to `paste-keys.json` in `%LOCALAPPDATA%\dev.andidev.snaptocursor`, for example `{"Cursor.exe": "alt"}`.

### Windows can't read my iPhone's HEIC photos.

Windows needs Microsoft's **HEIF Image Extensions** and **HEVC Video Extensions** from the Microsoft Store to read HEIC photos and HEVC videos. Without them, SnapToCursor still pastes or saves the file, but can't show it as an image, and an agent gets only the file's path.

### Pasting stopped working after an update.

macOS sometimes forgets the Accessibility permission when an app that isn't notarized is updated, even though the switch still looks on. Open **System Settings → Privacy & Security → Accessibility**, select SnapToCursor, remove it with **−**, then open SnapToCursor again and allow it.

### The phone can't connect.

* Both devices must be on the same network. Guest networks and some office Wi-Fi block devices from talking to each other.
* Allow incoming connections if macOS asks.
* On Windows, allow SnapToCursor when Windows Firewall asks, with **Private networks** ticked. If your Wi-Fi is set to **Public**, the firewall still keeps phones out: Settings warns about it, and **Settings → Network & internet** switches it to **Private**. Missed the prompt? Allow SnapToCursor under **Windows Security → Firewall & network protection → Allow an app through firewall**.
* SnapToCursor uses ports **47800** (phone) and **47801** (agents). If another program holds one, Settings says which.

### How do I update?

When a new version is out, you get a notification and SnapToCursor's menu shows **Update to …**. Click it: SnapToCursor installs the update and restarts. Settings shows which version you have.

### Does it work away from home?

Not yet. Phone and computer need to be on the same network.

### Why "Cursor"?

It's the cursor where you type: SnapToCursor pastes into any app. (Yes, that includes the Cursor editor.)

## Build from source

Requires Node 24+, pnpm and Rust. On Windows, also the Visual Studio Build Tools with **Desktop development with C++** (WebView2 is part of Windows 11).

```sh
pnpm install
pnpm build      # builds the phone page, settings and the app (.app on macOS, setup .exe on Windows)
pnpm test
pnpm dev        # runs the app in development
```

## Security

See [SECURITY.md](SECURITY.md) for what SnapToCursor exposes on your network and how to report a problem.

## License

[Apache-2.0](LICENSE) © Anders Steiner
