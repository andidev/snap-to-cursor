# Marker tool (highlighter pen) in the screenshot editor: design

Date: 2026-12-13. Chosen with the owner from mocks (canvas "Rectangle fill color mocks", Marker page)
and a teardown of 14 tools (below). The owner chose the per-stroke blend for dark screenshots
(option 3 of 3).

## Why

People paste screenshots to someone or to a coding agent to point at the line that matters: an error
in a log, a setting, a line of code. Today that takes a rectangle or an arrow. A highlighter pen
marks the exact words and keeps them readable under the mark. Many of these screenshots are dark
(terminals, editors), so the highlight must show on dark screenshots as well as on light ones.

## Goals

- A **Marker** tool, key **M**, placed between Pencil and Hide in the editor bar.
- Dragging draws a freehand band; holding **⇧** draws a straight line from where the drag started.
- The text under a highlight stays readable on light and on dark screenshots.
- Highlights are marks like the others: select, move, recolour, resize, delete, multi-select, ⌘A,
  undo and redo.

## Non-goals (for now)

Text detection that snaps the band to a line of text (CleanShot X's "smart highlighter"), an opacity
slider, rectangle or ellipse markers (the rectangle's Tint fill covers areas), a choice of round or
flat ends, and pressure.

## Anti-goals

- Text under the highlight becoming harder to read than without it.
- A highlight that disappears on a dark screenshot.
- A white outline around the band (the halo other marks get), which washes the text out.
- Any difference between what the editor shows and what Done exports.

## Approaches considered

For dark screenshots:

1. **Multiply everywhere** (Flameshot, ksnip, PDF.js). Black text stays black on light screenshots,
   but on dark ones the band barely shows: only the light text turns the colour.
2. **Plain see-through colour everywhere** (Satty, tldraw, Excalidraw). Visible everywhere, but it
   washes dark text out a little on light screenshots.
3. **Pick per stroke (chosen).** Multiply when the pixels under the stroke are mostly light;
   "screen", multiply's mirror image, when they are mostly dark. On dark screenshots screen lays a
   visible band of the colour and keeps light text light. Nothing is stored for it: the choice is
   worked out from the pixels every time the stroke is drawn, so Done exports what the editor shows.
   No tool in the teardown does this.

For the model (the builder's call, made here): a `highlighter` flag on the pencil mark, rather than a
new kind. A highlight has the same shape as a pencil line (points, colour, size), so moving, hit-
testing, bounds, undo and JSON stay one code path; only drawing and the menu branch on the flag.
Windows Ink (`IsHighlighter`), Satty (a brush mode) and ksnip (MarkerPen subclasses Pen) do the same;
tldraw and Flameshot use a separate type.

## Behaviour

- **Drawing.** With the Marker tool active, a drag draws a freehand band through the points the
  pointer passes, as Pencil collects them. With ⇧ held when the drag ends, the stroke is a straight
  line from the press to the pointer (snapped to 45° steps, like the arrow); the snapped points are
  stored in `points`, so nothing new is stored. ⇧ can be pressed or released during the drag and the
  live stroke follows. A click without a drag draws nothing.
- **Look.** One stroke is one path drawn once, with flat (butt) ends and round joins, in the mark's
  colour at a fixed strength; overlapping parts of the same stroke stay even. Two strokes that cross
  get darker where they cross (accepted; see "Later"). No white halo.
- **Blend per stroke.** Before drawing a highlight, the editor looks at the pixels under the stroke,
  as painted so far (the image and any Hide), and works out their average lightness. Mostly light:
  the stroke is drawn with multiply. Mostly dark: with screen. The threshold and how many pixels to
  sample are the builder's to set; the result for a stroke must not flip while nothing under it
  changes, and a stroke over mixed ground takes one blend for the whole stroke.
- **Order.** Highlights are drawn right after Hide and before every other mark, so arrows, boxes,
  text, pencil lines and steps sit on top. Among highlights, mark order holds. Selection and hit-
  testing follow what is on top: where a highlight and another mark overlap, a click picks the other
  mark.
- **Colours.** The mark menu of a selected highlight shows four swatches: yellow, green, blue, red.
  Black and white are hidden (they mean nothing as a highlight). A selection that mixes highlights
  and other marks shows all six; picking black or white leaves the highlights' colour as it was.
- **Default colour.** Yellow. The marker remembers its own last colour, separately from the other
  tools' shared colour (which stays red by default): picking a colour for a highlight sets the next
  highlight's colour, and does not change the next arrow's. It is kept in this machine's local storage
  (key `snaptocursor.editor.marker-color`) for the next screenshot, like the Step style.
- **Sizes.** S, M and L are bands 14, 20 and 28 points tall (× the capture's density), sized to the
  height of UI text. The marker shares the editor's remembered size with the other tools. The menu's
  S/M/L icons show bands for a highlight.
- **Selecting.** A highlight is hit when the pointer is within half its band width (plus the usual
  tolerance) of its path. Selected, it shows the dashed outline Pencil uses, around the band (bounds
  grow by half the band width). No handles.
- **Bar and hints.** The tool button shows its glyph, "Marker" and the key M. Its tooltip: "Marker (M):
  drag to highlight. Hold ⇧ for a straight line".

### Small cases (calls made while writing this, not asked of the owner)

- **Over Hide.** A highlight drawn over a Hide area is on top of it, so a click there picks the
  highlight, not the Hide.
- **While dragging.** The blend is worked out again as a stroke is drawn or moved, so it may switch
  from multiply to screen as it crosses onto dark ground. Once the stroke stops moving it is stable.
- **What is sampled.** Only pixels inside the image count (outside it the canvas is transparent),
  and only the image and Hide: other highlights are left out, so moving one highlight never changes
  another's blend.
- **⌥** does nothing special with the Marker (no drawing from the centre).
- **Colour memory in the reducer.** Recolouring or drawing a highlight updates the marker's own last
  colour and leaves the shared `lastColor` alone; recolouring other marks works as today.

## Research (teardown, 2026-12-13)

How the field does it, with each claim's tag (documented, observed in a screenshot or source, or
inferred). Kept here because the raw notes were in a temporary folder.

| System | What it does | Tag | Source |
|---|---|---|---|
| CleanShot X | Separate Highlighter next to Pencil; "smart highlighter" detects words and sets the brush size; Cmd turns snapping off. Opacity slider in the colour picker. | documented | cleanshot.com/features, cleanshot.com/changelog |
| Shottr | Separate Text Highlighter; Cmd+Enter switches flat/round ends. | documented | shottr.cc/newversion.html |
| Snagit | Highlighter is an area tool (rectangle; Mac also oval, polygon); opacity slider; "Apply Only to Text" on Mac. | documented | techsmith.com/learn/tutorials/snagit/highlighter |
| macOS Markup | No highlighter pen; users fake one with a 50% rectangle or a thick translucent line. | documented / observed | support.apple.com/guide/mac-help/mark-up-files-mchl1fd88863/mac; macmost.com/how-to-highlight-text-in-mac-screenshots.html |
| Windows Snipping Tool | Separate Pen and Highlighter; straight lines only with a rotatable ruler. | documented | support.microsoft.com (Snipping Tool) |
| ShareX | Highlight (H) is a rectangle effect, default #FFFF00, darken blend (`min(pixel, colour)`). | documented / observed in source | getsharex.com/docs/image-editor; ShareX `HighlightAnnotation.cs` |
| Greenshot | Highlight (H) is a rectangle with four modes; text highlight is a darken blend. | documented / observed in source | getgreenshot.org/help/#editor-highlight; `HighlightFilter.cs` |
| Flameshot | Marker (M), straight lines only (two points), multiply at a fixed 0.35, square ends, wider than the pencil. | documented / observed in source | flameshot.org/docs/guide/key-bindings; `src/tools/marker/markertool.cpp` |
| ksnip | Marker pen, rect and ellipse; pen shares the Pen's model; multiply, no shadow, default yellow, width 30 (pen 3). | observed in source | ksnip/kImageAnnotator `AnnotationMarkerPen.cpp`, `Config.cpp` |
| KDE Spectacle | Freehand Highlighter; Plasma 6.4 added ⇧ for a straight line after complaints of wobbly highlights. | documented | bugs.kde.org 498327, 504958 |
| Markup Hero | Separate Pen and Highlighter; ⇧ for a straight line with either. | documented | roadmap.markuphero.com/updates/combine-markups-draw-straight-more |
| Zight | Highlighter draws straight lines only; editable after drawing. | documented | support.zight.com/hc/en-us/articles/5823913189399 |
| tldraw | Separate `highlight` shape (Shift+D); drawn twice, underlay at 0.82 beneath all shapes plus overlay at 0.35; width tied to text size; one path per stroke. | documented / observed in source | tldraw.dev/sdk-features/default-shapes; `HighlightShapeUtil.tsx` |
| Satty | Highlighter is a brush mode on the pen drawable; 40% alpha; ⇧ straight segment snapped to 15°. | observed in source | gabm/Satty `src/tools/brush.rs`, README |
| PDF.js | `highlight` / `free_highlight`; CSS `mix-blend-mode: multiply`; exported with `/BM /Multiply`. | observed in source | mozilla/pdf.js `src/display/editor/highlight.js`, `src/core/annotation.js` |
| Windows Ink | `IsHighlighter` / `DrawAsHighlighter` flag on stroke attributes; highlighters drawn below all ink, grouped per colour at 50%, so same-colour strokes never darken where they cross. | documented | learn.microsoft.com DrawingAttributes.IsHighlighter; dotnet/wpf `Renderer.cs` |
| Apple PencilKit | `.marker` ink type on the shared stroke; strokes in one render group blend as if still wet. | documented | developer.apple.com PKInkingTool.InkType.marker, PKStroke.renderGroupID |

What the field agrees on: a separate tool next to the pen; a multiply or darken blend at a fixed
strength with no outline; ⇧ for a straight line is what users expect; highlights below other marks.
Where it splits: freehand vs straight-only (Flameshot, Zight) vs rectangles only (Snagit, ShareX,
Greenshot); a flag on the pen stroke vs its own type.

## Constraints

- Marks are pure TypeScript in `apps/settings/src/screenshot/marks.ts`, drawn by `draw.ts`
  (`drawDoc`); the Done export must go through the same `drawDoc` path.
- The editor draws by kind (Hide, boxes, arrows, pencil, text, steps); highlights get their own pass
  right after Hide.
- The rectangle Tint fill is built in parallel in another branch and also changes `draw.ts` and the
  mark menu; whichever lands second rebases.
- Every new string goes into all locales under `locales/*/settings.ftl` (tool name, hint).
- Reading pixels follows `hide.ts`, which already reads them with a `willReadFrequently` canvas.

## Later

Grouping same-colour highlights so crossings don't darken (Windows Ink, PencilKit); snapping to
detected text (CleanShot X).

## Left to the builder

The blend threshold and sampling (how many points along the path, a small cache keyed by the
stroke's points and the pixels' source); the fixed strength of each colour under multiply and under
screen (tuned by eye so text stays readable, as the Tint table does); the toolbar glyph; how the
menu's band-size icons look.
