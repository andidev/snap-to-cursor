# Spotlight fill for rectangles in the screenshot editor: design

Date: 2026-12-19. Chosen with the owner, who took every recommendation below.

## Why

People send screenshots to someone or to a coding agent to point at one part of them. Crop throws
the rest away; often the rest is context worth keeping. A spotlight keeps the whole screenshot and
dims everything outside the part that matters.

Crop (being mocked in another session) also dims what it will cut away. Two dimmed looks with
opposite meanings inside one tool would confuse people, so Spotlight is not part of Crop: it is a
mark, a fourth Rectangle fill, drawn, moved, recoloured and undone like any rectangle.

## Goals

- A fourth fill choice, **Spotlight**, after No fill · Tint · Solid in the rectangle's menu.
- A spotlighted rectangle's inside stays as it is; the image outside it is dimmed.
- Remembered like the other fills: the next rectangle, and the next screenshot's, get it
  (`snaptocursor.editor.box-fill`).
- The editor and the saved PNG look the same.

## Non-goals

A dim strength setting, rounded or oval spotlights, a blur outside instead of a dim, and picking the
dim per screenshot (light or dark).

## Anti-goals

- Marks getting dimmed: an arrow or text outside the spotlight must stay as bright as ever.
- Two spotlights making the outside darker than one.
- Any difference between the editor and the export.

## Approaches considered

1. **One shared dim (chosen).** Every spotlight rectangle is a hole in one dim layer; overlaps stay
   lit and the outside is the same darkness however many there are. CleanShot X, Snagit and Skitch
   work this way.
2. **Each rectangle dims on its own.** Simpler to draw (each paints its own outside), but each new
   spotlight darkens the image further and dims the ones before it.

For the model: `fill: "spotlight"` on the box mark, not a new kind. Moving, resizing, recolouring,
selecting, undo and JSON all stay the rectangle's own code; only painting and the menu branch.

## Behaviour

- **Dim.** Black at 55% over the image, everywhere outside every spotlight rectangle. One fixed
  value, light or dark screenshot. On a dark screenshot the dim shows less; accepted.
- **Layering.** The dim is painted right after Hide and before highlights and every other mark, so
  no mark is dimmed. It covers only the image: marks drawn past its edges, and the transparent room
  an export grows to hold them, are not dimmed.
- **Several spotlights.** One dim with a hole for each; overlapping holes are lit, not doubled.
- **Outline.** The rectangle keeps its outline in its colour, with the halo on both sides, as a box
  with no fill does (the inside is not see-through colour, so there is nothing to keep the halo out
  of). Recolouring changes the outline.
- **Clicking.** Hit on its outline only, like No fill, not anywhere inside: the lit area is where
  people go on to draw arrows and text, and a click there should not grab the spotlight.
- **Selected.** The usual rectangle handles; the dim stays on while it is dragged or resized.
- **Menu.** A fourth button, label "Spotlight", hint saying it dims everything outside the
  rectangle. Its swatch: a clear square in the mark's colour with a dark band around it.
- **Strings.** `editor-fill-spotlight` and `editor-fill-spotlight-hint` in every locale.

## How it is painted (the builder's call, made here)

In `drawDoc`, after Hide: if any box has `fill: "spotlight"`, save, then for each spotlight clip to
"the image rectangle minus this rectangle" (an even-odd clip of the two). Clips intersect, so the
result is the image minus the union of all spotlights. Fill the image rectangle with
`rgba(0, 0, 0, 0.55)` once, then restore. Nothing is read back from the canvas, so it works the same
on the live canvas, an OffscreenCanvas and in tests.

## Left to the builder

Exact hint wording and translations, and the swatch's exact CSS.
