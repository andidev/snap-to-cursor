// Annotation marks: the model, its reducer, undo history and hit-testing.
// Pure TypeScript shared by every OS; coordinates are image pixels.
import type { HideLook } from "./hide";
import { sampleCurve } from "./curve";

export type Color = "red" | "yellow" | "blue" | "green" | "black" | "white";

export const COLORS: Record<Color, string> = {
  red: "#e5484d",
  yellow: "#f5c400",
  blue: "#3b5bff",
  green: "#1f9d55",
  black: "#15171c",
  white: "#ffffff",
};

export type Pt = { x: number; y: number };
/**
 * A mark's size: small, medium (the default, left out of the mark) or large. Text gets that letter
 * size, lines that thickness, in points (see draw.ts): 15, 28 and 42 pt text, 3, 5.6 and 8.4 pt
 * lines.
 */
export type Size = "s" | "m" | "l";
export const SIZES: Size[] = ["s", "m", "l"];
export const SIZE_SCALE: Record<Size, number> = { s: 15 / 28, m: 1, l: 1.5 };
export type Box = { x: number; y: number; w: number; h: number };
/**
 * Text: lines split by Enter. With a `width` (set by dragging its side) it wraps to that width;
 * without one it is as wide as its longest line. `at` is the box's top-left.
 */
export type TextMark = { id: string; kind: "text"; at: Pt; text: string; width?: number; color: Color; size?: Size };
/** Where an arrow has heads: at `to`, at both ends, or none (a plain line). */
export type Heads = "end" | "both" | "none";
/** An arrow: a smooth curve from `from` through its bends (`via`, in order) to `to`. */
export type ArrowMark = { id: string; kind: "arrow"; from: Pt; to: Pt; via?: Pt[]; heads: Heads; color: Color; size?: Size };
/**
 * A freehand line (Figma's Pencil): the pointer's path, drawn smoothed. With `highlighter` it is a
 * Marker highlight: a wide see-through band drawn under the other marks (see marker.ts).
 */
export type PencilMark = { id: string; kind: "pencil"; points: Pt[]; color: Color; size?: Size; highlighter?: true };
/** A Marker highlight. */
export type HighlightMark = PencilMark & { highlighter: true };
export const isHighlight = (m: Mark): m is HighlightMark => m.kind === "pencil" && m.highlighter === true;
/** The colours a highlight can have: black and white mean nothing as a highlight. */
/** A highlight that paints nothing: every point within a pixel of the first (flat ends draw no dot). */
export const isEmptyHighlight = (m: Mark): boolean =>
  isHighlight(m) && m.points.every((p) => Math.hypot(p.x - m.points[0].x, p.y - m.points[0].y) < 1);
export const MARKER_COLORS: Color[] = ["yellow", "green", "blue", "red"];
/** A highlight's band height in points, per size: sized to UI text. */
export const MARKER_PT: Record<Size, number> = { s: 14, m: 20, l: 28 };
/** A highlight's band height in image pixels. */
export function markerWidth(density: number, size: Size = "m"): number {
  return Math.round(MARKER_PT[size] * density * 100) / 100;
}
/** How a step badge is counted: 1, 2, 3 … or A, B, C …. */
export type StepStyle = "number" | "letter";
export const STEP_STYLES: StepStyle[] = ["number", "letter"];
/** A numbered or lettered badge; `at` is its centre. Its glyph comes from its place in the marks. */
export type StepMark = { id: string; kind: "step"; at: Pt; style: StepStyle; color: Color; size?: Size };
/** Measures the marks whose size depends on the canvas: text, and step badges. */
export type Measure = (m: TextMark | StepMark) => Box;
/**
 * A rectangle's inside: nothing (left out of the mark), its colour seen through or opaque, or a
 * spotlight (the image outside it dimmed).
 */
export type BoxFill = "none" | "tint" | "solid" | "spotlight";
export const BOX_FILLS: BoxFill[] = ["none", "tint", "solid", "spotlight"];
export type BoxMark = { id: string; kind: "box"; rect: Box; color: Color; size?: Size; fill?: Exclude<BoxFill, "none"> };
export type Mark =
  | ArrowMark
  | StepMark
  | PencilMark
  | BoxMark
  | TextMark
  /** Hide (the tool once called Blur, hence its kind): `look` is how, blur when left out. */
  | { id: string; kind: "blur"; rect: Box; look?: HideLook };

