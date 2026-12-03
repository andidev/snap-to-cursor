# Screenshots with annotations (Mac) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ⌘⇧2 opens a picker (window, area or whole screen), the capture opens in an annotation editor
(arrow, box, text, blur), and Done puts the PNG on the clipboard or saves it to the save folder.

**Architecture:** "Freeze first": on ⌘⇧2 Rust grabs every display and every window outline at once
(ScreenCaptureKit), shows a pre-created full-screen web overlay per display, and crops the frozen
image. The picker's rules and the session live in platform-neutral Rust (`src/screenshot/`) behind
two small per-OS traits (`ScreenGrabber`, `ScreenshotClipboard`). The overlay and the editor are
hash routes of the existing settings web app; the editor's marks are plain TypeScript data.

**Tech Stack:** Rust, Tauri 2, `tauri-plugin-global-shortcut` 2, `objc2-screen-capture-kit` 0.3,
`image` 0.25, React 19 + Tailwind (apps/settings), Vitest.

**Spec:** `docs/superpowers/specs/2026-12-03-screenshots-design.md`. Read it before any task.

## Global Constraints

- Commands on the owner's Mac: prefix cargo with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`, run pnpm as `npx -y pnpm@10.29.3`, bound every long command with `perl -e 'alarm 600; exec @ARGV' …`. Never launch the release app; never edit shell profiles.
- Rust tests: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`. Web tests: `npx -y pnpm@10.29.3 --filter @snaptocursor/settings test`.
- Screenshots need macOS 14 or later (runtime check). On older macOS the shortcut is not registered and Settings says "Screenshots need macOS 14 Sonoma or later." The app itself keeps running there.
- Default shortcut ⌘⇧2, stored as the accelerator `CmdOrCtrl+Shift+2`.
- Captures are PNG at full resolution. Kind `Screenshot`, mime `image/png`, origin `Owner`.
- Clipboard content for a screenshot: `public.png` + `public.tiff`, no file URL, no path text.
- Saved name: `SnapToCursor <YYYY-MM-DD> at <HH.MM.SS>.png` (the existing `timestamped_name`), into the phone's save folder (Downloads unless a custom folder is set), never overwriting, with the same fall-back-to-Downloads as phone captures.
- The screenshot's "Goes to" (`clipboard` | `folder`, default `clipboard`) is its own setting in `screenshot.json`; `DeliveryConfig` and the phone's Goes to are never changed by screenshots.
- Marks: default red `#e5484d` with a white outline; swatches red `#e5484d`, blue `#3b5bff`, green `#1f9d55`, black `#15171c`, white `#ffffff` (white marks get a `#15171c` outline).
- Copy under the editor toggle: Clipboard → `Copied. Press ⌘V where you want it.`; folder → `Saves to <folder name>`.
- A screenshot becomes the latest capture (`LatestCapture::set`) and never answers an open agent request.
- Windows and Linux: the code compiles there (`ScreenGrabber` returns `unsupported`), nothing is registered.

## Review Focus

1. **Retina and mixed-scale displays:** a selection in points must crop the same pixels on a 2× display as on a 1× one. → `crop_rect_scales_points_to_pixels` (Task 1).
2. **A display left of or above the main one (negative origin):** hover, click and drag must hit the right window and crop the right pixels. → `negative_origin_display_hits_and_crops` (Task 1).
3. **The owner copies something else while the editor is open:** Esc and folder-mode Done must not wipe it. → `discard_leaves_a_newer_clipboard_alone` (Task 5).
4. **Screen Recording not granted:** ⌘⇧2 must explain and open the right System Settings page, never show a picker of wallpaper. → `start_without_permission_asks_instead_of_picking` (Task 5).
5. **Typing in a text mark:** Enter, Esc and Backspace while typing must edit the text, not finish, discard or delete the mark. → `keys_while_typing_edit_the_text` (Task 7).

---

## File map

