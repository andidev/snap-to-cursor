# Flameshot — Marker tool (data)
Source: src/tools/marker/markertool.cpp (github.com/flameshot-org/flameshot master)
- MarkerTool extends AbstractTwoPointTool: model = two points + color + size. Straight line only, no freehand marker. Orthogonal/diagonal snap supported (m_supportsOrthogonalAdj/DiagonalAdj).
- Render: QPainter CompositionMode_Multiply, opacity 0.35, QPen(color, size) — default QPen cap = SquareCap, join BevelJoin (Qt default). Width = toolSize + 14 padding.
- No highlighter flag on the pen tool; separate tool type TYPE_MARKER. Z: drawing order. Export: flattened image only.
