# ksnip / kImageAnnotator — MarkerPen, MarkerRect, MarkerEllipse (data)
Sources: src/annotations/items/AnnotationMarkerPen.cpp, AbstractAnnotationItem.cpp, src/backend/Config.cpp, src/annotations/core/AnnotationPropertiesFactory.cpp (github.com/ksnip/kImageAnnotator master)
- Separate tool types MarkerPen / MarkerRect / MarkerEllipse. MarkerPen subclasses AnnotationPen (same AnnotationPathProperties: color, width, opacity, smoothing), only overrides compositionMode() -> Multiply and drops shadow.
- Defaults: yellow, width 30 (pen default 3), opacity 1.0 (per-tool opacity setting exists). Translucency comes from Multiply, not alpha.
- Render: one QPainterPath stroked once with RoundCap/RoundJoin => self-overlap even.
- Z: zValue = creation order (mNextZValue++), arrange up/down available. Straight variant: not found (path smoothing only).
- Export: rendered to image by ksnip; no editable annotation file found.
