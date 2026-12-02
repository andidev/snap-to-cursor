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
  &nbsp;·&nbsp; <a href="https://andidev.github.io/snap-to-cursor/">Website</a>
  &nbsp;·&nbsp; Windows coming soon
  &nbsp;·&nbsp; <a href="LICENSE">MIT licensed</a>
</p>

<!-- Demo GIF goes here: phone takes a photo → it appears in the chat box on the Mac. -->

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

### Pair once

Scan a QR code from the menu bar and you're connected, across reboots and Wi-Fi reconnects. Add the page to your Home Screen and it opens like an app. One phone can be paired with several computers, each with its own name.

### Stays up to date

When a new version is out, SnapToCursor tells you once and adds **Update** to its menu bar menu. Nothing installs until you click it.

### Works with the phone you have

iPhone (Safari or Chrome) and Android (Chrome). Nothing to install from an app store.

## Install

1. Download the `.dmg` from the [latest release](https://github.com/andidev/snap-to-cursor/releases/latest) and open it. macOS stops it the first time (see below).
2. Drag **SnapToCursor** into **Applications** and open it from there. macOS stops it once more, the same way.
3. Once it's running, SnapToCursor lives in the **menu bar**.
4. Allow **Accessibility** when asked. It's needed to paste into other apps. Without it, captures are only copied to the clipboard.

### "Apple could not verify SnapToCursor is free of malware"

SnapToCursor is free and open source, and it isn't notarized by Apple yet (notarization requires a paid Apple developer account). So macOS shows this warning twice: first for the downloaded `.dmg`, then for the app. Each time:

1. Click **Done** in the warning (not **Move to Trash**).
2. Open **System Settings → Privacy & Security** and scroll down to **Security**.
3. Next to *was blocked to protect your Mac*, click **Open Anyway**, then confirm with your password or Touch ID.

After that, SnapToCursor opens normally, and updates from the menu bar don't ask again.

<details>
<summary>Prefer the Terminal?</summary>

Before opening the downloaded `.dmg`, remove its "downloaded from the internet" mark. Then neither the `.dmg` nor the app asks:

```sh
xattr -d com.apple.quarantine ~/Downloads/SnapToCursor_*.dmg
```

Already copied the app? This does the same for it:

```sh
xattr -dr com.apple.quarantine /Applications/SnapToCursor.app
```

</details>

You can check what you're running: every release is built from this repository's source by GitHub Actions, and the build log is public.

## Connect your phone

1. Make sure your phone and computer are on the **same Wi-Fi**.
2. In the menu bar, choose **Connect a phone…** and scan the QR code with your phone's camera.
3. Optional: **Add to Home Screen** from the browser's share menu, so it opens like an app.

On the phone, **Goes to** chooses where captures end up: **Paste** at your cursor, or a folder (Downloads unless you pick another in Settings).

## Let your AI agent ask for photos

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

Check that **Accessibility** is on for SnapToCursor in **System Settings → Privacy & Security → Accessibility**. Settings shows a warning with an **Open Settings** button when it's off. Also make sure a text field has focus on the computer.

### Pasting stopped working after an update.

macOS sometimes forgets the Accessibility permission when an app that isn't notarized is updated, even though the switch still looks on. Open **System Settings → Privacy & Security → Accessibility**, select SnapToCursor, remove it with **−**, then open SnapToCursor again and allow it.

### The phone can't connect.

* Both devices must be on the same network. Guest networks and some office Wi-Fi block devices from talking to each other.
* Allow incoming connections if macOS asks.
* SnapToCursor uses ports **47800** (phone) and **47801** (agents). If another program holds one, Settings says which.

### How do I update?

When a new version is out, you get a notification and the menu bar menu shows **Update to …**. Click it: SnapToCursor installs the update and restarts. Settings shows which version you have.

### Does it work away from home?

Not yet. Phone and computer need to be on the same network.

### Why "Cursor"?

It's the cursor where you type: SnapToCursor pastes into any app. (Yes, that includes the Cursor editor.)

## Build from source

Requires Node 24+, pnpm and Rust.

```sh
pnpm install
pnpm build      # builds the phone page, settings and the macOS app
pnpm test
pnpm dev        # runs the app in development
```

## Security

See [SECURITY.md](SECURITY.md) for what SnapToCursor exposes on your network and how to report a problem.

## License

[MIT](LICENSE) © Anders Steiner
