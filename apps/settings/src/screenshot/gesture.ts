// The editor's pointer gestures as pure geometry: what a drag in progress makes of a mark.
// Coordinates are image pixels.
import type { HideLook } from "./hide";
import { sampleCurve } from "./curve";
import { arrowPoints, isHighlight, markerWidth, normalizeBox, withFill, withSize, type ArrowMark, type Box, type BoxFill, type Color, type Measure, type Mark, type Pt, type Size, type StepStyle } from "./marks";

export type Tool = "arrow" | "box" | "text" | "step" | "pencil" | "marker" | "blur";

/** A mouse-down on the image until its mouse-up. `down` is where it started. */
export type Gesture =
  /**
   * Drawing a new mark. With Text, the drag sets the width of a new text box (`min` the narrowest);
   * with Pencil and Marker, `points` collects the path after `down`.
   */
  | { kind: "draw"; tool: Tool; down: Pt; id: string; color: Color; size?: Size; min?: number; points?: Pt[]; look?: HideLook; style?: StepStyle; fill?: BoxFill }
  /**
   * Moving the selected marks, pressed on `hit`; with `copies` (⌥ held at the press), copies with
   * those ids (one per mark, in order) move instead. `shift`: ⇧ was held at the press, and `added`:
   * that press added `hit` to the selection (else a ⇧-click takes it out).
   */
  | { kind: "move"; marks: Mark[]; down: Pt; hit: string; copies?: string[]; shift?: boolean; added?: boolean }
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
export function handles(m: Mark, measureText: Measure): Pt[] {
  switch (m.kind) {
    case "arrow":
      return arrowPoints(m);
    case "box":
    case "blur":
      return corners(m.rect);
    case "pencil":
    case "step":
      return [];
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
  if (m.kind === "pencil" || m.kind === "step") return "move"; // they have no handles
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
export function handleAt(m: Mark, p: Pt, radius: number, measureText: Measure): number {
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

/** Modifier keys held during a gesture, as in Figma. */
export type Mods = { shift?: boolean; alt?: boolean };

/** `p` turned about `o` to the nearest multiple of 45°, at the same distance. */
function snap45(o: Pt, p: Pt): Pt {
  const step = Math.PI / 4;
  const a = Math.round(Math.atan2(p.y - o.y, p.x - o.x) / step) * step;
  const len = Math.hypot(p.x - o.x, p.y - o.y);
  const round = (v: number) => Math.round(v * 1000) / 1000;
  return { x: round(o.x + len * Math.cos(a)), y: round(o.y + len * Math.sin(a)) };
}

/** `p` moved so the box from `o` to it has the proportions `w`:`h` (a square for 1:1), as big as
 *  the larger of its two sides asks for. */
function keepRatio(o: Pt, p: Pt, w: number, h: number): Pt {
  const dx = p.x - o.x;
  const dy = p.y - o.y;
  const s = Math.max(Math.abs(dx) / w, Math.abs(dy) / h);
  return { x: o.x + (dx < 0 ? -1 : 1) * w * s, y: o.y + (dy < 0 ? -1 : 1) * h * s };
}

/** `p` mirrored through `c`: the other end of a shape drawn or resized from its center. */
const mirror = (c: Pt, p: Pt): Pt => ({ x: 2 * c.x - p.x, y: 2 * c.y - p.y });

/**
 * The marks a gesture makes with the pointer at `p`: a move, every mark it moves; the others,
 * one mark. The modifiers work as in Figma: while
 * drawing, ⇧ makes a square or keeps an arrow at 45° steps, ⌥ draws from the center; while
 * resizing, ⇧ keeps a box's proportions or an arrow end's 45° steps, ⌥ resizes from the center;
 * while moving, ⇧ keeps to one axis.
 */
export function gestureMarks(g: Gesture, p: Pt, mods: Mods = {}): Mark[] {
  if (g.kind !== "move") return [gestureMark(g, p, mods)];
  let dx = p.x - g.down.x;
  let dy = p.y - g.down.y;
  if (mods.shift) {
    if (Math.abs(dx) >= Math.abs(dy)) dy = 0;
    else dx = 0;
  }
  return g.marks.map((m, i) => {
    const moved = moveBy(m, dx, dy);
    return g.copies ? { ...moved, id: g.copies[i] } : moved;
  });
}

/** The one mark a draw, handle or bend gesture makes (see `gestureMarks`). */
export function gestureMark(g: Exclude<Gesture, { kind: "move" }>, p: Pt, mods: Mods = {}): Mark {
  switch (g.kind) {
    case "draw":
      return withSize(drawn(g, p, mods), g.size ?? "m");
    case "handle": {
      const m = g.mark;
      if (m.kind === "arrow") {
        const pts = arrowPoints(m);
        const last = pts.length - 1;
        const via = m.via ?? [];
        if (g.handle === 0) return { ...m, from: mods.shift ? snap45(pts[1], p) : p };
        if (g.handle === last) return { ...m, to: mods.shift ? snap45(pts[last - 1], p) : p };
        return { ...m, via: via.map((q, i) => (i === g.handle - 1 ? p : q)) };
      }
      if (m.kind === "box" || m.kind === "blur") {
        // The opposite corner stays put, or with ⌥ the center does.
        const r = normalizeBox(m.rect);
        const center = { x: r.x + r.w / 2, y: r.y + r.h / 2 };
        const o = mods.alt ? center : corners(m.rect)[(g.handle + 2) % 4];
        const q = mods.shift && r.w > 0 && r.h > 0 ? keepRatio(o, p, r.w, r.h) : p;
        return { ...m, rect: between(mods.alt ? mirror(center, q) : o, q) };
      }
      if (m.kind === "text" && m.width !== undefined) {
        // The other side stays put, or with ⌥ the middle does; never narrower than `min`.
        const min = g.min ?? 1;
        if (mods.alt) {
          const mid = m.at.x + m.width / 2;
          const half = Math.max(min / 2, Math.abs(p.x - mid));
          return { ...m, at: { x: mid - half, y: m.at.y }, width: 2 * half };
        }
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

/** The new mark a draw gesture makes (at medium size; `gestureMark` gives it the gesture's). */
function drawn(g: Extract<Gesture, { kind: "draw" }>, p: Pt, mods: Mods): Mark {
  let q = p;
  if (mods.shift && g.tool === "arrow") q = snap45(g.down, p);
  else if (mods.shift && (g.tool === "box" || g.tool === "blur")) q = keepRatio(g.down, p, 1, 1);
  const a = mods.alt ? mirror(g.down, q) : g.down;
  switch (g.tool) {
    case "step":
      return { id: g.id, kind: "step", at: p, style: g.style ?? "number", color: g.color };
    case "pencil": {
      const pts = [g.down, ...(g.points ?? [])];
      const last = pts[pts.length - 1];
      if (last.x !== p.x || last.y !== p.y) pts.push(p);
      return { id: g.id, kind: "pencil", points: pts, color: g.color };
    }
    case "marker": {
      // ⇧: a straight line from the press, in 45° steps (Spectacle, Markup Hero); ⌥ does nothing.
      if (mods.shift) return { id: g.id, kind: "pencil", points: [g.down, snap45(g.down, p)], color: g.color, highlighter: true };
      const pts = [g.down, ...(g.points ?? [])];
      const last = pts[pts.length - 1];
      if (last.x !== p.x || last.y !== p.y) pts.push(p);
      return { id: g.id, kind: "pencil", points: pts, color: g.color, highlighter: true };
    }
    case "arrow":
      return { id: g.id, kind: "arrow", from: a, to: q, heads: "end", color: g.color };
    case "box":
      return withFill({ id: g.id, kind: "box", rect: between(a, q), color: g.color }, g.fill ?? "none");
    case "blur":
      return g.look && g.look !== "blur" ? { id: g.id, kind: "blur", rect: between(a, q), look: g.look } : { id: g.id, kind: "blur", rect: between(a, q) };
    case "text": {
      const r = between(a, q);
      return { id: g.id, kind: "text", at: { x: r.x, y: r.y }, text: "", width: Math.max(g.min ?? 1, r.w), color: g.color };
    }
  }
}

/** `m` moved by (dx, dy): for dragging, nudging with the arrow keys and placing a duplicate. */
export function moveBy(m: Mark, dx: number, dy: number): Mark {
  const by = (q: Pt): Pt => ({ x: q.x + dx, y: q.y + dy });
  switch (m.kind) {
    case "arrow":
      return { ...m, from: by(m.from), to: by(m.to), via: m.via?.map(by) };
    case "box":
    case "blur":
      return { ...m, rect: { ...m.rect, x: m.rect.x + dx, y: m.rect.y + dy } };
    case "text":
    case "step":
      return { ...m, at: by(m.at) };
    case "pencil":
      return { ...m, points: m.points.map(by) };
  }
}

/** The arrow without bend `index` (counted in `via`). */
export function withoutBend(m: ArrowMark, index: number): ArrowMark {
  return { ...m, via: (m.via ?? []).filter((_, i) => i !== index) };
}

/**
 * The rectangle a mark covers, for placing its menu and selection outline. A highlight's takes in
 * its whole band, whose height depends on `density`.
 */
export function markBounds(m: Mark, measureText: Measure, density = 1): Box {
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
    case "pencil": {
      const xs = m.points.map((q) => q.x);
      const ys = m.points.map((q) => q.y);
      const half = isHighlight(m) ? markerWidth(density, m.size) / 2 : 0;
      const x = Math.min(...xs) - half;
      const y = Math.min(...ys) - half;
      return { x, y, w: Math.max(...xs) + half - x, h: Math.max(...ys) + half - y };
    }
    case "box":
    case "blur":
      return normalizeBox(m.rect);
    case "text":
    case "step":
      return measureText(m);
  }
}
