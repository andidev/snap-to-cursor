# Changelog

All notable changes to SnapToCursor are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-02

The first public release, for macOS (Apple silicon and Intel).

### Added

- Take a photo, record a video or send any file from your phone, and it's pasted at the
  cursor on your Mac, or saved to Downloads or a folder you choose ("Goes to" on the phone).
- AI agents can ask you for a photo or video through MCP (`request_photo`, `request_video`,
  `wait_for_capture`, `get_latest_capture`). Any capture answers a request, and the agent is
  told when it got another kind. Videos come back as still frames plus the file.
- Pair a phone by scanning a QR code from the menu bar, or ask the Mac to pair from the phone.
  Pairing survives reboots and Wi-Fi reconnects.
- One phone can be paired with several Macs, each with its own name.
- Works in Safari and Chrome on iPhone, and Chrome on Android. Add the page to the Home Screen
  to open it like an app.
- Delete old captures automatically after a number of days.
- Updates: SnapToCursor tells you when a new version is out and installs it when you choose
  "Update" in the menu bar menu.
