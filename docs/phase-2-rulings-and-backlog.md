# Phase 2: decisions made during the build, and the backlog

The owner was away and approved working on my own. The design's own calls are marked "(Claude's call)" in `docs/superpowers/specs/2026-12-01-snaptocursor-phase-2-design.md`. Below are the extra rulings made while executing the plan, in order. Each one says what it costs if it was wrong.

## Rulings

- **P0.** The environment rules are the same as phase 1's.
  - The controller quits the owner's installed app for device runs, then reopens it.
  - *If wrong: brief downtime of the owner's app.*
- **P1.** The app keeps a concrete `MacDelivery` handle so the debug-only dry-run switch can reach it. *If wrong: trivial.*
- **P2.** "It's also in SnapToCursor's captures folder." is appended only to OS errors, never to configuration messages.
  - After the final review this became an explicit `kind: config|os` field.
  - *If wrong: one sentence duplicated.*
- **P3.** Dry-run is checked before the Accessibility check, so unattended e2e never triggers a permission prompt. *If wrong: none.*
- **P4 / P5.** Small review fixes were carried into the next task:
  - the bundle-id constant;
  - autorelease pools;
  - Accessibility functions return `u8`;
  - the paste-ready JPEG is made only in Paste mode;
  - 4 KiB limit on `/api/delivery`;
  - no relative Downloads fallback.

  *If wrong: slightly larger tasks.*
- **P6.** e2e never sends a capture in Downloads mode, so the owner's real `~/Downloads` stays untouched. *If wrong: none.*
- **Task 5.**
  - Choosing a folder also switches the mode to Custom folder.
  - "Show" resets when the pairing changes.
  - The folder picker runs on the Rust side, with no extra JS permission.

  *If wrong: small.*
- **Task 6.**
  - Decline after a failed upload resets the card.
  - The "Goes to" picker is disabled while it saves.
  - A free upload of the wrong type says "That's not a photo or video."

  *If wrong: small.*
- **Final review fix wave.**
  - The notification warning shows only when notifications are Denied ("Not asked yet" shows no warning).
  - A locked Mac copies instead of claiming "Pasted".
  - Failure messages are readable.
  - Owner captures get their file extension from an allow-listed MIME type, never from the filename.
  - Pastes are serialized.
  - Tests use a no-op delivery fake.

  *If wrong: small.*

## Verified

- Every task was reviewed. The whole branch was reviewed, followed by one fix wave and a re-review.
- `cargo test`: 153 pass. Phone vitest: 74. Settings vitest: 21.
- On the owner's iPhone 15 Pro, 11/11 scenarios pass in Chrome and in Safari. That covers:
  - the 7 phase 1 scenarios;
  - freefolder, latest, freepaste (dry-run) and picker.

## Still to check in normal use (docs/manual-checklist.md items 8–11)

- A real paste at the cursor:
  - a photo into Terminal with Claude Code (Ctrl+V);
  - a chat app (⌘V);
  - a video into Terminal, which pastes the path;
  - a locked Mac.
- Downloads mode, including the first macOS "Files and Folders" prompt.
- Choose folder…
- Both Open System Settings buttons.
- Accessibility must be allowed for the installed app. It may need allowing again after each rebuild, because the app is ad-hoc signed.

## Backlog

- Give the "Send to your Mac" section an `aria-label`, so the e2e test finds it by name instead of by position.
- When the front app is a terminal, a copied photo should say "press Ctrl+V".
- Per-app keystroke overrides in the UI. Today they live only in `paste-keys.json`.
- A rate limit or free-space check for free uploads.
- A threat-model note: a leaked token can now paste into the front app, or plant an image that `get_latest_capture` hands to an agent. It can now also plant any file in the save folder. Owner-sent files are quarantined so Gatekeeper checks them, but the free-upload rate limit and disk-space check matter more now.
- Smaller items:
  - the delivery settings file writes even when nothing changed;
  - a stray `.tmp` file is left if a write fails;
  - an unknown mode drops the folder;
  - an interrupted e2e run can leave dev delivery state behind;
  - "1 minutes" grammar.
- **Android support: done over plain HTTP (2026-12-02).** The phone page works in Android
  Chrome: pairing (`.local` and IP), Photo/Video/File, both "Goes to" sides, and a home-screen
  shortcut that opens the page in Chrome, still paired. The Mac now also listens on IPv6, since
  Android resolves `.local` to IPv6 first. `E2E_PHONE=android e2e/run.sh` checks it over USB.
  Dropped by the owner: HTTPS, installing as a full-screen app (WebAPK), and the share-sheet
  entry. All three need a certificate the phone trusts. A local CA means every user installs a
  certificate by hand, and a public one needs a domain and the relay, which isn't planned. A
  spike proved the share sheet itself works once the page is on HTTPS. Results:
  `docs/checklist-results-2026-12-02-android.md`. Design and spike findings:
  `docs/superpowers/specs/2026-12-02-android-design.md`.
- Carried from phase 1 (`docs/phase-1-rulings-and-backlog.md`): a Dock app, app icons, and the Claude desktop app and Cursor timeout measurements.
