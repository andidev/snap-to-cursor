# Linux checklist results, 2026-12-05: zbus 6

Re-run after porting the Linux D-Bus code from zbus 5 to zbus 6 (PR #63, branch
`renovate/zbus-6.x`, commit 237a770 on top of `main` at ce9342f). It covers the rows that use
D-Bus: keyboard access through the RemoteDesktop portal, logind's lock state, the tray host
watch, agent notifications, and the screenshot portal and permission store.

The release build was `apps/desktop/src-tauri/target/release/bundle/appimage/SnapToCursor_0.3.0_amd64.AppImage`,
built in WSL (Ubuntu) with `pnpm tauri build` and no updater key (the build ends with exit 1 on
the missing `TAURI_SIGNING_PRIVATE_KEY`, after the AppImage is written, as before). It was
copied into the VM as the autostarted `~/Apps/SnapToCursor.AppImage`.

Test machine: the same VirtualBox VM as on 2026-12-03 (Ubuntu 24.04.5, GNOME Shell 46.0, KDE
Plasma 5.27, xdg-desktop-portal 1.18.4, one 1278×798 display). It ran on the Hyper-V (NEM)
backend and stalled now and then for 18 s to several minutes (VirtualBox's log shows the guest
stopped); it was started with `--type gui` after one such stall. Rows hit by a stall were run
again (see Notes).

Method: no row in scope needs a phone, so none was used. A script in the VM uploads a capture
exactly as the phone page does (`POST /api/captures` with the pairing token); an MCP client
(HTTP and stdio) acts as the agent, with a thread answering the capture request as the phone
would; `dbus-monitor` records the portal, notification and logind traffic; keys and the mouse
come from VirtualBox (scan codes, `IMouse.PutMouseEventAbsolute`), and VirtualBox takes the
screenshots.

## Builds and checks

| Check | Result |
|-------|--------|
| `cargo build` | PASS |
| `cargo clippy --all-targets` | PASS, warnings only in files this change doesn't touch (as on `main`) |
| `cargo test --lib` | PASS, 483 passed, 11 ignored |
| `pnpm test` | PASS (settings, phone and the Rust suites) |
| Ignored hardware tests in the VM, GNOME Wayland: `prints_the_lock_session` (unlocked and locked, run from SSH: the session comes from `User.Display`), `watches_the_lock_session` (printed `false -> true` and `true -> false`), `the_portal_takes_a_screenshot`, `png_round_trip_and_restore` and the four `delivery::linux_clipboard` tests | PASS |
| `cargo deny check` | PASS, with a warning for a yanked `pin-project-lite` that comes in through zbus 5's dependencies |
| `osv-scanner scan source -r .` | PASS, no issues |

## GNOME 46 on Wayland

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | First paste asks for keyboard access | PASS | With the grant removed: the capture says `no_keyboard`, the "Remote Desktop" dialog opens; after **Allow** the next capture says `pasted`. |
| 2 | The waiting capture pastes after a quick Allow | PASS | Allowed 7 s after the upload: Ctrl+V (`NotifyKeyboardKeysym` 65507, 118) goes out the moment the session starts. |
| 3 | The grant survives restarts and logins | PASS | Restart: restored with no dialog. Reboot with autologin: restored with no dialog, the next capture pastes. |
| 4 | A revoked grant | PASS | Entry deleted from the permission store, app restarted: the dialog GNOME shows for the dead token is closed 5 s after it opens (`Start` at 20:21:33, `Request.Close` at 20:21:38), the token file is deleted, and the next capture asks again. First run invalidated by a VM stall; see Notes. |
| 7 | Agent request over MCP (HTTP and stdio) | PASS | `request_photo` on `http://127.0.0.1:47801/mcp` and on the AppImage's `--mcp-stdio`; the uploaded capture comes back. |
| 8 | Locked screen | PASS | Uploads while locked say `locked`; a restart of the app while locked keeps the token. logind's `LockedHint=false` at 20:22:18.140, the app opens the portal session at 18.157, and a paste 1 s after unlocking says `pasted`, with no dialog. |
| 8b | Tray icon with the AppIndicator extension | PASS | Extension off → Settings opens after the grace period with "Your desktop can't show SnapToCursor's icon"; on again → the warning goes and the icon is back. App started with no tray host → Settings with the warning after the grace period. Host appearing 6 s after the app → no Settings, the icon registers. The early-start case was run again after a VM stall; see Notes. |
| 13 | Notification for an agent request | PASS | With no phone connected, `request_photo` shows "An agent is asking for a photo" and opens Connect a Phone. |
| 14 | Connect a Phone and Settings draw | PASS | Connect a Phone with its QR code and banner; Settings draws (also from a second launch). |

### Screenshot rows (from 2026-12-04, GNOME Wayland)

| # | Check | Result |
|---|-------|--------|
| 2 | Alt+Shift+2 opens the picker | PASS |
| 4 | Click → the whole display; Enter → 1278×798 PNG on the clipboard | PASS |
| 14 | App not running: Alt+Shift+2 starts it and shows the picker | PASS, picker 572 ms after the key; the app logs that it left the scope of app id `sh` |
| 15 | First use, started like autostart: GNOME asks; Deny → "Screenshots were not allowed"; Alt+Shift+2 → "Screenshots are turned off" and the permission store entry is deleted; Alt+Shift+2 → GNOME asks; Allow → picker | PASS |
| 16 | The portal's file in `~/Pictures` is deleted after each grab | PASS, none left |
| 17 | Repeated grabs | PASS, 10 in a row at 260–320 ms each |

