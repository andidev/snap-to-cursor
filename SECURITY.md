# Security

SnapToCursor moves photos, videos and files from your phone to your computer over your own
network. This page says what it exposes, what it doesn't protect against, and how to report a
problem.

## What SnapToCursor exposes

- **The phone server**, on your local network, port **47800**, over plain HTTP. On Windows,
  Windows Firewall lets it through on Private networks only, once you allow it. The page and
  its assets load for anyone who can reach that port; everything that sends, receives or reads
  captures (`/api/*`) needs the pairing token from the QR code. A phone without the token can
  only ask to pair, and the request has to be allowed on the computer. Over IPv6, only
  addresses on the local network are accepted.
- **The agent (MCP) server**, on `127.0.0.1:47801` only. It can't be reached from the network;
  any program on your computer can use it.
- **Received files.** Files that aren't photos or videos are saved with macOS's quarantine
  flag, or Windows' Mark of the Web, so the OS checks them before they open, as with a
  download.

## What it doesn't protect against

- **Traffic on your network isn't encrypted.** Someone on the same network can see captures
  in transit and the pairing token. Use SnapToCursor on networks you trust (home, office), not
  on public Wi-Fi.
- **Anyone with the pairing link can send captures** to your computer, and paste into whatever
  has focus. Keep the link private. **Unpair phone…** in Settings makes a new token and
  disconnects every phone.
- **Programs on your computer** can ask for captures through the agent server, like any
  agent you set up.

## Updates

Updates are signed with SnapToCursor's own updater key, and the app checks the signature
before installing. The app is signed with a self-made certificate (not Apple's), so macOS asks
you to click **Open Anyway** the first time (for the `.dmg`, then the app); it keeps its permissions across updates because
every release carries the same signature. The Windows installer isn't code-signed, so
SmartScreen asks you to click **More info → Run anyway** the first time.

## Reporting a vulnerability

Please report it privately with GitHub's
[**Report a vulnerability**](https://github.com/andidev/snap-to-cursor/security/advisories/new)
(the Security tab), not in a public issue. Expect a reply within a week.

## Supported versions

Only the latest release gets fixes. The app updates itself when you choose **Update** in the
menu bar menu.
