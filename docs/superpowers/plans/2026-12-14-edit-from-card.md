# Edit from the card, and ⌥ to skip the editor: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Phone photos and videos get an Edit button on their card; holding ⌥ while picking a screenshot or recording area skips the editor, and those captures get Edit too.

**Architecture:** One new card button, `CardAction::Edit { file }`, routed by the existing card handler chain: the screenshot side takes PNG/JPEG files into the existing open-image path, the recording side takes video files into a new `RecSession::open_video` that wraps the file as a take. ⌥ travels from the picker overlay to Rust as a `skip_editor` flag on the gesture (screenshots) or on `recording_ready` (recordings); each session then runs its own Done path at once and marks the card editable.

**Tech Stack:** Rust (Tauri 2) in `apps/desktop/src-tauri`, React + Vitest in `apps/settings`, Fluent `.ftl` locales.

**Spec:** `docs/superpowers/specs/2026-12-14-edit-from-card-design.md`

## Global Constraints

- No new settings; `ScreenshotConfig`, `RecordingConfig`, `DeliveryConfig` and the phone app are untouched.
- Phone delivery is unchanged; only the card gains Edit.
- Done after Edit saves `<stem> edited.<ext>` beside the original and copies it; never pastes, never overwrites (clashes get ` (2)` via `delivery::copy_to_folder_as`). Esc after Edit changes nothing.
- No Edit for: other phone files, answers to an agent's request, HEIC, media this computer can't decode, failed captures, captures that went through the editor.
- ⌥ is read at the moment of release / window click / Enter, not when the drag starts.
- Every new user-facing string goes into all 8 locales in `locales/languages.json` (en, es, pt-BR, de, fr, ja, zh-Hans, sv).
- Commands: Rust `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml <filter>`; UI `npx pnpm --filter @snaptocursor/settings test -- <file>`; everything `npx pnpm test`.

## Review Focus

1. **Edit pressed while an editor is already open** — a photo Edit queues behind the open photo editor (existing `OpenOutcome::FinishingEditor`); a video Edit while the video editor or a recording is busy fails with a reason on the card, never a silent no-op. Tests in Tasks 2 and 6.
2. **The original was moved or deleted before Edit** — the card shows `card-capture-gone` ("This capture is no longer available."). Tests in Tasks 2 and 6.
3. **⌥ released before the mouse button** — the flag is the release event's `altKey`, so the editor opens. Test in Task 5.
4. **Editing the same file twice** — the second Done writes `<stem> edited (2).<ext>`; the original and the first edited copy are untouched. Test in Task 2.
5. **⌥ held during the countdown or a key start** — the recording still skips the editor at Stop (the flag rides with the take, not the phase). Test in Task 4.

---

### Task 1: The Edit card button

