# Linux support — design

## Intent

Ship SnapToCursor for desktop Linux (x86_64): the same phone page, pairing, paste at the
cursor, save to a folder, and MCP requests, from the same tag and the same `latest.json` as
macOS and Windows. macOS and Windows keep working exactly as they do in 0.2.0.

The owner asked for Linux support and chose to skip the design questions ("just dive in",
2026-12-03). Every decision below that isn't forced by the code or the platform is Claude's
call; they are collected under **Calls made without the owner** for review.

## What the code shows today (main at 1e4c750)

The crate does not compile for Linux. The three backends are chosen by `target_os`, and Linux
matches neither:

- `delivery/mod.rs`, `media/mod.rs` and `platform/mod.rs` export `PlatformDelivery`,
  `PlatformPermissions`, `PlatformMedia` and the `platform::*` functions (`data_base`,
  `downloads_dir`, `reveal`, `launch_app`, `local_host_name`, `computer_name`,
  `own_ipv6_prefixes`, `drop_unacked_after`, `quarantine`) for macOS and Windows only.
- `app.rs` has a `macos` and a `windows` block at lines 235/286 and 419/427, and no Linux one.
- `phone_server.rs:1010` names `platform::TCP_RXT_CONNDROPTIME` (macOS).
- **Silent wrong defaults** (these compile on Linux and are wrong there):
  - `Platform::current()` returns `Mac` for anything that isn't Windows.
  - `config.rs:60` and `:122` and `store.rs:404` treat anything that isn't Windows as macOS.
  - `paste_keys::paste_key` returns `PasteKey::Cmd` for anything that isn't a photo, and
    its terminal list holds macOS bundle ids.
- `pairing.rs` already uses `#[cfg(unix)]` for the 0600 file mode, so it works as is.
- `tauri.conf.json` bundles `app` and `dmg`, and `tauri.windows.conf.json` bundles `nsis`.
  There's no Linux config.
- `release.yml` and `test.yml` have no Linux jobs.

## Target

- **Primary:** Ubuntu 24.04 LTS, GNOME, Wayland session (the default install).
- **Must work:** the same machine logged into "Ubuntu on Xorg" (X11 session).
- **Secondary:** KDE Plasma 6 on Wayland (Kubuntu 24.10+ or Fedora KDE).
- **Best effort:** other X11 desktops, and Sway/Hyprland, which get copy-only paste (see goal 1).
- Glibc floor: whatever `ubuntu-22.04` CI builds against (2.35), so Ubuntu 22.04, Debian 12
  and Fedora 37+ run the AppImage.

## Goals

0. **Spike first (throwaway, in a VM).** Before building delivery, a one-day spike on Ubuntu
   24.04 GNOME Wayland and Kubuntu settles the two things nobody can promise from docs:
   - Does the RemoteDesktop portal on GNOME 46 grant a keyboard with `persist_mode = 2`, and
     does the restore token still work after logout and after an app restart, with no second
     prompt?
   - Which clipboard route works from a tray app with no focused window: `arboard` (with the
     `wayland-data-control` feature), GTK's clipboard on the main thread, or spawning
     `wl-copy`? Each is checked by pasting a PNG into Chrome, an Electron chat app, LibreOffice,
     and Claude Code in GNOME Terminal.
   Results go in `docs/checklist-results-<date>-linux-spike.md`. If the portal doesn't persist,
   goal 1's Wayland path stays but asks once per session, and the FAQ says so.

