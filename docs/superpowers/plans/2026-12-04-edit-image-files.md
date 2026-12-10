# Edit Any Image in the Screenshot Editor: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Open any PNG or JPEG (Finder → Open With → SnapToCursor), or the latest screenshot (menu-bar "Edit Last Screenshot"), in the existing screenshot editor. Draw on top, and let Done follow the Goes-to toggle.

**Architecture:** `Session` (Tauri-free, unit-tested) gets a second way into `Editing`. The opened image is decoded, re-encoded as PNG into the capture store as a new `Screenshot` record, and the editor, `frozen://capture` and `done` then work unchanged. `Editing` remembers its source (a fresh capture with its clipboard snapshot, or an opened file), and `done`/`discard` branch on it. `ui.rs`/`app.rs` glue: `RunEvent::Opened`, a menu item, and `bundle.fileAssociations`. The web editor needs no change: it already shows `EditorInit.folder_name` and the Done outcome.

**Tech Stack:** Rust (Tauri 2, `image` 0.25 with png+jpeg, `png-fast` via `encode_png`), TypeScript editor (unchanged).

**Spec:** `docs/superpowers/specs/2026-12-04-edit-image-files-design.md`

## Global Constraints

- Prefix every cargo command with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";` and bound it: `perl -e 'alarm 600; exec @ARGV' cargo …`. Run from `apps/desktop/src-tauri`.
- Never overwrite or delete the user's original file.
- Opening a file must not change how ⌘⇧2 or phone captures behave. All existing `session.rs` tests keep passing, with their assertions unchanged (only renamed helpers may change).
- File types: PNG and JPEG only (`png`, `jpg`, `jpeg`, any case). The result is always PNG.
- Folder-mode name beside the original: `<original stem> edited.png`, with ` (2)`, ` (3)`… on a clash (existing `delivery::copy_to_folder_as`).
- The app registers as an **Alternate** handler for images, never the default.
- macOS only for this plan. Off macOS the code compiles, and the open path is a no-op.

## Calls made while planning (not in the spec)

- **Edit Last Screenshot is always enabled.** Clicking it with no usable screenshot shows a notification instead. Tauri can't cheaply refresh a tray item when the latest capture changes. (The spec said "enabled when…".)
- `RunEvent::Opened` with several files opens the first `file://` URL and ignores the rest.
- Notification copy: saved → title `Image saved`, body `<file> is in <folder>.` · open failed → title `Couldn't open the image`, body = reason · nothing to edit → title `No screenshot to edit`, body `Take a screenshot first.`

## Review Focus

1. **The original's folder can't be written** (a mounted disk image, a read-only share): Folder-mode Done falls back to the save folder with the timestamped name, as for Edit Last Screenshot. It never fails and never loses the edit. → Task 3 test `folder_done_falls_back_when_the_original_folder_is_read_only`.
2. **A file that isn't really an image** (renamed `.png`, truncated JPEG, empty file): no editor opens, the notification explains, and nothing is left in the store. → Task 1 test `load_image_rejects_non_images`, Task 2 test `open_image_failure_leaves_no_store_file`.
3. **Esc on an opened file:** the original is byte-identical, the clipboard is untouched (no write, no restore), and the store copy is gone. → Task 2 test `discard_of_an_opened_file_touches_neither_original_nor_clipboard`.
4. **Odd names:** `Photo.JPG`, `my shot.v2.png`, a name with no extension, non-ASCII names → `Photo edited.png`, `my shot.v2 edited.png`, `<name> edited.png`. → Task 1 test `edited_name_cases`.
5. **Open while the editor is open:** the open editor finishes as Done (exactly like ⌘⇧2), then the new file opens. Opening while picking is ignored. → Task 2 tests `open_while_editing_finishes_then_opens` and `open_while_picking_is_ignored`.

---

### Task 1: Image loading helpers

**Files:**
- Create: `apps/desktop/src-tauri/src/screenshot/open.rs` (register `pub mod open;` in `screenshot/mod.rs`)
- Modify: `apps/desktop/src-tauri/src/screenshot/mod.rs` (add `display_scale`), `apps/desktop/src-tauri/src/screenshot/macos_grab.rs`
- Test: unit tests in `open.rs`

