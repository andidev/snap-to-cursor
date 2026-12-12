# Capture card and non-blocking exports: design

Date: 2026-12-11. Chosen with the owner from the interactive mock "Export progress directions"
(direction D): https://claude.ai/artifact/DAaLcLyvKDrZEJbS78ao7P (local copy in the session notes
folder, `export-progress-mocks.html`).

## Problem

A GIF export of a 12 s clip in a dev build took about 3 minutes. The editor closed on Done, and the
only sign of the export was a bare "37%" next to the tray icon. Record Screen and the record
shortcut silently did nothing while it ran, and nothing said what was being made or where it
would go.

## Decisions

1. **Record never waits on an export.** Done closes the editor at once. The export runs in the
   background as an export job, and the session goes straight back to Idle. A new recording, a
   screenshot or another export can start at once. Several exports can run at the same time.
2. **One corner card reports everything that finished or is in progress.** It covers recording
   exports (progress, done, failed), screenshots, phone photos and phone videos. It replaces
   today's system notifications for these.
3. **Card content.** Every capture is always copied and saved ("Paste at cursor" pastes as well),
   so the title says only "copied", and the second line shows `{folder} · {file}`. Only a failure
   names the half that's missing ("Screenshot copied, not saved"). Titles never say "pasted".
4. **Card behaviour.**
   - It sits in the bottom-right corner of the display the capture was on (the main display for
     phone captures). It never takes keyboard focus and isn't in the Dock, taskbar or window list.
   - Cards stack, newest at the bottom (nearest the corner), at most 3. Older ones beyond that go.
   - A finished card fades after 4 s. The countdown keeps running under the pointer; once its time is up a card fades out over a second while the pointer is off it; the pointer back on it makes it opaque again, and the fade starts over when it leaves. The card shows no countdown bar.
   - Progress and failure cards stay until they end or are closed.
   - Clicking a card body shows the file in Finder, Explorer or the file manager. A card without a
     file (in progress, failed) does nothing on click.
   - The close button is a plain ✕ inside the top-right corner, with no border, circle or shadow
     of its own and a faint background on hover.
   - Closing a progress card leaves the export running. When that export ends, a finished one
     sends one system notification instead of a card, and a failed one brings its card back.
5. **Never in a capture.** The card is excluded from screenshots and recordings by its window
   title, like the recording controls. It is also hidden while the picker is open.
6. **Export card actions.** Cancel Export while in progress. When failed: Try again, Save as MP4
   (GIF only) and Open in editor. Try again or Open in editor while another take is open fails
   with the session's existing message, which the card shows.
7. **Phone captures during a recording.** While a recording is in Ready, Countdown, Recording or
   Paused, a phone capture is copied and saved but not pasted, even with "Paste at cursor" on. Its
   card says "Not pasted while you record" and offers Paste.
8. **Tray.**
   - Title: the recording time (`● m:ss`) wins while recording. Otherwise, with exports running,
     it shows `{FORMAT} {pct}%` for the newest export. The ⚠︎ after a failed export stays as today.
   - Menu: each running export gets a header "Making {FORMAT} · {pct}%" and its own "Cancel
     Export". Record Screen is enabled whenever the session is Idle.
9. **Setting.** "Show a card after each capture", in the delivery group, on by default. When it's
   off, the system notifications come back as they are today, and progress shows only in the tray.
10. **Leftover removed.** The screenshot and recording "Goes to" (Clipboard/Folder) no longer
    changes anything. The unused `GoesToToggle` UI and the `goes_to` argument to recording Done
    go. The settings fields stay in the JSON for compatibility and are ignored.
11. **Text.** All new text goes through Fluent in all 8 shipped languages. Swedish is reviewed by
    the owner; the other languages are machine-translated, as in #100.

## Out of scope

- Lowering export priority while recording. Measure dropped frames in a release build first.
- A Copy again or drag-out action on cards.
- Try again for a failed screenshot save.
