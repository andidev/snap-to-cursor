# Security

SnapToCursor moves photos, videos and files from your phone to your computer over your own
network. This page says what it exposes, what it doesn't protect against, and how to report a
problem.

## What SnapToCursor exposes

- **The phone server**, on your local network, port **47800**, over plain HTTP. It listens
  only after you first connect a phone, or an agent asks for a photo with no phone connected,
  and then at every launch until you unpair; until then SnapToCursor opens no network port for
  phones. After you unpair it keeps listening until SnapToCursor next quits. On Windows,
  Windows Firewall lets it through on Private networks only, once you allow it (it asks when
  you first connect a phone). On Linux, a firewall you turned on has to allow port 47800 (and
  UDP 5353 for the `.local` name when Avahi isn't running, since SnapToCursor then answers
  mDNS itself, started the same way). The page and its assets load for anyone who can reach
  that port. Each phone gets its own key when it pairs, by scanning the QR code or by asking
  to pair (the request has to be allowed on the computer). Everything that sends, receives or
  reads captures (`/api/*`) has to come from a paired phone, encrypted with its key; anything
  else is refused. A phone that isn't paired can only pair. Over IPv6, only addresses on the
  local network are accepted.
- **The agent (MCP) server**, on `127.0.0.1:47801` only. It can't be reached from the network;
  any program on your computer can use it.
- **Keyboard access on Linux (Wayland).** To paste, SnapToCursor asks the desktop for the
  RemoteDesktop portal's keyboard permission, once. It covers keyboard only (no screen or
  mouse). GNOME has no settings screen for it: to take it back, quit SnapToCursor and delete
  the `portal-token*` files in `~/.local/share/SnapToCursor`, and it has to ask again.
  SnapToCursor never needs root.
- **Screen Recording on the Mac.** Used only for screenshots: SnapToCursor captures the screen
  when you press the screenshot shortcut or choose Take Screenshot, never in the background.
  The screenshot is saved with your other captures, so, like them, any program on your computer
  can read the latest one through the agent server for up to 24 hours after it is taken. Settings
  can delete old captures after a number of days.
- **Received files.** Files that aren't photos or videos are saved with macOS's quarantine
  flag, or Windows' Mark of the Web (Linux has no equivalent, so they are plain files), so the OS checks them before they open, as with a
  download.

## What it doesn't protect against

- **Someone who can change traffic on your network.** Everything your phones and your computer
  exchange is encrypted, and each phone has its own key, which protects against anyone
  listening on the network: they can't see your captures, and they can't act as your phone
  except through an old link (see the next point). But the page itself loads over plain HTTP,
  so someone who can change traffic on your network (not just read it) could swap it. Use
  SnapToCursor on networks you trust (home, office), not on public Wi-Fi.
- **Anyone with the QR code's link can pair a phone**, then send captures to your computer and
  paste into whatever has focus. Keep the link private. A "New phone paired" notification names
  every phone that pairs. Settings lists your phones under **Phones**: **Remove** takes one
  away and makes a new QR code (your other phones keep working), and **Unpair all…** makes a
  new code and removes every phone. Links made by SnapToCursor 0.5 and earlier keep pairing a
  phone for one year, so your phones move over without scanning again. If you used
  SnapToCursor on a network you don't trust, choose **Unpair all…** to stop that.
- **Programs on your computer** can ask for captures through the agent server, like any
  agent you set up.

## Updates

Updates are signed with SnapToCursor's own updater key, and the app checks the signature
before installing. The app is signed with a self-made certificate (not Apple's), so macOS asks
you to click **Open Anyway** the first time you open the app; it keeps its permissions across updates because
every release carries the same signature. The Windows installer isn't code-signed, so
SmartScreen asks you to click **More info → Run anyway** the first time. On Linux, the AppImage updates itself with the same signature check; the `.deb` doesn't update itself.

## How the code is checked

Every pull request and every push to `main`, and once a week regardless:

- **Dependencies:** Rust crates are checked against the RustSec advisory database with
  [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) (also licenses and sources), and
  npm packages with `pnpm audit`.
- **Our own code:** [CodeQL](https://codeql.github.com) scans the Rust, TypeScript and
  workflow code.
- **The build workflows:** [zizmor](https://docs.zizmor.sh) checks the GitHub Actions setup.
  Every action is pinned to a commit, and release builds use no caches.
- **Updates:** [Renovate](https://docs.renovatebot.com) proposes dependency updates every
  week, and security fixes as soon as they're out. A new version reaches users only when a
  release is published by hand, after testing.
- **New releases wait 3 days:** pnpm installs no npm version published less than 3 days ago,
  direct or indirect (`minimumReleaseAge` in `pnpm-workspace.yaml`), and Renovate waits as long
  before proposing a new version of a direct dependency. Most hijacked or broken releases are
  pulled within hours. An urgent security fix younger than that can be let through by adding
  its package to `minimumReleaseAgeExclude`.
- **Practices:** [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/andidev/snap-to-cursor)
  rates the project's security setup weekly.

## Reporting a vulnerability

Please report it privately with GitHub's
[**Report a vulnerability**](https://github.com/andidev/snap-to-cursor/security/advisories/new)
(the Security tab), not in a public issue. Expect a reply within a week.

## Supported versions

Only the latest release gets fixes. The app updates itself when you choose **Update** in the
menu bar menu.
