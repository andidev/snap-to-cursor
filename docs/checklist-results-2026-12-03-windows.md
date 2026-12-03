# Windows checklist results, 2026-12-03

The release build was installed from `apps/desktop/src-tauri/target/release/bundle/nsis/SnapToCursor_0.1.0_x64-setup.exe`, built on this PC from branch `windows-support` at 987e0e2 (no updater key, so no update bundle). The owner ran the installer from File Explorer: a per-user install into `%LOCALAPPDATA%\SnapToCursor`, no administrator prompt. A locally built file carries no Mark of the Web, so SmartScreen's "More info → Run anyway" could not be checked here; it needs a downloaded release.

PC: HP OMEN, Windows 11 Home 10.0.26300, host name `hpomenmax`, on Ethernet (192.168.86.69, network set to Private) and Wi-Fi (192.168.86.76) on the same LAN. Phones on the same Wi-Fi: the owner's iPhone, and a moto g(60) (Android 12, Chrome 158, its UI in Spanish) also on USB for `adb`.

`pnpm test` and `cargo test` pass on this PC (Settings 52, phone page 119, Rust 175 unit and 87 integration tests). A `cargo check --tests` for `aarch64-apple-darwin` passes with no warnings (type-checked only; the macOS tests run on macOS CI).

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | Windows Firewall prompt on first run | PASS | "Allow" with Private ticked made two inbound rules (TCP and UDP) for `snaptocursor.exe`, Private profile only. |
| 2 | Tray icon and menu | PASS | Colour icon, under **^** by default. Menu: status line, Connect a phone…, Settings…, Open save folder, Send test request, Quit. |
| 3 | Pair the iPhone from the QR code (`.local` URL) | PASS | `http://hpomenmax.local:47800/?t=…` → Connected. |
| 4 | Pair the Moto from the QR code (`.local` URL) | PASS after a fix | First build: `DNS_PROBE_FINISHED_NXDOMAIN`. Android asks for `<name>.local` from a random port and listens only there (RFC 6762 §6.7); Windows' own mDNS responder answers only by multicast to port 5353, which Android never hears (captured: every Android query got a multicast answer from 192.168.86.69:5353 and still failed). macOS answers such lookups directly, which is why `.local` worked with the Mac. Fix 2aca425: SnapToCursor answers those one-shot lookups itself on Windows. After it, `ping hpomenmax.local` on the Moto resolves to 192.168.86.69 and the QR code connects. |
| 5 | The Moto from the IP URL | PASS | `http://192.168.86.69:47800/` loads with the Windows wording ("Ask your PC to pair", "on your PC"). |
| 6 | "Ask your PC to pair" | PASS | The Connect a Phone window came forward by itself: "Android phone · Chrome is asking to send captures to this PC", code 4587. |
| 7 | Photo pasted into Notepad | PASS (as designed) | The phone says "Pasted into Notepad"; nothing shows, since Notepad can't show images (design decision 5). The clipboard held a 1176×1568 bitmap (`CF_DIB`) and the JPEG as a file (`CF_HDROP`). |
| 8 | Photo pasted into a browser chat box (Chrome) | PASS | The photo appears as an image. A PDF and a video paste as file attachments, as on the Mac. |
| 9 | Photo pasted into Claude Code | PASS | Into the Claude Code desktop app's message box (owner). Claude Code in Windows Terminal (Alt+V) was not tested: the CLI isn't installed on this PC. |
| 10 | Save to folder: photo, video and file | PASS | `SnapToCursor 2026-12-03 at 01.24.30.jpg` (4.4 MB), `SnapToCursor 2026-12-03 at 01.24.41.mp4` (3.8 MB), `android-check.pdf` (own name) in `C:\Users\Anders\Downloads`. Only the PDF carries the Mark of the Web: `[ZoneTransfer] ZoneId=3`. |
| 11 | Agent request through MCP (HTTP) | PASS | `request_photo` on `http://127.0.0.1:47801/mcp`, answered from the phone after 24.4 s: one JPEG (245 KB) and "Photo saved at C:\Users\Anders\AppData\Local\dev.andidev.snaptocursor\captures\…_photo_aep26t.jpg". |
| 12 | MCP over stdio | PASS | The installed `snaptocursor.exe --mcp-stdio` (a GUI-subsystem release build) answers `initialize` and lists `get_latest_capture, request_photo, request_video, wait_for_capture`. |
| 13 | Settings on Windows | PASS | "Tells this PC apart", "Show in File Explorer", no Permissions section, `.local` URL first and the IP second, **Open at login** on. |
| 14 | Paste into an app running as administrator | PASS | Command Prompt (Run as administrator): nothing pasted; the phone said the app runs as administrator and to press Ctrl+V there. Ctrl+V pasted the file's path. The message faded too fast to read, so results that ask for action now stay until OK (c2ab6ba). |
| 15 | Windows notification for an agent request | PASS | With both phone pages closed: a toast "An agent is asking for a photo" with the prompt, and the "An agent wants a photo" banner in Settings. The agent's text said "on the Mac"; it now says "PC" on Windows. |
| 16 | Photo into a text-only field pastes its path | PASS | After d48ec8a (photos also carry their path as text): Notepad pastes the path, and Cursor's chat still gets the image. Chrome and the Claude Code app were not re-tested with this change. |

After 0.2.0 was published (v0.2.0, built by the Release workflow from b1c3e9c):

| # | Item | Result | Notes |
|---|------|--------|-------|
| 17 | Public downloads | PASS | Without signing in: `releases/latest/download/latest.json` says 0.2.0 with `darwin-*` and `windows-x86_64` entries; the setup `.exe` (5,298,272 bytes) and the update asset behind `latest.json`'s URL download in full. The website shows **Download for Windows**. |
| 18 | Update from 0.1.0 to the published 0.2.0 | PASS | A local 0.1.0 build installed over 0.2.0. It offered **Update to 0.2.0** in the tray, downloaded the published installer, checked its signature, installed it and restarted. `snaptocursor.exe` is 0.2.0 afterwards, and pasting a photo into Claude works. |
| 19 | SmartScreen on the downloaded installer | PASS | Downloaded from the release page in Chrome: "Windows protected your PC", then **More info → Run anyway** installs it, as the README says. |

Not checked:


- Claude Code in Windows Terminal with Alt+V.
- The Public-network warning in Settings (this PC's network is Private).
- HEIC photos from the iPhone on a PC without the HEVC extension. This PC has the HEIF extension but not HEVC, so the HEIC fixture fails with the "HEIF Image Extensions and HEVC Video Extensions" message, and a HEIC photo in Paste mode would be pasted as a file (tested with a fake backend).
