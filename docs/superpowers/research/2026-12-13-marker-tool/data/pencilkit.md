# Apple PencilKit — PKInkingTool.InkType.marker (data)
Sources: developer.apple.com/documentation/pencilkit (PKInkingTool, PKInk, PKStroke, PKStrokePoint, renderGroupID, controlling-stroke-rendering-for-animation-and-editing, supporting-backward-compatibility-for-ink-types)
- Marker is an ink type (.marker, "appearance of a felt-tip marker") on the same PKStroke model: ink {inkType, color}, path (PKStrokePath of PKStrokePoint{location,timeOffset,size,opacity,force,azimuth,altitude,...}), transform, mask, randomSeed, id, renderGroupID, renderState.
- Per-point opacity and size. renderGroupID: contiguous marker strokes with the same UUID blend "as wet ink" instead of layering (no darker overlap between strokes).
- Z: stroke order. Export: PKDrawing.dataRepresentation() (opaque), image(from:scale:). Straight: not in model.
