# Marker / highlighter: how other tools do it

Teardown made on 2026-12-13 for the Marker tool
([spec](../../specs/2026-12-13-marker-tool-design.md), merged in #114). The spec's
"Research" section has the summary table; these are the notes behind it, one file per system.

- `experience/`: what each tool offers and how it behaves (help pages, release notes, reviews).
- `data/`: how each one models and renders a highlight (source code and API references).

Each claim is tagged where it came from: **documented** (the product's own docs), **observed** (read
in source or seen in a review), **inferred**, or **not found**.

## What the field does

- **Look.** Multiply (Flameshot at 0.35, ksnip, PDF.js), darken per channel (Greenshot, ShareX), or
  plain transparency (Satty at 40%, tldraw, Excalidraw). None found switches on dark screenshots;
  SnapToCursor multiplies on light ground and screens on dark, judged by median lightness.
- **Shape.** Mostly freehand. Straight lines only: Flameshot, Zight. Rectangles only: Snagit,
  ShareX, Greenshot. ⇧ for a straight line: Satty, Markup Hero, Spectacle.
- **Order.** Under other marks: Windows Ink, tldraw (its underlay).
- **Overlap.** One stroke is one path, so it doesn't darken where it crosses itself. Windows Ink and
  PencilKit also keep same-colour strokes from darkening where they cross each other.
- **Model.** A flag on the pen stroke (Windows Ink, Satty, ksnip) or a separate type (tldraw,
  Flameshot).

Systems: CleanShot X, Excalidraw, Flameshot, Greenshot, ksnip, macOS Markup, Markup Hero, PDF
(ISO 32000), PDF.js, PDFKit, PencilKit, Satty, ShareX, Shottr, Skitch, Snagit, Snipping Tool,
Spectacle, tldraw, Windows Ink, Zight.

Screenshots and copied source files from the research are not kept here: they belong to their
owners.