Rust (`apps/desktop/src-tauri/src/`):
- `screenshot/mod.rs`: module root, shared types (`Rect`, `Point`, `DisplayShot`, `WindowInfo`, `Frozen`), the two traits, `supported()`.
- `screenshot/picker.rs`: hit-testing, click versus drag, selection, crop. Pure.
- `screenshot/settings.rs`: `ScreenshotConfig` + `ScreenshotSettings` (`screenshot.json`).
- `screenshot/session.rs`: the idle → picking → editing state machine, clipboard snapshot/restore, finishing.
- `screenshot/macos_grab.rs`, `screenshot/macos_clipboard.rs`: the Mac implementations.
- `screenshot/windows.rs`: overlay and editor webview windows, global shortcut, Tauri commands (Mac only wiring, kept out of the pure modules).
- Modified: `store.rs` (kind `Screenshot`, `save_bytes`), `delivery/mod.rs` (`write_atomic` → `pub(crate)`, `PermissionPane::ScreenRecording`), `delivery/macos.rs` (ScreenRecording URL), `config.rs` (`screenshot_file`), `mcp_server.rs` (wording, Screenshot arm), `app.rs` (plugin, menu item, setup), `commands.rs` (status + settings commands), `lib.rs`.

Web (`apps/settings/src/`):
- `main.tsx`: routes `#picker` and `#editor`.
- `screenshot/Picker.tsx`: the overlay.
- `screenshot/marks.ts`: mark types, reducer, history, hit-testing, geometry.
- `screenshot/draw.ts`: canvas drawing and flattening.
- `screenshot/Editor.tsx`: the editor window.
- `App.tsx`: the Screenshots group and the Screen Recording row.
- Tests in `apps/settings/test/`.

---

### Task 1: Picker rules (pure Rust)

**Files:**
- Create: `src/screenshot/mod.rs`, `src/screenshot/picker.rs`
- Modify: `src/lib.rs` (add `pub mod screenshot;`)

**Interfaces:**
- Produces (in `screenshot/mod.rs`):
  - `#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)] pub struct Point { pub x: f64, pub y: f64 }`, global points, origin at the main display's top-left, y down.
  - `pub struct Rect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }` with the same derives, plus `fn contains(&self, p: Point) -> bool`, `fn intersect(&self, o: &Rect) -> Option<Rect>`.
  - `pub struct DisplayShot { pub id: u32, pub frame: Rect, pub scale: f64, pub image: image::RgbaImage }`
  - `pub struct WindowInfo { pub id: u32, pub frame: Rect, pub pid: i32, pub app: String, pub title: String, pub layer: i32 }`
  - `pub struct Frozen { pub displays: Vec<DisplayShot>, pub windows: Vec<WindowInfo> }`, windows frontmost first.
