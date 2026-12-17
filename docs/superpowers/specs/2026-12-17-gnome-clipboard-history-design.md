# Fewer clipboard history entries on GNOME

## Why

PR #148 keeps the copies made before Done out of clipboard history by marking them
(`x-kde-passwordManagerHint` on Linux). KDE's Klipper honors that marker. GNOME's Clipboard
Indicator (v71) does not: it records every clipboard change, skipping only a copy identical to
its newest entry. Tested on the Omen (Ubuntu 24.04, GNOME Wayland):

- a screenshot gave 3 entries (the pick, then 2 copies made while marking up; Done matched the
  last one and was skipped);
- Esc in the editor left the discarded screenshot in the history;
- a recording gave 2 entries (the take at Stop, the video at Done).

The app can't remove or replace an entry there, so the only lever is writing less to the
clipboard before Done.

## Goal

On GNOME, stop the copies made while editing, so a screenshot leaves at most two entries
(pick and Done), and one when Done changes nothing.

## Non-goals

- Exactly one entry on GNOME for every case: an edited screenshot still leaves 2, Esc still
  leaves 1, a recording still leaves 2.
- Changing macOS, Windows or KDE, where the marker already gives one entry.
- Detecting which GNOME clipboard extension is installed.

## Approaches considered

1. **On GNOME, copy only on Done.** One entry always, but no paste before Done.
2. **On GNOME, copy at the pick and on Done, with no copies while editing.** Chosen: it keeps the
   paste right after picking, and an unedited screenshot leaves one entry.
3. **Option 1 only when a history extension that ignores the marker is enabled.** Rejected:
   detecting GNOME extensions is fragile across extensions and versions.

## Design

- The screenshot clipboard says whether the desktop honors the "don't record" marker
  (a `ScreenshotClipboard` method, `true` by default). The Linux clipboard answers `false` when
  `XDG_CURRENT_DESKTOP` names GNOME (as in `GNOME` or `ubuntu:GNOME`), `true` elsewhere.
- When it is `false`, the editor's copies while editing (`copy_live`) do nothing: a paste
  mid-edit gets the screenshot as picked, and Done copies the marked-up one.
- The pick still copies at once, and Done still copies. The marker is still sent: it costs
  nothing and helps an extension that does read it.
- **Builder's call: recordings stay as they are.** The take is still copied at Stop, so
  a recording leaves 2 entries on GNOME.

## Tests

- Screenshot session with a fake clipboard that doesn't honor the marker: marking up writes
  nothing, the pick and Done each write once, and an unedited Done still copies.
- The rule for reading `XDG_CURRENT_DESKTOP` (pure function in `linux_rules`): `GNOME`,
  `ubuntu:GNOME` → GNOME; `KDE`, unset → not.
- By hand on the Omen with Clipboard Indicator: unedited → 1 entry, edited → 2.