/**
 * `selected`: the selected marks' ids (several with ⇧-click or ⌘A). `lastColor` and `lastSize`:
 * what the next mark gets (the last one picked); `lastFill` what the next rectangle gets.
 * `lastMarker`: the next highlight's colour, kept apart from the other marks' (yellow when unset).
 */
export type Doc = {
  marks: Mark[];
  selected: string[];
  lastColor: Color;
  lastMarker?: Color;
  lastSize?: Size;
  lastHide?: HideLook;
  lastStep?: StepStyle;
  lastFill?: BoxFill;
  /** What the finished image keeps, in whole image pixels; left out for the whole capture. */
  crop?: Box;
};

export type Action =
  | { type: "add"; mark: Mark }
  | { type: "update"; mark: Mark }
  | { type: "delete"; id: string }
  | { type: "select"; ids: string[] }
  | { type: "flip"; id: string }
  | { type: "heads"; id: string; heads: Heads }
  | { type: "color"; id: string; color: Color }
  | { type: "size"; id: string; size: Size }
  /** A Hide mark's look; the next Hide mark gets it too. */
  | { type: "look"; id: string; look: HideLook }
  /** A step badge's style; the next one gets it too. */
  | { type: "style"; id: string; style: StepStyle }
  /** A rectangle's fill; the next rectangle gets it too. */
  | { type: "fill"; id: string; fill: BoxFill }
  /** The crop (null: the whole capture again), its edges rounded to whole pixels. */
  | { type: "crop"; box: Box | null }
  /** Several actions as one undo step: an edit to every selected mark. */
  | { type: "all"; actions: Action[] };

/** Only changes the selection, so not an undo step. */
const selectsOnly = (a: Action): boolean => a.type === "select" || (a.type === "all" && a.actions.every(selectsOnly));

/** `b` with each edge on a whole pixel. */
export function wholePixels(b: Box): Box {
  const x = Math.round(b.x);
  const y = Math.round(b.y);
  return { x, y, w: Math.round(b.x + b.w) - x, h: Math.round(b.y + b.h) - y };
}

const sameBox = (a: Box | undefined, b: Box | undefined): boolean =>
  a === b || (!!a && !!b && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h);

/** Sets the crop it already has: no change, so not an undo step. */
const cropsToSame = (doc: Doc, a: Action): boolean => a.type === "crop" && sameBox(doc.crop, a.box ? wholePixels(a.box) : undefined);

function mapMark(doc: Doc, id: string, f: (m: Mark) => Mark): Doc {
  return { ...doc, marks: doc.marks.map((m) => (m.id === id ? f(m) : m)) };
}

const colorOf = (m: Mark): Color | undefined => (m.kind === "blur" ? undefined : m.color);
/** A mark's size; none for blur. */
export const sizeOf = (m: Mark): Size | undefined => (m.kind === "blur" ? undefined : (m.size ?? "m"));

/** `m` at `size` (medium is left out, as the default). Blur has no size. */
export function withSize<M extends Mark>(m: M, size: Size): M {
  if (m.kind === "blur") return m;
  const { size: _old, ...rest } = m as M & { size?: Size };
  return (size === "m" ? rest : { ...rest, size }) as M;
}

/** A rectangle's fill: none when left out. */
export const fillOf = (m: BoxMark): BoxFill => m.fill ?? "none";

/** `m` with `fill` (none is left out, as the default). */
export function withFill(m: BoxMark, fill: BoxFill): BoxMark {
  const { fill: _old, ...rest } = m;
  return fill === "none" ? rest : { ...rest, fill };
}

/** The size one step bigger (`by` 1) or smaller (-1), staying within small…large. */
export function stepSize(size: Size, by: 1 | -1): Size {
  return SIZES[Math.max(0, Math.min(SIZES.length - 1, SIZES.indexOf(size) + by))];
}

/** What a mark's new colour sets: the next highlight's colour, or the other marks' shared one. */
function remembered(doc: Doc, m: Mark | undefined, color: Color | undefined): Pick<Doc, "lastColor" | "lastMarker"> {
  if (!color) return { lastColor: doc.lastColor, lastMarker: doc.lastMarker };
  return m && isHighlight(m) ? { lastColor: doc.lastColor, lastMarker: color } : { lastColor: color, lastMarker: doc.lastMarker };
}