**Files:**
- Modify: `apps/desktop/src-tauri/src/card/mod.rs` (`CardAction`, `label`)
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs:1739` (`RecordingActions::act` match stays exhaustive)
- Modify: `locales/*/desktop.ftl` (all 8)
- Test: `apps/desktop/src-tauri/src/card/mod.rs` tests

**Interfaces:**
- Produces: `CardAction::Edit { file: PathBuf }`, serialized `{"kind":"edit","file":"…"}`, label key `card-edit` = "Edit". `CardAction::OpenInEditor { dir }` now also labels with `card-edit`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn edit_round_trips_and_is_labelled_edit() {
    let a = CardAction::Edit { file: "/c/a.jpg".into() };
    assert_eq!(json(&a), serde_json::json!({"kind": "edit", "file": "/c/a.jpg"}));
    let back: CardAction = serde_json::from_value(serde_json::json!({"kind": "edit", "file": "/c/a.jpg"})).unwrap();
    assert_eq!(back, a);
    assert_eq!(a.label(), "Edit");
    assert_eq!(CardAction::OpenInEditor { dir: "/r".into() }.label(), "Edit");
}
```

- [ ] **Step 2: Run it** — `cargo test … edit_round_trips` → FAIL (no variant `Edit`).
- [ ] **Step 3: Add the variant and `card-edit`** in `card/mod.rs`; add `card-edit = Edit` to all 8 `desktop.ftl` (translated); make `RecordingActions::act` return `None` for `Edit` for now.
- [ ] **Step 4: Run** `cargo test … card::` → PASS.
- [ ] **Step 5: Commit** `feat(card): an Edit button`.

### Task 2: Edit opens a photo or screenshot; JPEG stays JPEG

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/open.rs` (`edited_name`)
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs` (`save_beside`)
- Modify: `apps/desktop/src-tauri/src/screenshot/ui.rs` (new `ScreenshotActions`, `card_actions`)
- Modify: `apps/desktop/src-tauri/src/app.rs:~741` (register the handler)
- Test: `screenshot/open.rs`, `screenshot/session.rs` tests

**Interfaces:**
- Consumes: `CardAction::Edit { file }` (Task 1).
- Produces: `pub fn edited_name(original: &Path) -> String` now keeps `.jpg`/`.jpeg` (`<stem> edited.jpg`), PNG and anything else → `.png`. `pub fn card_actions(app: &AppHandle) -> Option<Arc<dyn CardActions>>` in `screenshot/ui.rs`; its `act` takes `Edit { file }` only when `open::is_editable_image(file)`, else `None`.

- [ ] **Step 1: Write the failing tests**

```rust
// open.rs
#[test]
fn edited_name_keeps_jpeg() {
    assert_eq!(edited_name(Path::new("/d/IMG_1.JPG")), "IMG_1 edited.jpg");
    assert_eq!(edited_name(Path::new("/d/a.png")), "a edited.png");
}
// session.rs
#[test]
fn done_of_an_opened_jpeg_writes_a_jpeg_beside_it() { /* open_image(jpeg, beside=true); done(png); file "<stem> edited.jpg" exists, starts with FF D8, original bytes unchanged */ }
#[test]
fn a_second_edit_of_the_same_file_does_not_overwrite() { /* two open+done cycles → "x edited.jpg" and "x edited (2).jpg", original unchanged */ }
#[test]
fn edit_of_a_missing_file_fails_with_capture_gone() { /* open_image on a deleted path → OpenOutcome::Failed(reason) */ }
```

- [ ] **Step 2: Run** `cargo test … edited_name_keeps_jpeg done_of_an_opened_jpeg a_second_edit edit_of_a_missing` → FAIL.
- [ ] **Step 3: Implement.** `save_beside`: when the edited name ends `.jpg`, decode the store PNG and write JPEG quality 90 to a temp file in the store, then `copy_to_folder_as` it; the clipboard copy stays PNG. `open_image` on a missing file returns `Failed(t("card-capture-gone"))`. `ScreenshotActions::act(Edit)` calls `open_image(app, file, true)` and returns `Some(Ok(()))` (failures already notify). Register via `cards.add_actions` next to the recording one in `app.rs`.
- [ ] **Step 4: Run** `cargo test … screenshot::` → PASS.
- [ ] **Step 5: Commit** `feat(screenshot): Edit on a card opens the photo; JPEGs stay JPEG`.

### Task 3: ⌥ skips the screenshot editor (Rust)

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/picker.rs` (`GestureDto`)
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs` (`finish_unedited`, `report_saved`)
- Modify: `apps/desktop/src-tauri/src/screenshot/ui.rs:1347` (`picker_finish`)
- Test: `screenshot/session.rs` tests

**Interfaces:**
- Produces: `GestureDto { …, #[serde(default)] pub skip_editor: bool }` (JSON `skipEditor` via `#[serde(rename = "skipEditor")]`). `pub fn finish_unedited(&self) -> FinishOutcome` on `ScreenshotSession`: requires `Phase::Editing` with `Source::Capture`, reads the capture file and runs `done` with it, and its card carries `actions: vec![CardAction::Edit { file: <saved file> }]`. Cards from a normal Done keep `actions: Vec::new()`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn finish_unedited_copies_saves_and_offers_edit() {
    // pick → finish_unedited() → FinishOutcome::Saved, phase Idle, clipboard holds the PNG,
    // the reported card has actions == [CardAction::Edit { file: saved_path }]
}
#[test]
fn a_normal_done_card_has_no_edit() { /* pick → done(png) → card.actions.is_empty() */ }
#[test]
fn gesture_dto_reads_skip_editor() {
    let d: GestureDto = serde_json::from_value(serde_json::json!({"kind":"click","x":1.0,"y":2.0,"skipEditor":true})).unwrap();
    assert!(d.skip_editor);
    let d: GestureDto = serde_json::from_value(serde_json::json!({"kind":"click","x":1.0,"y":2.0})).unwrap();
    assert!(!d.skip_editor);
}
```

- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement.** `report_saved` takes an `editable: bool`; `done` passes `false`, `finish_unedited` passes `true`. In `picker_finish`, keep `gesture.skip_editor` before `finish_pick`; on `Ok(Some(_))` call `finish_unedited` (blocking task) instead of `open_editor`, then `release_keyboard_soon`.
- [ ] **Step 4: Run** `cargo test … screenshot::` → PASS.
- [ ] **Step 5: Commit** `feat(screenshot): ⌥ at release skips the editor`.

### Task 4: ⌥ skips the recording editor (Rust)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/session.rs` (`State`/`Take`, `set_skip_editor`, `stop`, `JobEnd`)
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs` (`recording_ready`, `recording_stop`, `on_record_shortcut`, `end_card`)
- Test: `recording/session.rs`, `recording/ui.rs` tests

**Interfaces:**
- Produces: `pub fn set_skip_editor(&self, skip: bool)` on `RecSession` (copied into the take when it starts; reset to `false` after). `pub enum StopOutcome { Editing(EditorInit), Exporting(JobId) }`; `stop(&self) -> anyhow::Result<StopOutcome>`. With the flag, `stop` runs `done_locked(st, self.settings.get().format)` (an over-30 s GIF falls back to `Format::Mp4`). `JobEnd { …, pub skipped_editor: bool }`; `end_card` adds `CardAction::OpenInEditor { dir }` to a Done card when `skipped_editor`. `recording_ready(app, source, frame, skip_editor: Option<bool>)`; `recording_stop` returns `StopOutcome` (serde `{"editing":…}` / `{"exporting":id}`), and the pill page handles `exporting` by closing like after Done.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_skipped_take_exports_at_stop_in_the_last_format() {
    // set_skip_editor(true); ready; record; stop() → Exporting(id); phase Idle; wait_export;
    // the JobEnd has skipped_editor == true and format == settings.format
}
#[test]
fn skip_survives_a_countdown() { /* set_skip_editor(true) before ready with a countdown start; after record(), stop → Exporting */ }
#[test]
fn a_normal_take_still_opens_the_editor() { /* stop → Editing(_), skipped_editor false on its later end */ }
#[test]
fn a_skipped_gif_over_30s_exports_mp4() { /* format Gif, 31 s take, skip → job format Mp4 */ }
// ui.rs
#[test]
fn end_card_of_a_skipped_take_offers_edit() { /* JobEnd{export: Ready, skipped_editor: true} → actions == [OpenInEditor{dir}] */ }
```

- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** as in Interfaces; update the existing `stop()` callers and tests to match `StopOutcome::Editing`.
- [ ] **Step 4: Run** `cargo test … recording::` → PASS.
- [ ] **Step 5: Commit** `feat(recording): ⌥ at pick time skips the editor; Edit on its card`.

### Task 5: The picker reads ⌥ and says so

**Files:**
- Modify: `apps/settings/src/screenshot/Picker.tsx` (`finish`, `Hint`, Alt tracking)
- Modify: `apps/settings/src/recording/*` (the pill's `recording_stop` result handling)
- Modify: `locales/*/settings.ftl` (all 8)
- Test: `apps/settings/test/Picker.test.tsx`

**Interfaces:**
- Consumes: `picker_finish` gesture `skipEditor` (Task 3), `recording_ready` `skipEditor` (Task 4).
- Produces: new Fluent keys. Copy (en), shown after the existing hint text:
  - `picker-skip-hint = <b>⌥:</b> skip the editor` (Windows/Linux: `<b>Alt:</b> …`, via the existing platform key naming)
  - while ⌥ is down, instead of the line above: `picker-skip-held = { $then -> [records] Release to record, no editor after *[nothing] Release to copy, no editor }`

- [ ] **Step 1: Write the failing tests**

```tsx
it("sends skipEditor when Alt is down at release", async () => { /* drag, pointerup with altKey:true → invoke("picker_finish", {display, gesture: expect.objectContaining({skipEditor: true})}) */ });
it("opens the editor when Alt is released before the mouse", async () => { /* keydown Alt, keyup Alt, pointerup altKey:false → skipEditor false */ });
it("passes skipEditor to recording_ready in Video mode", async () => { /* video mode, click with altKey → invoke("recording_ready", expect.objectContaining({skipEditor: true})) */ });
it("shows the held hint while Alt is down", async () => { /* keydown Alt → hint contains "Release to copy, no editor"; keyup → back to the ⌥ skip line */ });
```

- [ ] **Step 2: Run** `npx pnpm --filter @snaptocursor/settings test -- Picker` → FAIL.
- [ ] **Step 3: Implement.** `finish(gesture, skipEditor: boolean)` takes `e.altKey` from the pointer or key event that ends the pick; track Alt with keydown/keyup (and `blur` → false) only for the hint. Translate the two keys in all 8 `settings.ftl`.
- [ ] **Step 4: Run** the Picker and Recording tests → PASS.
- [ ] **Step 5: Commit** `feat(picker): hold ⌥ to skip the editor, and the hint says so`.

### Task 6: A phone video opens in the video editor

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/session.rs` (`open_video`, `Take.save_as`)
- Modify: `apps/desktop/src-tauri/src/recording/deliver.rs` (`Deliver::to_folder_as`)
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs` (`RecordingActions::act` takes `Edit` for videos; opens the editor window as `Redo::Open` does)
- Test: `recording/session.rs` tests

**Interfaces:**
- Consumes: `CardAction::Edit { file }` (Task 1); `MediaBackend::video_duration_secs`, `video_frames(path, 1)`.
- Produces: `pub fn open_video(&self, file: &Path) -> anyhow::Result<EditorInit>`: requires `Phase::Idle` (else "A recording is already open"); a missing file → `t("card-capture-gone")`; creates a take folder in the store with the file hard-linked (copy on failure) as `take.mp4`/`take.mov` by extension, writes its record (duration, width, height from the probe; trim = whole), marks the take `reopened: true` and `save_as: Some(original)`. Export of a take with `save_as` delivers to `<dir of original>/<stem> edited.<mp4|gif>` via `Deliver::to_folder_as(path, dir, name) -> anyhow::Result<PathBuf>` (clash → ` (2)`), still copies to the clipboard. `pub fn is_video_file(path: &Path) -> bool` (`mp4`, `mov`, `m4v`, any case) in `recording/mod.rs`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn open_video_makes_a_reopened_take_and_done_saves_beside_it() {
    // rig with a fake media probe (3 s, 640×360); open_video("/phone/IMG_2.MOV") → Editing,
    // init.reopened; done(Mp4); wait_export → "/phone/IMG_2 edited.mp4" exists, original untouched
}
#[test]
fn open_video_while_recording_says_one_is_open() { /* phase Recording → Err containing "already open" */ }
#[test]
fn open_video_of_a_missing_file_says_it_is_gone() { /* Err text == t("card-capture-gone") */ }
#[test]
fn esc_on_an_opened_video_leaves_everything() { /* open_video; esc() → Ask::None, Idle, no export, original untouched */ }
```

- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** as in Interfaces. `RecordingActions::act(Edit { file })` returns `None` unless `is_video_file(file)`; otherwise opens through the same window path as `Redo::Open`, returning the error string for the card on failure.
- [ ] **Step 4: Run** `cargo test … recording::` → PASS.
- [ ] **Step 5: Commit** `feat(recording): open a phone video in the video editor`.

### Task 7: Edit on phone photo and video cards

**Files:**
- Modify: `apps/desktop/src-tauri/src/phone_server.rs` (`PhoneCard`, `phone_card`, the owner delivery at ~1488)
- Test: `phone_server.rs` tests (next to the existing `phone_card` tests)

**Interfaces:**
- Consumes: `CardAction::Edit` (Task 1), `open::is_editable_image` (Task 2), `recording::is_video_file` (Task 6), `MediaBackend`.
- Produces: `PhoneCard { …, editable: bool }`. The owner delivery sets it to `true` when the kind is Photo and the file `is_editable_image` (so not HEIC), or the kind is Video, `is_video_file` and `media.video_frames(path, 1)` succeeds (run in the existing `spawn_blocking`). The MissingCodec path (~1462) and agent answers pass `false`. `phone_card` appends `CardAction::Edit { file: <saved file> }` after any Paste when `editable` and the card isn't Failed and a saved file exists.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_pasted_photo_card_offers_edit() { /* editable, held false, saved Ok("/d/IMG.jpg") → actions == [Edit{file:"/d/IMG.jpg"}] */ }
#[test]
fn a_held_photo_card_offers_paste_then_edit() { /* held → [Paste{..}, Edit{..}] */ }
#[test]
fn no_edit_when_not_editable_or_failed() { /* editable false → no Edit; copy failed → no Edit; saved Err → no Edit */ }
```

- [ ] **Step 2: Run** `cargo test … phone_server::` → FAIL.
- [ ] **Step 3: Implement** as in Interfaces.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat(phone): Edit on photo and video cards`.

### Task 8: Whole-app check

- [ ] **Step 1:** `npx pnpm test` → all green (typecheck, phone build, vitest, cargo).
- [ ] **Step 2:** On the Mac dev build with the paired iPhone (dev-environment notes): send a photo with Paste at cursor on and off, press Edit on each card, mark, Done → `<stem> edited.jpg` beside, original unchanged; send a video, Edit, trim, Done → `<stem> edited.mp4`; ⌘⇧1 with ⌥ held at release → no editor, card has Edit; ⌘⇧2 with ⌥ → no editor at Stop, card has Edit.
- [ ] **Step 3: Commit** any fixes; note what couldn't be checked (Windows/Linux HEVC, Alt-drag on KDE/Xfce).
