# SnapToCursor phase 2: owner-initiated captures (design)

Status: written by Claude on 2026-12-01 while the owner was away. The owner approved this approach in chat ("start phase 2 design after merge and also implement it with the method you suggest") and asked for no questions until they're back. Every call marked **(Claude's call)** can be corrected; none of them is hard to change later.

## Intent

Phase 1 only lets the owner send a capture when an agent asks. When the owner tried it, they expected to be able to send whenever they want. The phone page sat idle with "No requests right now", and the original vision (spec goal 5, roadmap v1.1) promises exactly this:

- the owner takes a photo or video at any time;
- it lands where they're working: pasted at the cursor, in Downloads, or in a folder they chose;
- an agent can pick it up afterwards ("look at what I just sent").

The proof use case still comes first. Free captures are the fast path for "here, look at this" without waiting for the agent to ask.

## Goals

1. The phone page always shows **Take photo** and **Record video**, below any pending agent requests. One tap sends, like phase 1: the upload starts when the camera returns, with Cancel and Try again.
2. **Delivery mode**, set from the phone or the Settings window, applies to free captures only:
   - **Paste at cursor** (default) puts the capture on the clipboard and pastes it into the frontmost app.
   - **Downloads** copies the file to `~/Downloads`.
   - **Custom folder** copies the file to a folder chosen in the Settings window. The phone shows the folder's name, or "not set".
3. After a send, the phone says what happened. The exact copy is under Phone page below.
4. A new MCP tool lets an agent read the most recent free capture.
5. The Settings window gets a **Permissions** section. It shows Accessibility (needed to paste) and Notifications (needed for agent requests), each with its status and an **Open System Settings** button. A blocked permission shows a warning at the top of Settings. This was the owner's request on 2026-12-01.
6. The pairing token is masked in Settings: the URL shows `?t=••••••`. A **Copy link** button copies the full URL, and a **Show** toggle reveals it. The QR code stays as it is. The owner asked for this after a screenshot and a photo leaked the token.
7. A link from an old pairing gets a clear message on the phone: "This link is from an old pairing. Scan the new QR code in SnapToCursor's Settings." A 401 for a page that has a `t=` token in its URL, or a stored one, shows this message instead of the generic one.

## Non-goals

