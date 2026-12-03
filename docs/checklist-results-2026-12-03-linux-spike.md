# Linux paste spike results (plan Task 0), 2026-12-03

## Decisions

- **Portal:** **persists across logins** on GNOME 46. The RemoteDesktop dialog appeared once.
  The second run and a run after logging out and in were granted silently with the saved
  restore token (`persist_mode` 2). The token came back unchanged each time.
- **Clipboard route:** **data-control if the compositor offers it, else an X11 selection
  owner.** Task 4 implements exactly this order. Never GTK on the Wayland backend.
  - GNOME 46 has no data-control (`wl-clipboard-rs` reports `MissingProtocol`
    "ext-data-control, or wlr-data-control"), so on GNOME Wayland the app owns the X11
    `CLIPBOARD` through XWayland. Mutter bridges it to Wayland apps.
  - On an X11 session the X11 selection owner is the only route anyway.
  - KDE Plasma 6 advertises data-control, so it would take the first branch, but this wasn't
    tested (see "Not tested").

## Setup

VirtualBox VM, Ubuntu 24.04.5 LTS, GNOME Shell 46.0 (Wayland), mutter 46.2,
xdg-desktop-portal 1.18.4 with xdg-desktop-portal-gnome 46.2, Xwayland 23.2.6, GTK 3.24.41,
Firefox 155 (snap), GNOME Terminal 3.52. Spike binary: `ashpd` 0.14.3, `wl-clipboard-rs` 0.9,
`x11rb` 0.14, `gtk` 0.18, run from SSH inside the logged-in user's session (no app window, so
nothing of ours had focus, the same as the tray app). The spike code wasn't kept.

## Portal (RemoteDesktop, keyboard only)

| Run | Dialog | `start` took | Ctrl+V reached the focused app |
|---|---|---|---|
| 1, no token | yes (user clicked Share) | 566 s (waiting for the user) | yes, Text Editor |
| 2, saved token | no | 10 ms | yes |
| 3, after logout and login | no | 23 ms | yes |

- Portal interface version 2; available device types 7 (keyboard, pointer, touch); granted 1
  (keyboard).
- `notify_keyboard_keysym` with Control_L (0xffe3), Shift_L (0xffe1) and `v` works for both
  Ctrl+V and Ctrl+Shift+V.
- The portal logs "Failed to associate portal window with parent window" because we pass no
  parent window. The dialog still shows.

## Clipboard routes (GNOME Wayland)

Payload: `image/png` (2.7 KB), `text/uri-list`, `x-special/gnome-copied-files`,
`text/plain;charset=utf-8`, `text/plain`, `UTF8_STRING`.

| Route | Result |
|---|---|
| (a) `wl-clipboard-rs` `copy_multi` (data-control) | fails: `MissingProtocol` on GNOME 46 |
| (b) X11 selection owner via `x11rb` on XWayland | works: `wl-paste --list-types` and `xclip` both list every target |
| (c) GTK `Clipboard::set_with_data`, Wayland backend | returns `true` but takes nothing (no focused surface, no input serial) |
| (c) same, `GDK_BACKEND=x11` | works, the same as (b) underneath |

Pasting from route (b), the key sent by the portal:

| App | Key | Targets it asked for | Result |
|---|---|---|---|
| Firefox, contenteditable page | Ctrl+V | `text/uri-list`, text | **image as a File** (`test.png`, image/png, 2687 B), built from the URI list. It never asked for `image/png`. |
| GNOME Terminal | Ctrl+Shift+V | text | the path |
| Files (Nautilus) | Ctrl+V | `x-special/gnome-copied-files` (polled) | no file created. Focus was probably not in the file view. Not a target the app needs. |

So keep `text/uri-list` in the offer: Firefox's chat boxes upload the file from it.

## Not tested (left for Task 10's device checks)

- KDE Plasma 6 (portal persistence, the data-control route) and the GNOME on Xorg session.
- Chrome, an Electron app, LibreOffice Writer and Claude Code in a terminal: not installed in
  the VM.
- Images larger than one X11 request (INCR transfers). The spike PNG was 2.7 KB. Task 4 must
  handle INCR for real photos.
