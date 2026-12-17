# Fewer Clipboard History Entries on GNOME Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** On GNOME, the screenshot editor stops its live clipboard copies, and Done with no marks copies the pick's own bytes, so Clipboard Indicator gets one entry for an unedited screenshot and two for an edited one.

**Architecture:** `ScreenshotClipboard` gains `honors_no_history()` (default `true`). `ScreenshotSession::copy_live` returns `Ok(())` without writing when it is `false`. The Linux clipboard answers from `XDG_CURRENT_DESKTOP` through a pure rule in `linux_rules`.

**Tech Stack:** Rust (Tauri app, `apps/desktop/src-tauri`).

**Spec:** `docs/superpowers/specs/2026-12-17-gnome-clipboard-history-design.md`

## Global Constraints

- macOS, Windows and KDE behavior unchanged.
- The pick still copies at once, and Done still copies; the `x-kde-passwordManagerHint` marker is still sent on GNOME.
- Recordings unchanged.
- Rust tests: `cargo test --lib` in `apps/desktop/src-tauri` (toolchain at `~/.cargo/bin`).

## Review Focus

- `XDG_CURRENT_DESKTOP` as a colon list in any case (`ubuntu:GNOME`, `GNOME-Classic:GNOME`, `gnome`) → GNOME; `GNOME-Flashback:GNOME` → GNOME. Pinned in Task 2's test.
- `XDG_CURRENT_DESKTOP` unset or empty → not GNOME (keep live copies). Pinned in Task 2's test.
- `KDE`, `X-Cinnamon`, `XFCE` → not GNOME. Pinned in Task 2's test.
- On GNOME, an edited Done must still copy the marked-up image, not the pick. Pinned in Task 1's test.
- On GNOME, Esc still puts the clipboard back. Pinned in Task 1's test.
- Marks drawn and then all deleted: Done has no marks, so it copies the pick's bytes. Pinned in Task 3's editor test.

---

### Task 1: Session skips live copies when the clipboard doesn't honor the marker

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/mod.rs` (trait)
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs` (`copy_live`, tests, `FakeClipboard`)

**Interfaces:**
- Produces: `ScreenshotClipboard::honors_no_history(&self) -> bool` with default body `true`.

- [ ] **Step 1: Write the failing test** in `session.rs` tests. Give `FakeClipboard` a field `ignores_marker: AtomicBool` and implement `honors_no_history` as `!ignores_marker`.

```rust
#[test]
fn where_history_ignores_the_marker_marking_up_copies_nothing() {
    let f = fixture();
    f.clipboard.ignores_marker.store(true, Ordering::SeqCst);
    let rec = pick(&f);
    let raw = std::fs::read(&rec.path).unwrap();
    f.session.copy_live(&annotated()).unwrap();
    assert_eq!(f.clipboard.pngs(), vec![raw]);
    let png = annotated();
    assert!(matches!(f.session.done(&png), FinishOutcome::Saved { .. }));
    assert_eq!(f.clipboard.pngs().last(), Some(&png));
    assert_eq!(f.clipboard.pngs().len(), 2);
}

#[test]
fn where_history_ignores_the_marker_esc_still_puts_the_clipboard_back() {
    let f = fixture();
    f.clipboard.ignores_marker.store(true, Ordering::SeqCst);
    pick(&f);
    f.session.copy_live(&annotated()).unwrap();
    f.session.discard();
    assert_eq!(f.clipboard.text().as_deref(), Some("before"));
}
```

- [ ] **Step 2: Run** `cargo test --lib where_history_ignores_the_marker` — expect a compile error (no `honors_no_history`).
- [ ] **Step 3: Add the trait method** (doc: "Whether clipboard history here leaves out writes marked [`History::Skip`]. Where it doesn't (GNOME's Clipboard Indicator), the editor makes no live copies."), and in `copy_live` return `Ok(())` before writing when `!self.clipboard.honors_no_history()`.
- [ ] **Step 4: Run** `cargo test --lib screenshot::` — expect all pass.
- [ ] **Step 5: Commit** `screenshot: no live copies where clipboard history ignores the marker`.

