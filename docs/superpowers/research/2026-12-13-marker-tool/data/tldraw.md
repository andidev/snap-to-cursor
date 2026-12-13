# tldraw — highlight shape (data)
Sources: packages/tlschema/src/shapes/TLHighlightShape.ts; packages/tldraw/src/lib/shapes/highlight/HighlightShapeUtil.tsx; packages/tldraw/src/lib/shapes/draw/getPath.ts; packages/editor/src/lib/editor/managers/ThemeManager/defaultThemes.ts; packages/tldraw/src/lib/shapes/draw/toolStates/Drawing.ts (github.com/tldraw/tldraw main, read 2026-12-13)
- Separate shape type `highlight` (not a flag on `draw`). Props: color (named style), size (s/m/l/xl), segments[{type:'free'|'straight', path: b64 delta-encoded points, dim 2D|3D (z=pressure)}], isComplete, isPen, scale, scaleX, scaleY. No opacity field. (documented in source)
- Colour: same named palette as other shapes, but mapped to a dedicated `highlightSrgb`/`highlightP3` value per colour (yellow #fddd00, a saturated variant). Width = fontSize*FONT_SIZES[size]*1.12 (much wider than draw).
- Render: whole stroke is one SVG <path> stroked once (strokeLinecap="round"), opacity on the element => self-overlap stays even. Drawn TWICE: backgroundComponent (underlay, behind every shape, opacity 0.82) + component (overlay at its z, opacity 0.35). Effect: strong colour under text/shapes, faint tint over them. No blend mode.
- perfect-freehand options: thinning 0, simulatePressure false => constant width.
- Straight: segments of type 'straight' (shift-click in Drawing state), mixed with free segments in one shape.
- Export: toSvg + toBackgroundSvg reproduce both layers; JSON record in store with migrations.
