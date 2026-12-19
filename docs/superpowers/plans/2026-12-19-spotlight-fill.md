# Spotlight Fill Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A fourth Rectangle fill, Spotlight, that dims the image outside every spotlighted rectangle, live and in the saved PNG.

**Architecture:** `fill: "spotlight"` on `BoxMark`. `drawDoc` paints one shared dim right after Hide by intersecting one even-odd clip per spotlight; the box itself is drawn like a box with no fill. The mark menu gets a fourth button from `BOX_FILLS`.

**Tech Stack:** TypeScript, React, Canvas 2D, Vitest, Fluent (`locales/*/settings.ftl`).

**Spec:** `docs/superpowers/specs/2026-12-19-spotlight-fill-design.md`

## Global Constraints

- Dim colour: `rgba(0, 0, 0, 0.55)`, one fixed value.
- Dim covers only the image (`0, 0, frame.w, frame.h` in image pixels), painted after Hide, before highlights and every other mark.
- Order of fills everywhere: `["none", "tint", "solid", "spotlight"]`.
- New strings `editor-fill-spotlight` and `editor-fill-spotlight-hint` in every locale under `locales/` (en-XA is generated from en).
- Commands, from `apps/settings`: `node_modules/.bin/tsc --noEmit`, `node_modules/.bin/vitest run`.

## Review Focus

- Two overlapping spotlights: the overlap is lit, the outside dimmed once (one fill, two clips). Pinned in Task 1.
- A reverse-dragged spotlight (negative w/h): the hole is the normalized rectangle. Pinned in Task 1.
- A spotlight dragged partly off the image: the dim stays inside the image; no dim outside it on a grown export. Pinned in Task 1 (fill rect is the image).
- Clicking inside a spotlight does not select it; clicking its outline does. Pinned in Task 1.
- A remembered `spotlight` in localStorage is accepted on the next screenshot. Pinned in Task 2.

---

### Task 1: Model and painting

**Files:**
- Modify: `apps/settings/src/screenshot/marks.ts` (`BoxFill`, `BOX_FILLS`, `BoxMark.fill`, `hits` for box)
- Modify: `apps/settings/src/screenshot/draw.ts` (`drawDoc`; export `SPOTLIGHT_DIM`)
- Test: `apps/settings/test/draw.test.ts`, `apps/settings/test/marks.test.ts`

**Interfaces:**
- Produces: `BoxFill = "none" | "tint" | "solid" | "spotlight"`; `BoxMark.fill?: "tint" | "solid" | "spotlight"`; `export const SPOTLIGHT_DIM = "rgba(0, 0, 0, 0.55)"` in `draw.ts`.

- [ ] **Step 1: Failing tests** in a `describe("spotlight")` in `draw.test.ts`, using `fakeCtx`:
  - `the_outside_of_a_spotlight_is_dimmed_once_over_the_image_before_other_marks`: one spotlight `{x:10,y:20,w:-8,h:30}` plus an arrow; exactly one `fillRect` with fill `SPOTLIGHT_DIM`, args `[0, 0, 3000, 2000]` (the canvas); it comes after `image` and before the arrow's `stroke`; a `clip` with `"evenodd"` precedes it, and the `rect` calls before that clip include `[0,0,3000,2000]` and `[2,20,8,30]`.
  - `several_spotlights_share_one_dim`: two overlapping spotlights → one dim `fillRect`, two `evenodd` clips before it.
  - `a_spotlight_keeps_its_outline_on_both_sides_and_fills_nothing_inside`: no `fillRect` with a box colour; two `strokeRect` (halo `#ffffff`, then the colour).
  - `no_spotlight_no_dim`: a tint box only → no `fillRect` with `SPOTLIGHT_DIM`.
  - In `marks.test.ts`: `a_spotlight_is_hit_on_its_outline_not_inside` (hitTest at the centre → null; at the edge → its id).
- [ ] **Step 2:** Run `node_modules/.bin/vitest run test/draw.test.ts test/marks.test.ts`; expect the new tests to fail.
- [ ] **Step 3:** Implement. In `drawDoc`, after the Hide loop: if any spotlight, `save`; per spotlight `beginPath; rect(0,0,frame.w,frame.h); rect(normalized); clip("evenodd")`; `fillStyle = SPOTLIGHT_DIM; fillRect(0,0,frame.w,frame.h)`; `restore`. In the box loop, `tinted` becomes `m.fill === "tint" || m.fill === "solid"`. In `hits`, only tint/solid count as filled.
- [ ] **Step 4:** Rerun; all pass, plus `tsc --noEmit`.
- [ ] **Step 5:** Commit.

### Task 2: Menu, memory and strings

**Files:**
- Modify: `apps/settings/src/screenshot/Editor.tsx` (`fillNames`, fill swatch)
- Modify: `locales/{de,en,es,fr,ja,pt-BR,sv,zh-Hans}/settings.ftl`
- Test: `apps/settings/test/Editor.test.tsx`

**Interfaces:**
- Consumes: `BoxFill` with `"spotlight"`, `BOX_FILLS` from Task 1.

- [ ] **Step 1: Failing tests** next to `solid_is_the_third_fill_choice`:
  - `spotlight_is_the_fourth_fill_choice`: draw a rectangle; the button named "Spotlight" has a title containing "outside"; clicking it gives `painted()[0]` `{kind:"box", fill:"spotlight"}`, `aria-pressed="true"`, localStorage `box-fill` = `"spotlight"`; the next rectangle drawn is a spotlight too.
  - `a_new_screenshot_starts_rectangles_in_spotlight_when_it_was_last_picked`: localStorage `spotlight` → first rectangle has `fill: "spotlight"`.
- [ ] **Step 2:** Run `node_modules/.bin/vitest run test/Editor.test.tsx`; expect failures.
- [ ] **Step 3:** Implement: `fillNames.spotlight`; swatch for spotlight `{ border: 1.5px solid COLORS[boxColor], boxShadow: "0 0 0 2px rgba(0, 0, 0, 0.55)" }`. en strings: `Spotlight` / `Spotlight: dims everything outside the rectangle, so what is inside stands out`; translate into each locale.
- [ ] **Step 4:** Full `vitest run` and `tsc --noEmit` pass.
- [ ] **Step 5:** Commit.