1. **Paste at the cursor.** The clipboard gets the capture, then the paste keys are pressed.
   - **Clipboard formats** (offered together, so each app takes the best one it reads):
     - Photo: `image/png` (from the agent JPEG), `image/jpeg`, `text/uri-list` with the JPEG's
       `file://` URL, `x-special/gnome-copied-files` (`copy\nfile://…`), and the path as
       `text/plain;charset=utf-8` and `UTF8_STRING`. The path as text matches the Windows
       ruling of 2026-12-03: a text-only field pastes the path.
     - Video, File: the same minus the two image types.
   - **The clipboard must stay owned.** On both X11 and Wayland the data lives in the owning
     process, so SnapToCursor keeps serving it until another app takes the clipboard. The
     route is the one the spike picks.
   - **X11 session** (`XDG_SESSION_TYPE=x11`, or `DISPLAY` set and no `WAYLAND_DISPLAY`):
     - The target is `_NET_ACTIVE_WINDOW`. Its `WM_CLASS` class (`kitty`, `Alacritty`,
       `gnome-terminal-server`, `org.wezfurlong.wezterm`, `com.mitchellh.ghostty`, `konsole`,
       `Code`, `Slack`) plays the role of the bundle id in `paste_keys` and
       `paste-keys.json`. The app name shown on the phone is the `.desktop` entry's `Name`
       when one matches `StartupWMClass` or the class, and the class otherwise.
     - Keys go through the XTest extension (`x11rb`). No `libxdo` and no `xdotool`.
     - SnapToCursor's own windows are skipped, as on the Mac and Windows.
     - Settings hides the Accessibility row: X11 needs no permission.
   - **Wayland session:**
     - Keys go through the **RemoteDesktop portal** (`org.freedesktop.portal.RemoteDesktop`,
       via `ashpd`), asking for the keyboard only, with `persist_mode = 2`. The restore token is
       saved in the data folder. The first paste shows the desktop's own "Allow remote
       interaction" dialog once. Until it is granted, captures are copied only.
     - Wayland won't say which window is in front, so the target app is unknown: `app` is
       `None`, the phone says "Pasted", and per-app paste keys can't apply. Ctrl+V is pressed
       for everything. Terminals that take Ctrl+V as a control key (photo into Claude Code)
       work. A video or file pasted into a terminal sends `^V`, and the agent gets the file
       from the clipboard if it reads one, otherwise nothing. The FAQ says to use Ctrl+Shift+V
       there by hand.
     - Settings shows a **Keyboard access** row in place of Accessibility: granted, not yet
       asked, or refused, with a button that asks again. "Refused" also covers a desktop with
       no RemoteDesktop portal (Sway, Hyprland, older GNOME).
     - New `CopyReason::NoKeyboard`: the portal is missing or refused. The phone says
       "Copied. Allow keyboard access in SnapToCursor's Settings to paste for you."
   - **Paste keys** (X11, by `WM_CLASS`): a new `PasteKey::CtrlShift`. Photos into a known
     terminal use Ctrl+V (the terminal passes `^V` to the agent, which reads the image, as on
     the Mac). Videos and files into a terminal use Ctrl+Shift+V (the terminal pastes the path
     as text). Everything else uses Ctrl+V. `paste-keys.json` overrides by `WM_CLASS`, and
     accepts `"ctrlshift"`.
   - **Locked:** logind's session `LockedHint` (`org.freedesktop.login1`), or the session not
     being active, means `CopyReason::Locked`.
   - There's no elevated-app case on Linux.

2. **Still frames and HEIC** by running the system's own tools, found on `PATH`. Nothing is
   linked or bundled.
   - JPEG and PNG: the `image` crate (add its `png` feature), applying EXIF orientation.
   - HEIC/HEIF: `heif-dec` (libheif 1.17+; `heif-convert` on older systems) to a temp PNG,
     which already applies orientation. Ubuntu 24.04's ffmpeg 6.1 can't read iPhone HEIC
     tile grids, so it isn't used for stills.
   - Video: `ffprobe` for the duration, and one `ffmpeg -ss <t> -frames:v 1` per still, which
     applies the rotation tag.
   - Each call has a timeout (`config.rs` gains it) and its stderr is logged on failure.
   - A missing tool means `MissingCodec`, as on Windows: the capture is pasted or saved anyway,
     an agent gets the path and a note, and Settings says
     `sudo apt install ffmpeg libheif-examples` (with the `dnf` line in the FAQ).

3. **No Mark of the Web.** Linux has no equivalent that file managers or apps check.
   `quarantine()` is a no-op on Linux.