- Produces (in `screenshot/picker.rs`):
  - `pub const DRAG_THRESHOLD_PT: f64 = 4.0;`
  - `pub enum Gesture { Click(Point), Drag(Point, Point), Enter(Point) }`
  - `pub fn classify(down: Point, up: Point) -> Gesture`: `Drag` when either axis moved ≥ `DRAG_THRESHOLD_PT`.
  - `pub fn window_at(windows: &[WindowInfo], p: Point, own_pid: i32) -> Option<&WindowInfo>`: the first window with `layer == 0`, `pid != own_pid`, containing `p`.
  - `pub enum Selection { Window { display: u32, rect: Rect }, Area { display: u32, rect: Rect }, Display { display: u32 } }`
  - `pub fn resolve(g: &Gesture, displays: &[DisplayShot], windows: &[WindowInfo], own_pid: i32) -> Option<Selection>`: Click on a window → `Window` (the window's frame clipped to the display holding the click point). Click on no window → `Display`. `Enter(p)` → `Display` under `p`. Drag → `Area`, the normalised rectangle clipped to the display where the drag started. `None` when the point is on no display or the clipped rect is empty.
  - `pub fn crop_rect(sel: &Selection, d: &DisplayShot) -> (u32, u32, u32, u32)`: x, y, w, h in that display's image pixels: `(rect - frame.origin) * scale`, floor for the origin, ceil for the far edge, clamped to the image.
  - `pub fn crop(frozen: &Frozen, sel: &Selection) -> Option<image::RgbaImage>`

- [ ] **Step 1: Write the failing tests** in `picker.rs` `#[cfg(test)] mod tests`, using a helper `shot(id, frame, scale)` that makes a `DisplayShot` with a blank image of `frame.w*scale × frame.h*scale`.

```rust
#[test] fn small_move_is_a_click() { assert!(matches!(classify(p(10.,10.), p(13.,12.)), Gesture::Click(_))); }
#[test] fn four_points_is_a_drag() { assert!(matches!(classify(p(10.,10.), p(14.,10.)), Gesture::Drag(..))); }
#[test] fn hover_skips_own_and_non_normal_layers() {
    // [own app window at front, menu bar layer 25, Safari behind] → Safari
    assert_eq!(window_at(&wins, p(50.,50.), OWN).unwrap().app, "Safari");
}
#[test] fn click_on_window_takes_window_clipped_to_display() {
    // window 1800..2400 wide crossing a 1920-wide display edge → rect w == 120
}
#[test] fn click_on_desktop_takes_display() { assert_eq!(resolve(&Gesture::Click(p(5.,5.)), &ds, &[], OWN), Some(Selection::Display { display: 1 })); }
#[test] fn drag_backwards_is_normalised_and_clipped_to_start_display() {}
#[test] fn crop_rect_scales_points_to_pixels() {
    // display 1 frame (0,0,1512,982) scale 2; Area (10.5,20,100,50) → (21,40,200,100)
}
#[test] fn negative_origin_display_hits_and_crops() {
    // display 2 frame (-1920,-200,1920,1080) scale 1; window at (-1000,0,400,300)
    // Click(-900,10) → Window{display:2, rect:(-1000,0,400,300)}; crop_rect → (920,200,400,300)
}
#[test] fn point_off_every_display_is_none() {}
```

- [ ] **Step 2: Run the tests and confirm they fail** (`cargo test … screenshot::picker`): compile errors, the module doesn't exist yet.
- [ ] **Step 3: Implement** the types in `mod.rs` and the functions in `picker.rs` as specified in Interfaces.
- [ ] **Step 4: Run the tests and confirm they pass**, plus the full `cargo test`.
- [ ] **Step 5: Commit** `feat(screenshot): picker rules: hit-testing, gestures, crop`

### Task 2: Capture store kind, screenshot settings, Screen Recording pane

**Files:**
- Modify: `src/store.rs`, `src/config.rs`, `src/delivery/mod.rs`, `src/delivery/macos.rs`, `src/delivery/windows.rs`, `src/delivery/linux.rs`, `src/mcp_server.rs`, `src/phone_server.rs` (only where an exhaustive `match` on `CaptureKind` now needs an arm)
- Create: `src/screenshot/settings.rs`
- Test: `tests/mcp_tools.rs`

**Interfaces:**
- Produces:
  - `CaptureKind::Screenshot` (serde `"screenshot"`, `as_str` `"screenshot"`).
  - `impl Store { pub fn save_bytes(&self, meta: SaveMeta, bytes: &[u8]) -> Result<CaptureRecord, StoreError> }`: synchronous, the same naming and record as `save_stream`.
  - `Paths.screenshot_file = root.join("screenshot.json")`
  - `pub(crate) fn write_atomic` in `delivery/mod.rs`.
  - `PermissionPane::ScreenRecording`. macOS opens `x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture`; Windows and Linux return.
  - `screenshot/settings.rs`:
    - `#[serde(rename_all = "lowercase")] pub enum GoesTo { #[default] Clipboard, Folder }`
    - `#[serde(default)] pub struct ScreenshotConfig { pub goes_to: GoesTo, pub shortcut: String }`, default shortcut `"CmdOrCtrl+Shift+2"`.
    - `pub struct ScreenshotSettings` with `load(path) -> Arc<Self>`, `get()`, `set_goes_to(GoesTo) -> io::Result<ScreenshotConfig>`, `set_shortcut(String) -> io::Result<ScreenshotConfig>`. Same shape as `DeliverySettings`.
  - MCP: `LATEST_DESCRIPTION` becomes `"Get the most recent photo, video or file the person sent from their phone, or screenshot they took on the computer, on their own (not one you requested). Use it when they say they just sent, took or showed you something."` `render_capture` decodes a `Screenshot` like a `Photo` and its text reads `Screenshot saved at {shown}`. `a_kind(Screenshot)` is `"a screenshot"`.

- [ ] **Step 1: Write the failing tests**
  - `store.rs`: `save_bytes_writes_a_png_record` (kind Screenshot, mime `image/png`, origin Owner, file name ends in `_screenshot_<suffix>.png`, bytes equal).
  - `settings.rs`: `defaults_to_clipboard_and_cmd_shift_2`, `set_goes_to_persists_and_reloads`, `unknown_file_loads_defaults`.
  - `tests/mcp_tools.rs`: `latest_screenshot_is_returned_as_an_image` (set latest to a Screenshot record of a small PNG fixture; the result has one image block and the text starts with `Screenshot saved at`).
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement** as specified in Interfaces. Add arms to every exhaustive match the compiler flags. A screenshot never reaches the phone page, so phone wording is unchanged.
- [ ] **Step 4: Run the full `cargo test` and the web tests. Confirm everything passes.**
- [ ] **Step 5: Commit** `feat(screenshot): Screenshot capture kind, its own settings file, Screen Recording pane`

### Task 3: Mac grab and clipboard

**Files:**
- Create: `src/screenshot/macos_grab.rs`, `src/screenshot/macos_clipboard.rs`
- Modify: `src/screenshot/mod.rs`, `Cargo.toml` (macOS deps: `objc2-screen-capture-kit = "0.3"`, plus the features it needs)

**Interfaces:**
- Produces (traits in `screenshot/mod.rs`):
  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)] #[serde(rename_all = "snake_case")]
  pub enum CapturePermission { Granted, Denied, Unsupported }
  pub trait ScreenGrabber: Send + Sync {
      fn permission(&self) -> CapturePermission;   // preflight only, never prompts
      fn request_permission(&self);                  // the system prompt (CGRequestScreenCaptureAccess)
      fn grab(&self) -> anyhow::Result<Frozen>;      // all displays + on-screen windows, one instant
  }
  pub struct ClipboardSnapshot { pub items: Vec<Vec<(String, Vec<u8>)>>, pub change_count: i64 }
  pub trait ScreenshotClipboard: Send + Sync {
      fn snapshot(&self) -> ClipboardSnapshot;       // every readable type of every item
      fn write_png(&self, png: &[u8]) -> anyhow::Result<i64>;  // public.png + public.tiff; returns change count after
      fn change_count(&self) -> i64;
      fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()>;
  }
  pub fn supported() -> bool;   // macOS ≥ 14 (NSProcessInfo operatingSystemVersion); false elsewhere
  pub fn platform_grabber() -> Arc<dyn ScreenGrabber>;
  pub fn platform_clipboard() -> Arc<dyn ScreenshotClipboard>;
  ```
  On Windows and Linux, `platform_grabber()` returns a grabber whose `permission()` is `Unsupported` and whose `grab()` errors. `platform_clipboard()` returns one whose methods error.
- `MacGrabber::grab`: `SCShareableContent` (on-screen windows only, excluding desktop windows) gives the window list and display frames. `SCScreenshotManager.captureImage` runs per display in parallel, at the display's native pixel size (`scale` = pixel width / point width). The returned `CGImage` becomes an `RgbaImage`. Log `grab: N displays in X ms` with `eprintln!`.

- [ ] **Step 1: Write the tests.**
  - `macos_clipboard.rs`: `png_round_trip_and_restore`. Use a private, uniquely named `NSPasteboard`; the struct takes the pasteboard by name, and `general()` is used in the app. The test snapshots a string, writes a PNG, checks that `public.png` and `public.tiff` are present and that `public.file-url` is absent, restores, and reads the string back.
  - `macos_grab.rs`: `#[ignore]` test `grabs_every_display`, run by hand on the owner's Mac with permission. It asserts that every display's image size equals its frame times scale.
