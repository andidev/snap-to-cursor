# ShareX (new ImageEditor) — HighlightAnnotation (data)
Sources: ShareX.ImageEditor/Core/Annotations/Effects/HighlightAnnotation.cs, Presentation/Rendering/AnnotationVisuals/HighlightAnnotation.Visual.cs, Core/Annotations/Shapes/FreehandAnnotation.cs (github.com/ShareX/ShareX develop)
- HighlightAnnotation : BaseEffectAnnotation — rectangle effect. FillColor "#FFFF00" (comment: "opaque for logic, transparency comes from blend"), StrokeWidth 0.
- Render on the bitmap: per channel min(value, limit) (darken), mixed by color alpha: value - (value-min)*alpha/255. Preview visual draws the fill at 0x55 alpha.
- Freehand is a separate FreehandAnnotation (Points, smoothing) with no highlighter flag found.
