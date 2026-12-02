# File button — design

## Intent

Let the owner send things the camera can't take: a screenshot, a saved photo or video, or a
downloaded file they want an agent to check. A web page can't capture the phone's screen (no
`getDisplayMedia` on iOS or Android, installed or not), so the owner takes the screenshot
themselves and picks it, along with any other file, from a third button on the phone page.

## Goals

- A third round button, **File**, next to Photo and Video. It opens the OS picker. On iOS
  that's Photo Library / Take Photo or Video / Choose File, so screenshots and Files-app
  downloads are both one pick away.
- The Mac accepts any file type from the owner, keeps its name and extension, and delivers it
  by the current "Goes to" mode.
- Paste at cursor for a non-photo, non-video file: the clipboard gets the file (file URL) and
  its absolute path (plain text), the same way videos are pasted today. The target app takes
  what it supports: Cursor takes the file if it can, otherwise it pastes the path.

## Non-goals

- **Android share-sheet entry (Web Share Target).** It needs Chrome to install the page as an
  app, which requires HTTPS. The phone reaches the Mac over `http://<name>.local:47800`, so it
  can't work until the Mac serves HTTPS with a certificate the phone trusts. That's a project
  of its own, queued under "Android support" in `docs/phase-2-rulings-and-backlog.md`.
- Agents asking for a file (a `request_file` MCP tool). Requests stay photo/video.
- iOS Shortcut / Back Tap automation.

## Anti-goals

- Photo and Video must keep opening the camera in one tap, exactly as today.
- A file's name must never decide where it is saved or let it escape the capture folder.

## Approaches considered

1. **A: third round File button.** Chosen by the owner: equal weight, one tap, and the
   name doesn't promise a screenshot the page can't take.
2. B: a text link under the two shutters. Kept the shutters big but hid the feature.
3. Screenshot-only button. Rejected: it's the same picker, but a narrower promise and a
   confusing name.

## Design

### Phone (`apps/phone`)

- `Shutter` gains a `file` kind: a ghost-style button (haze fill, paperclip icon), caption
  "File", with an `<input type="file">` that has no `accept` and no `capture`.
- The three buttons fit across the bottom bar. The button size shrinks from 82 px only as far
  as needed on a 375 px-wide screen.
- Idle copy: "Send a photo, video or file to your Mac. When an agent asks for one, it shows up
  here."
- While an agent's request is open, File stays usable as a free send, the way the other
  button works during a request of the other kind. It never answers a request, because
  requests are photo or video only.
- File sends only free captures (`POST /api/captures`). As today, the Mac picks the kind from
  the MIME type, not from the button: a screenshot picked through File is a PNG, so it is a
  photo and pastes as an image. Only other types become `file`.
- The phone tracks which button started a send (today it guesses from the file's type), so
  the right button shows the progress ring and Cancel.
- Sending, cancel, retry, preview: same flow as now. The preview for a non-media file is a
  generic file tile with the file name.

### Mac (`apps/desktop/src-tauri`)

- `CaptureKind::File` (serialized `"file"`). `POST /api/captures` classifies uploads as
  photo or video when the MIME type is on today's allow-list, and as file otherwise. Nothing
  is refused for its type any more. The size limit stays at `MAX_UPLOAD_BYTES`.
- Saved name for files: the original file name, sanitized (path separators, leading dots and
  control characters stripped, length capped). Fallback `file.bin`. The saved path is still
  built by the store under the capture folder.
- Delivery:
  - **Paste:** file URL + absolute path string on the clipboard, then the usual paste
    keystroke.
  - **Folder** (the save folder, `~/Downloads` by default): copied under its sanitized
    name, as photos and videos are.
- `get_latest_capture` / `wait_for_capture` may return `kind: "file"`. Agents get the path and
  MIME type, the same as for video.
- macOS notification and status text say "file".

## Left to the builder

- The exact sanitizing rules and name-collision suffixing (follow what the store does today).
- The generic file preview tile's look, in the existing style.
- Whether the settings app's history list needs a file icon.

## Testing

- Phone unit tests: File button renders, has no `accept` or `capture`, and its upload uses
  kind "file".
- Rust tests: arbitrary MIME is accepted as File, name sanitization, paste writes both pasteboard
  types for File.
- Manual on iPhone: send a screenshot from Photo Library and a PDF from Files with Goes to set
  to Paste, and check what Cursor does with each.