- [ ] **Step 2: Run the clipboard test and confirm it fails.**
- [ ] **Step 3: Implement** both files.
- [ ] **Step 4: Run `cargo test`**, then on the Mac `cargo test … grabs_every_display -- --ignored`. Note the logged time in the commit message.
- [ ] **Step 5: Commit** `feat(screenshot): grab displays and windows with ScreenCaptureKit; PNG clipboard with restore`

### Task 4: Picker spike: ⌘⇧2 → overlay → crop to clipboard (OWNER CHECKPOINT)

**Files:**
- Create: `src/screenshot/windows.rs`, `apps/settings/src/screenshot/Picker.tsx`, `apps/settings/test/Picker.test.tsx`
- Modify: `Cargo.toml` (`tauri-plugin-global-shortcut = "2"`), `src/app.rs`, `apps/settings/src/main.tsx`, `src/delivery/macos.rs` if a level helper is needed

**Interfaces:**
- Consumes: Task 1 `resolve`/`crop`/`window_at`, Task 2 `Store::save_bytes`, `ScreenshotSettings`, and Task 3's traits.
- Produces:
  - Overlay windows labelled `picker-<display id>`, URL `index.html#picker`. They're built at startup and rebuilt when the display set changes at ⌘⇧2. Each is hidden, borderless, transparent, without a shadow, visible on all Spaces, and above the menu bar (`NSScreenSaverWindowLevel` via `ns_window()`).
  - Frozen images are served on the custom scheme `frozen://<display id>`. The spike picks the encoding by measuring: try `image` PNG with `CompressionType::Fast` first, and if that takes over 60 ms on the owner's largest display, switch to a transparent overlay over the live screen. Write down which one was chosen.
  - Rust → overlay event `picker:show` with `{ display: u32, frame: Rect, image: Option<String> }`. Hiding is done by Rust.
  - Commands: `picker_hover(display: u32, x: f64, y: f64) -> Option<Rect>` (overlay-local points in and out), `picker_finish(display: u32, gesture: GestureDto)`, `picker_cancel()`. `GestureDto` is `{ kind: "click"|"drag"|"enter", x, y, x2?, y2? }` in overlay-local points. Rust adds the frame origin.
  - `Picker.tsx` draws: the frozen image (dimmed 15%), the hovered window's outline, and a drag rectangle with `w × h` in points. It calls `picker_hover` once per animation frame, `picker_finish` on mouse up or Enter, and `picker_cancel` on Esc.
  - Spike behaviour of a pick: `crop`, then PNG, then `Store::save_bytes` (kind Screenshot), then `ScreenshotClipboard::write_png` and `LatestCapture::set`. No editor yet.
  - Timings logged: `shortcut→overlay visible`, `mouse up→clipboard`.