### Task 2: The Linux clipboard reports GNOME

**Files:**
- Modify: `apps/desktop/src-tauri/src/delivery/linux_rules.rs` (rule + test)
- Modify: `apps/desktop/src-tauri/src/screenshot/linux_clipboard.rs` (impl)

**Interfaces:**
- Produces: `pub fn desktop_is_gnome(xdg_current_desktop: Option<&str>) -> bool` in `linux_rules`: true when any `:`-separated entry equals `GNOME` case-insensitively.
- Consumes: `ScreenshotClipboard::honors_no_history` from Task 1.

- [ ] **Step 1: Write the failing test** `desktop_is_gnome_reads_xdg_current_desktop` in `linux_rules` tests: true for `GNOME`, `ubuntu:GNOME`, `GNOME-Classic:GNOME`, `GNOME-Flashback:GNOME`, `gnome`; false for `KDE`, `X-Cinnamon`, `XFCE`, `GNOME-Flashback` alone, `""`, and `None`.
- [ ] **Step 2: Run** `cargo test --lib desktop_is_gnome` — expect a compile error.
- [ ] **Step 3: Implement** `desktop_is_gnome`, and in `LinuxClipboard` implement `honors_no_history` as `!desktop_is_gnome(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())`.
- [ ] **Step 4: Run** `cargo test --lib desktop_is_gnome` on macOS (the rule compiles everywhere); the Linux impl compiles in CI and on the Omen.
- [ ] **Step 5: Commit** `linux: GNOME's clipboard history gets no live screenshot copies`, add a CHANGELOG line under the existing Fixed entry, push, and ask the Omen to check with Clipboard Indicator: unedited → 1 entry, edited → 2.

### Task 3: Done with no marks copies the image as picked

**Files:**
- Modify: `apps/desktop/src-tauri/src/screenshot/session.rs` (`done_unmarked`, test)
- Modify: `apps/desktop/src-tauri/src/screenshot/ui.rs` (`screenshot_done_unmarked` command, same follow-up as `screenshot_done`: `run_pending(&app, session, true)` unless failed)
- Modify: `apps/desktop/src-tauri/src/app.rs` (register the command)
- Modify: `apps/settings/src/screenshot/Editor.tsx` (`done`)
- Test: `apps/settings/test/Editor.test.tsx`

**Interfaces:**
- Produces: `ScreenshotSession::done_unmarked(&self) -> FinishOutcome`: reads the editing record's file (any source) and runs `finish(&bytes, false)`; `finish_unedited` keeps its Capture-only check and `editable = true`, sharing the file read.
- Produces: Tauri command `screenshot_done_unmarked() -> FinishOutcome`.

- [ ] **Step 1: Write the failing tests.** Rust: `done_unmarked_copies_the_saved_bytes` — pick, `done_unmarked()`, assert `Saved`, `clipboard.pngs().last()` and `remembered()` equal the file's bytes read before Done, and the card has no Edit button (as `done` does). Vitest: `done_with_no_marks_finishes_unmarked` — press Enter with no marks; expect one `screenshot_done_unmarked` call and no `screenshot_done`; and `done_after_deleting_every_mark_finishes_unmarked`.
- [ ] **Step 2: Run** `cargo test --lib done_unmarked` and `pnpm --filter @snaptocursor/settings test -- Editor` — expect failures.
- [ ] **Step 3: Implement** the session method, the command and its registration, and in `Editor.tsx` `done`: when `marks.length === 0`, `invoke<FinishOutcome>("screenshot_done_unmarked")` instead of flattening.
- [ ] **Step 4: Run** both test suites — expect all pass.
- [ ] **Step 5: Commit** `screenshot: Done with no marks copies the image as picked`.
