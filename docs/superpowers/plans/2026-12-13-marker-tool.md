# Marker tool (highlighter pen) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Marker tool (key M) in the screenshot editor that draws a translucent band over text, readable on light and dark screenshots.

**Architecture:** A highlight is a pencil mark with `highlighter: true`. The model, reducer and hit-testing live in `marks.ts`; the per-stroke blend (multiply on light ground, screen on dark) is a small pure module `marker.ts` plus one pixel read; `draw.ts` paints highlights in their own pass right after Hide; `gesture.ts` builds the mark (⇧ = straight); `Editor.tsx` adds the tool, the remembered marker colour and the menu rules.

**Tech Stack:** TypeScript, React, Canvas 2D, Vitest (`pnpm --filter settings test`, run from the repo root; see the dev-environment memory for the PATH and `npx pnpm` notes).

**Spec:** `docs/superpowers/specs/2026-12-13-marker-tool-design.md`

## Global Constraints

- Tool key **M**, between Pencil and Hide; Hide keeps H.
- Colours for highlights: yellow, green, blue, red (`MARKER_COLORS`); default **yellow**; remembered in local storage under `snaptocursor.editor.marker-color`, separately from the shared `lastColor`.
- Band heights: S **14**, M **20**, L **28** points, × density.
- No white halo on highlights; butt caps, round joins; one path drawn once per stroke.
- Highlights are drawn right after Hide and before every other mark; the Done export uses the same `drawDoc`.
- Blend per stroke from the image + Hide only (not other highlights), pixels inside the image only: mostly light → `multiply`, mostly dark → `screen`.
- Every new string in all eight `locales/*/settings.ftl` (de, en, es, fr, ja, pt-BR, sv, zh-Hans).

## Review Focus

- **A stroke half off the image** (drawn into the room around it): sampling must ignore the transparent part and the export must grow to include the band, not just its centre line. Tests in Tasks 2 and 4.
- **Recolouring a mixed selection to black or white**: highlights keep their colour, the other marks change. Tests in Tasks 1 and 5.
- **A highlight over a Hide area, and an arrow over a highlight**: clicks pick the highlight, then the arrow. Test in Task 1.
- **A plain click with the Marker** (no drag): no mark is added, as with Pencil. Test in Task 5.
- **A canvas that can't read pixels** (the test fake, a failed `getImageData`): drawing falls back to multiply and never throws. Test in Task 2.

---

### Task 1: Model, reducer and hit-testing

**Files:**
- Modify: `apps/settings/src/screenshot/marks.ts`
- Test: `apps/settings/test/marks.test.ts`