- [ ] **Step 1: Write the failing web tests** in `Picker.test.tsx` (mock `invoke` and `listen` like `App.test.tsx`): `drag_reports_a_drag_in_local_points`, `click_reports_a_click`, `enter_reports_enter_at_the_mouse`, `escape_cancels`, `shows_size_while_dragging` (`"200 × 100"`).
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement** `Picker.tsx`, the `#picker` route, `screenshot/windows.rs` (shortcut registration from `ScreenshotSettings`, only when `supported()`), and the spike pick path.
- [ ] **Step 4: Run all tests, then `npx -y pnpm@10.29.3 dev`** (debug build). Press ⌘⇧2 on each display: hover, click, drag, Enter, Esc. Paste into TextEdit.
- [ ] **Step 5: Commit** `feat(screenshot): picker spike: ⌘⇧2, frozen overlay, crop to clipboard`
- [ ] **Step 6: STOP for the owner.** Report the two timings and which image route was chosen, and ask the owner to try ⌘⇧2 in the dev build. Go on to Task 5 only when the owner says it feels instant. If they don't, the plan switches the overlay to native AppKit (spec approach 3), keeping Tasks 1–3, before any further task.

### Task 5: Session: editing, Done, Esc

**Files:**
- Create: `src/screenshot/session.rs`
- Modify: `src/screenshot/windows.rs` (the pick opens the editor; commands), `src/app.rs`

