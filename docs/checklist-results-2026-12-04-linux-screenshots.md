# Linux screenshots checklist results, 2026-12-04

A debug build (`cargo build --features tauri/custom-protocol`) of branch
`claude/screenshot-linux-impl`, run in the Ubuntu 24.04.5 VirtualBox VM (GNOME 46 on Wayland,
session `ubuntu`, one 1278×798 display at scale 1, xdg-desktop-portal 1.18.4,
xdg-desktop-portal-gnome 46.2). Keys were sent as scan codes (`VBoxManage controlvm …
keyboardputscancode`), the mouse through the VirtualBox COM API
(`IMouse.PutMouseEventAbsolute`); results were read from VM screen captures, the app log, the
clipboard (`xclip`, `wl-paste`) and GNOME's settings (`gsettings`). The app was started both
from SSH and in `app-gnome-SnapToCursor-<n>.scope`, the unit GNOME's autostart and app grid use.

## Decisions

- **Capture:** the xdg Screenshot portal, non-interactive: one image of the whole desktop, cut
  per display. About 230–450 ms per grab. It works on GNOME and KDE, on Wayland and X11.
- **Windows:** Wayland tells no app where other windows are, so the window list is empty. A
  click takes the display under it, and a drag takes an area. On X11 the same holds (there is
  no window list from the portal either).
