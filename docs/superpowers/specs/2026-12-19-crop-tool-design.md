# Crop tool in the screenshot editor: design

Date: 2026-12-19. Agreed with the owner from a throwaway mock in the real editor (the Crop tool
button, frame, menu and snapping as tried there), then "implement, snap enabled by default".

## Why

A capture often holds more than the point being made: a whole window when one panel matters, a
display when one dialog does. Today the only fix is to capture again. Crop lets the editor trim the
screenshot to what matters, after marks are already drawn, without starting over.

## Goals

- A **Crop** tool, key **C**, after Hide in the editor bar.
- Picking it puts a frame on the image's edges with 8 handles (4 corners, 4 sides). Outside the
  frame is dimmed; a size label (image pixels, "1280 × 640") sits at the top of the frame.
- Drag a handle to resize, drag inside to move, drag on the dimmed area to draw a new frame
  (⇧ keeps it square). A frame that fills the image can't move, so a drag inside it draws a new
  frame; the pointer shows which a drag will do (crosshair draws, move cursor moves). Thirds
  guides show while dragging.
- A small menu under the frame: **Snap toggle · Reset (⌫) · Cancel (Esc) · ✓ Crop (↵)**. ⌫ or
  Delete resets (R is Rectangle).
  Enter or a double-click on the frame applies too; Esc cancels; C or another tool leaves Crop
  (same as Cancel).
- **Snap to borders, on by default.** Sides snap to long straight borders found in the image (and
  to the image's edges) within 6 pt; the borders snapped to are drawn as blue guides. A new frame's
  first corner snaps too, and before pressing a blue dot and faint guides show where it would
  start. ⌘ (Ctrl on Windows/Linux) held: no snapping for that drag. The magnet toggle in the menu is
  remembered on this machine (local storage `snaptocursor.editor.crop-snap`).
- **Sides are grabbable along their whole length:** a 10 pt strip on each side, under the
  handles, with the side's resize pointer.
- **A dragged corner snaps near the pointer.** Dragging a corner, or a new frame's far corner, a
  side only takes a border that passes within 40 pt of the pointer; dragging a side's middle
  handle, any border along the side counts.
- **The ⌘ hint.** While dragging with snapping on, the size label adds "· ⌘ free" (Ctrl on a
  PC) for the whole drag, so it never blinks as snaps come and go. Once ⌘ has been used in a drag
  it stops showing (local storage `snaptocursor.editor.crop-free-known`).
- The crop is **one undo step** and never deletes pixels: picking Crop again shows the whole
  capture with the current frame, so it can be widened again. Reset goes back to the whole image.
- **Applied:** outside the crop is covered by a near-opaque mask in the editor; Done, the live
  clipboard copy and the saved file are exactly the crop.

## Non-goals (for now)

Fixed aspect ratios (16:9, 1:1) beyond ⇧ square; typing exact sizes; snapping to drawn marks; a
crop larger than the capture; zooming the editor's view to the cropped area; rotate/straighten.

## Anti-goals

- A spotlight-like dim with a different meaning in Crop (spotlight is a Rectangle fill instead, PR
  #150): in Crop, dimmed always means "cut away".
- A sticky frame: snapping that can't be escaped or fights the user on busy screens.

## Approaches considered

1. **Crop tool with a frame, menu and apply (picked).** Like macOS Markup, CleanShot X, Shottr.
   Clear mode, room for snapping and the menu.
2. **Image edges always draggable, no tool.** Quicker, but collides with drawing near the edges,
   which is common here.
3. **A separate full-screen crop step.** Clean, but more UI than this editor needs.

## Behaviour and rules

- **Model.** `Doc.crop?: Box` in image pixels, whole pixels, inside the capture, at least 16 px a
  side; left out when it is the whole image. Action `{ type: "crop", box: Box | null }` is an undo
  step (not when nothing changes).
- **Export.** `flatten(img, marks, density, crop?)`: with a crop the PNG is exactly the crop's
  pixels with the marks painted and clipped to it; marks past the image's edges are cut off.
  Without a crop nothing changes (the image grows to fit marks drawn past its edges). Done with
  no marks and no crop still sends the capture byte for byte (`screenshot_done_unmarked`).
- **Live copy.** The clipboard copy follows the crop as it follows the marks.
- **While cropping.** Selection is cleared, marks can't be picked or drawn, the start hint is
  hidden. Done while cropping applies the frame first, then finishes. ⌘Z while cropping leaves
  Crop and undoes as usual.
- **After cropping.** Drawing works everywhere as before; what falls outside the crop is masked
  and cut off on export.
- **Border finding.** Once per screenshot (when Crop first opens), on the capture's pixels:
  brightness steps of at least 22/255 between neighbouring pixels that run unbroken (gaps of up to
  2 px) for at least 48 px and 5% of the image's side; of two neighbouring lines, the longer one
  is kept. A side only snaps to a border that runs alongside it.
- **Strings** in every locale: the tool's name and hint, Reset, Cancel, Crop, the snap toggle's
  name and its on/off hints.

## Left to the builder

Module layout (the mock's `CropMock.tsx`/`cropSnap.ts` become `crop.tsx`/`cropSnap.ts`), exact
styling within the bar's existing look, test names.