export function reduce(doc: Doc, a: Action): Doc {
  switch (a.type) {
    case "add":
      // A mark given its own colour (text coloured while typing) makes that the next one's too.
      return {
        ...doc,
        marks: [...doc.marks, a.mark],
        selected: [a.mark.id],
        ...remembered(doc, a.mark, colorOf(a.mark)),
        lastSize: sizeOf(a.mark) ?? doc.lastSize,
        lastStep: a.mark.kind === "step" ? a.mark.style : doc.lastStep,
        lastFill: a.mark.kind === "box" ? fillOf(a.mark) : doc.lastFill,
      };
    case "update": {
      const before = doc.marks.find((m) => m.id === a.mark.id);
      const recoloured = before && colorOf(before) !== colorOf(a.mark) ? colorOf(a.mark) : undefined;
      const resized = before && sizeOf(before) !== sizeOf(a.mark) ? sizeOf(a.mark) : undefined;
      return {
        ...mapMark(doc, a.mark.id, () => a.mark),
        ...remembered(doc, a.mark, recoloured),
        lastSize: resized ?? doc.lastSize,
      };
    }
    case "delete":
      return {
        ...doc,
        marks: doc.marks.filter((m) => m.id !== a.id),
        selected: doc.selected.filter((id) => id !== a.id),
      };
    case "select":
      return { ...doc, selected: a.ids };
    case "flip":
      return mapMark(doc, a.id, (m) =>
        m.kind === "arrow" ? { ...m, from: m.to, to: m.from, via: m.via && [...m.via].reverse() } : m,
      );
    case "heads":
      return mapMark(doc, a.id, (m) => (m.kind === "arrow" ? { ...m, heads: a.heads } : m));
    case "color": {
      const mark = doc.marks.find((m) => m.id === a.id);
      // Black and white are not highlight colours: a highlight keeps its own.
      if (mark && isHighlight(mark) && !MARKER_COLORS.includes(a.color)) return doc;
      const next = mapMark(doc, a.id, (m) => (m.kind === "blur" ? m : { ...m, color: a.color }));
      return { ...next, ...remembered(doc, mark, a.color) };
    }
    case "size": {
      const next = mapMark(doc, a.id, (m) => withSize(m, a.size));
      return { ...next, lastSize: a.size };
    }
    case "look": {
      const next = mapMark(doc, a.id, (m) => (m.kind !== "blur" ? m : a.look === "blur" ? { id: m.id, kind: m.kind, rect: m.rect } : { ...m, look: a.look }));
      return { ...next, lastHide: a.look };
    }
    case "style": {
      const next = mapMark(doc, a.id, (m) => (m.kind === "step" ? { ...m, style: a.style } : m));
      return { ...next, lastStep: a.style };
    }
    case "fill": {
      const next = mapMark(doc, a.id, (m) => (m.kind === "box" ? withFill(m, a.fill) : m));
      return { ...next, lastFill: a.fill };
    }
    case "crop": {
      const { crop: _old, ...rest } = doc;
      return a.box ? { ...rest, crop: wholePixels(a.box) } : rest;
    }
    case "all":
      return a.actions.reduce(reduce, doc);
  }
}

/** Undo/redo over whole docs. Selection changes are not undo steps. */
export class History {
  private past: Doc[] = [];
  private future: Doc[] = [];
  private current: Doc;

  constructor(initial: Doc) {
    this.current = initial;
  }

  get doc(): Doc {
    return this.current;
  }

  /** There is a step to undo or redo: the bar's buttons are off without one. */
  get canUndo(): boolean {
    return this.past.length > 0;
  }

  get canRedo(): boolean {
    return this.future.length > 0;
  }

  apply(a: Action): Doc {
    if (cropsToSame(this.current, a)) return this.current;
    const next = reduce(this.current, a);
    if (!selectsOnly(a)) {
      this.past.push(this.current);
      this.future = [];
    }
    this.current = next;
    return next;
  }

  undo(): Doc {
    const prev = this.past.pop();
    if (prev) {
      this.future.push(this.current);
      this.current = this.keepSelection(prev);
    }
    return this.current;
  }

