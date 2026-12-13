# tldraw — Highlighter (Shift+D)
- Separate highlight shape/tool; Shift+D (documented, https://tldraw.dev/blog/release-notes-20230609). "Sandwich" rendering.
- Two passes: underlay 0.82 opacity drawn beneath shapes, overlay 0.35 above, "to imitate a highlighter pen"; sizes s/m/l/xl; yellow etc. (documented, https://tldraw.dev/sdk-features/default-shapes; screenshot tldraw-highlight-shape-docs.jpg).
- Source: strokeWidth = fontSize[size] * 1.12 (width tied to text size), dedicated highlight colour variants; one shape = one path so no self-overlap darkening (observed, HighlightShapeUtil.tsx; self-overlap point inferred from single-path render).
