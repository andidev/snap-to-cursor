# File Button Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A third phone button, File, that sends any file (screenshots, saved photos, downloads) to the Mac. The Mac saves non-media as a new `file` kind and pastes it as file URL plus path text.

**Architecture:** The Mac's free-capture route stops refusing non-media. Allow-listed images and videos stay `photo`/`video`, and everything else becomes `CaptureKind::File`, saved under a sanitized copy of its own name. Delivery treats `File` like `Video` (file URL + path on the clipboard, ⌘V), and Folder mode keeps the file's name. The phone adds a third `Shutter` kind whose input has no `accept`/`capture`. It tracks which button started a send instead of guessing from the file type.

**Tech Stack:** Rust (Tauri 2, axum, objc2 NSPasteboard, rmcp), React 19 + Tailwind 4 + Vitest.

**Spec:** `docs/superpowers/specs/2026-12-02-file-button-design.md`

## Global Constraints

- Every cargo command runs as `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"; perl -e 'alarm 900; exec @ARGV' cargo …` with `--manifest-path apps/desktop/src-tauri/Cargo.toml`.
- pnpm runs as `perl -e 'alarm 300; exec @ARGV' npx -y pnpm@10.29.3 …`.
- Never launch the release app. Never edit shell profiles.
- Photo and Video keep opening the camera (`capture="environment"`, same `accept`), one tap, unchanged.
- The kind of a free send is decided by the Mac from the MIME type, never by the button.
- A file's name never decides where it is saved: the store builds the path inside its own folder, and names are sanitized first.
- Upload limit stays `MAX_UPLOAD_BYTES` (1 GiB).
- Agent requests stay photo/video only: File never answers a request.
- Copy, exactly: caption `File`; accessible name `Choose file`; idle text `Send a photo, video or file to your Mac. When an agent asks for one, it shows up here.`; MCP text `File saved at {path} ({mime}, {bytes} bytes)`.

## Review Focus

1. A screenshot (image/png) picked through File while a photo request is open: it must be a free send, not answer the request. Pinned in Task 5 (`File never answers an open request`).
2. Hostile or odd names (`../../.zshrc`, `a/b\c.pdf`, `:`, control characters, empty, only dots): sanitized, saved inside the captures folder. Pinned in Task 1 (`sanitize_file_name_cases`) and Task 2 (`free_file_name_cannot_escape`).
3. Sending the same `report.pdf` twice in Folder mode: the second is `report (2).pdf`, never an overwrite. Pinned in Task 3 (`copy_as_resolves_name_clash`).
4. A file with no extension and no MIME type (`application/octet-stream`): accepted as `file`, and the saved name still ends in the sanitized name. Pinned in Task 2 (`free_unknown_type_is_file`).
5. A 300-character name with multi-byte characters is capped without splitting a character, and the extension survives. Pinned in Task 1 (`sanitize_caps_length_keeps_extension`).

---

### Task 1: `File` kind and safe names in the store

**Files:**
- Modify: `apps/desktop/src-tauri/src/store.rs` (enum at 13–27, `CaptureRecord` 39–51, `save_stream` 164–215, tests)
- Modify: every `CaptureRecord { … }` literal (11 across `src/` and `tests/`) to add `name: None`

**Interfaces:**
- Produces: `CaptureKind::File` (serde `"file"`, `as_str` `"file"`); `pub fn sanitize_file_name(name: &str) -> String`; `CaptureRecord.name: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`), `Some(sanitized)` for `File` only.

- [ ] **Step 1: Write failing tests in `store.rs`'s test module**