**Interfaces:**
- Consumes: Tasks 1–3, `delivery::deliver`, `DeliverySettings`, `LatestCapture`, `notify`.
- Produces:
  ```rust
  pub enum StartOutcome { Picking, NeedsPermission, Unsupported, FinishingEditor }
  pub enum FinishOutcome { Copied, Saved { folder: String, message: Option<String> }, Failed(String) }
  pub struct Session { /* Mutex<Phase>; deps injected */ }
  impl Session {
      pub fn new(grabber: Arc<dyn ScreenGrabber>, clipboard: Arc<dyn ScreenshotClipboard>, store: Arc<Store>,
                 settings: Arc<ScreenshotSettings>, delivery: Arc<DeliverySettings>, latest: Arc<LatestCapture>,
                 downloads_dir: Option<PathBuf>) -> Self;
      pub fn start(&self) -> StartOutcome;              // Editing → FinishingEditor (editor is asked to flatten; start runs again after done)
      pub fn pick(&self, sel: &Selection) -> anyhow::Result<CaptureRecord>;   // save; Clipboard mode: snapshot, write_png, remember our change count
      pub fn cancel_pick(&self);
      pub fn done(&self, annotated_png: &[u8]) -> FinishOutcome;
      pub fn discard(&self);
      pub fn current(&self) -> Option<EditorInit>;      // for the editor window
  }
  #[derive(Serialize)] pub struct EditorInit { pub image: String /* frozen:// or capture:// URL */, pub width: u32, pub height: u32, pub goes_to: GoesTo, pub folder_name: String }
  ```
  - `done`: overwrite the record's file with the annotated PNG and update `bytes`. Clipboard mode: `write_png`, giving `Copied`. Folder mode: `deliver()` with a `DeliveryConfig { mode: Folder, folder: delivery.get().folder, cleanup_days: None }` and a `PasteInput { kind: Screenshot, original, agent_jpeg: None, file_name: None }`. Then restore the clipboard only if `change_count()` still equals ours. Either way `LatestCapture::set(record)`; a `Saved` outcome shows a notification naming the file and folder.
  - `discard`: delete the capture file, and restore the clipboard only if `change_count()` still equals ours.
  - Commands in `windows.rs`: `screenshot_current() -> Option<EditorInit>`, `screenshot_done(request: tauri::ipc::Request) -> FinishOutcome` (raw PNG body), `screenshot_discard()`, `set_screenshot_goes_to(goes_to: GoesTo)`. Editor window label `screenshot-editor`, URL `index.html#editor`, fits within 90% of the capture's display, centred there. Its close button and ⌘W call `discard`. ⌘⇧2 while editing emits `screenshot:finish-request` to the editor.

