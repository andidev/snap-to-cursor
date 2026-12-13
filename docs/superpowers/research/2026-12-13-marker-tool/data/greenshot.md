# Greenshot — Highlight (text highlight) (data)
Sources: src/Greenshot.Editor/Drawing/HighlightContainer.cs, Drawing/Filters/HighlightFilter.cs (github.com/greenshot/greenshot main)
- HighlightContainer is a FilterContainer (rectangle). Field PREPARED_FILTER_HIGHLIGHT selects TEXT_HIGHLIGHT / AREA_HIGHLIGHT / GRAYSCALE / MAGNIFICATION. FILL_COLOR default yellow.
- Render: per-pixel min(highlightColor, pixel) per channel = darken blend, fully opaque; text stays black, white turns yellow. No freehand, no straight-line stroke.
- Serializable container (.greenshot file). Z: container order.
