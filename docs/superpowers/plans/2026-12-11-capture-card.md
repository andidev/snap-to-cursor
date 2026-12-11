# Capture Card and Non-blocking Exports Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Recording exports run as background jobs that never block Record, and one corner card
reports every export and capture (recordings, screenshots, phone photos and videos) in place of
system notifications.

**Architecture:**
- `RecSession` replaces its single `Phase::Exporting` with a list of export jobs. Done spawns a
  job and returns the session to Idle, and each job has its own id, progress, cancel and end.
- A new `card` module has a pure `CardHub` (which cards show, what closing or ending does, when
  to fall back to a notification) and a `CardReporter`. The reporter drives one always-on-top,
  never-focused window (`#card`) and falls back to `Notifier` when the setting is off.
- The recording UI, the screenshot session and the phone server report to it.

**Tech Stack:** Rust (Tauri 2, tokio watch channels), React + Vitest (`apps/settings`), Fluent
(`locales/`).

**Spec:** `docs/superpowers/specs/2026-12-11-capture-card-design.md`

## Global Constraints

- Card window title: `SnapToCursor Card`, the constant `card::CARD_TITLE`.
- Card fade: 4000 ms after a finished state. Hover pauses it. At most 3 cards; the oldest goes first.
- Card copy follows the spec. Titles say "copied", the second line is `{ $folder } · { $file }`,
  only failures name what's missing, and no title says "pasted".
- Every new owner-facing string goes in `locales/<tag>/*.ftl` for all 8 tags in
  `locales/languages.json`: en, es, pt-BR, de, fr, ja, zh-Hans, sv. `en-XA` is derived from
  `locales/pseudo.json`, so add nothing there. Swedish copy comes from the spec's mock; the
  other languages are machine-translated, as in #100.