- [ ] **Step 1: Write the failing tests** in `session.rs`, with fake grabber and clipboard, a temp store and a fixed `now`:
  - `pick_in_clipboard_mode_copies_the_raw_png_at_once`
  - `pick_in_folder_mode_leaves_the_clipboard_alone`
  - `done_in_clipboard_mode_copies_the_annotated_png_and_sets_latest`
  - `done_in_folder_mode_saves_with_timestamped_name_and_falls_back_to_downloads` (custom folder missing)
  - `discard_deletes_the_capture_and_restores_the_clipboard`
  - `discard_leaves_a_newer_clipboard_alone` (the fake's change count bumped after pick)
  - `start_without_permission_asks_instead_of_picking` (`NeedsPermission`, `request_permission` called, no grab)
  - `start_while_editing_asks_the_editor_to_finish`
  - `discard_never_sets_latest`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement** `session.rs` and rewire `windows.rs` from the spike's direct path to `Session`. On `NeedsPermission`, open `PermissionPane::ScreenRecording` and show a notification: `SnapToCursor needs Screen Recording permission to take screenshots.`
- [ ] **Step 4: Run all tests and confirm they pass.**
- [ ] **Step 5: Commit** `feat(screenshot): session: editor handoff, Done to clipboard or folder, Esc leaves no trace`

### Task 6: Marks model and drawing (pure TypeScript)

**Files:**
- Create: `apps/settings/src/screenshot/marks.ts`, `apps/settings/src/screenshot/draw.ts`
- Test: `apps/settings/test/marks.test.ts`, `apps/settings/test/draw.test.ts`

**Interfaces:**
- Produces (`marks.ts`), with coordinates in image pixels:
  ```ts
  export type Color = "red" | "blue" | "green" | "black" | "white";
  export const COLORS: Record<Color, string>;           // the Global Constraints values
  export type Pt = { x: number; y: number };
  export type Box = { x: number; y: number; w: number; h: number };
  export type Mark =
    | { id: string; kind: "arrow"; from: Pt; to: Pt; both: boolean; color: Color }
    | { id: string; kind: "box"; rect: Box; color: Color }
    | { id: string; kind: "text"; at: Pt; text: string; color: Color }
    | { id: string; kind: "blur"; rect: Box };
  export type Doc = { marks: Mark[]; selected: string | null; lastColor: Color };
  export type Action =
    | { type: "add"; mark: Mark } | { type: "update"; mark: Mark } | { type: "delete"; id: string }
    | { type: "select"; id: string | null } | { type: "flip"; id: string } | { type: "toggleBoth"; id: string }
    | { type: "color"; id: string; color: Color };
  export function reduce(doc: Doc, a: Action): Doc;      // "color" also sets lastColor; "add" selects the new mark
  export class History { constructor(initial: Doc); get doc(): Doc; apply(a: Action): Doc; undo(): Doc; redo(): Doc }   // "select" is not an undo step
  export function hitTest(marks: Mark[], p: Pt, tolerance: number): string | null;   // topmost first; text uses its measured box via a passed-in measure fn
  ```
- Produces (`draw.ts`):
  ```ts
  export function strokeWidth(imageWidth: number): number;   // scales with the capture: max(4, round(imageWidth / 300))
  export function arrowGeometry(from: Pt, to: Pt, width: number, both: boolean): { shaft: [Pt, Pt]; heads: Pt[][] };
  export function drawDoc(ctx: CanvasRenderingContext2D, img: CanvasImageSource, marks: Mark[]): void;   // image, blurs, boxes, arrows, texts; each outlined
  export async function flatten(img: ImageBitmap, marks: Mark[]): Promise<Uint8Array>;   // PNG bytes via OffscreenCanvas
  ```

- [ ] **Step 1: Write the failing tests:**
  - `add_selects_the_new_mark`
  - `flip_swaps_from_and_to`
  - `toggle_both_flips_both`
  - `color_sets_last_color`
  - `delete_clears_selection`
  - `undo_redo_skip_selection`
  - `hit_test_prefers_the_topmost`
  - `hit_test_arrow_within_tolerance_of_the_shaft`
  - `arrow_head_points_at_to`
  - `both_has_two_heads`
  - `draw_order_is_image_blur_box_arrow_text` (a recording fake ctx)
  - `white_marks_get_a_dark_outline`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Blur uses `ctx.filter = "blur(<max(12, w/40)>px)"` over the clipped region of the image, drawn twice.
- [ ] **Step 4: Run them and confirm they pass.**
- [ ] **Step 5: Commit** `feat(screenshot): marks model, undo, hit-testing and drawing`

### Task 7: Editor window

**Files:**
- Create: `apps/settings/src/screenshot/Editor.tsx`, `apps/settings/test/Editor.test.tsx`
- Modify: `apps/settings/src/main.tsx` (`#editor`), `apps/settings/src/ui.tsx` (add `ClipboardIcon` and `FolderIcon`, the folder shape copied from `apps/phone/src/icons.tsx`)

**Interfaces:**
- Consumes: Task 6, and the commands and events from Task 5.
- Behaviour (spec §4–5, layout A from the mockups):
  - The image is fit to the window.
  - A floating bar at the bottom holds `Arrow · Text · Blur`, the `Clipboard | <folder>` toggle with the copy line under it, and `Done ↵`. The bar can be dragged.
  - Drag draws an arrow, ⇧-drag draws a box, double-click adds text, and in the Blur tool a drag draws a blur box.
  - Clicking a mark selects it. A selected mark can be dragged to move it, and its handles drag an arrow's ends or a box's corners.
  - A dark menu appears after drawing or when a mark is selected: swatches, ⇄ and ↔ for arrows, and delete.
  - Keys: Backspace and Delete delete the selection, ⌘Z / ⇧⌘Z undo and redo, Enter runs Done, Esc discards.
  - Done runs `flatten`, then `invoke("screenshot_done", bytes)`, and closes on `Copied` or `Saved`. `Failed` shows the message in the bar.

- [ ] **Step 1: Write the failing tests** (`invoke` and `listen` mocked; `flatten` mocked to return bytes):
  - `drag_draws_an_arrow_and_opens_its_menu`
  - `shift_drag_draws_a_box`
  - `double_click_adds_text_in_edit_mode`
  - `blur_tool_drag_adds_a_blur`
  - `backspace_deletes_the_selected_mark`
  - `cmd_z_undoes`
  - `menu_flip_and_both_and_color`
  - `enter_flattens_and_calls_screenshot_done`
  - `escape_calls_screenshot_discard`
  - `keys_while_typing_edit_the_text` (Enter ends the edit without Done, Esc ends the edit without discarding, Backspace deletes a character and keeps the mark)
  - `toggle_calls_set_screenshot_goes_to_and_changes_the_line`
  - `finish_request_event_runs_done`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement** `Editor.tsx`, styled with the app's Tailwind tokens: a white translucent rounded bar (backdrop blur, hairline border, soft shadow), a segmented tool group, the pill toggle shaped like the phone's `DestinationPicker`, and a `--color-cursor` Done button. The menu is a dark `#15171c` rounded strip.
- [ ] **Step 4: Run all tests, then try it in the dev build:** ⌘⇧2, mark it up, Done, and ⌘V into TextEdit and into a browser chat box.
- [ ] **Step 5: Commit** `feat(screenshot): annotation editor`

### Task 8: Settings, menu and shortcut changes

**Files:**
- Modify: `src/commands.rs`, `src/app.rs`, `src/screenshot/windows.rs`, `apps/settings/src/App.tsx`
- Test: `apps/settings/test/App.test.tsx`, unit tests in `commands.rs`

**Interfaces:**
- Produces:
  - `get_status` gains `screenshots: { supported: bool, permission: CapturePermission, shortcut: String, goes_to: GoesTo, shortcut_error: Option<String> }`.
  - Commands: `set_screenshot_shortcut(shortcut: String) -> Result<ScreenshotConfig, String>`. It unregisters the old shortcut and registers the new one; if registration fails it keeps the old one and returns `"That shortcut is in use by another app."`. `set_screenshot_goes_to` comes from Task 5.
  - A Settings group "Screenshots" with a "Shortcut" row (a recorder showing `⌘⇧2`) and a "Goes to" row (the same toggle as the editor). On unsupported macOS, the single line `Screenshots need macOS 14 Sonoma or later.`
  - The Permissions group gains a "Screen Recording" row like Accessibility, with the warning `Screen Recording is off, so SnapToCursor can't take screenshots.`
  - A menu item `Take Screenshot` with the shortcut shown as its accelerator, which calls `Session::start`. If the shortcut couldn't be registered at launch, `add_problem("Screenshot shortcut ⌘⇧2 is in use by another app")` is called, as for a taken port.

- [ ] **Step 1: Write the failing tests:**
  - `screenshots_group_shows_shortcut_and_goes_to`
  - `unsupported_mac_shows_the_one_line`
  - `screen_recording_off_warns_and_opens_settings`
  - `recording_a_new_shortcut_calls_set_screenshot_shortcut`
  - `shortcut_in_use_shows_the_error`
  - Rust: `taken_shortcut_keeps_the_old_one`, with the registrar behind a small trait so it can be faked.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run all tests and confirm they pass.**
- [ ] **Step 5: Commit** `feat(screenshot): Settings group, Screen Recording permission, menu item, shortcut change`

### Task 9: Docs and the Mac checklist

**Files:**
- Modify: `README.md`, `CHANGELOG.md` (`[Unreleased]`), `site/` (the features section)
- Create: `docs/checklist-results-<date>-screenshots.md`

- [ ] **Step 1: Write the docs.** README and site get a short "Screenshots (Mac)" section covering ⌘⇧2, window/area/screen, the editor marks, and Clipboard or folder. Add a CHANGELOG line.
- [ ] **Step 2: Build the release app with `scripts/build-mac.sh`** and leave launching it to the owner.
- [ ] **Step 3: Run the checklist with the owner** and record pass or fail per line:
  1. Two displays, one left of or above the main one.
  2. Retina and non-Retina.
  3. A full-screen app and a second Space.
  4. Marks on a dark and on a red background.
  5. ⌘V into Claude Code (terminal), Cursor, Slack, Mail and a browser chat box.
  6. Folder mode with a custom folder, then with that folder deleted.
  7. Esc after copying something else.
  8. The first run without Screen Recording permission.
  9. ⌘⇧2 while the editor is open.
  10. `get_latest_capture` from an agent.
- [ ] **Step 4: Commit** `docs: screenshots on the Mac`
