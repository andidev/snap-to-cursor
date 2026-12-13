# PDF.js — HighlightEditor (text + free highlight) (data)
Sources: src/display/editor/highlight.js, src/core/annotation.js (HighlightAnnotation), web/draw_layer_builder.css, web/app_options.js (github.com/mozilla/pdf.js master)
- One editor class, serialized type "highlight" vs "free_highlight". Fields: color, opacity (_DEFAULT_OPACITY 1), thickness (_DEFAULT_THICKNESS 12), quadPoints, outlines.
- Colours: preset pastel names yellow=#FFFF98, green=#53FFBC, blue=#80EBFF, pink=#FFCBE6, red=#FF4F5F (+HCM variants).
- Screen: SVG in draw layer, CSS mix-blend-mode: multiply (difference in forced-colors). Free highlight = outline polygon filled once => even.
- Save: /Highlight annotation, QuadPoints, /C, /CA; AP stream fills outlines with f*, ExtGState /BM /Multiply, ca when opacity != 1. Import of Ink-based highlights via inkLists.