- No new dependencies.
- Commands on the owner's Mac:
  - Prefix cargo with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`.
  - Run pnpm as `npx -y pnpm@12.26.0`.
  - Bound every long command with `perl -e 'alarm 900; exec @ARGV' …`.
- `cargo fmt`, `cargo clippy --all-targets`, `pnpm typecheck` and `pnpm test` stay clean.

## Review Focus

1. **An export that ends while a newer take is recording or in the editor** must leave that
   take's phase alone: no jump to Idle and no editor closing. Test it in Task 1
   (`an_export_ending_mid_recording_leaves_the_phase`).
2. **Cancelling one of two running exports** must not cancel, overwrite or delete the other's
   files. Task 1 (`cancel_stops_only_that_job`) and its part-name check.
3. **A card closed mid-export, then the export fails:** the failure card comes back. If it
   succeeds instead, exactly one notification and no card. Task 3
   (`closed_progress_then_fail_shows_again`, `closed_progress_then_done_notifies_once`).
4. **The card must never appear in a screenshot or recording**, including the frozen macOS grab
   and the Windows exclusion. Task 4 (`own_windows_to_keep_drops_the_card`,
   `recording_excludes_the_card`).
5. **A phone capture arriving mid-recording with Paste at cursor on** must not send ⌘V. Task 7
   (`a_capture_while_recording_copies_but_does_not_paste`).

---

### Task 1: Export jobs in the recording session (Record never waits)

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/session.rs`:
  - `Phase` (remove `Exporting`);
  - `State` (lines ~177-198);
  - `ExportEnd`;
  - `done`/`done_locked`, `run_export`, `produce`, `still_exporting`, `cancel_export`,
    `retry_export`, `reopen_last`/`reopen_locked`, `export_progress`, `can_start`;
  - the tests that assert `Phase::Exporting`.
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs`:
  - callers of `done` (drop `goes_to`), `export_progress`, `cancel_export` and `retry_export`;
  - the `Phase::Exporting` arms in `apply`, `tick` and `on_record_shortcut`;
  - tests at ~2501, ~2601, ~2683, ~2697.
- Modify: `apps/desktop/src-tauri/src/recording/tray.rs`: the `Phase::Exporting` arm. Task 2
  rewrites it; here just delete the arm so it compiles.
- Modify: `apps/desktop/src-tauri/src/commands.rs`: the recording Done command, which no longer
  takes `goes_to`.
- Modify: `apps/settings/src/recording/state.tsx` (drop `"exporting"` from `Phase`) and
  `apps/settings/src/recording/VideoEditor.tsx` (stop sending `goesTo`).

**Interfaces:**
- Produces:
  - `pub type JobId = u64;`
  - `pub struct ExportStatus { pub id: JobId, pub format: Format, pub pct: u8, pub dir: PathBuf }`
    (`Debug, Clone, PartialEq, Eq, Serialize`).
  - `RecSession::exports(&self) -> Vec<ExportStatus>`, oldest first.
  - `RecSession::done(&self, format: Format) -> anyhow::Result<JobId>`.
  - `RecSession::cancel_export(&self, id: JobId)`.
  - `RecSession::retry_export(&self, dir: &Path) -> anyhow::Result<JobId>`, which reopens that
    take and exports it again in its own format.
  - `RecSession::retry_as_mp4(&self, dir: &Path) -> anyhow::Result<JobId>`.
  - `RecSession::reopen(&self, dir: &Path) -> anyhow::Result<EditorInit>`.
  - `ExportEnd { pub gen: u64, pub job: Option<JobEnd> }` with
    `pub struct JobEnd { pub id: JobId, pub dir: PathBuf, pub format: Format, pub export: Export, pub note: Option<(String, String)>, pub file: Option<PathBuf> }`.
    `note` is today's (title, body) toast. `file` is the saved copy (the folder path the user
    can reveal), or `None` when it wasn't saved.
  - `can_start()` is `supported && phase == Idle` and ignores exports.
- `run_export` no longer calls `notifier.notify` or `set_phase`. The UI reports ends (Task 5).
  `cancel_export` doesn't touch the phase either.

- [ ] **Step 1: Write the failing tests** in `session.rs` `mod tests`, reusing the existing
  fixture and fake recorder (search for `fn fixture`/`Rec` helpers near line 1580):
  - `done_returns_to_idle_at_once`: after stop + `done(Format::Gif)`,
    `assert_eq!(r.s.phase(), Phase::Idle)` and `assert!(r.s.can_start())`;
    `assert_eq!(r.s.exports().len(), 1)` while the fake export is held.
  - `a_recording_starts_while_an_export_runs`: hold the first export (the existing gate the
    cancel tests use), start and stop a second take, and assert `Phase::Editing` for the second.
  - `an_export_ending_mid_recording_leaves_the_phase`: hold export A, start take B so it's
    Recording, release A, wait for `export_ends()`, then `assert_eq!(r.s.phase(), Phase::Recording)`.
  - `cancel_stops_only_that_job`: two held jobs. `cancel_export(a)`, release both. Job A ends
    `Failed { reason: "cancelled" }` and job B ends `Ready`, and B's folder holds `video.gif`
    while no `*.part*` remains in either.
  - `export_end_names_job_dir_and_note`: an ended job has `JobEnd.dir == take dir`,
    `note.0 == "Recording copied and saved"`, and `file.is_some()`.
  - `retry_export_by_dir`: a failed job's dir can be retried, and the new end is `Ready`.
  - `retry_as_mp4_exports_mp4`: a failed GIF job's dir retried with `retry_as_mp4` ends `Ready`,
    with `JobEnd.format == Format::Mp4`.
- [ ] **Step 2: Run the tests and see them fail**
  Run: `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"; perl -e 'alarm 900; exec @ARGV' cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml recording::session`
  Expected: compile errors (`exports`, `JobEnd` and `JobId` are missing).
