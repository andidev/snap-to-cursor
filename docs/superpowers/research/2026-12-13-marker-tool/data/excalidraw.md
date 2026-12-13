# Excalidraw — no highlighter (data)
Sources: packages/element/src/types.ts, packages/element/src/renderElement.ts; issues #1317 "Feature: Marker / Highlighter" (open), #11440 (open), #8254 (github.com/excalidraw/excalidraw)
- No highlighter type. Closest: freedraw element {points, pressures[], simulatePressure, strokeColor, strokeWidth, opacity 0-100}. Opacity is an element field applied via globalAlpha to the whole outline (perfect-freehand outline filled once) => even. No blend mode.
