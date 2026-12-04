// The editor's pointer gestures as pure geometry: what a drag in progress makes of a mark.
// Coordinates are image pixels.
import { sampleCurve } from "./curve";
import { arrowPoints, normalizeBox, type ArrowMark, type Box, type Color, type Mark, type Pt } from "./marks";

export type Tool = "arrow" | "box" | "text" | "blur";

type TextMark = Extract<Mark, { kind: "text" }>;

/** A mouse-down on the image until its mouse-up. `down` is where it started. */
export type Gesture =
  | { kind: "draw"; tool: "arrow" | "box" | "blur"; down: Pt; id: string; color: Color }
  | { kind: "move"; mark: Mark; down: Pt }
  /** Reshaping by a handle. For text, `mark` has its width fixed and `min` is the narrowest. */
  | { kind: "handle"; mark: Mark; handle: number; down: Pt; min?: number }
  /** Dragging a bend spot: a new bend at `index` in the arrow's `via`, following the mouse. */
  | { kind: "bend"; mark: ArrowMark; index: number; down: Pt };

function corners(rect: Box): Pt[] {
  const r = normalizeBox(rect);
  return [
    { x: r.x, y: r.y },
    { x: r.x + r.w, y: r.y },
    { x: r.x + r.w, y: r.y + r.h },
    { x: r.x, y: r.y + r.h },
  ];
}

const between = (a: Pt, b: Pt): Box => normalizeBox({ x: a.x, y: a.y, w: b.x - a.x, h: b.y - a.y });

/**
 * The points a selected mark can be reshaped by: an arrow's points, a box's corners (clockwise
 * from top-left), a text box's sides (left, right; at mid-height).
 */
export function handles(m: Mark, measureText: (m: TextMark) => Box): Pt[] {
  switch (m.kind) {
    case "arrow":
      return arrowPoints(m);
    case "box":
    case "blur":
      return corners(m.rect);
    case "text": {
      const b = measureText(m);
      const y = b.y + b.h / 2;
      return [
        { x: b.x, y },
        { x: b.x + b.w, y },
      ];
    }
  }
}

/**
 * The pointer for handle `handle` of `m`, with that handle at `at` (where it is now, while
 * resizing): a box's corner resizes along the diagonal through the opposite corner, which
 * changes when the corner is dragged past it on one side. An arrow's end resizes along the
 * arrow (the line from its neighbouring point to the end); a bend gets the crosshair. A text
 * box's sides resize its width.
 */
export function handleCursor(m: Mark, handle: number, at?: Pt): string {
  if (m.kind === "arrow") {
    const pts = arrowPoints(m);
    const last = pts.length - 1;
    if (handle !== 0 && handle !== last) return "crosshair";
    const p = at ?? pts[handle];
    const from = pts[handle === 0 ? 1 : last - 1];
    return alongCursor(p.x - from.x, p.y - from.y);
  }
  if (m.kind === "text") return "ew-resize";
  const c = corners(m.rect);
  const opposite = c[(handle + 2) % 4];
  const p = at ?? c[handle];
  return (p.x - opposite.x) * (p.y - opposite.y) >= 0 ? "nwse-resize" : "nesw-resize";
}

/** The two-headed resize pointer nearest the direction (dx, dy), in screen axes (y down). */
function alongCursor(dx: number, dy: number): string {
  // The angle folded into 0…180°, then the nearest of the four pointers 45° apart.
  const deg = ((Math.atan2(dy, dx) * 180) / Math.PI + 180) % 180;
  return ["ew-resize", "nwse-resize", "ns-resize", "nesw-resize"][Math.round(deg / 45) % 4];
}

/** The index of `m`'s handle within `radius` of `p` (the nearest), or -1. */
export function handleAt(m: Mark, p: Pt, radius: number, measureText: (m: TextMark) => Box): number {
  let best = -1;
  let bestDist = radius;
  handles(m, measureText).forEach((h, i) => {
    const d = Math.hypot(h.x - p.x, h.y - p.y);
    if (d <= bestDist) {
      best = i;
      bestDist = d;
    }
  });
  return best;
}

/** The mark a gesture makes with the pointer at `p`. ⇧ while drawing with Arrow makes a box too. */
export function gestureMark(g: Gesture, p: Pt, shift: boolean): Mark {
  switch (g.kind) {
    case "draw":
      if (g.tool === "blur") return { id: g.id, kind: "blur", rect: between(g.down, p) };
      if (g.tool === "box" || shift) return { id: g.id, kind: "box", rect: between(g.down, p), color: g.color };
      return { id: g.id, kind: "arrow", from: g.down, to: p, heads: "end", color: g.color };
    case "move": {
      const dx = p.x - g.down.x;
      const dy = p.y - g.down.y;
      const by = (q: Pt): Pt => ({ x: q.x + dx, y: q.y + dy });
      const m = g.mark;
      switch (m.kind) {
        case "arrow":
          return { ...m, from: by(m.from), to: by(m.to), via: m.via?.map(by) };
        case "box":
        case "blur":
          return { ...m, rect: { ...m.rect, x: m.rect.x + dx, y: m.rect.y + dy } };
        case "text":
          return { ...m, at: by(m.at) };
      }
      break;
    }
    case "handle": {
      const m = g.mark;
      if (m.kind === "arrow") {
        const via = m.via ?? [];
        if (g.handle === 0) return { ...m, from: p };
        if (g.handle === via.length + 1) return { ...m, to: p };
        return { ...m, via: via.map((q, i) => (i === g.handle - 1 ? p : q)) };
      }
      if (m.kind === "box" || m.kind === "blur") {
        // The opposite corner stays put.
        return { ...m, rect: between(corners(m.rect)[(g.handle + 2) % 4], p) };
      }
      if (m.kind === "text" && m.width !== undefined) {
        // The other side stays put; the box is never narrower than `min`.
        const min = g.min ?? 1;
        if (g.handle === 1) return { ...m, width: Math.max(min, p.x - m.at.x) };
        const right = m.at.x + m.width;
        const x = Math.min(p.x, right - min);
        return { ...m, at: { x, y: m.at.y }, width: right - x };
      }
      return m;
    }
    case "bend": {
      const via = [...(g.mark.via ?? [])];
      via.splice(g.index, 0, p);
      return { ...g.mark, via };
    }
  }
}

/** The arrow without bend `index` (counted in `via`). */
export function withoutBend(m: ArrowMark, index: number): ArrowMark {
  return { ...m, via: (m.via ?? []).filter((_, i) => i !== index) };
}

/** The rectangle a mark covers, for placing its menu and selection outline. */
export function markBounds(m: Mark, measureText: (m: TextMark) => Box): Box {
  switch (m.kind) {
    case "arrow": {
      if (!m.via?.length) return between(m.from, m.to);
      const pts = sampleCurve(arrowPoints(m));
      const xs = pts.map((q) => q.x);
      const ys = pts.map((q) => q.y);
      const x = Math.min(...xs);
      const y = Math.min(...ys);
      return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
    }
    case "box":
    case "blur":
      return normalizeBox(m.rect);
    case "text":
      return measureText(m);
  }
}
