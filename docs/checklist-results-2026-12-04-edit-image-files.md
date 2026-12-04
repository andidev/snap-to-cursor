# Checklist: edit any image in the screenshot editor (2026-12-04)

Run on 2026-12-04 by Claude with computer use, on a debug `.app` built from this branch (commit
`4209e65`) and signed with the "andidev" certificate. Debug builds use `SnapToCursor-dev` data and
never register a login item. Test images: a 144-dpi 800×500 PNG, a 600×400 JPEG tagged
Orientation 6 by ImageIO, a 3:2 PNG, and a text file named `broken.png`.

The test build could only be granted click-only control, so no marks were drawn: every Done
below flattened an image without marks.

| # | Step | Expected | Result |
|---|------|----------|--------|
| 1 | Right-click a PNG in Finder → Open With | SnapToCursor is listed. Double-clicking the PNG still opens Preview. | Pass. LaunchServices offers SnapToCursor for PNG and JPEG; the default stays Preview.app for both. |
| 2 | Open a macOS screenshot (⌘⇧4, 144 dpi) with SnapToCursor and draw an arrow and some text | The marks are the same size as on a fresh ⌘⇧2 capture | Not run: drawing needs drag, which click-only control refuses. Scale is right: the 144-dpi PNG opened at 2× (window sized for 400×250 pt). |
| 3 | Goes to: Clipboard → Done, then ⌘V in a chat box | The edited image pastes. The original file is unchanged. | Pass. The clipboard held an 800×500 PNG; the original's checksum was unchanged. Pasting with ⌘V was not tried. |
| 4 | Goes to: Folder → Done | `<name> edited.png` appears next to the original. The toggle showed that folder's name. | Pass. `Retina shot edited.png` (800×500) beside the original; the toggle read "edit-test-1". |
| 5 | Copy some text, open an image, press Esc | The editor closes, the original is unchanged, and ⌘V still pastes the text | Pass. The clipboard still held the copied text, the store copy was deleted, the original was unchanged. |
| 6 | Open a JPEG photo, Folder → Done | It opens; `<name> edited.png` is saved next to it | Pass. The JPEG opened upright (portrait) and saved as `upright edited.png`, 400×600. |
| 7 | ⌘⇧2 a screenshot, then menu → Edit Last Screenshot, Folder → Done | It opens with the earlier marks flattened in; the result goes to the save folder with the timestamped name | Pass. After ⌘⇧2 and Done, Edit Last Screenshot reopened that capture; the toggle read "Downloads". The "no screenshot yet" case was not run. |
| 8 | Menu → Edit Last Screenshot right after the app starts | Notification "No screenshot to edit" | Not run as written (it needs a fresh launch). A broken file opened no editor and left nothing in the store; macOS then asked to allow notifications (the owner allowed), so the notification text itself was not seen. |
| 9 | With the editor open, Open With on another image | The first edit finishes (copied or saved), then the second image opens | Pass. The first image was saved (`second edited.png`), then the second opened in a new editor. |
| 10 | Quit SnapToCursor, then Open With on an image | The app starts and the editor opens on the image | Pass. Opening `Retina shot.png` with the app not running launched it and opened the editor. |

## Found while testing

- A JPEG carrying two EXIF blocks (one tagged Orientation 6, a later one without orientation) opened
  sideways: the app reads the last block, macOS the first. Real cameras write one block. Minor.
- Edited copies are saved at 72 dpi; ⌘⇧2 captures are saved the same way today. Minor.
- Full-screen computer-use clicks changed the clipboard on their own (a click on the Goes to toggle,
  which never touches the clipboard, emptied it). Clipboard checks were therefore made only after
  background clicks (rows 3 and 5), where the clipboard behaved as expected.
