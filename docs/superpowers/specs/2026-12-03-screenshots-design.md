# Screenshots with annotations (Mac first): design

Date: 2026-12-03 · Branch: `claude/screenshot-annotations-478458` · Status: written, waiting for the owner's approval

## Why

SnapToCursor today gets photos, videos and files from the phone to the computer's cursor. The owner
also wants the computer's own screen: press a shortcut, pick what to capture, mark it up with an
arrow, a word or a blur, and have it ready to paste, in as few steps as possible. Screenshots go
both to AI agents (Claude Code, Cursor) and to people (Slack, email, tickets), about equally.

Mac first. Windows and Linux come later, so the code is split the same way the app already splits
delivery and platform code: what is the same everywhere is written once, and each OS implements
a few small pieces.

## Goals

- ⌘⇧2 anywhere opens a picker; one action takes a window, an area or a whole screen.
- An editor opens on the capture with arrows, text, blur and boxes, quick to use with the
  keyboard and mouse.
- Done puts the result on the clipboard or saves it to the save folder, by the screenshot's own
  setting.
- Esc leaves no trace.
- Agents using SnapToCursor's tools can get the finished screenshot as the latest capture.
- Windows, Linux and screen recording can be added later without rewriting the shared parts.

## Non-goals (v1)

- Windows and Linux capture (the editor is shared; only capture and the shortcut need porting).
- Screen recording (planned later; the capture engine and picker must not block it).
- Pasting into an app automatically. Screenshots never paste; the owner presses ⌘V.
- Numbered steps, crop, freehand pen, cloud links, a history browser.
- A "use ⌘⇧4" takeover of the macOS shortcut.
- A screenshot answering an agent's open photo or video request.

## Anti-goals (a failure even if it works)

- Slower than macOS's own ⌘⇧4: the picker must appear with no visible delay.
- A screenshot left behind after Esc: on the clipboard, in the save folder, or in the capture store.
- An arrow or text that disappears against the content under it.
- Anything that changes how phone captures behave.

## Constraints

- macOS 14 Sonoma or later for screenshots (ScreenCaptureKit `SCScreenshotManager`). The app has no
  declared minimum today and must keep running on older Macs: there the shortcut is not registered
  and Settings explains why.
- Screen Recording permission is new for the app (Accessibility is the only one today). Settings
  shows it in the Permissions group next to Accessibility; the first ⌘⇧2 without it explains and
  opens the right System Settings page instead of showing an empty picker.
- Windows are Tauri webview windows served from the settings app (`apps/settings`), routed by hash
  the way `index.html#pair` is today.
- The phone's delivery setting (`DeliveryConfig`) is not touched by screenshots.

## Approaches considered

1. **Freeze first, picker in a web overlay (picked).** On ⌘⇧2, grab every display and every
   window's outline at once, show a full-screen overlay per display, and crop the frozen image.
   The picker and editor are shared web code; each OS implements "grab displays", "list window
   outlines" and the global shortcut. Screen recording later reuses the picker and the Mac capture
   code.
2. **macOS `screencapture -i`, then our editor.** Least code, but its picker doesn't match the
   chosen behaviour (Space to switch to windows, no click-for-full-screen), and nothing carries to
   other OSes or to recording.
3. **Native AppKit overlay for the picker, web editor.** The smoothest picker, but Mac-only code
   rewritten per OS.

The owner picked 1, **with the picker built and tried on the owner's Mac before anything else.** If it
doesn't feel instant, switch to 3 at that point. To keep that switch cheap, the picker's rules
(hit-testing, click versus drag, what a desktop click means) live in Rust, and the web overlay
only draws.

## How it works

### 1. Shortcut

- ⌘⇧2 by default, registered as a global shortcut (Tauri's global-shortcut plugin, which also
  covers Windows and X11 later). Changeable in Settings. If the shortcut can't be registered
  (another app holds it), Settings says so and the menu-bar menu shows it as a problem, the way a
  taken port is shown today.
- A "Take Screenshot" item in the menu-bar menu does the same, showing the shortcut.
- ⌘⇧2 while an editor is open: the open editor finishes as if Done were pressed, then the new
  picker starts.

