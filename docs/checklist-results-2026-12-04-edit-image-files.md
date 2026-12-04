# Checklist: edit any image in the screenshot editor (2026-12-04)

Run this on the release build (`scripts/build-mac.sh`), installed in /Applications. Mark each line
pass or fail, with a note on anything off.

| # | Step | Expected | Result |
|---|------|----------|--------|
| 1 | Right-click a PNG in Finder → Open With | SnapToCursor is listed. Double-clicking the PNG still opens Preview. | |
| 2 | Open a macOS screenshot (⌘⇧4, 144 dpi) with SnapToCursor and draw an arrow and some text | The marks are the same size as on a fresh ⌘⇧2 capture | |
| 3 | Goes to: Clipboard → Done, then ⌘V in a chat box | The edited image pastes. The original file is unchanged. | |
| 4 | Goes to: Folder → Done | `<name> edited.png` appears next to the original. The toggle showed that folder's name. | |
| 5 | Copy some text, open an image, press Esc | The editor closes, the original is unchanged, and ⌘V still pastes the text | |
| 6 | Open a JPEG photo, Folder → Done | It opens; `<name> edited.png` is saved next to it | |
| 7 | ⌘⇧2 a screenshot, then menu → Edit Last Screenshot, Folder → Done | It opens with the earlier marks flattened in; the result goes to the save folder with the timestamped name | |
| 8 | Menu → Edit Last Screenshot right after the app starts | Notification "No screenshot to edit" | |
| 9 | With the editor open, Open With on another image | The first edit finishes (copied or saved), then the second image opens | |
| 10 | Quit SnapToCursor, then Open With on an image | The app starts and the editor opens on the image | |