**Interfaces:**
- Produces:
  - `pub struct LoadedImage { pub png: Vec<u8>, pub width: u32, pub height: u32, pub scale: Option<f64> }`
  - `pub fn load_image(path: &Path) -> Result<LoadedImage, String>`: the error is a user-facing reason such as `"<file name> isn't a PNG or JPEG image."` or `"<file name> couldn't be read."`
  - `pub fn png_scale(png: &[u8]) -> Option<f64>`: from the `pHYs` chunk when its unit is metre. dpi = ppm × 0.0254, scale = (dpi / 72) rounded to the nearest 0.5 and clamped to 1.0..=3.0. `None` when there's no `pHYs`, the unit is 0, or dpi < 72.
  - `pub fn edited_name(original: &Path) -> String`
  - `pub fn is_editable_image(path: &Path) -> bool`: the extension check, case-insensitive.
  - `screenshot::display_scale(display: u32) -> f64`: the display mode's pixel width ÷ point width on macOS (`CGDisplayCopyDisplayMode`, `CGDisplayModeGetPixelWidth`/`GetWidth`). 1.0 elsewhere or on failure.

- [ ] **Step 1: Write the failing tests** in `open.rs`:
  - `png_scale_reads_144_dpi_as_2`: build a PNG with `png` / `image` that has a `pHYs` of 5669 ppm (144 dpi) → `Some(2.0)`. 2835 ppm (72 dpi) → `Some(1.0)`. A PNG without `pHYs` → `None`.
  - `load_image_reencodes_jpeg_as_png`: write a 3×2 JPEG to a tempdir and load it. The result `png` starts with the PNG signature, `width == 3`, `height == 2`, `scale == None`.
  - `load_image_keeps_png_scale`: a 144-dpi PNG → `scale == Some(2.0)`.
  - `load_image_rejects_non_images`: an empty `x.png`, a text file named `x.png`, and a missing path each return `Err`, and the message contains `x.png`.
  - `edited_name_cases`: `Photo.JPG` → `Photo edited.png`, `my shot.v2.png` → `my shot.v2 edited.png`, `noext` → `noext edited.png`, `Captura de pantalla 2026-12-04 a las 9.41.00.png` → `Captura de pantalla 2026-12-04 a las 9.41.00 edited.png`.
  - `is_editable_image_cases`: `a.png`, `a.JPEG`, `a.jpg` → true; `a.gif`, `a` → false.
- [ ] **Step 2: Run them and check they fail.** `cargo test --lib screenshot::open` fails because the items don't exist yet.
- [ ] **Step 3: Implement `open.rs`.** Decode with `image::ImageReader::open(path)?.with_guessed_format()`, convert to `to_rgba8()`, and encode with `super::encode::encode_png`. Read the scale from the original bytes when they are a PNG. Write `png_scale` as a tiny chunk walk over the bytes; it needs no extra crate. Add `display_scale` to `mod.rs` and `macos_grab.rs`, following the pattern of `display_frames`.
- [ ] **Step 4: Run the tests and check they pass.** `cargo test --lib screenshot::open` passes. `cargo clippy --all-targets -- -D warnings` is clean.
- [ ] **Step 5: Commit.** `feat(screenshot): load PNG/JPEG files for the editor`