The leave-the-app-scope call (systemd over zbus) works at every start, and Mutter's layout mode
reads "Physical".

## GNOME 46 on Xorg

The session switched to "Ubuntu on Xorg"; the app autostarts 6 s after the shell.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 11 | Photo pasted into LibreOffice Writer | PASS | The app names the target "LibreOffice Writer". |
| 7 | Agent request over MCP (HTTP and stdio) | PASS | |
| 8 | Locked screen | PASS | Locked → `locked`; after unlocking → `pasted`. |
| 8b | Tray icon with the AppIndicator extension | PASS | Off/on and the start before the tray host, as on Wayland; the icon shows. |
| 13, 14 | Agent notification, Connect a Phone and Settings | PASS | |
| X1 | Alt+Shift+2 → picker; drag → editor; Enter → 600×450 PNG on the clipboard; Ctrl+V into Writer | PASS, picker 602 ms after the key. The first press after re-enabling the AppIndicator extension did nothing (gnome-shell was rebinding its keys at that second); the next press worked. |
| X3 | Enter on the picker → 1278×798 PNG; Esc in the editor → the text that was on the clipboard is back, no `xclip` left | PASS |

## KDE Plasma 5.27

Run because Plasma was tested on 2026-12-03 and 2026-12-04: KWin offers data-control and its
own RemoteDesktop portal, so these paths differ from GNOME's.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 16 | Plasma on X11: paste | PASS | Into LibreOffice Writer, named by the app. The tray icon shows; Settings draws (second launch). |
| — | Plasma on X11: locked screen | PASS | `LockedHint=yes` → `locked`; after `unlock-session` → `pasted`. |
| K1, K3 | Plasma on X11: Alt+Shift+2 → picker; drag → editor; Enter → 600×450 PNG; Ctrl+V into Writer | PASS | |
| K4 | Plasma on X11: Enter → 1278×798 PNG; Esc → the text is back, no `xclip` left | PASS | |
| 15 | Plasma on Wayland: paste and the keyboard grant | PASS, with the known limit | The `task10-tested` VM snapshot (it has `plasma-workspace-wayland`) with this AppImage. After the app starts, the first capture says `no_keyboard` and the following ones `pasted` (KDE 5.27 returns no restore token, as before). Pasted into LibreOffice Writer; the tray icon shows. |
| — | Plasma on Wayland: locked screen | PASS | Locked → `locked`; after unlocking → `pasted`. |
| W3, W4 | Plasma on Wayland: `snaptocursor --screenshot` → picker; drag → editor; Enter → 600×450 PNG (`wl-paste`); Ctrl+V into Writer | PASS | Pasting into Writer on Plasma Wayland wasn't checked on 2026-12-04; it works. |
| W5 | Plasma on Wayland: text on the clipboard, Enter → PNG, Esc → the text is back with all its types, 3 rounds | PASS | See Notes on `wl-copy`. |

## Notes

- **Nothing failed because of the port**, so no fixes were needed beyond the port itself.
- **zbus 5 is still in `Cargo.lock`**, through `tauri-plugin-notification` 2.8.1 and
  `tauri-plugin-single-instance` 2.5.5 (both the latest releases). So RUSTSEC-2026-0370, -0371
  and -0372 stay in `osv-scanner.toml`. notify-rust 4.19 already uses zbus 6.
- **Why not `zbus::block_on`:** with the `tokio` feature, zbus 6's `block_on` drives one shared
  single-threaded Tokio runtime, and its connections only make progress while some thread is
  inside it. The blocking calls now run as async calls on the app's multi-threaded runtime
  (`tauri::async_runtime::block_on`, wrapped as `platform::dbus_block_on`) from the same plain
  threads as before, inside the same `within(DBUS_TIMEOUT, …)`. No tokio worker blocks.
- **Row 4, first run:** a 93 s gap between the dialog and its close. VirtualBox's log showed the
  guest stopped for 85–92 s in that window. Re-run: closed after 5 s.
- **Row 8b, early start:** the first run was invalidated by a VM stall at the moment the host
  appeared. Re-run after starting the VM with `--type gui`: PASS.
- **Notification label:** GNOME once labelled the agent notification "Unknown" instead of the
  app's name. The `Notify` call's arguments were byte-for-byte the same as in the runs where it
  said SnapToCursor, so this is GNOME's own app matching, not the app.
- **WebKitWebProcess SIGBUS at 20:11:03:** from replacing the AppImage file while the old one was
  stopping, not from the app.
- **`wl-copy` on Plasma Wayland:** in this VM a plain `wl-copy` (no `--type`) announces a garbled
  type name, also with SnapToCursor stopped and after restarting plasmashell; the app then
  restores that same garbled type, so the first W5 round looked like a failure. With
  `wl-copy --type text/plain` the clipboard offers proper text types, and all 3 rounds bring
  the text back with them. Not an app problem.

Not checked:

- Phone rows (none were in scope).
- Plasma 6, a real (non-virtual) GPU.
