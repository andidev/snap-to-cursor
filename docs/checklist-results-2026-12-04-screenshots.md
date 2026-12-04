# Mac screenshots checklist results, 2026-12-04

Branch `claude/screenshot-annotations-478458`, release build 0.3.0 (`scripts/build-mac.sh`), MacBook Air (MacBookAir10,1), macOS 27.2.1, one built-in Retina display. Claude ran the items with synthetic key and mouse input and read the results from screen captures and the app's log; the owner handled permission prompts.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | Two displays, one left of or above the main one | not run | Needs a second display. |
| 2 | Retina and non-Retina | not run | Needs a non-Retina display. Retina only so far. |
| 3 | A full-screen app and a second Space | pass after fix | Picker and editor show on Preview's full-screen Space. The first run's first capture there had the picker's corner brackets in it; fixed in 5796419 (see #16). Three first captures on a fresh full-screen Space after the fix were clean. |
| 4 | Marks on a dark and on a red background | pass | Red, white, black and green marks read on both. Yellow and blue were not applied in this run. |
| 5 | ⌘V into Claude Code (terminal), Cursor, Slack, Mail and a browser chat box | pending | For the owner (Terminal, Cursor, a browser). Slack and Mail skipped, to avoid any chance of sending. |
| 6 | Folder mode with a custom folder, then with that folder deleted | partial | Downloads mode saved "SnapToCursor 2026-12-04 at 10.38.41.png" and left the clipboard alone. The custom folder and the deleted-folder fallback were not run here; the fallback is unit-tested. |
| 7 | Esc after copying something else | pass | Esc put the earlier clipboard back; after copying something new while the editor was open, Esc kept the new copy. |
| 8 | The first run without Screen Recording permission | not run | Needs the permission removed, the owner's call. |
| 9 | ⌘⇧2 while the editor is open | pass | Finished the open screenshot and showed a new picker. |
| 10 | `get_latest_capture` from an agent | pass | Returned the annotated capture. |
| 11 | Blur near the image's edge, and large text, on macOS 14 | not run | Needs macOS 14. |
| 12 | A display connected after the app started | not run | Needs a second display. |
| 13 | ⌘Q while the editor is open (capture gone, clipboard back) | pass | |
| 14 | Screen Recording "Open Settings" before the first ⌘⇧2 (app is listed) | not run | Needs the permission removed. |
| 15 | macOS 15 capture prompts | not run | Needs macOS 15. |
| 16 | Screenshot with Settings open: Settings shows in it; dev log has no "grab: no picker overlay listed yet" | pass after fix | Before: 1 of 7 grabs logged the fallback, and Settings was missing from that capture. ScreenCaptureKit sometimes listed the windows from before the picker was shown. The grab now asks again (up to 8 × 25 ms) until our app and a picker on every display are listed (5796419). After: 22 grabs with Settings open, no retry needed and no fallback logged. The race is rare, so this shows the fix does no harm more than that it works. |