4. **The phone reaches the computer.** Same ports (47800, 47801), same IPv4 + IPv6-only
   sockets, the same IPv6 local-peer filter (`getifaddrs`, so `libc` becomes a Linux
   dependency too), and `TCP_USER_TIMEOUT` = 15 s in place of `TCP_RXT_CONNDROPTIME`.
   - **`.local` name:** when `avahi-daemon` is running (it is by default on Ubuntu, Fedora and
     KDE distros), Avahi already answers for `<hostname>.local`, including the one-shot
     lookups Android sends from a random port. SnapToCursor checks for it on D-Bus
     (`org.freedesktop.Avahi`) at start. Without Avahi, it starts its own responder from
     `mdns.rs`, binding 5353 with `SO_REUSEPORT`, as Windows does. The QR code keeps `.local`
     first in both cases.
   - **Firewall:** Ubuntu's `ufw` is off by default. Fedora's firewalld blocks the ports. The
     app doesn't change firewall rules. The FAQ gives the `ufw` and `firewall-cmd` lines.

5. **Tray, notifications, start at login.** A colour tray icon through Tauri's tray
   (libayatana-appindicator), with the same menu.
   - GNOME only shows tray icons with the AppIndicator extension, which Ubuntu ships on and
     Fedora doesn't. At start, if no `org.kde.StatusNotifierWatcher` is on the session bus,
     the Settings window opens and says the menu-bar icon can't be shown and how to get it.
     Settings stays the way to reach everything the menu does.
   - Notifications through `tauri-plugin-notification` (freedesktop notifications).
   - Autostart through `tauri-plugin-autostart` (`~/.config/autostart/*.desktop`), turned on
     once on first run as on the other platforms. For the AppImage, the entry points at
     `$APPIMAGE`, not the mount path.