- [ ] **Step 3: Implement.**
  - In `State`, replace `export_gen`, `progress` and `goes_to` with
    `jobs: Vec<Job>` (`struct Job { id: JobId, dir: PathBuf, format: Format, pct: u8, cancelled: bool }`)
    and `next_job: JobId`. Keep `last` (Edit Last Capture) and `exports: Vec<JoinHandle<()>>`.
  - The `eg` that `run_export`, `produce`, `part_names` and `still_exporting` use becomes the job
    id, so part names stay unique per job.
  - `still_exporting(id)` is true while the job is listed and not `cancelled`.
  - The commit step in `produce` checks the same thing under the lock.
  - `run_export` removes its job from `jobs` and sends `ExportEnd` with `JobEnd`.
  - `cancel_export` marks the job `cancelled`, writes the "cancelled" record as today, removes
    the job and sends its end.
  - Remove `Phase::Exporting` and the `goes_to` parameter. The `let _ = goes_to;` in `produce`
    goes too.
- [ ] **Step 4: Update the UI side so it compiles.**
  - `ui.rs`: drop the `Phase::Exporting` arms and pass `pct` from `exports()`. Task 2 gives the
    tray its real model.
  - `commands.rs` and `VideoEditor.tsx`: call Done without `goes_to`.
  - `state.tsx`: remove `"exporting"`.
  - Fix the old tests that asserted `Exporting`: assert `exports()` instead.
- [ ] **Step 5: Run the tests and see them pass**
  Run the Step 2 command, then `… cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml recording`.
  Then run `npx -y pnpm@12.26.0 typecheck`.
  Expected: all pass.
- [ ] **Step 6: Commit** `git commit -m "Run recording exports as jobs, so Record never waits"`

### Task 2: Tray title and menu per export job

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/tray.rs`: `menu_model`, ids, `label`, tests ~387-460.
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs`: `tray_title`, `tray_update`,
  `refresh_tray`, `tick`, `is_menu_id`, `on_menu`, tests ~2910.
- Modify: `locales/*/desktop.ftl` (8 languages).

**Interfaces:**
- Consumes: `ExportStatus`, `RecSession::exports`, `cancel_export(id)` from Task 1.
- Produces:
  - `menu_model(phase: Phase, supported: bool, elapsed_ms: u64, exports: &[ExportStatus], failed: bool, mic: Option<bool>) -> Vec<MenuItem>`.
  - `tray_title(phase: Phase, elapsed_ms: u64, exports: &[ExportStatus], failed: bool) -> Option<String>`.
  - Menu id `rec-cancel-export:{id}`, built by `tray::cancel_export_id(id: JobId) -> String`
    and parsed by `tray::parse_cancel_export(id: &str) -> Option<JobId>`.
  - `MenuItem.id` becomes `String` if it is `&'static str` today.
- Strings (replacing `rec-menu-exporting`, which is deleted in all languages):
  - `rec-menu-making = Making { $format } · { $percent }%` (sv:
    `Gör { $format } · { $percent } %`);
  - `rec-menu-cancel-export = Cancel Export` (sv: `Avbryt export`).

- [ ] **Step 1: Write the failing tests.**
  - In `tray.rs`, `exports_get_a_header_and_cancel_each`: with two exports (GIF 37, MP4 12) and
    `Phase::Idle`, the model holds the headers "Making GIF · 37%" and "Making MP4 · 12%", each
    followed by `cancel_export_id` for that job, and `RECORD_SCREEN` is enabled.
  - In `tray.rs`, `recording_menu_keeps_exports`: while `Phase::Recording` with one export, the
    Stop item is still first, and the export header comes after the recording lines.
  - In `ui.rs`, `tray_title_prefers_the_recording_time`:
    - `tray_title(Recording, 4000, &[gif37], false) == Some("● 0:04")`;
    - `tray_title(Idle, 0, &[gif37], false) == Some("GIF 37%")`;
    - with two exports the newest wins;
    - `tray_title(Idle, 0, &[], true) == Some("⚠︎")`.
  - `cancel_id_round_trips`: `parse_cancel_export(&cancel_export_id(7)) == Some(7)`.
- [ ] **Step 2: Run them and see them fail** (`cargo test … recording::tray recording::ui`).
- [ ] **Step 3: Implement.**
  - `tick` refreshes the tray whenever `exports()` is non-empty or changed, whatever the phase.
  - `on_menu` routes ids starting with `rec-cancel-export:` to `cancel_export`.
  - Format names come from `Format` as `GIF`, or `MP4`/`WEBM` from `recorder.video_ext()`.
  - Add the strings in all 8 languages.