- **Overlays:** shown only after the grab (the portal can't leave our windows out), fullscreen
  on their own display.
- **Shortcut:** GNOME 46 has no GlobalShortcuts portal. On GNOME, on Wayland and Xorg alike,
  SnapToCursor writes its own custom keyboard shortcut. Its command reaches the running app over
  D-Bus (the single-instance plugin), or starts the app with `--screenshot`. On other X11
  desktops it's a global shortcut (the plugin grabs the keys). On other Wayland desktops there's
  no shortcut: the tray's Take Screenshot works, or a desktop shortcut for
  `snaptocursor --screenshot`. (GNOME on Xorg first used the plugin too; see below.)
- **Permission:** GNOME asks once ("Allow Applications to Take Screenshots?"). The portal keeps
  the answer per app id, which it takes from the app's systemd unit. GNOME shows the question
  for an app id only while the focused window belongs to `<id>.desktop`: never from a shortcut
  pressed in another app, and never for an AppImage started at login. So SnapToCursor moves
  itself into a scope of its own (`snaptocursor-<pid>.scope`) at start. The portal then knows
  it by no id, as it knows an app started from a terminal, and GNOME asks from anywhere.
  Decided with the parent session (option A): GNOME's own dialog stays the one that decides;
  the app never writes a grant for itself. **For the owner to confirm** (see the PR).

## The app id finding

xdg-desktop-portal 1.18 names a host app after its systemd unit
(`app-[<launcher>-]<id>-<random>.scope`) and keeps the screenshot answer per name. Grabs made
from these units (`systemd-run --user --scope --unit=<unit> python3 shot.py`, the empty id
already allowed):

| Unit | App id | Grab |
|------|--------|------|
| `app-gnome-foo-11.scope` | `foo` | refused (GNOME won't ask: not focused) |
| `app-gnome-dev.andidev.test-12.scope` | `dev.andidev.test` | refused |
| `app-gnome-snaptocursor-13.scope` | `snaptocursor` | refused |
| `app-SnapToCursor-14.scope` | `SnapToCursor` | refused |
| `session-test-15.scope` | none | taken, 348 ms |

gnome-shell refuses the portal's question ("Only the focused app is allowed to show a system
access dialog") unless the focused window belongs to `<id>.desktop`. With the app started in
`app-gnome-SnapToCursor-<n>.scope` and its own Settings window in front, it still refused:
without a `SnapToCursor.desktop` installed, its windows belong to no app. Started by the
shortcut while not running, the app was `sh`.

**Manual fallback** (if the scope move fails; the app logs "could not leave the scope of app
id …"), verified in the VM: after this, a grab as `SnapToCursor` passed without a dialog
(227 ms):

```sh
gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot SnapToCursor "['yes']"
```

## Launch paths with the scope move

An app-grid entry like the v0.3.0 `.deb`'s (`SnapToCursor.desktop`, `StartupWMClass=snaptocursor`)
pointed at the debug build; for autostart, `~/.config/autostart/SnapToCursor.desktop` pointed
at it for one boot (restored afterwards).

| Started from | Unit before → after | Tray, Settings, shortcut | Dock |
|--------------|--------------------|--------------------------|------|
| Autostart (VM rebooted) | `app-gnome-SnapToCursor-1958` → `snaptocursor-1958` | Pass | SnapToCursor's icon on the Settings window |
| App grid | `app-gnome-SnapToCursor-9202` → `snaptocursor-9202` | Pass | SnapToCursor's icon |
| App grid again while running | GNOME brings the running app forward; still one process | Pass | — |
| Shortcut, app not running | `app-gnome-sh-…` → `snaptocursor-…` | Pass, picker 465 ms after the key | — |
| Terminal (GNOME Terminal) | stays in `vte-spawn-….scope` (no app id: nothing to move) | Pass | Terminal's icon (as before) |
| Second copy from SSH while running | hands over to the first and exits (code 0) | Pass | — |

The dock matches windows by `StartupWMClass`, not by the unit: without that line the entry got
GNOME's generic icon with and without the move alike. Keyboard access is kept per app id too:
started from the grid without the move, Settings showed "Keyboard access is off" (this VM's
grant is for the empty id). After this update people are asked once more for it.

## Results

| # | Check | Result |
|---|-------|--------|
| 1 | Alt+Shift+2 registers as a GNOME custom shortcut (`<Alt><Shift>2`, listed in Keyboard settings) | Pass |
| 2 | Alt+Shift+2 opens the picker with the frozen screen and the hint pill | Pass, 260–470 ms after the key |
| 3 | Drag an area → editor with the crop; arrow + Enter → marked-up PNG on the clipboard, focus back in Writer | Pass (640×410 PNG with the arrow) |
| 4 | Click → the whole display in the editor; Enter → 1278×798 PNG on the clipboard | Pass |
| 5 | Paste into LibreOffice Writer (Ctrl+V) | Pass |
| 6 | Copy text in Writer, take a screenshot, Esc in the editor → the text is back with all its types | Pass |
| 7 | Esc on the picker, 10 rounds in a row | Pass after the fix below (before: about 1 in 4 lost) |
| 8 | Enter on the picker (whole display), then Esc in the editor, 8 rounds | Pass after the fix below (before: 2 of 6 lost) |
| 9 | Shortcut again while picking cancels | Pass |
| 10 | Downloads in the editor → PNG in `~/Downloads`; switching back to Clipboard | Pass |
| 11 | Tray → Take Screenshot | Pass after the fix below (before: the fading menu was in the image) |
| 12 | Settings → Screenshots shows on Linux; record Alt+Shift+3 → GNOME binding `<Alt><Shift>3`; Alt+Shift+3 opens the picker, Alt+Shift+2 no longer does; back to Alt+Shift+2 | Pass |
| 13 | Record keys another GNOME custom shortcut holds (Alt+Shift+5) | GNOME takes the keys before Settings sees them: nothing is recorded, the field keeps waiting. Documented in the README |
| 14 | App not running: Alt+Shift+2 starts it and shows the picker | Pass (465 ms) after the scope fix; before it, the grab failed: the portal knew the app as `sh` and GNOME refused to ask |
| 15 | First use, started like autostart: Alt+Shift+2 → GNOME asks; Deny → "Screenshots were not allowed"; Alt+Shift+2 → "Screenshots are turned off" (the Deny is forgotten); Alt+Shift+2 → GNOME asks; Allow → picker, the dialog not in the image | Pass after the scope fix; before it, GNOME refused to ask even with Settings in front |
| 16 | The portal's file in `~/Pictures` is deleted after each grab | Pass |
| 17 | Repeated grabs (10 in a row in one run, over 30 in all) | Pass after the fix below (before: the second grab hung) |
| 18 | `cargo test` (359 unit tests and the integration tests), `cargo clippy --all-targets` | Pass; clippy shows only the four earlier warnings (win_rules, ifaddrs, windows_rules) |
| 19 | Ignored hardware tests: `linux_clipboard` round trip and restore, `the_portal_takes_a_screenshot` | Pass |
| 20 | Settings `pnpm test` (196) and `tsc` | Pass |

## GNOME 46 on Xorg

The same debug build, after switching the VM's session to "Ubuntu on Xorg" (VMSVGA with 3D on).

| # | Check | Result |
|---|-------|--------|
| X1 | Alt+Shift+2 → picker with the hint pill; drag → editor; arrow + Enter → 600×450 PNG on the clipboard; Ctrl+V into Writer | Pass, 585–600 ms to the picker |
| X2 | Esc on the picker, 10 rounds | Pass after the fix below (before: the picker never had the keyboard; Esc went to Writer) |
| X3 | Enter on the picker → 1280×800 PNG; Esc in the editor → the text that was on the clipboard is back, no `xclip` left | Pass |
| X4 | App not running: Alt+Shift+2 starts it and shows the picker; Esc closes it, 5 cold starts | Pass after the fix below (before: 1 in 4 kept the keyboard in Writer) |
| X5 | Tray → Take Screenshot → picker without the menu; click → editor; Esc | Pass |
| X6 | Settings → record Alt+Shift+3 → GNOME binding `<Alt><Shift>3`; it opens the picker and Alt+Shift+2 doesn't; back to Alt+Shift+2 | Pass |

Found here: on Xorg the app grabbed the keys itself (the plugin), while the GNOME custom shortcut it
had written under Wayland stayed, holding the same keys: a stale second binding that would keep
the old keys working after a change in Settings. GNOME now always gets its custom shortcut, on
Xorg too, which also lets the shortcut start the app.

## KDE Plasma 5.27 on X11

The same build in the "Plasma (X11)" session. KDE's portal takes the screenshot without asking.

| # | Check | Result |
|---|-------|--------|
| K1 | Alt+Shift+2 (the plugin's key grab) → picker, 890–910 ms | Pass |
| K2 | Esc on the picker, 10 rounds | Pass |
| K3 | Drag → editor (with SnapToCursor's icon in the task bar); arrow + Enter → 600×450 PNG; Ctrl+V into Writer | Pass |
| K4 | Enter → whole display; Esc in the editor → the clipboard's text is back, no `xclip` left | Pass |
| K5 | Tray → Take Screenshot → picker; Esc, 11 rounds | Pass after the fix below (before: the fading menu was faintly in the image); 10 of 11 closed: one Esc right after a restart of the app was lost |
| K6 | Settings → record Alt+Shift+3; it opens the picker and Alt+Shift+2 doesn't; back to Alt+Shift+2 | Pass |

## KDE Plasma 5.27 on Wayland

The VM's `task10-tested` snapshot (it has `plasma-workspace-wayland`), the same branch built
there. Plasma 5.27 has no GlobalShortcuts portal either, so there is no shortcut: Settings says
so, and the tray and `snaptocursor --screenshot` (a shortcut people can add in KDE's settings)
take screenshots. KDE's portal takes the screenshot without asking.

| # | Check | Result |
|---|-------|--------|
| W1 | Tray and Settings with no shortcut | Pass after the fix below (before: the tray said "Screenshot shortcut Alt+Shift+2 is in use by another app"). Settings → Shortcut now reads "This desktop gives apps no global shortcuts…" |
| W2 | Tray → Take Screenshot → picker (740 ms), Esc | Pass |
| W3 | `snaptocursor --screenshot` from outside, then Esc, 6 rounds | Pass |
| W4 | Drag → editor; arrow + Enter → 600×450 PNG on the clipboard (`wl-paste`) | Pass |
| W5 | Text on the clipboard, then Enter → PNG, then Esc → the text is back with all its types, 6 rounds | Pass after restarting plasmashell; see below |
| W6 | `cargo test` (359) and clippy | Pass, clippy only the four earlier warnings |

Plasma's clipboard (Klipper, over data-control) broke once during the run: every copy, also
plain `wl-copy` text after text with SnapToCursor stopped, showed a garbled type name and no
content, until plasmashell was restarted. It was not seen again, in 6 rounds of W5. The
ignored clipboard hardware tests fail at random there (a different one each run; once the
clipboard suddenly held Plasma's own file-manager types between two of the test's copies):
Klipper takes the clipboard over between quick back-to-back copies. They pass on GNOME.

## Two displays (GNOME 46 on Wayland)

The VM was given a second virtual display (VirtualBox `--monitor-count 2`), to the right of the
first.

**Same scale** (two 1280×800 displays at scale 1): pass.
- The grab covers both displays (image 2560×800, about 760 ms), and both get an overlay.
- A drag on display 2 opens the editor on display 2 with display 2's pixels; Enter gave a
  500×300 PNG.
- A click on display 2 takes display 2 at 1280×800.
- Esc closed the picker in 24 of 25 rounds (one loss in the first batch, then 20 of 20).

**One display at scale 2** (2400×1350, Mutter's physical layout): pass, after the fix below.
- Before the fix the frame was 2400×1350 points where the window is 1200×675, so the overlay drew
  twice too large. Now the grab logs 1200×675 points, the overlay covers the display, a drag gave
  a PNG at full pixel density (600 pixels tall for 600 pixels dragged), a click took the display at
  2400×1350, and the editor fit. Esc closed the picker in 5 of 5 rounds.

**Mixed scale** (display 1 1278×798 at scale 1, display 2 2400×1350 at scale 2): **partly fixed.**
- Cause: GNOME without fractional scaling lays displays out in physical pixels (DisplayConfig
  `layout-mode` 2). GTK then gives display 2's geometry as 2400×1350 at scale 2, and tao
  multiplies by the scale again.
- Fixed in `linux_grab.rs` and `linux_rules.rs`: in the physical layout a display's size in points
  is its geometry over its scale, and the portal image is cut by the geometry at each display's
  own density. The grab (image 3678×1350), the cut, the editor and the crops are right.
- **Not fixed:** the overlay on the display the pointer is *not* on still draws wrong in some
  rounds (twice too large, or half size with the rest black): with the pointer on display 2,
  display 1 was wrong in 1 of 3 cold starts; with the pointer on display 1, display 2 was wrong
  in 3 of 3. The overlay on the pointer's display was always right. Plain GTK windows in the same
  flow are right, so this is in WebKitGTK; resizing, re-showing and re-fullscreening the window
  did not help.
- After the scale is changed while the app runs, the overlays can stay wrong until it restarts.
- Fractional scaling (Mutter's logical layout) was not tried.

**Same scale again, with the fix:** two cold starts with the pointer on each display: both
overlays full size and correct.

## Fixed during the run

- **Lost keys on the picker:** WebKitGTK sometimes drops a key its just-shown window got. The
  GTK window now takes Esc (cancels there), Enter and F (sent to the page as an event) first.
- **Second grab hung:** each grab ran on a private Tokio runtime, but ashpd keeps its D-Bus
  connection on the first one. Grabs now run on the app's runtime.
- **Tray menu in the image:** Take Screenshot from the menu waits 300 ms for GNOME's menu to fade.
- **Picker without the keyboard on Xorg:** GTK presented the overlay with no time, and GNOME's
  focus-stealing prevention kept the keyboard with the window the user last typed in. The
  overlay is now presented with the X server's current time, and again (every 100 ms, up to 4
  times) while it is shown without the keyboard.
- **Shortcut on GNOME with Xorg:** GNOME's custom shortcut, as on Wayland (above).
- **"In use by another app" where no shortcut can exist:** on a Wayland desktop without global
  shortcuts the tray and Settings said another app held the shortcut. Now the tray says nothing
  and Settings gives the reason.
- **Tray menu in the image on KDE:** Take Screenshot from the menu now waits 500 ms (300 ms was
  enough for GNOME, not for Plasma).
- **Permission:** read and reset for the app's own portal id, not always the empty id. Deny now
  reads "screenshots were not allowed" instead of the portal's raw error. The scope move above.

## Not tested

- Fractional scaling, and real hardware with several displays (two displays were tried in
  the VM; see above).
- Other Wayland desktops (Sway, Hyprland, …) and Plasma 6.
- Pasting a screenshot into an app on Plasma Wayland (LibreOffice didn't open there in that
  session); the clipboard was read with `wl-paste`. Pasting into Writer on Plasma Wayland
  was tested for 0.3.0.
- A real `.deb` or AppImage of this branch (the run used a debug build, started in the unit
  GNOME's autostart uses).
- Open With on Linux: the `.desktop` file's `Exec` has no `%F` yet, so a file opened with
  SnapToCursor doesn't reach it. A follow-up.
- Keyboard access (pasting phone captures) after the scope move was not tested end to end with
  a phone; the remote-desktop session started without asking, as this VM's grant is stored for
  the empty app id.
- The move failing (systemd not answering): only read in the code, which logs it and carries on
  in the unit the app was started in.

During the run the VM froze for about four minutes, twice (kernel RCU stall, all CPUs); systemd's
watchdog then restarted logind, which ended the desktop session. Not caused by the app; the VM was
reset and the run went on.
