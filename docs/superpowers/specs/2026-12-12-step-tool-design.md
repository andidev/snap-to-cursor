# Step tool (numbered badges) in the screenshot editor: design

Date: 2026-12-12. Chosen with the owner from inline mocks of three directions (option 2 picked).
This reverses the "numbered steps" non-goal in `2026-12-03-screenshots-design.md`.

## Why

Screenshots often show a sequence: "click here, then here, then here". Today that takes an arrow
and a typed number per step. A tool that drops 1, 2, 3 … with one click each makes a numbered walk-
through quick. Mostly the badges mean order; sometimes they are labels to refer to ("B is wrong")
in what is pasted alongside the image, so letters are offered as a second style. The editor's UI
stays minimal: one new toolbar button, nothing more on the main bar.

## Goals

- A **Step** tool, key **N**, placed between Text and Pencil in the editor bar.
- One click places the next badge: a filled circle with a white ring and a white glyph, in the
  current colour and size (the editor's six colours and S/M/L sizes).
- Two styles: **1, 2, 3 …** (default) and **A, B, C …** (capitals). Both may appear in one image.
- While the tool is active, a faint preview of the next badge follows the cursor.

## Non-goals (for now)

Roman numerals (i, ii, iii), pointer tails on badges, typing a badge's value by hand, a start value
or "restart sequence", reordering badges. The style is stored per badge, so a third style such as
Roman numerals can be added later as one more segment.

## Anti-goals

- No style dropdown or extra control on the main toolbar.
- Numbers that go stale: deleting or undoing must never leave a gap or a duplicate.

## Approaches considered

1. **Numbers only.** Leanest, but no way to label.
2. **Numbers by default; a 1 / A segment in the selected-mark menu (picked).** Same single toolbar
   button as 1; letters are one click away on a selected badge; the next badges follow the last
   style picked, like colour and size already do.
3. **Style dropdown on the Step toolbar button** (ShareX's way). Most discoverable, but clutters the
   main bar for something most screenshots don't need.

Prior art (researched 2026-12-12): CleanShot X, Snagit, ShareX, Greenshot and Shottr all place a step
with one click. ShareX stores style per badge (mixing allowed); Greenshot derives each number from
order (deleting closes gaps); Snagit and ShareX store fixed numbers (gaps stay). None showed a next-
number preview on the cursor.

## Behaviour

- **Placing.** A click (no drag needed) places a badge centred on the pointer. The tool stays
  active, so clicks keep counting. Clicking an existing mark selects it as with other tools.
- **Numbering.** A badge stores its style, not its value. Its glyph is its 1-based position among
  badges of the same style, in mark order (the order they were placed). Delete step 2 and step 3
  becomes 2. Undo/redo restores the marks and therefore the numbers. Letters go A … Z, then AA, AB …
- **Style.** The selected-mark menu shows a **1 / A** segment when the selection contains badges;
  picking one sets every selected badge to that style and becomes the style of the next badge
  (`lastStep` on the doc). The last 1/A choice is kept in this machine's local storage (key
  `snaptocursor.editor.step-style`) for the next screenshot, like Hide's look, not in the app
  config with colour and size.
- **Editing.** Badges move, recolour, resize, delete, multi-select and ⌘A like the other marks.
  They have no resize handles: size is S/M/L only.
- **Preview.** With the Step tool active and the pointer over the image, a badge of the next
  glyph is drawn at the pointer at reduced opacity. It is never part of the exported image.
- **Drawing order.** Badges are drawn as the last kind (above boxes, arrows, pencil and text),
  because the editor draws by kind; within badges, mark order holds.

## Constraints

- Marks are pure TypeScript in `apps/settings/src/screenshot/marks.ts`, drawn by `draw.ts`; the new
  kind (`step`, with `at`, `style`, `color`, `size?`) follows that model and its reducer/undo.
- The Done export must render badges identically to the editor (same `draw.ts` path).
- Every new string goes into all locales under `locales/*/settings.ftl` (tool name, hint, the two
  style labels).
- Glyphs must fit the circle at every size: two-character values (10+, AA) shrink the text rather
  than widen the badge.

## Left to the builder

Exact badge diameters per size, the white ring's width, the preview's opacity, the toolbar glyph,
and whether the Step tool's hint mentions the 1 / A switch.
