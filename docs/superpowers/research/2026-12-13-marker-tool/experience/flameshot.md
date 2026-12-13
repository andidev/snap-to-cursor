# Flameshot — Marker (M)
- Separate Marker tool, key m; Pencil p (documented, https://flameshot.org/docs/guide/key-bindings/; screenshot flameshot-keybindings.jpg). Mouse wheel = thickness.
- Source: MarkerTool extends AbstractTwoPointTool => always a straight start-end line, with adjustment snapping; drawn with CompositionMode_Multiply at fixed opacity 0.35; width = toolSize + padding, so wider than pencil at same size (observed, github.com/flameshot-org/flameshot src/tools/marker/markertool.cpp).