**Interfaces:**
- Produces:
  - `PencilMark = { id; kind: "pencil"; points: Pt[]; color: Color; size?: Size; highlighter?: true }`
  - `isHighlight(m: Mark): m is PencilMark & { highlighter: true }`
  - `MARKER_COLORS: Color[] = ["yellow", "green", "blue", "red"]`
  - `MARKER_PT: Record<Size, number> = { s: 14, m: 20, l: 28 }`
  - `markerWidth(density: number, size: Size = "m"): number` (= `MARKER_PT[size] * density`, rounded to hundredths)
  - `Doc.lastMarker?: Color` (the next highlight's colour; undefined means yellow)
  - `hitTest(marks, p, tolerance, measureText, density = 1)`

- [ ] **Step 1: Write the failing tests** (in `marks.test.ts`, a new `describe("highlights")`):

```ts
const hl: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 50 }, { x: 100, y: 50 }], color: "yellow", highlighter: true };

it("adding_a_highlight_sets_last_marker_not_last_color", () => {
  const d = reduce({ ...empty, lastColor: "red" }, { type: "add", mark: { ...hl, color: "green" } });
  expect(d.lastMarker).toBe("green");
  expect(d.lastColor).toBe("red");
});
it("recolouring_a_highlight_sets_last_marker_only", () => {
  const d = reduce({ ...empty, marks: [hl, arrow] }, { type: "color", id: "h", color: "blue" });
  expect(d.lastMarker).toBe("blue");
  expect(d.lastColor).toBe("red");
});
it("a_highlight_ignores_black_and_white", () => {
  const d = reduce({ ...empty, marks: [hl] }, { type: "all", actions: [{ type: "color", id: "h", color: "black" }] });
  expect((d.marks[0] as { color: string }).color).toBe("yellow");
  expect(d.lastMarker).toBeUndefined();
});
it("a_highlight_is_hit_within_half_its_band", () => {
  // Medium band at density 2 is 40 px: hit at 20 + tolerance from the line, missed beyond.
  expect(hitTest([hl], { x: 50, y: 50 + 22 }, 4, measure, 2)).toBe("h");
  expect(hitTest([hl], { x: 50, y: 50 + 25 }, 4, measure, 2)).toBeNull();
});
it("other_marks_win_over_a_highlight_and_a_highlight_wins_over_hide", () => {
  const hide: Mark = { id: "x", kind: "blur", rect: { x: 0, y: 0, w: 100, h: 100 } };
  const a: Mark = { ...arrow, from: { x: 0, y: 50 }, to: { x: 100, y: 50 } };
  expect(hitTest([a, hl], { x: 50, y: 50 }, 4, measure)).toBe("a"); // arrow drawn first, still on top
  expect(hitTest([hl, hide], { x: 50, y: 50 }, 4, measure)).toBe("h"); // hide drawn later, still under
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter settings test -- marks` — Expected: FAIL (`highlighter` not in the type, `lastMarker` undefined, hit order wrong).

- [ ] **Step 3: Implement in `marks.ts`**

- The type, `isHighlight`, `MARKER_COLORS`, `MARKER_PT`, `markerWidth` and `Doc.lastMarker` as in Interfaces.
- `reduce`: on `add` and `update`, a highlight's colour goes to `lastMarker` and leaves `lastColor`; size still goes to `lastSize`. On `color`, a highlight given black or white is left unchanged and nothing is remembered; a highlight given another colour sets `lastMarker`; other marks set `lastColor` as today.
- `hitTest`: look in three passes, each from the last mark to the first: marks that are neither highlights nor Hide; then highlights (hit within `markerWidth(density, size) / 2 + tolerance` of the polyline); then Hide. (This also lets a mark drawn before a Hide but painted over it be clicked; it follows what is on top, as the spec asks.)

- [ ] **Step 4: Run the tests**

Run: `pnpm --filter settings test -- marks` — Expected: PASS, including the existing `hit_test_prefers_the_topmost`.

- [ ] **Step 5: Commit**

`git commit -m "feat(editor): highlight marks in the model, reducer and hit test" -- apps/settings/src/screenshot/marks.ts apps/settings/test/marks.test.ts`

### Task 2: The per-stroke blend

**Files:**
- Create: `apps/settings/src/screenshot/marker.ts`
- Test: `apps/settings/test/marker.test.ts`

**Interfaces:**
- Consumes: `Pt`, `Color`, `PencilMark` from `marks.ts`.
- Produces:
  - `type MarkerBlend = "multiply" | "screen"`
  - `MARKER_ALPHA: Record<MarkerBlend, Record<Color, number>>` (strength per colour; only the four marker colours are used)
  - `samplePoints(points: Pt[], max = 64): Pt[]` — up to `max` points spread evenly along the polyline, ends included
  - `averageLightness(pixels: ArrayLike<number>, at: number[]): number | null` — mean relative luminance (0–1, the `lum` weights in `hide.ts`) of the RGBA pixels whose byte offsets are in `at`, skipping pixels with alpha 0; `null` when none count
  - `blendFor(lightness: number | null): MarkerBlend` — `"screen"` when `lightness < 0.45`, else `"multiply"` (null → multiply)
  - `groundBlend(ctx: CanvasRenderingContext2D, m: PencilMark, image: { w: number; h: number }): MarkerBlend` — reads the pixels under the stroke from `ctx` and returns the blend; any failure → `"multiply"`

- [ ] **Step 1: Write the failing tests**

```ts
it("samples_the_ends_and_spreads_the_rest", () => {
  const s = samplePoints([{ x: 0, y: 0 }, { x: 100, y: 0 }], 5);
  expect(s.map((p) => p.x)).toEqual([0, 25, 50, 75, 100]);
});
it("light_ground_multiplies_dark_ground_screens", () => {
  expect(blendFor(0.9)).toBe("multiply");
  expect(blendFor(0.1)).toBe("screen");
  expect(blendFor(null)).toBe("multiply");
});
it("transparent_pixels_do_not_count", () => {
  const px = [0, 0, 0, 255, 255, 255, 255, 0]; // one black pixel, one transparent white
  expect(averageLightness(px, [0, 4])).toBe(0);
  expect(averageLightness(px, [4])).toBeNull();
});
it("a_canvas_that_cannot_read_pixels_falls_back_to_multiply", () => {
  const ctx = { getImageData: () => { throw new Error("tainted"); }, getTransform: () => new DOMMatrix() } as unknown as CanvasRenderingContext2D;
  expect(groundBlend(ctx, { id: "h", kind: "pencil", points: [{ x: 0, y: 0 }, { x: 9, y: 0 }], color: "yellow", highlighter: true }, { w: 10, h: 10 })).toBe("multiply");
});
it("reads_dark_ground_as_screen_and_ignores_the_part_off_the_image", () => {
  // A 10×10 black image; the stroke runs from inside it to well outside (x 5 → 40).
  const data = new Uint8ClampedArray(10 * 10 * 4).map((_, i) => (i % 4 === 3 ? 255 : 0));
  const ctx = { getImageData: (x: number, y: number, w: number, h: number) => crop(data, 10, x, y, w, h), getTransform: () => new DOMMatrix() } as unknown as CanvasRenderingContext2D;
  expect(groundBlend(ctx, { id: "h", kind: "pencil", points: [{ x: 5, y: 5 }, { x: 40, y: 5 }], color: "yellow", highlighter: true }, { w: 10, h: 10 })).toBe("screen");
});
```

(`crop` is a small helper in the test file returning `{ data, width, height }` for the asked rectangle of the 10×10 buffer.)

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter settings test -- marker` — Expected: FAIL (module not found).

- [ ] **Step 3: Implement `marker.ts`**

`groundBlend`: sample points with `samplePoints`, keep those inside `0 ≤ x < image.w, 0 ≤ y < image.h`, map each through `ctx.getTransform()` to device pixels, read one `getImageData` over their bounding box (at least 1×1), and pass the offsets to `averageLightness`. Wrap it all in `try`, returning `"multiply"` on any throw or missing data. Starting strengths, tuned by eye in Task 5: multiply `{ yellow: 0.6, green: 0.45, blue: 0.4, red: 0.45 }`, screen `{ yellow: 0.55, green: 0.5, blue: 0.6, red: 0.55 }`; black and white `0` (never drawn).

- [ ] **Step 4: Run the tests** — `pnpm --filter settings test -- marker` — Expected: PASS.

- [ ] **Step 5: Commit**

`git commit -m "feat(editor): pick a highlight's blend from the ground under it" -- apps/settings/src/screenshot/marker.ts apps/settings/test/marker.test.ts`

### Task 3: Drawing gesture, ⇧ straight, bounds

**Files:**
- Modify: `apps/settings/src/screenshot/gesture.ts`
- Test: `apps/settings/test/gesture.test.ts`

**Interfaces:**
- Consumes: `markerWidth`, `isHighlight` (Task 1).
- Produces:
  - `Tool` gains `"marker"`
  - `drawn` for `tool: "marker"` returns `{ id, kind: "pencil", points, color, highlighter: true }`; with `mods.shift` the points are exactly `[g.down, snap45(g.down, p)]`
  - `markBounds(m, measureText, density = 1)`: a highlight's box grows by `markerWidth(density, size) / 2` on every side

- [ ] **Step 1: Write the failing tests** (new `describe("marker gestures")`):

```ts
const g = { kind: "draw" as const, tool: "marker" as const, down: { x: 0, y: 0 }, id: "h", color: "yellow" as const, points: [{ x: 10, y: 3 }, { x: 20, y: -2 }] };
it("a_marker_drag_keeps_the_path_and_is_a_highlight", () => {
  expect(gestureMark(g, { x: 30, y: 1 })).toMatchObject({ kind: "pencil", highlighter: true, points: [{ x: 0, y: 0 }, { x: 10, y: 3 }, { x: 20, y: -2 }, { x: 30, y: 1 }] });
});
it("shift_makes_it_a_straight_line_snapped_to_45_degrees", () => {
  expect((gestureMark(g, { x: 30, y: 2 }, { shift: true }) as { points: unknown }).points).toEqual([{ x: 0, y: 0 }, { x: 30, y: 0 }]);
});
it("alt_does_nothing_special", () => {
  expect(gestureMark(g, { x: 30, y: 1 }, { alt: true })).toEqual(gestureMark(g, { x: 30, y: 1 }));
});
it("a_highlight_s_bounds_take_in_its_band", () => {
  const h: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 50 }, { x: 100, y: 50 }], color: "yellow", highlighter: true, size: "l" };
  expect(markBounds(h, measure, 2)).toEqual({ x: -28, y: 22, w: 156, h: 56 });
});
```

- [ ] **Step 2: Run them and see them fail** — `pnpm --filter settings test -- gesture` — Expected: FAIL.
- [ ] **Step 3: Implement** the three Interfaces items; `moveBy` and `handles` already treat the mark as a pencil (move only, no handles) and need no change.
- [ ] **Step 4: Run the tests** — Expected: PASS.
- [ ] **Step 5: Commit** — `git commit -m "feat(editor): marker gesture with ⇧ for a straight line" -- apps/settings/src/screenshot/gesture.ts apps/settings/test/gesture.test.ts`

### Task 4: Painting highlights and growing the export

**Files:**
- Modify: `apps/settings/src/screenshot/draw.ts`
- Test: `apps/settings/test/draw.test.ts`

**Interfaces:**
- Consumes: `isHighlight`, `markerWidth`, `MARKER_COLORS` (Task 1); `groundBlend`, `MARKER_ALPHA` (Task 2); `markBounds(..., density)` (Task 3).
- Produces: `drawDoc` paints highlights; `exportRect` sizes highlights by their band.

- [ ] **Step 1: Write the failing tests** (with the file's `fakeCtx`, which records `stroke` calls and the paint state; extend its `states` to record `globalCompositeOperation`, `lineCap` and `lineWidth`):

```ts
const hl: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 5 }, { x: 50, y: 5 }, { x: 100, y: 5 }], color: "yellow", highlighter: true };
it("a_highlight_is_one_stroke_with_no_halo_flat_ends_and_its_band_width", () => {
  const f = fakeCtx();
  drawDoc(f.ctx, img, [hl], undefined, 2);
  const strokes = f.calls.filter((c) => c.k === "stroke");
  expect(strokes).toHaveLength(1);
  const s = f.states[f.calls.findIndex((c) => c.k === "stroke")];
  expect(s).toMatchObject({ stroke: "#f5c400", op: "multiply", cap: "butt", width: 40 });
});
it("highlights_are_painted_before_every_other_mark_but_after_hide", () => {
  const f = fakeCtx();
  const arrowFirst: Mark = { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 10, y: 0 }, heads: "end", color: "red" };
  drawDoc(f.ctx, img, [arrowFirst, hl], undefined, 1);
  const firstStroke = f.states[f.calls.findIndex((c) => c.k === "stroke")];
  expect(firstStroke.stroke).toBe("#f5c400");
});
it("the_context_is_left_as_it_was_after_a_highlight", () => {
  const f = fakeCtx();
  drawDoc(f.ctx, img, [hl], undefined, 1);
  expect(f.ctx.globalCompositeOperation ?? "source-over").toBe("source-over");
  expect(f.ctx.globalAlpha ?? 1).toBe(1);
});
it("the_export_grows_to_take_in_a_band_drawn_past_the_edge", () => {
  const off: Mark = { ...hl, points: [{ x: 0, y: 0 }, { x: 100, y: 0 }], size: "l" };
  expect(exportRect([off], 100, 100, measure, 1).y).toBeLessThanOrEqual(-14);
});
```

- [ ] **Step 2: Run them and see them fail** — `pnpm --filter settings test -- draw` — Expected: FAIL.
- [ ] **Step 3: Implement in `draw.ts`**

- In `drawDoc`, right after the Hide loop: first work out every highlight's blend with `groundBlend(ctx, m, { w: frame.w, h: frame.h })` (all before painting any, so one highlight never reads another), then paint each in mark order inside `ctx.save()`/`restore()`: `globalCompositeOperation` = the blend, `globalAlpha` = `MARKER_ALPHA[blend][m.color]`, `strokeStyle = COLORS[m.color]`, `lineWidth = markerWidth(density, m.size)`, `lineCap = "butt"`, `lineJoin = "round"`, one `beginPath` + `smoothPath` + `stroke`. Skip a highlight whose colour is not in `MARKER_COLORS`.
- The pencil loop skips highlights.
- `exportRect` passes `density` to `markBounds`, and for a highlight uses no extra `pad` beyond what `markBounds` already adds.
- [ ] **Step 4: Run the tests** — `pnpm --filter settings test -- draw` — Expected: PASS, with the existing draw tests unchanged.
- [ ] **Step 5: Commit** — `git commit -m "feat(editor): paint highlights under the other marks" -- apps/settings/src/screenshot/draw.ts apps/settings/test/draw.test.ts`

### Task 5: The tool in the editor, its menu and its strings

**Files:**
- Modify: `apps/settings/src/screenshot/Editor.tsx`
- Modify: `locales/*/settings.ftl` (all eight)
- Test: `apps/settings/test/Editor.test.tsx`

**Interfaces:**
- Consumes: everything above.
- Produces: the user-facing tool.

- [ ] **Step 1: Write the failing tests** in `Editor.test.tsx`, using that file's existing helpers for mounting the editor, dragging and pressing keys:
  - `marker_is_on_the_bar_with_key_m_between_pencil_and_hide`: the tool buttons' labels in order end `…, "Pencil", "Marker", "Hide"`; pressing `m` makes Marker pressed.
  - `a_marker_drag_adds_a_yellow_highlight`: with Marker chosen and the shared colour red, a drag adds a mark with `highlighter: true` and `color: "yellow"`.
  - `a_marker_click_adds_nothing`: a click without a drag on empty image adds no mark.
  - `the_marker_remembers_its_own_colour`: after recolouring a highlight to blue, `localStorage["snaptocursor.editor.marker-color"]` is `"blue"`, and the next arrow is still red; a new editor starts its next highlight blue.
  - `a_highlight_s_menu_shows_four_colours`: selecting a highlight shows the swatches Yellow, Green, Blue, Red and not Black or White.
  - `black_on_a_mixed_selection_leaves_the_highlight`: with a highlight and an arrow selected, clicking Black turns the arrow black and the highlight stays yellow.
- [ ] **Step 2: Run them and see them fail** — `pnpm --filter settings test -- Editor` — Expected: FAIL.
- [ ] **Step 3: Implement in `Editor.tsx`**
  - `tools(t)`: `{ tool: "marker", glyph: "▬", label: t("editor-tool-marker"), key: "M", title: t("editor-tool-marker-hint") }` between Pencil and Hide.
  - Collect points for `tool === "marker"` the same way as for Pencil (`PENCIL_STEP_PT`).
  - Starting a draw with the Marker uses `d.lastMarker ?? "yellow"` as the colour; a click without a drag adds nothing (the existing `!moved` path already does this for pencil-like draws: keep it so).
  - Remembered colour: `MARKER_KEY = "snaptocursor.editor.marker-color"`, `rememberedMarker(): Color` (a stored value in `MARKER_COLORS`, else yellow) and `rememberMarker(c)`, wired like `rememberedStep`/`rememberStep` (seed `lastMarker` in both `History` constructions; save when `doc.lastMarker` changes).
  - Pass `density` to every `hitTest` and `markBounds` call.
  - `MarkMenu`: when every coloured mark in the selection is a highlight, show only `MARKER_COLORS`; with a mix, show all six, and a black or white click sends colour actions only to the non-highlights. When every sized mark is a highlight, the size icons are bands: add a `"band"` `SizeLook` drawing a 14 px wide bar `{ s: 3, m: 5, l: 7 }` px tall with square corners.
  - Selection outline for a highlight uses the grown bounds (it already goes through `markBounds`).
- [ ] **Step 4: Add the strings** to all eight `settings.ftl`, after `editor-tool-pencil`:
  - en: `editor-tool-marker = Marker` and `editor-tool-marker-hint = Marker (M): drag to highlight. Hold ⇧ for a straight line`
  - de: `Textmarker` / `Textmarker (M): Ziehen zum Markieren. ⇧ halten für eine gerade Linie`
  - es: `Marcador` / `Marcador (M): arrastra para resaltar. Mantén ⇧ para una línea recta`
  - fr: `Surligneur` / `Surligneur (M) : faites glisser pour surligner. Maintenez ⇧ pour une ligne droite`
  - ja: `マーカー` / `マーカー (M)：ドラッグで強調。⇧ を押しながらで直線`
  - pt-BR: `Marca-texto` / `Marca-texto (M): arraste para destacar. Segure ⇧ para uma linha reta`
  - sv: `Överstrykningspenna` / `Överstrykningspenna (M): dra för att markera. Håll ned ⇧ för en rak linje`
  - zh-Hans: `荧光笔` / `荧光笔 (M)：拖动以高亮。按住 ⇧ 画直线`
- [ ] **Step 5: Run the editor tests and the whole suite**

Run: `pnpm --filter settings test` — Expected: all PASS (the i18n repo test checks every locale has the new keys).

- [ ] **Step 6: Typecheck and lint** — `pnpm --filter settings exec tsc --noEmit` and the repo's lint script — Expected: clean.

- [ ] **Step 7: Tune by eye in the real app** (run skill / dev build): highlight a line of black text on a white page, and a line of light text in a dark terminal, in all four colours. Adjust `MARKER_ALPHA` until text stays readable and the band is clearly visible on both; check Done exports the same picture.

- [ ] **Step 8: Commit** — `git commit -m "feat(editor): Marker tool (M) with its own remembered colour" -- apps/settings/src/screenshot/Editor.tsx apps/settings/src/screenshot/marker.ts apps/settings/test/Editor.test.tsx locales`