6. **Paths.**
   - Data in `$XDG_DATA_HOME/SnapToCursor` (default `~/.local/share/SnapToCursor`;
     `SnapToCursor-dev` for debug builds).
   - Downloads from the XDG user dirs (`xdg-user-dir DOWNLOAD`, via the `dirs` crate), so a
     renamed or translated Downloads folder is honoured. If that folder doesn't exist,
     `NO_DOWNLOADS_MESSAGE` applies, as on the Mac.
   - "Open save folder" runs `xdg-open <dir>`. "Show in folder" calls
     `org.freedesktop.FileManager1.ShowItems` over D-Bus and falls back to `xdg-open` on the
     parent folder.
   - Network name: `gethostname()`. Display name: the pretty hostname from `hostnamectl`
     (`/etc/machine-info`'s `PRETTY_HOSTNAME`), falling back to the hostname.
   - The stdio shim starts the app by running `$APPIMAGE` when set, otherwise its own exe.

7. **Packages and updates.**
   - **AppImage** is the main download and the only one the in-app updater serves.
     `tauri-action` adds `linux-x86_64` to the same `latest.json`, signed with the same
     updater key.
   - A **`.deb`** for people who want apt integration. It can't self-update: when `$APPIMAGE`
     isn't set, the Update menu item opens the release page in place of installing. It
     declares `Recommends: ffmpeg, libheif-examples`.
   - `tauri.linux.conf.json` sets `bundle.targets: ["appimage", "deb"]`.
   - `release.yml` gains an `ubuntu-22.04` entry that installs the Tauri build dependencies,
     builds, and checks that the AppImage's `.sig` exists. macOS and Windows steps are
     unchanged.

8. **Wording follows the platform.** `Platform` gains `Linux`. `computer()` returns "PC", as
   on Windows. The file manager is called "your file manager" (there's no single name like
   Finder or File Explorer). The phone page gets `linux` from the `snaptocursor-platform`
   meta tag. Every `cfg!(target_os = "windows")` check that means "not macOS" becomes an
   explicit match, so Linux never inherits macOS text or paths by accident.

9. **Tests.**
   - The pure Linux logic is in platform-neutral functions tested on every OS: the X11/Wayland
     choice from environment variables, `WM_CLASS` paste keys and `CtrlShift`, the clipboard
     format list, the `gnome-copied-files` text, the XDG paths, the AppImage-or-not update
     decision, and the ffmpeg argument lists.
   - X11, D-Bus and the portal are tested on Linux.
   - `test.yml` gains an `ubuntu-22.04` job. `cargo test` and `pnpm test` pass there, in WSL,
     and on the existing macOS and Windows jobs.
   - The manual checklist runs in a VirtualBox VM with **bridged** networking (so the phone
     and mDNS see it) on Ubuntu 24.04 Wayland, the same VM on Xorg, and KDE Plasma 6, with
     the moto g(60) and an iPhone. Results go in
     `docs/checklist-results-<date>-linux.md`.

## Non-goals

- arm64 Linux.
- Flatpak, Snap and `.rpm`. Fedora users take the AppImage.
- Paste on Wayland desktops without the RemoteDesktop portal (Sway, Hyprland). They get
  copy-only, with `NoKeyboard`.
- Telling the target app on Wayland, and per-app paste keys there.
- A Linux e2e suite.
- Mark of the Web.

## Anti-goals

- Nothing on macOS or Windows changes behaviour or wording: their CI stays green, and their
  signing, secrets and release steps are untouched.
- The app never needs root. No `/dev/uinput`, no udev rules, no `ydotoold`, no firewall
  changes, and it never asks for `sudo`. Settings and the FAQ may show a command for the
  owner to run.

## Approaches considered

**Pressing the paste keys on Wayland** (the one hard problem):

1. **RemoteDesktop portal (chosen).** The desktop's own, supported way. One prompt the user
   understands, and it lasts. GNOME 46 and KDE 6 have it. Wlroots desktops don't, and it gives
   no idea which app is in front.
2. **`/dev/uinput` (directly or via `ydotool`).** Works on every desktop with no prompt, but
   needs a udev rule or the `input` group, which means root setup, and that rule lets any of
   the user's processes type anywhere. Rejected by the anti-goal.
3. **Copy only on Wayland.** Simplest and always works, but the app's core promise ("it lands
   where you're typing") breaks on the default Ubuntu install. Kept as the fallback.

**Video stills and HEIC:**

1. **The system's `ffmpeg` and `heif-dec` at run time (chosen).** No build or licence
   weight, and the same missing-codec path Windows already has.
2. **Link libheif and FFmpeg's libraries, or GStreamer.** Better errors, but the AppImage
   must then bundle them (HEVC licensing, about 80 MB) or pin distro versions.
3. **Bundle a static ffmpeg.** Rejected for size and licensing, as on Windows.

**Development setup:** a second clone inside WSL (Ubuntu 24.04, mirrored networking) for
building and unit tests, since the toolchain needs Linux headers and Cargo is slow on
`/mnt/d`. WSL has no tray host and its paste only reaches WSLg windows, so all real checks
happen in the VM.

## Calls made without the owner

These are Claude's calls. Each is cheap to change before building starts:

1. Ubuntu 24.04 GNOME Wayland as the primary target, x86_64 only.
2. The RemoteDesktop portal for Wayland paste, and copy-only where it's missing.
3. Ctrl+V for everything on Wayland, since the app can't see which app is in front.
4. Photos carry their path as text on Linux from the start (the Windows ruling).
5. ffmpeg and libheif from the system, not bundled; missing means `MissingCodec`.
6. AppImage (self-updating) plus `.deb` (not), with no rpm, Flatpak or Snap.
7. "PC" for the computer and "your file manager" in wording.
8. Rely on Avahi for `.local`, and fall back to the app's own responder.
9. When there's no tray host, open Settings at start; no other fallback UI.

## Left to the builder

- Module layout: `delivery/linux.rs` (with `x11.rs` and `wayland.rs` under it if it grows),
  `media/linux.rs`, `platform/linux.rs`, each behind `#[cfg(target_os = "linux")]`.
- Crates: `x11rb` (XTest, EWMH atoms), `ashpd` and `zbus` (portal, logind, Avahi, file
  manager), `dirs`, and the clipboard crate the spike picks.
- Where the portal session lives (one long-lived session per app run is expected), and how a
  revoked or stale restore token is noticed and turned into "not yet asked".
- Checking whether the binary works as a stdio MCP server when run from inside the AppImage
  (it should; the AppImage runtime passes stdio through).
- The exact list of known terminals' `WM_CLASS` values.