### Task 2: Session can open a file (open, finish-first, discard)

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs`, `apps/desktop/src-tauri/src/delivery/mod.rs` (add `LatestCapture::get`)
- Test: `session.rs` tests module

**Interfaces:**
- Consumes: `open::load_image`, `open::LoadedImage` (Task 1).
- Produces:
  - `pub enum Pending { Pick, Open { path: PathBuf, beside: bool } }`. It replaces the `bool`s `Editing.start_after_done` and `State.start_pending` with `Option<Pending>`. `EditorInit.finish_requested = after_done.is_some()`.
  - `pub fn take_pending(&self) -> Option<Pending>` replaces `take_start_pending`. ⌘⇧2's flow sets `Pending::Pick` exactly where it set `true` before.
  - `pub enum OpenOutcome { Editing, FinishingEditor, Busy, Failed(String) }`
  - `pub fn open_image(&self, path: &Path, beside: bool, display: Rect, display_scale: f64) -> OpenOutcome`:
    - Idle: `load_image`, save to the store (`kind: Screenshot`, `mime: "image/png"`, `origin: Owner`, `original_name`: the file's name), and enter `Editing`.
    - Editing: set `after_done = Some(Pending::Open { .. })` and return `FinishingEditor`.
    - Picking: return `Busy`.
    - The scale is `loaded.scale.unwrap_or(display_scale)`. Nothing touches the clipboard.
  - `enum Source { Capture { clip: Option<Clip> }, File { original: PathBuf, beside: bool } }` replaces `Editing.clip`.
  - `EditorInit.folder_name`: for `File { beside: true }`, the original's parent folder name via `folder_display_name`; otherwise as today.
  - `pub fn latest_screenshot(&self) -> Option<PathBuf>`: `LatestCapture::get()` (new, `-> Option<CaptureRecord>`, no age limit) when `kind == Screenshot` and the file exists.

- [ ] **Step 1: Write the failing tests** (reuse `fixture()`, plus a helper that writes a small PNG to a tempdir):
  - `open_image_enters_editing_without_touching_the_clipboard`: → `OpenOutcome::Editing`. `current()` is `Some`, with the image's width and height. The fake clipboard has no writes. `capture_png()` equals the store copy, whose path differs from the original's.
  - `open_image_uses_the_files_scale_then_the_displays`: a 144-dpi PNG with `display_scale = 1.0` → `editor_frame()` matches `fit_editor(display, 2.0, …)`. A JPEG with `display_scale = 2.0` → scale 2.0.
  - `open_image_failure_leaves_no_store_file`: a text file named `.png` → `Failed(reason)`, the session is idle, and the store dir has no new file.
  - `open_while_editing_finishes_then_opens`: after `pick`, `open_image` → `FinishingEditor`, and `current().finish_requested`. Then `done(...)` → `take_pending() == Some(Pending::Open { path, beside: true })`.
  - `open_while_picking_is_ignored`: after `start()` → `Busy`, and still picking.
  - `discard_of_an_opened_file_touches_neither_original_nor_clipboard`: open, then `discard()`. The original's bytes are unchanged, the store copy is gone, and the fake clipboard has no writes or restores.
  - `folder_name_is_the_originals_folder_when_beside`: open `<tmp>/Desktopish/a.png` with `beside = true` → `current().folder_name == "Desktopish"`. With `beside = false` → `"Downloads"`.
  - `latest_screenshot_needs_an_existing_screenshot`: `None` at first. After pick + done → `Some(path)`. After the file is deleted → `None`.
- [ ] **Step 2: Run them and check they fail.** `cargo test --lib screenshot::session` fails.
- [ ] **Step 3: Implement it in `session.rs`.** Do the `Pending`/`Source` refactor first, then `open_image`, `latest_screenshot`, the `discard` branch and `LatestCapture::get`. Keep `pick`'s lock-held-to-the-end behaviour. Opening runs the decode outside the lock, then rechecks the phase before entering `Editing`; on a lost race, delete the store copy and return `Busy`.
- [ ] **Step 4: Run all `screenshot::session` tests and check they pass**, the old ones included. `cargo clippy --all-targets -- -D warnings` is clean.
- [ ] **Step 5: Commit.** `feat(screenshot): open an image file in the editor session`

### Task 3: Done for an opened file

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs`
- Test: `session.rs` tests module

**Interfaces:**
- Consumes: `Source::File { original, beside }` (Task 2), `open::edited_name` (Task 1), `delivery::copy_to_folder_as`.
- Produces: the behaviour of `done(&self, annotated_png) -> FinishOutcome` for `Source::File`:
  - The store copy is replaced with the annotated PNG, as now.
  - **Clipboard:** copy with `self.copy(png, self.clipboard.snapshot())` → `Copied`.
  - **Folder with `beside`:** `copy_to_folder_as(store_path, original.parent(), &edited_name(original))` → `Saved { folder: <parent's display name>, message: None }`, plus a notification `Image saved` / `<file> is in <folder>.` On any IO error, fall back to `save_to_folder` (the save folder, timestamped name). That function's message then says the original's folder couldn't be written: `"Couldn't save next to <name>; saved to <folder> instead."`
  - **Folder without `beside`:** `save_to_folder`, as for a screenshot.
  - In every successful case the record becomes the latest capture, and `take_pending` returns whatever `after_done` held.

