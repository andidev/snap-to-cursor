# Satty — Highlighter (freehand) + Block Highlighter (data)
Sources: src/tools/brush.rs, src/tools/highlight.rs, src/tools/mod.rs, src/style.rs, src/configuration.rs, README.md (github.com/gabm/Satty main @6a110fd, 2026-12-01)
- Freehand highlighter = BrushTool with BrushMode::Highlighter (same drawable as Pen: start_point + relative points[] + style). Tool type distinct (Tools::Highlighter), drawable shared.
- Style: color (RGBA) * opacity percent; highlighter built-in opacity 40%, sizes 15/30/45 px. Round caps off by default (Butt cap), LineJoin Round.
- Render: one femtovg path stroked once with color alpha => even self-overlap. No blend mode (source-over).
- Straight: Shift = 15-degree straight segment, Ctrl = horizontal, mixable with freehand in one stroke (0.23.0).
- Block highlighter: separate rectangle/ellipse tool, min alpha 20%.
- Z: drawing order. Export: flattened PNG/clipboard.