```rust
#[test]
fn sanitize_file_name_cases() {
    assert_eq!(sanitize_file_name("report.pdf"), "report.pdf");
    assert_eq!(sanitize_file_name("../../.zshrc"), "zshrc");
    assert_eq!(sanitize_file_name("a/b\\c.pdf"), "c.pdf");
    assert_eq!(sanitize_file_name("x:y\u{7}.txt"), "x-y.txt");
    assert_eq!(sanitize_file_name(""), "file.bin");
    assert_eq!(sanitize_file_name("..."), "file.bin");
}

#[test]
fn sanitize_caps_length_keeps_extension() {
    let long = format!("{}.pdf", "é".repeat(300));
    let s = sanitize_file_name(&long);
    assert!(s.chars().count() <= 100, "{}", s.chars().count());
    assert!(s.ends_with(".pdf"));
}

#[tokio::test]
async fn file_kind_keeps_its_name() {
    // meta() with kind File, origin Owner, mime "application/pdf", original_name "Q3 report.pdf"
    // saved name: "<ts>_file_<6 chars>_Q3 report.pdf"; record.name == Some("Q3 report.pdf")
}
```

- [ ] **Step 2: Run, expect compile failure**

Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib store::`
Expected: FAIL, `sanitize_file_name` / `CaptureKind::File` not found.

- [ ] **Step 3: Implement**

`sanitize_file_name` steps, in order: keep the text after the last `/` or `\`; drop control characters; replace `:` with `-`; trim whitespace and leading dots; empty → `file.bin`; cap at 100 chars, cutting the stem on a char boundary and keeping the extension (the text after the last `.`, if ≤ 10 chars). In `save_stream`, a `File` is named `format!("{ts}_file_{rand}_{sanitized}")` with no extra extension, and `record.name = Some(sanitized)`. Photo and video naming is unchanged. Add `CaptureKind::File` arms where the compiler demands them, using the minimal value: `mime_matches` → `false`; the MCP request notice → `"An agent is asking for a file"`; `paste_key` → see Task 3, use `PasteKey::Cmd` here.

- [ ] **Step 4: Run all Rust tests**

Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`
Expected: PASS (`record_without_origin_is_agent` still passes; old records have no `name`).

- [ ] **Step 5: Commit** `feat(mac): a file capture kind with sanitized names`

---

### Task 2: The free-capture route accepts any file

**Files:**
- Modify: `apps/desktop/src-tauri/src/phone_server.rs:695-725` (`free_capture` classification and doc comment)
- Test: `apps/desktop/src-tauri/tests/phone_captures.rs` (replace `free_capture_rejects_non_media` and `owner_capture_unknown_image_mime_rejected`)

**Interfaces:**
- Consumes: Task 1's `CaptureKind::File`, `CaptureRecord.name`.
- Produces: `POST /api/captures` returns `{"id","kind":"file","delivery"}` for non-media. It never returns 415.

- [ ] **Step 1: Write failing tests**

```rust
#[tokio::test]
async fn free_text_file_is_file() {
    // send(&e, "text/plain", "notes.txt") -> 200, body["kind"] == "file",
    // latest.kind == CaptureKind::File, latest.name == Some("notes.txt"),
    // latest.path file name ends with "_notes.txt", bytes are the sent bytes
}
#[tokio::test]
async fn free_svg_is_file_not_photo() { /* "image/svg+xml", "drawing.svg" -> kind "file" */ }
#[tokio::test]
async fn free_unknown_type_is_file() { /* "application/octet-stream", "README" -> kind "file", name "README" */ }
#[tokio::test]
async fn free_file_name_cannot_escape() {
    // "application/pdf", "../../evil.pdf" -> 200; latest.path.parent() == e.captures; name "evil.pdf"
}
```

Keep `owner_capture_extension_from_mime` as is: a JPEG named `Installer.pkg` is still a photo saved as `.jpg`.

