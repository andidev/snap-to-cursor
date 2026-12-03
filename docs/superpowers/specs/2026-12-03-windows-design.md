# Windows support — design

## Intent

Ship SnapToCursor for Windows 10 and 11 (x64): the same phone page, pairing, paste at the
cursor, save to a folder, and MCP requests, from the same tag and the same `latest.json` as
macOS. macOS keeps working exactly as it does in 0.1.0.

## What the code shows today (main at 24baf00)

The crate does not compile for Windows yet. Platform code that isn't behind a `cfg`:

- `app.rs` imports `delivery::macos`, `media::macos` and uses `ActivationPolicy`
  unconditionally; `MacosLauncher` is fine (ignored off macOS).
- `phone_server::own_ipv6_prefixes` calls `libc::getifaddrs`, and `libc` is a macOS-only
  dependency.
- `pairing::persist` uses `std::os::unix::fs::OpenOptionsExt` (mode 0600).
- `config::Paths::default_root`, `app::downloads_dir` read `HOME` and `~/Library/…`.
- `app::open_save_folder` and `stdio_shim::launch_app` run `open`.
- `hostname.rs` runs `/usr/sbin/scutil`.
- Tests: `delivery` and `pairing` tests use `std::os::unix` without a `cfg`.
- `tauri.conf.json` bundles `app` and `dmg` only.
- Settings and the phone page say "Mac", "Finder" and "Accessibility" throughout.

## Goals

1. **Paste at the cursor.** The clipboard gets the capture, then `SendInput` presses the paste
   keys in the foreground window:
   - Photo: `CF_DIB` (from the agent JPEG), plus `CF_HDROP` with the JPEG's path, like the
     Mac's image + file URL. (Built: no `PNG` format; browsers, Electron apps and PowerShell
     read `CF_DIB`.)
   - Video, File: `CF_HDROP` plus `CF_UNICODETEXT` with the path, like the Mac.
   - The target is the foreground window's process (`GetForegroundWindow` →
     `QueryFullProcessImageNameW`): its exe name (`WindowsTerminal.exe`) plays the role of the
     bundle id in `paste_keys` and `paste-keys.json`; the window title's app name is shown on
     the phone. SnapToCursor's own windows are skipped, as on the Mac.
   - **Administrator apps (UIPI).** Windows drops synthetic keys sent into an elevated app.
     Before pressing the paste keys, check whether the target's token is elevated
     (`TokenElevation`) and SnapToCursor's isn't. If so, copy only, with a new
     `CopyReason::Elevated`; the phone says "Copied. <App> runs as administrator, so press
     Ctrl+V there yourself." Settings says the same under Paste.
   - Locked: `OpenInputDesktop` fails, or the input desktop isn't `Default` (lock screen, UAC
     prompt), means `CopyReason::Locked`.
   - No Accessibility permission exists on Windows: Settings hides that row.
2. **Still frames and HEIC** via Windows' own codecs: WIC for stills (JPEG, PNG and HEIC,
   with EXIF orientation), Media Foundation (`IMFSourceReader`) for video duration and frames.
   No ffmpeg.
3. **Mark of the Web.** Received files (not photos or videos, as on the Mac) get a
   `Zone.Identifier` stream: `[ZoneTransfer]\r\nZoneId=3\r\n`. Written as
   `<path>:Zone.Identifier`. On a drive without streams (FAT32, exFAT) it is logged, as a
   failed `xattr` is on the Mac.
4. **The phone reaches the PC.** Same ports (47800, 47801), same IPv4 + IPv6-only sockets,
   same IPv6 local-peer filter (`GetAdaptersAddresses` instead of `getifaddrs`), and
   `TCP_MAXRT` = 15 s instead of `TCP_RXT_CONNDROPTIME`.
5. **Tray, notifications, start at login.** A colour tray icon (Windows has no template
   icons); the same menu. Notifications through `tauri-plugin-notification` (toasts, named
   after the installed app). Autostart through `tauri-plugin-autostart` (the `Run` registry
   key), turned on once on first run, as on the Mac.
6. **Paths.** Data in `%LOCALAPPDATA%\SnapToCursor` (`SnapToCursor-dev` for debug builds);
   Downloads from `SHGetKnownFolderPath(FOLDERID_Downloads)`, so a moved Downloads folder is
   honoured; "Open save folder" and "Show in File Explorer" run `explorer.exe`. The stdio shim
   starts the app by running its own exe without arguments.
7. **Installer and updates.** An NSIS `.exe` per-user installer (no admin, no UAC on install
   or update), via `tauri.windows.conf.json` (`bundle.targets: ["nsis"]`). Not signed:
   SmartScreen's "More info → Run anyway", documented like the README's "Open Anyway".
   `release.yml` gains a `windows-latest` entry; macOS-only steps get `if: runner.os ==
   'macOS'`, and a Windows step checks that `bundle/nsis/*-setup.exe.sig` exists.
   `tauri-action` adds `windows-x86_64` to the same `latest.json`.