- [ ] **Step 4: Run them and see them pass**, plus `npx -y pnpm@12.26.0 --filter @snaptocursor/i18n test`.
- [ ] **Step 5: Commit** `git commit -m "Tray: one line and Cancel per export; Record stays enabled"`

### Task 3: Card model and hub (pure)

**Files:**
- Create: `apps/desktop/src-tauri/src/card/mod.rs`, registered in `lib.rs`.

**Interfaces:**
- Produces (all `Debug, Clone, PartialEq, Serialize`, with serde `rename_all = "snake_case"`):
  - `pub const CARD_TITLE: &str = "SnapToCursor Card";`
  - `pub enum CardKind { Screenshot, Photo, Video, Recording }`
  - `pub enum CardStatus { Progress { pct: u8 }, Done, Held, Failed }`. `Held` means "copied,
    not pasted while you record".
  - `pub enum CardAction { CancelExport { job: u64 }, TryAgain { dir: PathBuf }, SaveAsMp4 { dir: PathBuf }, OpenInEditor { dir: PathBuf }, Paste { capture: PathBuf } }`
  - `pub struct Card { pub id: String, pub kind: CardKind, pub status: CardStatus, pub title: String, pub detail: String, pub file: Option<PathBuf>, pub thumb: Option<PathBuf>, pub actions: Vec<CardAction>, pub hint: Option<String>, pub display: Option<u32> }`.
    `hint` is the localized click hint ("Click to show in Finder"), set only when `file` is.
    Ids: `rec-{job}` for exports, and the capture's file stem for the others.
  - `pub enum Effect { Show(Vec<Card>), Notify { title: String, body: String }, None }`
  - `pub struct CardHub { cards: Vec<Card>, closed: BTreeSet<String> }` with:
    - `pub fn report(&mut self, card: Card, enabled: bool) -> Effect`
    - `pub fn close(&mut self, id: &str) -> Vec<Card>`, which hides the card and remembers that
      it was closed
    - `pub fn expire(&mut self, id: &str) -> Vec<Card>`, which hides it without remembering
    - `pub fn cards(&self) -> Vec<Card>`
- Rules for `report`:
  - With `enabled == false`, `Done`, `Held` and `Failed` give `Notify` with the card's title and
    detail, and `Progress` gives `None`.
  - With `enabled == true`, it upserts by id (replacing in place, keeping position), keeps at
    most 3 cards (dropping the oldest) and returns `Show`.
  - The exception is an id in `closed`. A `Progress` card gives `None`. A `Done` or `Held` card
    gives `Notify` and forgets the id. A `Failed` card forgets the id and shows.

- [ ] **Step 1: Write the failing tests** in `card/mod.rs` `mod tests`:
  - `progress_then_done_updates_in_place`
  - `fourth_card_drops_the_oldest`
  - `disabled_notifies_only_on_end`
  - `closed_progress_then_done_notifies_once`: a second `Done` for the same id shows a card
    again, because the id is no longer in `closed`.
  - `closed_progress_then_fail_shows_again`
  - `expire_forgets_without_closing`
- [ ] **Step 2: Run them and see them fail** (`cargo test … card::`).
- [ ] **Step 3: Implement `CardHub`.**
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit** `git commit -m "Card hub: which capture cards show, and when a notification stands in"`

### Task 4: Card window, reporter, commands and page

**Files:**
- Create: `apps/desktop/src-tauri/src/card/ui.rs`
- Create: `apps/settings/src/card/Card.tsx`, `apps/settings/src/card/fade.ts`,
  `apps/settings/src/card/fade.test.ts`