- [ ] **Step 2: Run, expect FAIL** (415s)

Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test phone_captures`

- [ ] **Step 3: Implement** the classification in `free_capture`'s closure: `image/*` with `owner_extension(&mime).is_some()` → `Photo`; `video/*` with `Some` → `Video`; otherwise `File`. Remove the 415 branch. Update the doc comment to "a photo, video or file".

- [ ] **Step 4: Run the full Rust suite; expect PASS**

- [ ] **Step 5: Commit** `feat(mac): free sends accept any file`

---

### Task 3: Deliver files: name-keeping Folder copies, file paste

**Files:**
- Modify: `apps/desktop/src-tauri/src/delivery/mod.rs` (`PasteInput` 291–295, `copy_to_folder` 256–290, `deliver` 367–392, tests)
- Modify: `apps/desktop/src-tauri/src/delivery/macos.rs:195-231` (`write_clipboard`)
- Modify: `apps/desktop/src-tauri/src/delivery/paste_keys.rs:28-44`
- Modify: `apps/desktop/src-tauri/src/phone_server.rs` (`free_capture` builds `PasteInput`)

**Interfaces:**
- Consumes: `CaptureRecord.name`.
- Produces: `PasteInput.file_name: Option<String>`; `pub fn copy_to_folder_as(src: &Path, dir: &Path, name: &str) -> io::Result<PathBuf>`. `copy_to_folder` and it share one private `copy_unique(src, dir, base: &str)` that holds today's clash loop.

- [ ] **Step 1: Write failing tests**

```rust
// delivery/mod.rs
#[test]
fn copy_as_keeps_name() { /* copy_to_folder_as(src, dir, "report.pdf") -> dir/"report.pdf" */ }
#[test]
fn copy_as_resolves_name_clash() { /* twice -> "report.pdf", "report (2).pdf"; and "README" twice -> "README (2)" */ }
#[test]
fn folder_mode_file_keeps_its_name() {
    // deliver(cfg Folder, input{kind File, file_name Some("report.pdf")}, …) saves dir/"report.pdf"
}
// paste_keys.rs
#[test]
fn file_always_uses_cmd() { /* paste_key("com.apple.Terminal", CaptureKind::File, &overrides with Ctrl) == PasteKey::Cmd */ }
```

- [ ] **Step 2: Run, expect FAIL**

Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib delivery::`

- [ ] **Step 3: Implement**
  - `deliver` uses `copy_to_folder_as(…, name)` when `input.file_name` is `Some`, else `copy_to_folder`, on both the custom-folder path and the Downloads fallback.
  - `paste_key`: `if kind != CaptureKind::Photo { return PasteKey::Cmd; }`.
  - `write_clipboard`: `CaptureKind::Video | CaptureKind::File` share the branch (file URL + path string), with an error message that names the kind ("could not write the file to the clipboard").
  - `free_capture` sets `file_name: record.name.clone()`. Agent-capture call sites pass `None`.

- [ ] **Step 4: Run the full Rust suite; expect PASS**

- [ ] **Step 5: Commit** `feat(mac): paste and save files by name`

---

### Task 4: Agents can read a file capture

**Files:**
- Modify: `apps/desktop/src-tauri/src/mcp_server.rs:348-385` (`render_capture`)
- Test: `apps/desktop/src-tauri/tests/mcp_tools.rs`

**Interfaces:**
- Consumes: `CaptureKind::File`.
- Produces: `get_latest_capture`/`wait_for_capture` on a file returns one text block, `File saved at {path} ({mime}, {bytes} bytes)`, and no images.

- [ ] **Step 1: Write the failing test** `latest_file_capture_is_path_only`: send `text/plain` `notes.txt` via `/api/captures`, call `get_latest_capture`, and assert exactly one content block, text equal to `format!("File saved at {} (text/plain, {} bytes)", path, n)`.
- [ ] **Step 2: Run, expect FAIL** (`media.decode` error text or panic).
- [ ] **Step 3: Implement** a `File` arm that returns `(vec![], None)` without decoding. The text match becomes a match on `kind`.
- [ ] **Step 4: Run** `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test mcp_tools`, then the full suite; expect PASS.
- [ ] **Step 5: Commit** `feat(mcp): file captures come back as a path`

---

### Task 5: The phone's File button