8. **Wording follows the platform.** "Mac" and "Finder" on macOS, "PC" and "File Explorer" on
   Windows. The phone page learns which from a `snaptocursor-platform` meta tag, beside the
   existing `snaptocursor-mac` name tag.
9. **Tests.** Pure Windows logic (the Zone.Identifier text, the elevated/locked paste
   decision, exe-name paste keys, the Windows paths, URL order) is in platform-neutral
   functions tested on every OS. Windows FFI is tested on Windows. `pnpm test` and
   `cargo test` pass on this PC and on macOS CI. `test.yml` gains a `windows-latest` job.

## Non-goals

- Code signing (owner's decision, 2026-12-03).
- MSI. NSIS alone serves the updater, and a per-user NSIS install needs no admin.
- Windows on ARM, and Windows 10 builds older than 1809.
- A Windows e2e suite. The Android CDP driver (`e2e/android/`) may be pointed at the Windows
  app later; this round is checked by hand on the moto g(60) and an iPhone.

## Anti-goals

- Nothing on macOS changes behaviour or wording: macOS CI stays green, and the macOS signing,
  secrets and release steps are untouched.

## Settled with the owner

The owner approved all six recommendations below on 2026-12-03.

1. **The QR code's URL: `.local` or IP first?** Windows 10 2004+ answers mDNS for
   `<hostname>.local`, but only where the "mDNS (UDP-In)" firewall rule is on (private
   networks), and Android resolves it to IPv6 first. `.local` survives DHCP changes; the IP
   always works on the day. **Decided:** test both on the iPhone and the Moto in week
   one; keep `.local` first if both pass, otherwise IP first on Windows (macOS unchanged).
   (Tested 2026-12-03: the iPhone resolved `.local`, the Moto didn't. Android asks from a
   random port and Windows answers only to port 5353. The owner then chose to have
   SnapToCursor answer those one-shot lookups itself (`mdns.rs`, `platform/windows_mdns.rs`),
   so `.local` stays first on Windows too. See `docs/checklist-results-2026-12-03-windows.md`.)
2. **The firewall prompt.** The first time the phone server listens, Windows asks to allow
   SnapToCursor (Private networks ticked). Allowing needs an admin account. A per-user
   installer can't add the rule itself without asking for admin. **Decided:** rely on
   the prompt; Settings warns when the Wi-Fi is set to **Public** (`INetworkListManager`),
   since the rule then doesn't apply; the FAQ explains both.
3. **HEIC without the codec.** WIC reads HEIC only with Microsoft's *HEIF Image Extensions*
   (free) and *HEVC Video Extensions* (paid, often preinstalled by the PC maker). iPhone
   Safari mostly uploads camera photos as JPEG already, so this mainly hits HEIC files sent
   with **File** and iPhone HEVC videos. **Decided:** when decoding fails, paste or
   save the original file anyway; an agent gets the file's path and a note that Windows
   lacks the codec, and Settings links to the Store page. No bundled ffmpeg (about 80 MB, and
   licensing).
4. **Paste keys in terminals.** Ctrl+V is right for most apps. Claude Code on Windows pastes
   images with **Alt+V**, and Windows Terminal takes Ctrl+V as text paste. **Decided:**
   photos into Windows Terminal, conhost, VS Code and Cursor's terminals use Alt+V (a new
   `PasteKey::Alt`); everything else Ctrl+V; `paste-keys.json` overrides by exe name. To be
   confirmed on the real apps. (Built: VS Code and Cursor get Ctrl+V, since the app can't
   tell their terminal from their chat box or editor; an override in `paste-keys.json` can
   switch them.)
5. **Notepad and photos.** Notepad can't show images. With the formats in goal 1 it pastes
   nothing. Adding the path as text would make Notepad paste the path, but some chat boxes
   might then paste text instead of the image. **Decided:** no text for photos; the
   phone says "Pasted" either way, as it does for TextEdit's plain-text mode on the Mac.
   (Changed 2026-12-03 by the owner, after testing: the path is the fallback. Photos also
   carry their path as text, so a text-only field pastes the path; image-capable apps were
   re-tested. macOS to follow, tested on a Mac.)
6. **"Mac" in the UI.** Goal 8 keeps "Mac" for Mac users. The other way is one neutral word
   ("computer") everywhere, which is simpler but changes macOS wording.

## Left to the builder

- Module layout: `delivery/windows.rs`, `media/windows.rs`, `platform/windows.rs` for paths
  and hostname, each behind `#[cfg(target_os = "windows")]`; small `cfg` shims where a file
  already holds the macOS version.
- The `windows` crate's feature list; COM initialisation per thread for WIC and Media
  Foundation.
- Whether the GUI-subsystem binary works as a stdio MCP server when a client pipes its
  stdio (it should: piped handles are inherited); if not, a small console twin binary.
- The results file, `docs/checklist-results-<date>-windows.md`, in the style of the Android
  one.