- Modify:
  - `apps/settings/src/main.tsx` (route `#card`);
  - `apps/desktop/src-tauri/src/app.rs` (build the reporter and register the commands);
  - `apps/desktop/src-tauri/src/delivery/mod.rs` (`DeliveryConfig.card: bool`, serde default
    `true`);
  - `apps/desktop/src-tauri/src/screenshot/macos_grab.rs` (`own_windows_to_keep`);
  - `apps/desktop/src-tauri/src/recording/session.rs` (exclude list ~545 and test ~1861);
  - `apps/desktop/src-tauri/src/screenshot/ui.rs` (`start` hides cards, `hide_overlays`
    reshows them);
  - `locales/*/settings.ftl` (8 languages).

**Interfaces:**
- Consumes: `CardHub`, `Card`, `Effect`, `CARD_TITLE` (Task 3), `Notifier`, `DeliverySettings`,
  `Delivery`.
- Produces:
  - `pub trait Reporter: Send + Sync { fn report(&self, card: Card); }`
  - `pub struct CardReporter`, built by
    `CardReporter::new(app: AppHandle, delivery: Arc<DeliverySettings>, notifier: Arc<dyn Notifier>, deliverer: Arc<dyn Delivery>) -> Arc<CardReporter>`,
    implementing `Reporter`. It is stored in Tauri state.
  - `pub fn hide_for_capture(app: &AppHandle)` and `pub fn after_capture(app: &AppHandle)`.
  - Event `card://cards` with payload `Vec<Card>`.
  - Commands:
    - `card_list() -> Vec<Card>`;
    - `card_close(id: String)`;
    - `card_expire(id: String)`;
    - `card_open(id: String)`, which reveals `file` (macOS `open -R`, Windows
      `explorer /select,`, Linux the `org.freedesktop.FileManager1.ShowItems` D-Bus call with
      `xdg-open` on the folder as fallback);
    - `card_act(id: String, action: CardAction) -> Result<(), String>`. Task 5 and Task 7 fill
      in the recording and phone actions; here it dispatches through
      `trait CardActions: Send + Sync { fn act(&self, action: &CardAction) -> Result<(), String>; }`,
      set later with `CardReporter::set_actions(Arc<dyn CardActions>)`.
  - Front end:
    - `fade.ts` exports `FADE_MS = 4000` and
      `fadeDeadline(status: CardStatus, shownAt: number, hoveredMs: number): number | null`,
      which is `null` for `progress` and `failed`.
    - `Card.tsx` renders the stack: thumbnail (`convertFileSrc(thumb)`), title, detail, progress
      bar, action buttons, and a ✕ that calls `card_close`.
    - Clicking the card body calls `card_open`. It expires a card when its deadline passes, and
      pauses the fade on hover.
    - The ✕ is a plain glyph inside the card's top-right corner, 22 px square, with no border,
      circle or shadow of its own. It's muted at rest and gets a faint background on hover. It
      needs an `aria-label` from `card-close`.
- Window: built like `build_control` in `recording/ui.rs`:
  - label `card`, title `CARD_TITLE`;
  - decorations off, transparent, always on top, skip taskbar, `focused(false)`, visible on all
    workspaces, `accept_first_mouse(true)`;
  - 300 × (n × 104 + 16) logical px, placed 14 px in from the bottom-right of the work area of
    the display in `card.display` (the main display when `None`).
  - On Windows and Linux, hide it with `crate::hidden::hide`. On macOS, use `shrink_hidden`.
- Strings, all 8 languages:
  - `card-close = Close` (sv: `Stäng`);
  - `card-show-in-folder = Click to show in { $fileManager }` (sv:
    `Klicka för att visa i { $fileManager }`);
  - `settings-capture-card = Show a card after each capture` (sv:
    `Visa ett kort efter varje skärmdump och inspelning`);
  - `settings-capture-card-detail = Instead of a notification. Click it to find the file.` (sv:
    `I stället för en notis. Klicka på det för att hitta filen.`).

  `$fileManager` is `Finder`, `File Explorer` or `Files`, chosen per OS in Rust by
  `card::ui::show_in_folder_hint() -> String`. Every reporter sets the card's `hint` with it when
  `file` is set. These names stay in English: they are product names.
