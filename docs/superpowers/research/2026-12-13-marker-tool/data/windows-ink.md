# Windows Ink — WPF DrawingAttributes.IsHighlighter / UWP InkDrawingAttributes.DrawAsHighlighter (data)
Sources: learn.microsoft.com .../system.windows.ink.drawingattributes.ishighlighter ; .../windows.ui.input.inking.inkdrawingattributes.drawashighlighter ; dotnet/wpf src/.../MS/internal/Ink/Renderer.cs
- Flag on the normal stroke's drawing attributes (bool, default false). Doc example: IgnorePressure=true, StylusTip=Rectangle, Height 30, Width 10.
- WPF Renderer: highlighters go in _highlightersRoot, added BELOW regular ink ("Highlighters go to the bottom, then regular ink"). Grouped into one container per colour; colour alpha forced to 255; container Opacity = 0.5 => overlapping same-colour highlighter strokes do not darken. Not rendered in high contrast.
- Export: ISF (Ink Serialized Format) keeps the attribute.
