# Edit from the card, and ⌥ to skip the editor

Date: 2026-12-14. Chosen with the owner on the canvas "Open the editor: phone items and
captures": https://claude.ai/artifact/4FbWgA7kV5iYwYjAX5GZAG (artboards 1–4 show the final
version).

## Why

Photos and videos sent from the phone can't be edited on the computer today: they are pasted, or
saved and copied, the moment they arrive. Screenshots and screen recordings are the other way
round: their editor always opens. The owner wants both directions available, while changing how
the app behaves today as little as possible and adding nothing to set or remember.

## Decisions

1. **No new settings.** Settings, the phone app and the phone's connection stay as they are.
2. **Phone photos and videos behave exactly as today** ("Paste at cursor" on: pasted; off: saved
   and copied). Their card on the computer gains an **Edit** button, whether the item was pasted
   or not (artboards 2 and 3).
3. **Screenshots and screen recordings open their editor as today.** Holding **⌥** (Alt on Windows
   and Linux) at the moment you release the area or click the window skips the editor for that one
   capture (artboards 1 and 4).
   - Screenshot: copied and saved at once, as if Done were pressed with no marks.
   - Recording: ⌥ is read when the area or window is picked. Recording runs as usual (the pill
     shows nothing different). Stop exports at once in the last format used, as Done would.
4. **The picker's hint says what release will do:** "Release to edit · ⌥ skip the editor", and while
   ⌥ is held, "Release to copy, no editor" (or "Release to record, no editor after" in Video mode).
5. **A screenshot or recording whose editor was skipped gets Edit on its card.** Captures that went
   through the editor don't: you have just edited them.
6. **Edit opens the delivered file in the matching editor:**
   - Photos and screenshots: the photo editor's existing open-image path
     (`ScreenshotSession::open_image`), titled with where it came from ("Photo from iPhone",
     "Screenshot").
   - Recordings: the video editor's existing reopen path (`RecordingSession::reopen`), from the
     untrimmed take.
   - Phone videos: the video editor, opened on the phone's video file (new: it is not a take yet).
7. **Done after Edit** saves the edited copy beside the original as `<name> edited.<ext>` and copies
   it. It never pastes, and never overwrites the original. **Esc or closing** leaves everything as
   it was (as Open With does today).
8. **No Edit button** for: other files from the phone, answers to an agent's request, a photo or
   video this computer can't decode or play (iPhone HEVC on Windows without Microsoft's extension,
   or on Linux without the codecs), and failed captures.

## Approaches considered

Earlier rounds on the canvas, in order:

- **A per-source "Open the editor" switch in Settings** (Screenshots, Recordings, Phone), with phone
  items opening the editor on arrival and held off the clipboard until Done. Dropped by the owner
  for this version: three new settings, and phone delivery would change (the phone would wait on
  the editor).
- **"Paste at cursor" off means "open the editor"** for phone items, and later the same as a
  two-option control (Paste at cursor | Edit on Mac). Dropped: it changes what "off" does today for
  people who use it to just save.
- **Chosen: Edit on the card, ⌥ to skip.** Nothing changes unless you press Edit or hold ⌥.
  It reuses the two existing open paths; the new parts are ⌥ in the picker, the Edit action on
  cards, and opening a phone video in the video editor.

## Builder's calls

- An edited photo keeps its format: a JPEG stays a JPEG (re-encoded at high quality), a PNG a PNG.
  Done with no marks still writes the edited copy (the owner asked for it by pressing Done).
- HEIC photos get no Edit button in this version: the Mac's decoder returns them shrunk for
  agents, so editing would lose resolution. The phone's browser sends camera photos as JPEG in
  most cases. (Revised while planning; it said "open from the decoded image" before.)
- A phone video's edited copy is `<stem> edited.mp4` (or `.gif`) beside the original, through the
  recording export; a screen recording's Edit re-exports as recordings do today.
- An Edit pressed while an editor is already open queues, as an opened image does today.
- A card fades after a few seconds; Edit is there only while it shows. The tray's existing "Edit
  Last Capture" is the way back to an older one (see Not in this change).
- Linux desktops that bind Alt-drag to moving windows (KDE, Xfce) may swallow ⌥ while dragging an
  area. The window click and an area drag where the desktop allows it still work; no workaround.

## Not in this change

- "Edit Last Capture" in the tray for phone items and ⌥ captures (today it is recordings only).
- Transcoding videos this computer can't play.
- Any phone-side control or Settings switch.

## Left to the builder

- How the picker reports ⌥ with the gesture (`GestureDto`) and how each session's "finish without
  the editor" reuses its Done path.
- The new `CardAction` for Edit, its label and translations in every locale, and how a phone video
  file is opened by the video editor.
- Detecting whether a photo or video can be opened on this computer, per platform.
- E2E on the Mac with the paired iPhone (see the dev-environment notes for its quirks).
