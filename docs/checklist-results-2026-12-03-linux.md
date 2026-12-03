# Linux checklist results, 2026-12-03

The release build was the AppImage from `apps/desktop/src-tauri/target/release/bundle/appimage/SnapToCursor_0.2.0_amd64.AppImage`, built in WSL (Ubuntu) from branch `docs/linux-design` with `pnpm tauri build` and no updater key, then copied into the VM. It was rebuilt after each fix below; the last rows ran on a build of 842bc4d (rows 18 and 19 also from its `.deb`).

Test machine: a VirtualBox VM on the Windows PC (bridged network, 192.168.86.85, host name `snaptocursor-vm`), Ubuntu 24.04.5 LTS, kernel 7.0.0-44, GNOME Shell 46.0, WebKitGTK 2.52.6, VMSVGA graphics with 3D on, 4 CPUs, 8 GB. Phones on the same Wi-Fi: the owner's second phone (192.168.86.158), and a moto g(60) (Android 12, Chrome 158, its UI in Spanish), also on USB for `adb`.

Most rows were run from the PC over SSH: a script in the VM uploads a capture exactly as the phone page does (`POST /api/captures` with the pairing token), XTest holds keys, `xinput test-xi2` records them, `dbus-monitor` watches notifications and logind, and VirtualBox takes the screenshots. Rows marked "phone" were done on a real phone.

`cargo test --lib` passes in WSL (238 unit tests, 8 ignored), and the Settings tests (61). The ignored X11 clipboard tests (`clipboard_survives_second_read`, `large_png_uses_incr`, `serves_again_after_another_app_takes_it`, `set_twice_replaces`) pass in the VM on GNOME Xorg.

## GNOME 46 on Wayland

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | First paste asks for keyboard access | PASS | Phone. The phone says to allow keyboard access; the GNOME "Remote Desktop" dialog opens. After **Allow** (Remember this selection), the next capture pastes. |
| 2 | The waiting capture pastes after a quick Allow | PASS | Phone. Allowed within 10 s: the same capture pastes. |
| 3 | The grant survives restarts and logins | PASS | Restart with the saved token: no dialog. Also after logging out and in. |
| 4 | A revoked grant | PASS | Entry deleted from the portal's permission store, app restarted: the dialog GNOME re-shows for the dead token is dismissed after 5 s, and the next capture asks again. |
| 5 | Photo, video and file paste | PASS | Phone. Into Chrome, LibreOffice Writer and Claude Code in a terminal ("All pasted fine"). |
| 6 | Save to folder | PASS | Phone. To Downloads and to Documents. |
| 7 | Agent request over MCP (HTTP and stdio) | PASS | `request_photo` on `http://127.0.0.1:47801/mcp`, and the AppImage with `--mcp-stdio`: `get_latest_capture` returned the JPEG. |
| 8 | Locked screen | PASS after two fixes | Phone. First run: the phone said to allow keyboard access instead of "Unlock it and press Ctrl+V". The app read the lock state of the session in `XDG_SESSION_ID`, which was an SSH session; fix e548b7b asks logind for the user's graphical session (`User.Display`). The lock also cost the grant: GNOME refuses new remote-desktop sessions while locked ("Session creation inhibited") and the silent restore took that as a revoked token and deleted it; fix 594ca79 keeps the token and skips the restore while locked. After both: "Unlock it and press Ctrl+V", and after unlocking, Ctrl+V pastes the photo. Re-run with 93e9931: pastes while locked say `locked`; a restart while locked keeps the token; after unlocking, the second paste pastes with no dialog. The first paste after unlocking still said `no_keyboard`; fix 5975d30 restores keyboard access when logind reports the unlock, and a paste waits up to 3 s for that restore. After it: a paste 1 s after unlocking says `pasted`, with no dialog. |
| 8a | Settings and Connect a Phone draw on Wayland | PASS | After 884de76 (row 14), which leaves Wayland alone: Settings draws with the "Keyboard access is off… Allow" banner. |
| 8b | Tray icon with the AppIndicator extension | PASS after a fix | At login on Xorg the app started 7 s after GNOME Shell, before the extension claimed `org.kde.StatusNotifierWatcher`, so it opened Settings with "Your desktop can't show SnapToCursor's icon" although the icon showed. Fix 93e9931 waits up to 10 s for the tray host and then follows it. Checked on Wayland: extension off → Settings opens after the grace period with the warning; on again → the warning goes and the icon is back. |
| 9 | Pair both phones with Avahi running | PASS | Phone. `.local` and IP URLs. |
| 10 | Pair both phones with Avahi stopped | PASS | Phone. `systemctl stop` alone is not enough on Ubuntu: `cups-browsed` restarts Avahi over D-Bus in the same second, so it was masked (`mask --runtime`). The app checks for Avahi only at start: started after the mask, it answers `.local` itself and both phones connect. |

## GNOME 46 on Xorg