### 2. Picker

On ⌘⇧2:

1. Grab every display and the frontmost-first list of on-screen windows (frame, owner, title,
   level) at the same instant. This frozen state is what is cropped, so nothing that changes after
   the press appears in the capture.
2. Show a borderless full-screen overlay above everything on each display, created hidden ahead of
   time so showing it is immediate. It shows the frozen image (dimmed slightly) or, if passing the
   image to the webview turns out slow, is transparent over the live screen (the spike decides).
3. Behaviour (picker option A):
   - **Hover** highlights the window under the mouse. **Click** takes that window.
   - **Drag** draws an area with its size shown. Releasing takes the area.
   - **Click on the empty desktop, or Enter**, takes the whole display the mouse is on.
   - **Esc** cancels: nothing is captured, the clipboard is untouched.
4. SnapToCursor's own windows and the overlay itself are never offered as windows.
5. A window is cropped from the frozen display image by its frame, so overlapping windows in front of
   it appear as they were. (A later version may capture a single window on its own; not v1.)

Multi-display: one overlay per display, the same frozen instant. An area can't cross displays.

### 3. After the pick

- The capture is written as a PNG at full resolution into the app's capture store, with
  `origin: Owner` and a new kind `Screenshot`, which sits next to Photo, Video and File.
- If the screenshot setting is **Clipboard**, the clipboard's current contents are kept in memory
  first, then the raw screenshot is put on the clipboard straight away, so ⌘V works before
  annotating.
- **What goes on the clipboard (my call):** the image as PNG plus TIFF, and no file URL or path.
  PNG keeps on-screen text sharp, TIFF is what older Mac apps read, and a file URL would point at a
  store file that Esc and cleanup delete. This needs a PNG writer next to the phone's
  `write_clipboard`, which writes JPEG + TIFF + a file URL. The checklist confirms ⌘V in
  Claude Code (terminal), Cursor, Slack, Mail and a browser chat box.
- **Saving the clipboard (my call):** every type the clipboard holds that can be read is copied
  back, accepting that data an app only produces on paste is lost.
- The editor window opens on the display the capture came from.

### 4. Editor