- Changing how agent requests work. A free capture never answers a pending request; the request cards do that.
- An editable per-app keystroke table in the UI. A default table ships in code, plus an optional override file. Editing it in the UI comes later. **(Claude's call)**
- A Dock app or windowed main app. The owner said it's undecided. Later.
- Real app icons. They come after phase 2, as design proposals.
- Video quality. 360×480 frames are iOS's limit for `<input capture>` video. The design documents the limit and doesn't work around it.
- Windows. The delivery code sits behind a trait so Windows can implement it later.

## Anti-goals

- **A capture that silently goes nowhere.** Every send ends in a visible result on the phone, and on the Mac when it's a paste. If the paste can't happen, the capture is still on the clipboard and saved in the captures folder, and the phone says so.
- **Pasting into the wrong place without saying where.** The phone always names the app it pasted into.
- **Stealing focus or pasting into SnapToCursor itself.** If the frontmost app is SnapToCursor, or no app is frontmost, the capture is copied but not pasted.

## Constraints

Everything from phase 1's spec and Global Constraints still holds:
- same stack
- same LAN-only plain-HTTP token model
- macOS first, Apple silicon
- neutral wording ("the agent")
- every command bounded
- the token is never logged

In addition:
- Paste needs the macOS **Accessibility** permission (to send a keystroke). Without it the app must still work: copy only, and explain why.
- Release and debug builds use separate data folders (`SnapToCursor` and `SnapToCursor-dev`, from phase 1's fix wave). The delivery settings live in that folder.
- The e2e tests must never paste into the owner's apps or write into their real Downloads folder. They use a custom folder inside the test data folder, and the debug build exposes no real-keystroke path to tests (see Testing).

## Approaches

1. **The Mac delivers (chosen).** The phone uploads to a new endpoint. The Mac saves the capture, then applies the delivery mode: clipboard plus keystroke, or a file copy. This is the only way to reach "where the cursor is". A web page can't paste into another app, and phase 1's spec already rejected the static-page-only design for that reason.
2. **The phone shares through the iOS share sheet or AirDrop.** Rejected. It adds taps, can't paste at the cursor, and AirDrop drops files into Downloads with a system prompt.
3. **Universal Clipboard** (copy on the phone, paste on the Mac). Rejected. It only works when Handoff is on with the same Apple ID, gives no paste at the cursor, and gives no feedback.

## How it works

### Phone ↔ Mac API (token-protected like every `/api` route)

- `POST /api/captures`: multipart upload of one file, field `file`. It reuses the phase 1 streaming store, size cap and `.part` cleanup. The capture kind comes from the MIME type (`image/*` or `video/*`). Anything else gets 415.
  - The response is JSON: `{ "id", "kind", "delivery": { "mode", "result", "app"?, "folder"? } }`.
  - `result` is one of `pasted`, `copied`, `saved`, `failed`. `failed` carries a `message`.
- `GET /api/delivery` returns `{ "mode", "folder_name": string|null }`.
- `PUT /api/delivery` takes `{ "mode": "paste"|"downloads"|"folder" }` and returns the same shape.
  - Choosing `folder` with no folder set is allowed. The next capture then saves to the captures folder only, with `result: "failed"` and the message "No custom folder set. Choose one in SnapToCursor's Settings."
  - Folders are picked only on the Mac. The phone never sends a path.
- The existing `/api/events` SSE also sends a `delivery` event when the mode or folder changes. The phone and the Settings window stay in sync.

### Mac: what happens to a free capture

1. Save it into the captures folder exactly like an agent capture, with its sidecar JSON. The sidecar gets `"origin": "owner"`.
2. Record it as the latest free capture: id, kind, path, time. This is in memory, plus a field in the sidecar.
3. Deliver according to the mode:
   - **Paste at cursor**
     1. Find the frontmost app with `NSWorkspace.frontmostApplication`.
     2. If it's SnapToCursor or nothing: copy only (`result: copied`).
     3. Write the clipboard, using `NSPasteboard` through objc2 **(Claude's call: objc2 is already in the crate, and arboard can't write file URLs)**:
        - For a **photo**, write the agent-ready JPEG (`to_agent_jpeg`, the same 1568 px version agents get) as image data (`public.jpeg`, plus `public.tiff` for apps that want it), and the file URL of the saved JPEG as a second representation. **(Claude's call: chat apps and terminals accept image data; the 1568 px size keeps pastes fast and matches what the agent sees.)**
        - For a **video**, write the file URL of the saved original, as the spec says.
     4. If the screen is locked (`CGSessionCopyCurrentDictionary`: `CGSSessionScreenIsLocked` true, or `kCGSessionOnConsoleKey` false): copy only (`result: copied`, `reason: locked`). A keystroke would go nowhere.
        Otherwise, if Accessibility is trusted (`AXIsProcessTrusted()`), send the paste keystroke to the frontmost app with `CGEvent` (`result: pasted`, `app: <localized name>`).
        - The keystroke comes from a default table keyed by bundle id: terminals get **Ctrl+V**, because Claude Code's CLI pastes images with Ctrl+V. That covers Apple Terminal, iTerm2, Ghostty, Warp, kitty, WezTerm, Alacritty and Hyper. Everything else gets **⌘V**.
        - An optional `paste-keys.json` in the data folder maps a bundle id to `"cmd"` or `"ctrl"` and overrides the table.
     5. If it isn't trusted: copy only (`result: copied`). Settings shows the Accessibility warning.
     6. Don't restore the previous clipboard contents. **(Claude's call: restoring races with the target app reading the clipboard, and users expect the pasted item to stay on the clipboard.)**
   - **Downloads / Custom folder:** copy the original file to the target as `SnapToCursor YYYY-MM-DD at HH.MM.SS.<ext>`, in local time. A name clash gets ` (2)`, ` (3)` and so on (`result: saved`, `folder: <display name>`). Copy errors give `result: failed` with the OS message.
4. A delivery failure never deletes the capture. It stays in the captures folder.

### Delivery settings

- They live in `delivery.json` in the data folder: `{ "mode": "paste", "folder": null | "/abs/path" }`.
- The default mode is `paste`. **(Claude's call: it's the product's name and the owner's original ask.)**
- The Settings window has a **Captures you send** section:
  - three radio options;
  - a **Choose folder…** button (Tauri dialog plugin), which shows the folder's name;
  - **Open captures folder**, moved here.
- New Tauri commands:
  - `get_delivery() -> Delivery`
  - `set_delivery_mode(mode)`
  - `choose_delivery_folder() -> Option<String>`
  - `get_permissions() -> { accessibility: "granted"|"denied", notifications: "granted"|"denied"|"not_determined" }`
  - `open_permission_settings(which: "accessibility"|"notifications")`
  - As built: `get_delivery` and `get_permissions` were folded into the existing `get_status` (fields `delivery` and `permissions`), and `accessibility` is a bool.
- The System Settings deep links are:
  - `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`
  - `x-apple.systempreferences:com.apple.Notifications-Settings.extension`
- For accessibility, the app also calls `AXIsProcessTrustedWithOptions` with the prompt option the first time paste mode is used, so macOS shows its own prompt. **(Claude's call)**

### MCP tool: `get_latest_capture`

- **Description:** "Get the most recent photo or video the person sent from their phone on their own (not one you requested). Use it when they say they just sent or showed you something."
- **Argument:** `max_age_minutes`, an optional integer from 1 to 1440, default 15.
- **Result:** the same rendering as an agent capture. A photo gives the image block plus "Photo saved at …". A video gives the frames plus "Video saved at … (N s)". If nothing is newer than `max_age_minutes`, it returns the text "No photo or video from the phone in the last N minutes." This is not an error.
- It doesn't consume the capture. Calling it twice returns the same one. **(Claude's call: simple and predictable; agents may re-read.)**

### Phone page

```
┌──────────────────────────────┐
│ SnapToCursor        ● Connected
│ [pending request cards…]     │
│ ── Send to your Mac ──────── │
│ [ Take photo ] [ Record video ]
│ Goes to: Paste at cursor ▾   │
└──────────────────────────────┘
```

- The section title is **"Send to your Mac"**. Its two buttons reuse the RequestCard capture flow: native camera, auto-upload, Cancel and Try again.
- A **Goes to** picker lists *Paste at cursor*, *Downloads* and *Custom folder (name or "not set")*. Changing it calls `PUT /api/delivery`.
- Results:

  | Result | Copy |
  |---|---|
  | `pasted` | "Pasted into {app}" |
  | `copied`, not trusted | "Copied on your Mac. Press ⌘V to paste. To paste automatically, allow Accessibility in SnapToCursor's Settings." |
  | `copied`, no target app | "Copied on your Mac. Press ⌘V to paste." |
  | `copied`, Mac locked | "Copied on your Mac. Unlock it and press ⌘V to paste." |
  | `saved` | "Saved to {folder}" |
  | `failed` | the message, plus "It's also in SnapToCursor's captures folder." when `kind` is `os` (or absent); a `config` message stands alone |

  The confirmation lingers 4 s, as in phase 1.
- The section is disabled, greyed out, while the page is unpaired or reconnecting.

### Platform seam

A `Delivery` trait (`deliver(capture, mode) -> DeliveryResult`) and a `Permissions` trait sit behind a macOS module. The router and tests use a fake. That is the Windows seam the phase 1 spec asked for.

## Testing

- **Rust unit and integration tests**, on ephemeral ports, with fake `Delivery` and `Permissions`:
  - the endpoint and every result shape;
  - the MIME checks (415);
  - saving with a timestamped name and resolving clashes;
  - the `delivery.json` round trip and its default;
  - the SSE `delivery` event;
  - `get_latest_capture` returning the newest, ignoring agent captures, honouring the age limit, and the "none" text;
  - choosing `folder` with no folder set gives `failed`.
- **The macOS delivery module:**
  - an `#[ignore]`d test that writes the clipboard and reads it back, run once by the controller;
  - the keystroke table as a pure function with unit tests.
- **vitest:**
  - the free buttons are always present;
  - one tap uploads to `/api/captures`;
  - every result shows its copy;
  - the picker sends PUT and reflects SSE;
  - the section is disabled when unpaired;
  - the old-pairing message;
  - the token masking and the Copy link and Show controls in Settings.
- **The iPhone e2e**, with new scenarios:
  - free photo with mode Custom folder, pointed at a temporary folder inside `SnapToCursor-dev` and set through a debug hook: the phone shows "Saved to …" and the file exists;
  - free photo with mode Paste: the debug build's Delivery has a debug-only "dry run" switch that copies but never sends a keystroke, so the test checks "Copied…" and the clipboard type (`osascript -e 'clipboard info'`);
  - `get_latest_capture` over MCP returns that photo;
  - the picker change on the phone shows up in `GET /api/delivery`.

  The real keystroke into the owner's apps is never exercised by e2e. It's a manual checklist item, which the owner runs in normal use.

## Left to the builder

- Internal names, module layout and how the latest-capture record is stored.
- The exact objc2 calls.
- How the phone reuses the RequestCard flow: extract a hook or a shared component.
- Visual styling of the new section, in the same Tailwind look as phase 1.

## Decisions after the builder check (all Claude's calls)

1. **Photo formats.**
   - Downloads and Custom folder copy the original upload as-is. A HEIC stays HEIC; macOS opens it.
   - For a photo, paste writes the agent-ready render (`to_agent_jpeg`, 1568 px) to the captures folder as `<capture-stem>.agent.jpg`. The clipboard gets that file's image data (`public.jpeg`, plus `public.tiff`) and its file URL.
   - `get_latest_capture` reports the original's path, as agent captures do.
2. **Video paste.**
   - The clipboard gets the file URL **and** the absolute path as plain text.
   - The keystroke for videos is **⌘V in every app**, terminals included. A terminal then pastes the path, which Claude Code can read.
   - Ctrl+V is used only for photos in terminals, where it pastes image data.
   - `pasted` means "the paste keystroke was sent to {app}". The Mac can't confirm what the app did with it, so the phone copy stays "Pasted into {app}".
3. **Accessibility and ad-hoc signing.**
   - The grant is tied to the code identity. Each rebuild of an ad-hoc signed build, and the separate `SnapToCursor-dev` binary, may need it granted again.
   - This is a documented limitation in the checklist and in a one-line hint under the Settings Accessibility row: "After updating SnapToCursor you may need to allow it again."
   - The app trusts `AXIsProcessTrusted()` and doesn't try to detect a post that silently failed.
4. **Free capture and pending requests.** The free buttons are always shown, and their uploads are independent of the request cards. A card upload and a free upload may run at the same time. Each has its own upload state and confirmation.
5. **Keeping delivery in sync.**
   - **Phone:** the SSE stream sends a `delivery` event right after connecting, next to the first `pending` snapshot, and on every change. A watch channel on the delivery settings drives it. `GET /api/delivery` is kept for an explicit refresh.
   - **Settings window:** it reads delivery and permissions through its existing 2 s status poll, as extra fields in `get_status`. No Tauri events are needed.
6. **Masking.**
   - Every pairing URL shown as text in Settings is masked as `?t=••••••`. **Show** reveals all of them.
   - **Copy link** copies `pairing_urls[0]` (the `.local` URL).
   - The QR code is unchanged.
7. **Old-pairing message.**
   - Shown only when the page presented a token (from the URL or storage) and got 401.
   - With no token at all, the page keeps the existing not-paired message.
