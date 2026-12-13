# ShareX — Highlight (H)
- Separate "Highlight" tool, key H; rectangle region effect, not a stroke. "Draw a translucent highlight region... without fully covering the underlying image" (documented, https://getsharex.com/docs/image-editor; screenshot sharex-image-editor-highlight.jpg). Freehand is F. Keys customisable.
- Source: HighlightAnnotation default FillColor #FFFF00, per-channel Math.Min(pixel, colour) = darken blend, so dark text stays dark and overlaps don't stack (observed, github.com/ShareX/ShareX ShareX.ImageEditor/Core/Annotations/Effects/HighlightAnnotation.cs).