  redo(): Doc {
    const next = this.future.pop();
    if (next) {
      this.past.push(this.current);
      this.current = this.keepSelection(next);
    }
    return this.current;
  }

  private keepSelection(target: Doc): Doc {
    const selected = this.current.selected.filter((id) => target.marks.some((m) => m.id === id));
    return { ...target, selected };
  }
}

/** The glyph of step `n` (1-based): its number, or its letter: A … Z, then AA, AB … */
export function stepLabel(style: StepStyle, n: number): string {
  if (style === "number") return String(n);
  let s = "";
  for (let k = n; k > 0; k = Math.floor((k - 1) / 26)) s = String.fromCharCode(65 + ((k - 1) % 26)) + s;
  return s;
}

/** Every step mark's glyph by id: each style counts on its own, in mark order. */
export function stepLabels(marks: Mark[]): Map<string, string> {
  const count: Record<StepStyle, number> = { number: 0, letter: 0 };
  const labels = new Map<string, string>();
  for (const m of marks) if (m.kind === "step") labels.set(m.id, stepLabel(m.style, ++count[m.style]));
  return labels;
}

function distToSegment(p: Pt, a: Pt, b: Pt): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2));
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

/** An arrow's points in order: its start, its bends, its end. */
export function arrowPoints(m: ArrowMark): Pt[] {
  return [m.from, ...(m.via ?? []), m.to];
}

function distToPolyline(p: Pt, pts: Pt[]): number {
  let best = Infinity;
  for (let i = 0; i < pts.length - 1; i++) best = Math.min(best, distToSegment(p, pts[i], pts[i + 1]));
  return best;
}

/** The same rectangle with non-negative w/h (a reverse drag gives negatives). */
export function normalizeBox(r: Box): Box {
  return { x: Math.min(r.x, r.x + r.w), y: Math.min(r.y, r.y + r.h), w: Math.abs(r.w), h: Math.abs(r.h) };
}

function inBox(p: Pt, rect: Box, pad: number): boolean {
  const r = normalizeBox(rect);
  return p.x >= r.x - pad && p.x <= r.x + r.w + pad && p.y >= r.y - pad && p.y <= r.y + r.h + pad;
}

/** Topmost (last) mark under `p`. Boxes are hit on their outline, not their inside. */
export function hitTest(
  marks: Mark[],
  p: Pt,
  tolerance: number,
  measureText: Measure,
  density = 1,
): string | null {
  // What is on top wins: the other marks, then highlights (painted under them), then Hide (under all).
  const layers: ((m: Mark) => boolean)[] = [(m) => m.kind !== "blur" && !isHighlight(m), isHighlight, (m) => m.kind === "blur"];
  for (const inLayer of layers) {
    for (let i = marks.length - 1; i >= 0; i--) {
      const m = marks[i];
      if (inLayer(m) && hits(m, p, tolerance, measureText, density)) return m.id;
    }
  }
  return null;
}

function hits(m: Mark, p: Pt, tolerance: number, measureText: Measure, density: number): boolean {
  let hit = false;
  switch (m.kind) {
    case "arrow":
      hit = distToPolyline(p, m.via?.length ? sampleCurve(arrowPoints(m)) : [m.from, m.to]) <= tolerance;
      break;
    case "pencil":
      hit = distToPolyline(p, m.points) <= tolerance + (isHighlight(m) ? markerWidth(density, m.size) / 2 : 0);
      break;
    case "box": {
      const r = normalizeBox(m.rect);
      // A filled one is hit anywhere on its colour; a plain one or a spotlight (clear inside) only
      // near its line.
      hit =
        inBox(p, r, tolerance) &&
        (m.fill === "tint" || m.fill === "solid" || !inBox(p, { x: r.x + tolerance, y: r.y + tolerance, w: r.w - 2 * tolerance, h: r.h - 2 * tolerance }, 0));
      break;
    }
    case "blur":
      hit = inBox(p, m.rect, 0);
      break;
    case "text":
      hit = inBox(p, measureText(m), tolerance);
      break;
    case "step":
      hit = Math.hypot(p.x - m.at.x, p.y - m.at.y) <= measureText(m).w / 2 + tolerance;
      break;
  }
  return hit;
}