**Files:**
- Modify: `apps/phone/src/Shutter.tsx` (kind, face, input attributes, size)
- Modify: `apps/phone/src/icons.tsx` (add `PaperclipIcon`)
- Modify: `apps/phone/src/App.tsx` (`kindOf` 33, `Preview` 35–51, `pick` 123–128, `busyKind` 132, idle copy, shutter row 299–301)
- Modify: `apps/phone/src/api.ts:65` (`FreeCaptureResponse.kind` adds `"file"`)
- Test: `apps/phone/test/App.test.tsx`

**Interfaces:**
- Produces: `ShutterKind = "photo" | "video" | "file"`.

- [ ] **Step 1: Write failing tests** in `App.test.tsx`. Add a helper `fileInput()` that finds the input inside the `Choose file` button:

```ts
it("File opens the picker, not the camera", () => {
  // button named "Choose file" exists, caption "File";
  // its input has no accept and no capture attribute;
  // Photo/Video inputs still have accept image/* / video/* and capture="environment"
});
it("a PDF from File goes to /api/captures and shows its name", async () => {
  // pick new File(["x"], "report.pdf", {type:"application/pdf"}) -> POST /api/captures;
  // preview shows the text "report.pdf"; the File button shows Cancel while sending; Photo and Video are dimmed
});
it("File never answers an open request", async () => {
  // with a photo request pending, pick an image/png through File -> POST /api/captures, not /api/requests/{id}/capture
});
it("says photo, video or file when idle", () => {
  // text "Send a photo, video or file to your Mac. When an agent asks for one, it shows up here."
});
```

- [ ] **Step 2: Run, expect FAIL**

Run: `perl -e 'alarm 300; exec @ARGV' npx -y pnpm@10.29.3 --filter @snaptocursor/phone test`

- [ ] **Step 3: Implement**
  - `Shutter` with `kind="file"`: face `bg-haze`, `PaperclipIcon`, aria-label `Choose file`, and an `<input type="file">` with no `accept` and no `capture`. Cancel uses an ink-colored `CloseIcon`. All three buttons go from 82 px to 72 px, and the row gap goes from `gap-14` to `gap-8`, so the row fits 375 px with the 20 px gutters.
  - `App`: keep the kind that was picked in state set by `pick`. `busyKind` reads it, not `kindOf(file)`. `pick` targets a request only when `kind !== "file"` and the kind matches the open request. Caption for `file`: `File` (`Retake` after a failed send, like the others). Never `Answer`.
  - `Preview` decides from `file.type`: `image/*` → `<img>`, `video/*` → `<video>`, otherwise a haze tile with a file icon and the file name (truncated). `Preview` therefore takes the `File`, not a `video` flag.
  - Idle copy as in Global Constraints.

- [ ] **Step 4: Run the phone tests and build; expect PASS**

Run: `perl -e 'alarm 300; exec @ARGV' npx -y pnpm@10.29.3 --filter @snaptocursor/phone test` then `… --filter @snaptocursor/phone build`

- [ ] **Step 5: Commit** `feat(phone): a File button for screenshots and other files`

---

### Task 6: Verify end to end and record it

**Files:**
- Modify: `docs/manual-checklist.md` (add a File item)

- [ ] **Step 1: Run everything:** `perl -e 'alarm 900; exec @ARGV' npx -y pnpm@10.29.3 test`. Expected: all phone, settings and Rust suites pass.
- [ ] **Step 2: Run the iPhone e2e** with `e2e/run.sh` (quit the installed release app first; it holds ports 47800/47801). Expected: every existing scenario passes. The e2e can't drive the iOS file picker, so File is checked by hand in Step 3.
- [ ] **Step 3: Add a manual-checklist item.** On iPhone: File → Photo Library → newest screenshot pastes into Cursor as an image. File → Choose File → a PDF from Downloads, with Goes to = Paste: record whether Cursor takes the file or pastes its path. With Goes to = Folder: `report.pdf` lands in the save folder under its own name. Then ask the owner to run it.
- [ ] **Step 4: Commit** `docs: manual check for the File button`