- [ ] **Step 1: Write the failing tests:**
  - `clipboard_done_of_an_opened_file_copies_and_sets_latest`: the fake clipboard holds the annotated PNG, `latest_path` is the store copy, and the original is unchanged.
  - `folder_done_saves_beside_the_original`: original `<tmp>/a/Shot.png`. Done → the file `<tmp>/a/Shot edited.png` exists with the annotated bytes, the outcome is `Saved { folder: "a", message: None }`, and the original is unchanged. A second open + Done → `Shot edited (2).png`.
  - `folder_done_falls_back_when_the_original_folder_is_read_only`: chmod the original's dir to 0o555 (restore it at the end) → the outcome is `Saved` with `message` containing `Couldn't save next to Shot.png`, a timestamped file is in the fixture's downloads dir, and nothing new is in `<tmp>/a`.
  - `folder_done_of_the_last_screenshot_goes_to_the_save_folder`: `open_image(latest, beside = false, …)` → a timestamped file in the downloads dir.
- [ ] **Step 2: Run them and check they fail.** `cargo test --lib screenshot::session` fails.
- [ ] **Step 3: Implement the `Source::File` branch in `done`.**
- [ ] **Step 4: Run them and check they pass.** `cargo test --lib` passes in full, and `cargo clippy --all-targets -- -D warnings` is clean.
- [ ] **Step 5: Commit.** `feat(screenshot): Done for an opened image saves beside it or copies`

### Task 4: Wiring (Open With, menu item) and manual check

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/ui.rs`, `apps/desktop/src-tauri/src/app.rs`, `apps/desktop/src-tauri/tauri.conf.json`
- Create: `docs/checklist-results-2026-12-04-edit-image-files.md`

**Interfaces:**
- Consumes: `Session::open_image`, `latest_screenshot`, `take_pending`, `Pending`, `OpenOutcome` (Tasks 2–3), `screenshot::display_scale`, `mouse_location`, `display_frames`.
- Produces:
  - `pub fn open_image(app: &AppHandle, path: PathBuf, beside: bool)` in `ui.rs`. It runs on a background thread and picks the display under `mouse_location()` (the first display when unknown). `Editing` → `open_editor`. `FinishingEditor` → emit `FINISH_REQUEST_EVENT` to the editor. `Busy` → log only. `Failed(r)` → notification `Couldn't open the image` / `r`.
  - `pub fn edit_last_screenshot(app: &AppHandle)`: `latest_screenshot()` → `open_image(app, path, false)`, otherwise the notification `No screenshot to edit` / `Take a screenshot first.`
  - `screenshot_done`: after success, `match session.take_pending()`: `Pick` → `start(...)` as now. `Open { path, beside }` → `open_image(app, path, beside)`.
  - `app.rs`:
    - Menu item `edit-last-screenshot`, labelled "Edit Last Screenshot", placed right after "Take Screenshot" (same `supported()` gate) and routed to `edit_last_screenshot`.
    - `RunEvent::Opened { urls }` (macOS): the first `file://` URL → `to_file_path()` → when `open::is_editable_image`, `open_image(app, path, true)`.
  - `tauri.conf.json` `bundle.fileAssociations`: PNG (`ext: ["png"]`, `contentTypes: ["public.png"]`, `mimeType: "image/png"`) and JPEG (`ext: ["jpg","jpeg"]`, `contentTypes: ["public.jpeg"]`, `mimeType: "image/jpeg"`), with `role: "Viewer"` and `rank: "Alternate"`. If this Tauri version's schema has no `rank`, put the same `CFBundleDocumentTypes` (with `LSHandlerRank` = `Alternate`) in `src-tauri/Info.plist`, which the bundler merges.

- [ ] **Step 1: Build and check it compiles.** `cargo build` passes, `cargo clippy --all-targets -- -D warnings` is clean, and `cargo test --lib` passes.
- [ ] **Step 2: Check the bundled plist.** Build the app with `scripts/build-mac.sh` (don't launch it; the owner does the first launch). Run `plutil -p <built .app>/Contents/Info.plist | grep -A12 CFBundleDocumentTypes`: it shows both types with `LSHandlerRank => "Alternate"`.
- [ ] **Step 3: Write the manual checklist** in `docs/checklist-results-2026-12-04-edit-image-files.md`, for the owner to run on the release build. Each line is a step and its expected result:
  1. Right-click a PNG in Finder → Open With shows SnapToCursor. Double-clicking still opens Preview.
  2. Open a macOS screenshot (144 dpi): arrows and text are the same size as on a fresh ⌘⇧2 capture.
  3. Clipboard mode Done → ⌘V pastes the edited image. The original is unchanged.
  4. Folder mode Done → `<name> edited.png` beside the original. The toggle showed that folder's name.
  5. Esc → the original is unchanged, and the clipboard still holds what was copied before.
  6. Open a JPEG photo → it opens. Done in Folder mode gives `<name> edited.png`.
  7. Edit Last Screenshot after a ⌘⇧2 → opens it, and Folder mode saves to the save folder. With no screenshot yet → the notification.
  8. Open With while the editor is open → the first one finishes (copied or saved), then the second opens.
  9. Open With when the app isn't running → it launches and opens the editor.
- [ ] **Step 4: Commit.** `feat(screenshot): Open With and Edit Last Screenshot`
