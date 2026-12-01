# SnapToCursor — design

*Working name; the final name is open (see [Name](#name)).* Date: 2026-12-01.

## Intent

Coding agents increasingly need **real-world proof** to validate their work:
"is the LED green now?", "what does the label on the router say?", "show me
the printed receipt". Today the owner gets that proof to the agent by taking a
photo on the iPhone, AirDropping or messaging it to the Mac, finding the file
and dragging or pasting it into the agent. SnapToCursor cuts that to: the agent
asks, the phone shows what it asked for, the owner taps, the agent has it.

The primary user is the owner, working in **Claude Code** (the CLI in a
terminal and the Claude desktop app). Other agentic tools that speak MCP
(Cursor, Codex CLI, Gemini CLI, VS Code, Zed, Windsurf) should work without
special cases. Other people with the same need are a likely second audience,
not a v1 target.

## Goals

1. **Agent asks, owner captures, agent receives.** An agent calls a tool to
   request a photo or a short video with a plain-language prompt; the request
   appears on the paired iPhone; the owner captures it; the tool returns it to
   the agent.
2. **Pair once.** The phone is paired to the Mac once (QR code shown by the
   Mac app) and stays paired across agent sessions, reboots and Wi-Fi
   reconnects.
3. **Agent-agnostic.** One MCP server, standard transports, neutral wording
   ("the agent", never "Claude") in tools, phone page and settings.
4. **Video the agent can use.** Agents cannot watch video, so a video request
   returns a handful of still frames plus the path to the video file.
5. **Owner-initiated captures (phase 2).** The owner can also capture without
   a request; that capture is delivered according to a setting chosen on the
   phone page: paste at the current cursor, save to Downloads, or save to a
   custom folder defined in the Mac app.
6. **Windows later** without a rewrite: platform-specific pieces sit behind
   small interfaces.

## Non-goals (v1)

- Working away from the Mac's Wi-Fi (needs the relay; later).
- Encrypted transport, live in-page camera preview, live video streaming,
  web push notifications (need a trusted HTTPS certificate; later, with the
  relay — see Approaches, option B).
- A native iPhone app.
- Windows and Android builds (design for them; don't build them).
- Proving a photo is authentic (timestamps, GPS stamps, signatures). The
  "proof" here is evidence for an agent, not certified evidence.
- Multiple phones per Mac, multiple Macs per phone.
- Distribution to other people (signing, notarization, auto-update, store).

## Anti-goals (failure even if it technically works)

- **A tap that does nothing.** The owner's trial of CCPhoto failed exactly
  here: tapping "take photo" on the phone page did nothing, silently. Every
  failure on the phone page must say on screen what went wrong.
- **Pairing that depends on the agent.** CCPhoto relies on the agent copying a
  QR code from a tool result into its reply; in the owner's trial nothing
  appeared. Pairing lives in the Mac app; agents never see it.
- **Re-pairing every session.**
- **Requests that hang forever** or agents left waiting with no answer when
  the owner ignores or declines a request.
- **Anything listening beyond what it needs** (MCP endpoint reachable from
  the LAN; phone endpoints usable without the pairing token).

## Constraints

- **iPhone, Chrome first, then Safari.** Every iOS browser runs on WebKit, so
  behavior is nearly identical; Chrome on iPhone is the first test target.
- **Same Wi-Fi only** in v1.
- **Plain HTTP on the LAN** (approach A). Consequence: iOS gives the page no
  `getUserMedia` (no in-page camera); capture goes through the native camera
  via `<input type="file" accept="image/*" capture>` and
  `accept="video/*" capture`, which works without a secure context.
- **macOS first**, Apple silicon; Windows later.
- Agents generally cannot ingest video, and image inputs have practical size
  limits; returned images must be downscaled.
- MCP clients enforce tool-call timeouts; a request that waits for a human
  must stay alive (progress notifications) and end with an answer.

## Approaches considered

### Where it runs

- **Static web page only** — rejected: a web page cannot paste into another
  app, write to arbitrary folders, or host an MCP server.
- **Native iPhone app + Mac app** — rejected for v1: App Store/TestFlight
  overhead, and the phone's browser can already capture photos and video.
- **Phone web page served by a Mac menu-bar app** — **chosen.**

### Mac app framework

- **Electron** — familiar stack (the owner's vibe-pos project uses Electron
  44, React, Vite), Node/TypeScript everywhere, identical rendering on Mac and
  Windows. Costs ~90–120 MB download, ~60–100 MB idle memory.
- **Tauri 2** — **chosen.** ~3–10 MB download, roughly a third of Electron's
  memory, fits a small menu-bar utility. The owner chose it once reusing
  vibe-pos code stopped being a goal. Costs: Rust for the Mac side (two
  languages), slower builds, WebKit/WebView2 rendering differences in the
  settings window (minor, it is small).

### Who starts a capture

- **Owner sends to cursor** — works with any app, but key-simulation is
  fragile (focus, Ctrl+V in the Claude Code CLI vs ⌘V elsewhere).
- **Agent asks (MCP tool)** — fits the proof use case; no paste, no focus
  problems; MCP-capable tools only.
- **Both, agent-asks first** — **chosen.** Same phone page and Mac app; only
  the delivery differs.

### How the phone reaches the Mac

- **A. Plain HTTP + native camera via `<input capture>`** — **chosen for v1.**
  No certificates, photo and video on iPhone. Costs: no in-page preview or
  live video, unencrypted on the Wi-Fi (token-protected), the phone only
  notices requests while the page is open.
- **B. Real certificate via our own domain** (the Plex `plex.direct` pattern:
  `192-168-1-5.<id>.<ourdomain>` resolving to the LAN IP, certificate issued by
  a small cloud service) — **later, built together with the relay**, since
  both need the cloud piece. Unlocks encryption, home-screen install, web
  push, in-page camera.
- **C. Self-signed certificate trusted manually on the iPhone** — rejected:
  profile install plus "full trust" in Settings is a dealbreaker for anyone
  but the owner, and B supersedes it.

The transport must be isolated so B can replace A without touching the rest.

### Prior art

- **CCPhoto** (`npx ccphoto`, Node MCP server, stdio): the closest existing
  tool; QR in the agent's reply, phone page over HTTP with `<input capture>`,
  per-session token, SSE "request pulse". The owner tried it: no QR appeared,
  and the capture button did nothing. Lessons are the first two anti-goals.
- Peek, Remote Camera, onsense, mcp-webcam: smaller camera MCP servers; none
  pairs persistently or delivers to the cursor or a folder.
- macOS Continuity Camera ("Insert from iPhone"): inserts at the cursor, but
  only in Apple-style apps, not terminals or browsers, and no video.

## Design

### Parts

```
 iPhone (Chrome/Safari)          Mac menu-bar app (Tauri 2)              Agent (Claude Code, …)
 ──────────────────────          ──────────────────────────              ──────────────────────
 Phone page  ── HTTP/LAN ──▶  Phone server (LAN IP, token)                     
   pending requests ◀── SSE ──   request queue ◀── MCP server ◀── HTTP ──  request_photo
   capture via <input capture>   capture store    (127.0.0.1 only)         request_video
   settings (delivery mode)      frame extractor                           
                                 delivery (paste / folder)  [phase 2]      stdio shim ──▶ (for
                                 tray menu + settings window                stdio-only clients)
```

1. **Phone server** — HTTP on the Mac's LAN interface. Serves the phone page
   (built assets embedded in the app binary), accepts uploads, streams pending
   requests to the page over SSE, serves and stores phone-side settings.
   Every request requires the pairing token.
2. **MCP server** — Streamable HTTP bound to `127.0.0.1` only, validating
   `Origin` (DNS-rebinding protection). Plus a **stdio shim**: the same app
   binary run with a flag (e.g. `--mcp-stdio`) that proxies stdio to the
   running app's HTTP endpoint, for clients that only launch stdio servers.
3. **Request queue** — holds pending agent requests; the phone shows them
   newest first; each resolves as captured, declined (with an optional reason
   typed on the phone), or timed out.
4. **Capture store** — saves every capture (original file) under the app's
   data folder, with a sidecar record (request id, prompt, timestamps, kind).
5. **Frame extractor** — turns a video into N evenly spaced JPEG stills.
6. **Delivery** *(phase 2)* — for owner-initiated captures: paste at cursor,
   save to Downloads, or save to the custom folder.
7. **Tray menu and settings window** — pairing QR, paired-phone status,
   custom folder picker, captures folder, MCP setup instructions (the exact
   `claude mcp add …` line and a generic JSON snippet), revoke pairing, quit,
   launch at login.

### When the Mac app isn't running (my call)

- "Launch at login" is on by default.
- The stdio shim, finding no running app, launches it and waits up to ~10 s
  for its endpoint; if it still can't connect, tool calls return a clear
  text result ("SnapToCursor isn't running — open it from Applications").
- HTTP-transport clients simply see the server as unavailable; the setup
  instructions in settings say so.
- The app is single-instance.

### Pairing

- The settings window shows a QR code encoding
  `http://<mac>.local:<port>/?t=<token>`; the page then stores the token
  (localStorage) and the owner can bookmark it or add it to the home screen.
- Token: random, long-lived, stored by the Mac app; "Revoke" in settings makes
  a new one and the phone must re-scan.
- Address: prefer the Mac's Bonjour name (`<name>.local`, resolvable by iOS)
  so a DHCP IP change doesn't break the bookmark; fall back to the IP.
- Fixed default port, configurable if taken.

### MCP tools

- `request_photo(prompt: string, timeout_seconds?: number)`
- `request_video(prompt: string, max_seconds?: number, frames?: number, timeout_seconds?: number)`
- `wait_for_capture(request_id: string, timeout_seconds?: number)`

Behavior:

- The call blocks until the request resolves. It sends MCP progress
  notifications while waiting so client timeouts don't fire. Default timeout
  5 minutes; the agent may set it.
- *My call — clients that don't honor progress:* not every client resets its
  timeout on progress (Cursor and the Claude desktop app are unverified). The
  request outlives the call: if the call ends before the capture arrives, the
  request stays open on the phone, and the result tells the agent its
  `request_id` and to call `wait_for_capture` to keep waiting. A capture that
  lands between calls is held until collected. Each client's real timeout is
  checked early (see Testing).
- *My call — `max_seconds`:* iOS can't limit recording length from a web
  page, so `max_seconds` is a hint shown in the prompt on the phone ("about
  10 s"). The Mac accepts any length up to a size cap (default 1 GB),
  streams uploads to disk (no in-memory buffering) and spreads the frames
  over the whole video.
- On success, `request_photo` returns an image content block (JPEG,
  downscaled so the long edge is ≤ 1568 px) **and** a text block with the
  absolute path to the original file. `request_video` returns `frames` stills
  (default 6) as image blocks plus the path to the video and its duration.
- Declined or timed out → a normal (non-error) text result saying so, with
  the owner's reason if given, so the agent can carry on.
- If the phone page isn't open, the Mac shows a macOS notification ("An agent
  is asking for a photo: <prompt>") so the owner knows to open it.
- Tool descriptions tell the agent to use the tool when it needs to see
  something in the physical world and to phrase `prompt` as an instruction
  to a person ("Photo of the router's front panel, all LEDs visible").

### Phone page

- One screen: pending requests at the top (each with its prompt, a big
  capture button — photo or video per request — and a "Can't / decline"
  action), then the free capture buttons (phase 2), then settings.
- Capture: the button opens the native camera via `<input capture>`; after
  capture, show a preview with Send / Retake; upload with visible progress;
  on success show "Sent to the agent"; on any failure show a message saying
  what failed (no camera access, upload failed, server unreachable, token
  rejected) and a retry.
- Connection state always visible (connected / reconnecting / not paired).
- Settings (phase 2): delivery mode for owner-initiated captures — Paste at
  cursor / Downloads / Custom folder (the custom folder itself is chosen in
  the Mac app; the phone shows its name, or "not set").
- Neutral wording: "the agent", never a product name.
- iOS uploads from `<input capture>` usually arrive as JPEG for photos and
  QuickTime (`.mov`, H.264/HEVC) for video; the Mac must accept HEIC too.

### Delivery (phase 2)

- **Paste at cursor**: put the capture on the clipboard, then send the paste
  keystroke to the frontmost app. Keystroke depends on the app: terminals
  where Claude Code's CLI runs (Terminal, iTerm2, Ghostty, Warp, …) take
  Ctrl+V for images; most other apps take ⌘V. Ship a default per-app table
  and let the owner override it in settings. Needs the macOS Accessibility
  permission; the app explains why and links to the setting. Videos paste as
  a file (path) rather than image data.
- **Downloads / custom folder**: copy the file there with a timestamped name.

### Platform seams for Windows

Paste keystroke + clipboard, video frame extraction, notifications, Bonjour
name, launch at login: each behind a small Rust trait with a macOS
implementation now and a Windows one later. Everything else is
platform-neutral.

### Stack (owner's calls and mine)

- Mac app: **Tauri 2**, Rust (owner's call).
- Phone page and settings window UI: TypeScript, Vite, React, Tailwind —
  the owner's familiar stack (my call; vibe-pos versions as the reference:
  React 19.2.x, Vite 8, Tailwind 4, TypeScript, vitest; pnpm).
- Rust crates in mind (builder may substitute): `axum`/`tokio` for both
  servers, `rmcp` for MCP, `enigo` for keystrokes, `arboard` for clipboard,
  `image` for resizing, macOS ImageIO/AVFoundation (via `objc2` bindings) for
  HEIC decoding and video frames, `mdns-sd` or the system Bonjour name, Tauri
  plugins for tray, notifications, autostart, dialog.

### Testing

- The capture button on a real iPhone (Chrome, then Safari) is the riskiest
  part; prove it end-to-end first, before building anything else around it.
  **Chrome on iPhone is a must for v1** (owner's call): if capture fails in
  Chrome, a time-boxed investigation comes before any other work; shipping
  Safari-only is not acceptable.
- Automated: request queue, timeouts/decline, token checks, Origin checks,
  downscaling, frame extraction, the stdio shim, MCP tool results (against an
  MCP client in tests).
- Early: measure how long the Claude Code CLI, the Claude desktop app and
  Cursor actually let a tool call run with progress notifications; record it
  next to the tool defaults.
- Manual checklist: pairing, request while page closed (notification),
  Wi-Fi reconnect, Mac IP change, Claude Code CLI and desktop app, one other
  MCP client (Cursor).

## Phases

1. **v1 — agent asks**: pairing, phone page with pending requests, photo and
   video capture, MCP tools (HTTP + stdio shim), capture store, frame
   extraction, notifications, tray and settings.
2. **v1.1 — owner-initiated captures**: free capture buttons, delivery
   setting on the phone, paste at cursor, Downloads, custom folder.
3. **Later**: relay + trusted certificates (approach B), Windows, Android,
   naming and distribution.

## Name

Open. Avoid "Proof" (crowded by authenticity-camera apps: ProofCam,
ProofSnap, Proofy, ProofMode — and it would imply certification). Avoid
anything that reads as "for Cursor" since Cursor is a target client. Already
taken: LookHere (site-photo app), Peek (camera MCP server). Candidates still
to check: Fieldeye, Witness, ShowMe. Not blocking v1.

*My call:* until the name is picked, build with the working name as the
bundle id, data folder and MCP server name, behind one constant each, and
rename before anything is shared (renaming later changes clients' MCP
configs and, in phase 2, resets the Accessibility grant).

## Left to the builder

- Repo layout (e.g. pnpm workspace with the Tauri app and the phone page).
- Exact port, file naming, data-folder layout, sidecar format.
- Crate choices within the constraints above.
- Signing for local builds (a stable identity is needed so macOS keeps the
  Accessibility grant across rebuilds in phase 2).