- Settings UI: in `App.tsx`, a switch row under "Paste at cursor" (same markup as lines
  668-685), id `capture-card`, bound through a new command `set_capture_card(on: bool)` in
  `commands.rs` that saves `DeliveryConfig.card`.

- [ ] **Step 1: Write the failing tests.**
  - In `macos_grab.rs`, `own_windows_to_keep_drops_the_card`: a listed own window titled
    `CARD_TITLE` is not in the kept indexes.
  - In `session.rs`, `recording_excludes_the_card`: the exclude list holds `CARD_TITLE`.
  - In `delivery/mod.rs`, `old_delivery_json_turns_the_card_on`: a config JSON without `card`
    loads with `card == true`.
  - `fade.test.ts`:
    - `fadeDeadline("done", 1000, 0) === 5000`;
    - `fadeDeadline("done", 1000, 700) === 5700`;
    - `fadeDeadline("progress", 1000, 0) === null`.
- [ ] **Step 2: Run them and see them fail**
  (`cargo test … screenshot::macos_grab recording::session delivery`,
  `npx -y pnpm@12.26.0 --filter @snaptocursor/settings test`).
- [ ] **Step 3: Implement the window, reporter, commands, page, setting and strings.**
- [ ] **Step 4: Run them and see them pass**, plus `npx -y pnpm@12.26.0 typecheck` and the i18n test.
- [ ] **Step 5: Commit** `git commit -m "Capture card window, reporter and setting"`

### Task 5: Recording exports report to the card

**Files:**
- Modify: `apps/desktop/src-tauri/src/recording/ui.rs`: `follow_exports`, `tick`,
  `after_failure`, the `Recording` struct, `ExportFollower`.
- Modify: `locales/*/desktop.ftl` (8 languages).

**Interfaces:**
- Consumes:
  - `JobEnd`, `ExportStatus`, `retry_export(dir)`, `retry_as_mp4(dir)`, `reopen(dir)` and
    `cancel_export(id)` from Task 1;
  - `Reporter`, `Card`, `CardActions` from Tasks 3 and 4.
- Produces:
  - `fn export_card(status: &ExportStatus, video_ext: &str, folder: &str) -> Card`, a
    `Progress` card with the `CancelExport` action;
  - `fn end_card(end: &JobEnd, video_ext: &str) -> Card`:
    - `Ready` gives `Done`, titled `rec-card-copied` (`{ $format } copied`), with `file` and
      `detail = "{folder} · {file}"`;
    - `Failed` (not "cancelled") gives `Failed`, titled with the existing
      `rec-save-failed-title`, with the reason as detail and the actions `TryAgain`,
      `OpenInEditor`, plus `SaveAsMp4` for a GIF;
    - "cancelled" gives no card. The hub closes it: call `CardHub::expire`.
  - `RecordingActions` implementing `CardActions` for the three recording actions and
    `CancelExport`. `TryAgain` and `OpenInEditor` open the editor as `after_failure` does today.
- Strings, all 8 languages:
  - `rec-card-making = Making { $format }…` (sv: `Gör { $format }…`);
  - `rec-card-then = Then copied, and saved to { $folder }` (sv:
    `Kopieras sedan och sparas i { $folder }`);
  - `rec-card-copied = { $format } copied` (sv: `{ $format } kopierad`);
  - `rec-card-save-as-mp4 = Save as MP4` (sv: `Spara som MP4`).
- The tray's `failed` flag and the Try again and Open in editor menu items stay, now keyed to the
  last failed job's dir.
- With the card setting off, the hub's `Notify` reproduces today's `rec-copied-and-saved` toast.
  Use `JobEnd.note` as title and body for `Done`, so the off path is unchanged.