Layout: the screenshot fills a window sized to fit that display, with a floating bar at the bottom
(layout A from the mockups): **Arrow · Text · Blur** tools, the **📋 Clipboard | 📁 Downloads**
toggle (the folder's name when a custom folder is set), and **Done ↵**. The bar can be dragged if
it covers something.

Marks:

- **Arrow (default tool).** Drag draws an arrow. Red by default, with a white outline so it stays
  visible on any background.
- **Box.** Hold ⇧ while dragging to draw a rectangle outline in the same style.
- **Text.** Double-click anywhere adds text: bold, red with a white outline. Enter ends editing,
  and a double-click on it edits again.
- **Blur.** Pick Blur, then drag a box. The pixels under it are blurred (strong enough that text
  can't be read).

Selecting:

- Click a mark to select it. Drag a selected mark to move it, and drag an arrow's ends or a box's
  corners to change it.
- The small dark menu opens right after a mark is drawn and whenever one is selected:
  - colour swatches (red, blue, green, black, white)
  - for arrows: flip direction (⇄) and arrowheads on both ends (↔)
  - delete
- **Backspace / Delete** removes the selected mark. **⌘Z / ⇧⌘Z** undo and redo.
- The last colour picked becomes the default for the next mark.

Keys: **Enter** = Done (unless editing text), **Esc** = discard (while editing text, Esc first
ends the text edit).

### 5. Finishing

- **Done / Enter.** The marks are flattened onto the image (PNG). Then:
  - **Clipboard:** the clipboard is replaced with the annotated image. The text under the toggle
    reads "Copied. Press ⌘V where you want it."
  - **Folder:** saved as `SnapToCursor <date> at <time>.png` into the save folder (Downloads unless
    a custom folder is set, the same folder phone captures use), never overwriting. The clipboard is
    not touched; if it was set in step 3 it goes back to what it held before. A notification names the
    file and folder.
  - The store record points at the annotated image and becomes the **latest capture**
    (`state.latest`), so an agent gets it with `get_latest_capture`, the way it gets a photo the
    owner sent on their own. A screenshot **never answers an open agent request** (the owner's
    decision; answering requests is a possible follow-up). `get_latest_capture`'s description
    changes from "from their phone" to cover screenshots, and its result says it was a screenshot.
- **Esc.** The editor closes, the capture is deleted from the store, and the clipboard goes back to
  what it held before ⌘⇧2. Nothing is saved anywhere.
- **Restoring the clipboard only when it still holds our screenshot (my call).** Both Esc and Done in
  folder mode check the pasteboard's change count first. If the owner has copied something else since,
  that is left alone: "no trace" means no trace of the screenshot, not undoing the owner's own copy.
- **Clicking away** does nothing. The editor stays open until Done, Esc, or the next ⌘⇧2.
- **Closing the window** (red button or ⌘W) counts as Esc.

### 6. Settings

A new **Screenshots** group in Settings:
- the shortcut (shows ⌘⇧2, can record another)
- "Goes to": Clipboard | folder (the same toggle as in the editor, which changes this setting)
- on macOS 13 and older, one line saying screenshots need macOS 14

The Permissions group gains a **Screen Recording** row like the Accessibility row.

The screenshot setting is stored with the app's other settings but separately from
`DeliveryConfig`, so phone captures keep their own Goes to.

## Code organisation

Rust (`apps/desktop/src-tauri/src/screenshot/`):

- `mod.rs`: platform-neutral.
  - the session state machine: idle → picking → editing → done/discarded
  - clipboard snapshot and restore
  - the picker's rules: hit-testing window frames, click versus drag threshold, desktop click =
    whole display
  - writing to the store, finishing to clipboard/folder through the existing delivery helpers
    (`copy_to_folder`, the clipboard writer), the screenshot settings
  - all unit-tested
- `trait ScreenGrabber` in `mod.rs`: grab all displays (image, frame, scale), list window frames,
  check/request permission. `macos.rs` implements it with ScreenCaptureKit and CGWindowList info.
  `windows.rs`/`linux.rs` come later. Recording later adds a stream method to the same trait.
- The shortcut through the cross-platform plugin. A per-OS file only where the plugin falls
  short (Wayland, later).
- The clipboard: macOS's existing image writer in `delivery/macos.rs` is reused. A "read the
  current clipboard, put it back" helper is added next to it.

Web (`apps/settings`, new hash routes, no new app):

- `#picker`: the overlay. It only draws what Rust tells it: the frozen image or nothing, the
  highlighted window, the drag rectangle. It sends mouse and key events back.
- `#editor`: the annotation editor. The marks are data (a list of arrows, boxes, texts, blurs
  with colours and positions), drawn on a canvas, and flattened on Done. That data model and
  its drawing are plain TypeScript with unit tests, so every OS shares them.

## Build order

1. **Picker spike, to be judged on the owner's Mac.** ⌘⇧2 → frozen grab → overlay → hover/drag/click
   → the cropped PNG saved to the store and copied to the clipboard. No editor. Measure the time from
   the key press to the overlay showing, and from release to the clipboard. The owner tries it. If
   it isn't instant, switch the overlay to native (approach 3) before going on.
2. Editor: arrows, box, text, blur, selection, menu, undo, the toggle, Done/Esc.
3. Finishing: clipboard restore, folder save, store record and latest capture, MCP wording, notification.
4. Settings: the Screenshots group, Screen Recording permission, shortcut change, macOS < 14
   handling. Menu-bar item.
5. Docs: README, CHANGELOG, site. A checklist run on the owner's Mac: multiple displays, Retina and
   non-Retina, full-screen apps, Spaces, a dark and a red background.

## Left to the builder

- Click versus drag threshold, colour values, line widths, blur radius, text size (scaled to the
  capture's resolution).
- How the frozen image reaches the webview (custom protocol, raw pixels, or a transparent overlay),
  decided by the spike's timings.
- Whether a JPEG copy for agents (like `agent_jpeg` for phone photos) is made for screenshots.
- Exact Settings wording, within the app's existing style.