| # | Item | Result | Notes |
|---|------|--------|-------|
| 11 | Photo pasted into LibreOffice Writer | PASS | The app names the target "LibreOffice Writer"; the photo appears in the document. The clipboard offers `image/png`, `image/jpeg`, `text/uri-list`, `x-special/gnome-copied-files` and text. |
| 12 | Paste while Alt is held | PASS | Alt held through XTest while the capture arrived. Recorded keys: Alt released by the app, then Ctrl down, V down, V up, Ctrl up. |
| 13 | Notification for an agent request | PASS | With no phone connected, `request_photo` shows "An agent is asking for a photo" with the prompt, and opens Connect a Phone. |
| 14 | Connect a Phone and Settings draw | PASS after a fix | Connect a Phone opened without its QR code and banner (and once with stale "Phone connected" text), and Settings was blank right after login. A probe that wrote the page's state into its window title showed the DOM was right but only 0–2 animation frames ever ran: WebKitGTK 2.52's DMA-BUF renderer stalls on this Xorg (VMware SVGA3D, Mesa 25.2). Fix 884de76 sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` at start on X11 only, unless the user set it. After it: both windows draw, also at login. |

## KDE Plasma 5.27

| # | Item | Result | Notes |
|---|------|--------|-------|
| 15 | Plasma on Wayland: paste and the keyboard grant | PASS after a fix, with a limit | First run: every paste failed with "the clipboard did not accept the data in time". KWin offers data-control (GNOME doesn't, so that path had never run), and `wl-clipboard-rs` panicked on `assert!(options.foreground)`. Fix c4287a4 sets `foreground(true)` and offers the same targets as the X11 path; the ignored clipboard tests pass on KDE over data-control. After it: the clipboard offers all nine targets and paste works. KDE 5.27 shows no dialog for keyboard access, only a "Remote control session started" notification, and returns no restore token, so it is not remembered: after each start of the app the first capture is copied, the phone says to allow keyboard access, and that capture pastes a moment later when the session starts. The tray icon shows. |
| 16 | Plasma on X11: paste | PASS | Into LibreOffice Writer, named by the app. Settings draws and the tray icon shows. |

## Install

| # | Item | Result | Notes |
|---|------|--------|-------|
| 17 | AppImage on a fresh install | PASS | Needs `libfuse2t64` (Ubuntu 22.04: `libfuse2`). |
| 18 | `.deb` on a clean snapshot | PASS after a fix | On the snapshot from before any SnapToCursor install, `sudo apt install ./SnapToCursor_0.2.0_amd64.deb` installs package `snap-to-cursor` with `/usr/bin/snaptocursor` and the menu entry. apt ends with a note that `_apt` couldn't read the file in the home folder (13: Permission denied): harmless, apt reads it as root (README now says so). The app runs, asks for keyboard access on the first paste, then pastes into LibreOffice Writer; a second launch opens Settings in the running app; "Open at login" writes `~/.config/autostart/SnapToCursor.desktop` and after a reboot the app starts at login and pastes with no dialog. Update, with `SNAPTOCURSOR_UPDATE_URL` pointing at a local HTTPS `latest.json` offering 0.9.0: the tray item opens `https://github.com/andidev/snap-to-cursor/releases/latest` in the default browser and downloads nothing. But the item said "Update to 0.9.0… (restarts SnapToCursor)", the notification said to choose it "in the menu bar menu to install it", and Settings said "Installing restarts SnapToCursor"; fix dccab63 says "Get 0.9.0… (opens the download page)", "in SnapToCursor's menu to download it" and "Opens the download page." for a package install. |

| 19 | The grant across ways of starting the app | PASS after a fix | Found with the `.deb`: xdg-desktop-portal files a grant under the app id it reads from the process's systemd unit, `SnapToCursor` when the menu or autostart started it (`app-gnome-SnapToCursor-2088.scope`), none from a terminal or SSH. The grants made in earlier rows came from SSH, so the autostarted app's silent restore failed, GNOME asked again at the first login, and the failed restore deleted the one token file. Starting the app from a terminal once did the same to the autostart's grant. Fix 842bc4d keeps a token per launch context (`portal-token-gnome-SnapToCursor`, `portal-token`). After it, alternating starts in an `app-gnome-SnapToCursor-….scope` (as the menu and autostart run it, through `systemd-run --user --scope`) and from SSH: each asked once, then each restored silently and pasted with no dialog. Autostart after a reboot was checked with the build before the fix (same scope name): it restored with no dialog. |

## Findings left open

- **KDE Plasma 5.27 doesn't remember keyboard access** (row 15). The phone's "allow keyboard access" message after each start is misleading there, since the capture pastes a moment later by itself.
- **Avahi is checked only at start** (row 10). If Avahi stops or starts while SnapToCursor runs, `.local` follows only after a restart of the app; the IP link always works.
- **Not checked: which app id a double-clicked AppImage gets.** With 842bc4d it gets its own grant either way; the open question is only how many times GNOME asks.
- **The menu entry has no category** (`Categories=` is empty in `SnapToCursor.desktop`). GNOME lists it anyway; other desktops may file it under "Other".
- **VirtualBox's shared clipboard crashed the VM** when it was set to bidirectional and SnapToCursor offered a photo; host-to-guest is fine. A VirtualBox problem, noted for whoever tests in a VM next.

Not checked:

- Plasma 6 (Ubuntu 24.04 ships Plasma 5.27).
- A real (non-virtual) GPU.
- Updating from a published release: no Linux release exists yet.
