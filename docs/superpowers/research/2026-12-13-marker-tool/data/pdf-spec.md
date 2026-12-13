# PDF (ISO 32000) — Highlight and Ink annotations (data)
Sources: ISO 32000-1 12.5.6.10 (text markup), 12.5.6.13 (ink) as cited by pdf_oxide/iText; mupdf PDFAnnotation docs; PDF.js src/core/annotation.js (how a writer fills the dict).
- Highlight: Subtype /Highlight, /QuadPoints (quads over text), /C colour, /CA constant opacity. Rectangular text regions only, no freehand path in the model.
- Ink: Subtype /Ink, /InkList (array of point arrays = strokes), border width via /BS. No highlighter flag in the dict.
- Look is carried by the /AP appearance stream; writers put /BM /Multiply in its ExtGState (PDF.js does).