- [ ] **Step 1: Write the failing tests** in `ui.rs`:
  - `end_card_for_a_gif`: a Ready GIF `JobEnd` gives a `Done` card titled "GIF copied", with
    `file` set and a detail containing " · ".
  - `failed_gif_offers_mp4`: a `Failed` GIF has the actions `[TryAgain, OpenInEditor, SaveAsMp4]`,
    and an MP4 has no `SaveAsMp4`.
  - `cancelled_end_gives_no_card`.
  - `export_card_shows_progress_and_cancel`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
  - `tick` reports an `export_card` per job whenever its pct changes.
  - `follow_exports` reports the `end_card`, or expires the card for a cancel.
  - Register `RecordingActions` with `set_actions`. Each action is dispatched by its own type,
    so the phone's `Paste` (Task 7) goes through the same `CardActions` composite.
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit** `git commit -m "Recording exports show on the card"`

### Task 6: Screenshots report to the card

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs`: the `Session` struct (~227), the
  notify sites at ~695, ~699, ~744 and ~769, and their tests.
- Modify: `apps/desktop/src-tauri/src/screenshot/ui.rs` (`setup` passes the reporter).
- Modify: `locales/*/desktop.ftl` (8 languages).

**Interfaces:**
- Consumes: `Reporter`, `Card`, `CardKind::Screenshot`.
- Session gains a `reporter: Arc<dyn Reporter>` field next to `notifier`. Tests use a
  `FakeReporter(Mutex<Vec<Card>>)`.
- Cards:
  - copied and saved: `Done`, `card-shot-copied` ("Screenshot copied"), detail
    `{folder} · {file}`, `file` the saved path, `thumb` the same path;
  - copied, not saved: `Failed`, title `shot-copied-not-saved`, detail the reason;
  - saved, not copied: `Failed`, title `shot-saved-not-copied`;
  - saved beside an opened image: `Done`, title `shot-image-saved`, detail `{folder} · {file}`.
  - The card's `display` is the display the pick was on.
- Strings, all 8 languages: `card-shot-copied = Screenshot copied` (sv: `Skärmdump kopierad`).
  `card-place = { $folder } · { $file }` is not localized differently, but add it in every
  language so the format is in one place.

- [ ] **Step 1: Update the tests first.** The existing tests that check `notifier` notes after
  Done now check `reporter` cards:
  - `done_copies_and_saves_the_annotated_png_and_sets_latest` also asserts one `Done` card titled
    "Screenshot copied", with `file == Some(saved path)`.
  - The copy-fails and save-fails tests assert `Failed` cards with the existing titles.
- [ ] **Step 2: Run them and see them fail** (`cargo test … screenshot::session`).
- [ ] **Step 3: Implement**: replace the four `notifier.notify` calls with `reporter.report`.
  `save_to_folder` needs the saved file's real path. Use the path `delivery::save` writes
  (extend its result with `saved: Option<PathBuf>` if it lacks one, and test that in
  `delivery/mod.rs`).
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit** `git commit -m "Screenshots show on the card"`

### Task 7: Phone captures report to the card; no paste while recording

**Files:**
- Modify: `apps/desktop/src-tauri/src/phone_server.rs`: `PhoneState` (~167), the upload handler
  (~880-947), and the test fixture that builds `PhoneState`.
- Modify: `apps/desktop/src-tauri/src/app.rs`, which wires `reporter` and `recording_busy`.
- Modify: `locales/*/desktop.ftl` (8 languages).

**Interfaces:**
- Consumes: `Reporter`, `Card`, `CardKind::{Photo, Video}`, `CardStatus::Held`,
  `CardAction::Paste`, `CardActions`.
- `PhoneState` gains:
  - `reporter: Arc<dyn Reporter>`;
  - `recording_busy: Arc<dyn Fn() -> bool + Send + Sync>`, which is true when the recording
    phase is Ready, Countdown, Recording or Paused.
- Busy with `mode == Paste`: deliver with a copy of `cfg` in `DeliveryMode::Folder` (copy and
  save, no paste). Report a `Held` card with `CardAction::Paste { capture: record.path }`.
- `PhoneActions` implements `CardActions` for `Paste`, which calls `deliverer.paste` with a
  `PasteInput` rebuilt from the stored capture.
- Cards: `Done` titled `card-photo-copied` or `card-video-copied`, with detail
  `{folder} · {file}`, `file` the saved path and `thumb` the agent JPEG for photos. A failed
  delivery gives `Failed` with the delivery message.
- Strings, all 8 languages:
  - `card-photo-copied = Photo from { $device } copied` (sv: `Foto från { $device } kopierat`);
  - `card-video-copied = Video from { $device } copied` (sv: `Video från { $device } kopierad`);
  - `card-held = Not pasted while you record. It's on the clipboard.` (sv:
    `Klistras inte in medan du spelar in. Den ligger i urklipp.`);
  - `card-paste = Paste` (sv: `Klistra in`).

  `$device` is the paired phone's name as stored by the pairing. Use `"phone"` when it's unknown.

