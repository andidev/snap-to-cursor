# Edit any image in the screenshot editor: design (short)

Date: 2026-12-04 · Branch: `claude/previous-screenshot-editing-189da8` · Status: written, waiting for the owner's approval

## Why

The owner wants to go back to a screenshot and keep marking it up, and to mark up any image on
disk the same way. Re-editing with live marks (keeping originals and marks) is a later step; this
one draws new marks on top of the flattened image.

## Goals

- Right-click a PNG or JPEG in Finder → Open With → SnapToCursor opens it in the screenshot editor.
- A menu-bar item, **Edit Last Screenshot**, opens the latest screenshot the same way.
- Done follows the screenshot's **Goes to** toggle (option A):
  - **Clipboard:** the result is copied, as after a screenshot.
  - **Folder:** a new PNG is saved **next to the original** as `<name> edited.png` (` (2)`, … on a
    clash). It is never overwritten. When the original sits in the app's capture store (Edit Last
    Screenshot), or its folder can't be written, it goes to the usual save folder with the
    timestamped name instead.
- The result becomes the latest capture, so `get_latest_capture` returns it.
- **Esc** closes the editor and touches nothing: not the original, not the clipboard.

## Non-goals

- Moving or deleting marks from an earlier edit. Old marks are pixels now; a blur cannot be undone.
- Becoming the default app for images: the app registers as an alternate handler only.
- A Finder Quick Action or extension (maybe later if Open With feels too deep).
- A recent-screenshots list.
- Windows and Linux file opening (file associations come with those ports).

## Anti-goals

- Overwriting or deleting the user's original file.
- Opening a file changing how ⌘⇧2 or phone captures behave.

## Approaches

1. **Open With through a file association (picked).** Tauri's `bundle.fileAssociations` declares PNG
   and JPEG with the `Alternate` rank; macOS delivers the file as `RunEvent::Opened`. Little code,
   and the same mechanism exists on Windows and Linux.
2. **Quick Action / Service.** One click shorter in Finder, but it needs native `NSServices` code.
3. **Finder Sync extension.** A separate native extension; far too much for this.

## How (the parts decided)

- `Session` gets a second way into `Editing`: `open_file(path)`. The image is copied into the capture
  store as a new `Screenshot` record, so the editor, `frozen://capture` and `done` work as they do
  now. `Editing` records where it came from (a fresh capture with its clipboard snapshot, or an
  opened file with its original path).
- `done` for an opened file: flatten into the store copy (as now), then clipboard, or save next to
  the original by the rule above. `discard` deletes only the store copy and never touches the
  clipboard.
- The editor opens on the display under the mouse. Scale (pixels per point) comes from the image's
  PNG `pHYs` resolution (144 dpi → 2) when present, otherwise from that display.
- An open while already editing finishes the open editor as Done first, as ⌘⇧2 does now. An open
  while picking is ignored.
- A file that isn't a readable PNG or JPEG gives a notification; no editor opens.
- **Edit Last Screenshot** is enabled when the latest capture is a screenshot whose file still
  exists.

## Left to the builder

- The exact Info.plist and `tauri.conf.json` keys, and launching the app from a file when it isn't
  running yet.
- Notification and menu text, following the existing screenshot wording.
- A size limit for very large images, if one turns out to be needed.
