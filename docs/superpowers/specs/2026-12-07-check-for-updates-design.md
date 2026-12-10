# Check for updates any time — design

## Why

0.4.0 was published at 10:35 local on 2026-12-07; an app launched at 01:54 that day had
checked once, 10 s after launch, and would not check again for 24 hours. The owner had no
way to ask for the update short of quitting and relaunching.

## Goals

- The owner can check for an update whenever they like, from the menu bar menu and from
  Settings, and always sees what the check found.
- A new release reaches a running app within hours, without the owner doing anything.

## Non-goals and anti-goals

- No automatic install. An update still installs only when the owner clicks (unchanged).
- No new update channel, endpoint or signing change.
- A check must never be able to run twice at once, or announce the same version twice.

## Approaches considered

- **A. Menu item only** ("Check for Updates…"): the Mac convention, but Settings would still
  hide the version state until an update is found.
- **B. Settings only** (always-visible Update group with "Check now"): shows state well but
  is two clicks deep, and the menu is where the update is offered.
- **C. Both, sharing one check, plus a shorter schedule** — chosen by the owner. Both entry
  points run the same check; the background schedule drops from 24 h to 6 h and also checks
  when the computer wakes, which alone would have caught 0.4.0.

## Design

- **One check.** `updates::check_now` runs `check_once`, applies the result through the
  existing `found` / `none_available` / `check_failed`, records when it ran and whether it
  failed, and moves the next scheduled check to 6 h later (1 h after a failure). A
  `checking` flag makes a second concurrent call return "already checking". The background
  loop uses the same function.
- **Schedule.** `CHECK_EVERY` 24 h → 6 h. The loop already ticks every 10 min by wall clock;
  when a tick finds the wall clock jumped far past one tick (the computer slept) and the
  last check is over an hour old, it checks now.
- **Menu bar.** A "Check for Updates…" item after "Settings…". While a check runs it reads
  "Checking for Updates…" and is disabled. Afterwards a dialog says what happened:
  - newer found: "SnapToCursor 0.4.0 is available" with **Update and Restart** (or **Get
    0.4.0** for a Linux package install) and **Later**; the first starts the existing install;
  - nothing newer: "You're up to date — SnapToCursor 0.4.0 is the latest version.";
  - failed: "Couldn't check for updates" with the reason.
  The existing "Update to …" item and the once-per-version notification are unchanged.
- **Settings.** The Update group is always shown. Idle: "SnapToCursor 0.3.0 · Checked 9
  hours ago" and a **Check now** button. Checking: "Checking…". After a failed check:
  "Couldn't reach GitHub. Try again." When an update is offered the group keeps today's
  "is available" row and install button. `UpdateView` gains `checking`,
  `checked_at` (unix seconds, or none before the first check) and `check_failed`.

## Left to the builder

Exact dialog wording within the lines above; how Settings phrases "checked … ago".