- [ ] **Step 1: Write the failing tests** in `phone_server.rs` tests, using the fake deliverer
  that counts paste and copy calls:
  - `a_capture_while_recording_copies_but_does_not_paste`: with `recording_busy` true and Paste
    mode, it gives 0 pastes, 1 copy and one `Held` card with a `Paste` action.
  - `a_capture_when_idle_pastes_and_reports_done`: 1 paste and one `Done` card titled
    "Photo from … copied".
  - `a_video_capture_reports_a_video_card`.
- [ ] **Step 2: Run them and see them fail** (`cargo test … phone_server`).
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit** `git commit -m "Phone captures show on the card; no paste while recording"`

### Task 8: Remove the Goes to leftovers, and verify end to end

**Files:**
- Delete: `apps/settings/src/screenshot/GoesToToggle.tsx`. Move its `GoesTo` type into
  `App.tsx`'s settings types only if JSON parsing still needs it; otherwise drop the
  `goes_to` fields from the TS types in `App.tsx`, `Editor.tsx` and `VideoEditor.tsx`.
- Modify: `apps/settings/src/ui.tsx`: remove `ClipboardIcon`/`FolderIcon` if nothing else uses
  them.
- Modify:
  - `apps/desktop/src-tauri/src/commands.rs` and `app.rs`: remove `set_recording_goes_to`;
  - `apps/desktop/src-tauri/src/screenshot/ui.rs`: remove `set_screenshot_goes_to`;
  - `screenshot/settings.rs` and `recording/settings.rs`: keep the `goes_to` fields (serde
    compatibility), marked `/// Ignored since 0.6: everything is copied and saved.`;
  - `locales/*/settings.ftl`: delete keys that are no longer used (`editor-goes-to`,
    `editor-clipboard` and any Goes to hints) in all 8 languages.
- Create: `docs/checklist-results-2026-12-1x-capture-card.md` with the manual run's results.

- [ ] **Step 1: Remove the leftovers.** Then run `rg -n "goes_?to|GoesTo|editor-goes-to|editor-clipboard" apps locales`.
  Expected: only the two ignored settings fields and their compatibility tests.
- [ ] **Step 2: Run the whole suite.**
  Run: `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"; perl -e 'alarm 1800; exec @ARGV' npx -y pnpm@12.26.0 test`
  Then run `cargo clippy --all-targets` and `cargo fmt --check` in `apps/desktop/src-tauri`.
  Expected: all clean.
- [ ] **Step 3: Manual check in the dev app** (`npx -y pnpm@12.26.0 dev`). Record each item in
  the checklist file:
  1. Record a 10 s GIF and press Done. The editor closes, a progress card shows with Cancel, and
     the tray shows "GIF n%".
  2. Start a new recording at once. It works, and the tray shows "● m:ss".
  3. Close the card mid-export. When the export ends, one notification appears and no card.
  4. Take a screenshot while a card is showing. The card is not in the image.
  5. Screenshot alone: a "Screenshot copied" card with `{folder} · {file}`. Clicking it shows
     the file in Finder, and it fades after about 4 s.
  6. Send a photo from the phone while recording. It isn't pasted, a Held card appears, and
     Paste pastes it.
  7. Turn the setting off. Notifications are back and no card shows.
  8. Switch the language to Svenska and check the card copy against the spec.
- [ ] **Step 4: Commit** `git commit -m "Drop the unused Goes to setting; capture card checklist"`
