// Snapping the crop frame to the borders in the screenshot (panels, cards, windows): found once
// when Crop opens; the frame's sides jump onto one when near it.
import type { Box } from "./marks";

/** A straight border in the image: a vertical one at x = `at` from y `from` to `to`, or a horizontal one. */
export interface Edge {
  at: number;
  from: number;
  to: number;
}
export interface Edges {
  /** Vertical borders (a line between columns `at - 1` and `at`). */
  v: Edge[];
  /** Horizontal borders. */
  h: Edge[];
}

/** How different two neighbouring pixels' brightness must be (0–255) to count as a border. */
const CONTRAST = 22;
/** A border must run unbroken for this long, in pixels (and a share of the image), to count:
 *  text and icons make many short edges that would make the frame sticky. */
const MIN_RUN_PX = 48;
const MIN_RUN_SHARE = 0.05;
/** Gaps a border may have and still count as one, in pixels (antialiasing, dotted lines). */
const GAP_PX = 2;
/** Borders this close side by side are one line's two edges (a 1–2 px separator, antialiasing):
 *  only one of them counts. */
const SAME_LINE_PX = 3;

/** The long borders in `img`, plus its own four sides. */
export function findEdges(img: ImageBitmap): Edges {
  const w = img.width;
  const h = img.height;
  // No canvas to read pixels with (tests): the image's own sides only.
  if (typeof OffscreenCanvas === "undefined") return edgesFromLuma(null, w, h);
  const c = new OffscreenCanvas(w, h);
  const ctx = c.getContext("2d");
  if (!ctx) return edgesFromLuma(null, w, h);
  ctx.drawImage(img, 0, 0);
  const px = ctx.getImageData(0, 0, w, h).data;
  const lum = new Uint8Array(w * h);
  for (let i = 0, j = 0; i < lum.length; i++, j += 4) lum[i] = (px[j] * 54 + px[j + 1] * 183 + px[j + 2] * 19) >> 8;
  return edgesFromLuma(lum, w, h);
}

/** The long borders in a `w`×`h` brightness image (row by row, 0–255), plus its own four sides. */
export function edgesFromLuma(lum: Uint8Array | null, w: number, h: number): Edges {
  const sides: Edges = { v: [{ at: 0, from: 0, to: h }, { at: w, from: 0, to: h }], h: [{ at: 0, from: 0, to: w }, { at: h, from: 0, to: w }] };
  if (!lum) return sides;
  const scan = (lines: number, len: number, diff: (line: number, k: number) => number, min: number): Edge[] => {
    const out: (Edge & { len: number })[] = [];
    for (let a = 1; a < lines; a++) {
      let start = -1;
      let gap = 0;
      for (let k = 0; k <= len; k++) {
        const on = k < len && diff(a, k) >= CONTRAST;
        if (on) {
          if (start < 0) start = k;
          gap = 0;
        } else if (start >= 0 && (++gap > GAP_PX || k === len)) {
          // The run ends at a gap, or at the image's far edge: a border that reaches it still
          // counts (a sidebar's edge runs to the bottom of a window).
          const end = k - gap + 1;
          if (end - start >= min) out.push({ at: a, from: start, to: end, len: end - start });
          start = -1;
          gap = 0;
        }
      }
    }
    // A thin line or a soft (antialiased) border shows as steps a pixel or few apart: keep the
    // longer, or the first of two as long.
    const wins = (o: Edge & { len: number }, e: Edge & { len: number }) =>
      o.len > e.len || (o.len === e.len && o.at < e.at);
    return out
      .filter((e) => !out.some((o) => o !== e && Math.abs(o.at - e.at) <= SAME_LINE_PX && wins(o, e) && o.from < e.to && e.from < o.to))
      .map(({ at, from, to }) => ({ at, from, to }));
  };
  const v = scan(w, h, (x, y) => Math.abs(lum[y * w + x] - lum[y * w + x - 1]), Math.max(MIN_RUN_PX, h * MIN_RUN_SHARE));
  const hz = scan(h, w, (y, x) => Math.abs(lum[y * w + x] - lum[(y - 1) * w + x]), Math.max(MIN_RUN_PX, w * MIN_RUN_SHARE));
  return { v: [...sides.v, ...v], h: [...sides.h, ...hz] };
}

/** A border a side snapped to, to draw as a guide. */
export interface Guide {
  axis: "v" | "h";
  edge: Edge;
}

/** The border nearest `pos` within `tol` that runs alongside `lo…hi` (the frame's side), if any. */
function nearest(edges: Edge[], pos: number, lo: number, hi: number, tol: number): Edge | null {
  let best: Edge | null = null;
  for (const e of edges) {
    if (e.to <= lo || e.from >= hi) continue;
    const d = Math.abs(e.at - pos);
    if (d <= tol && (!best || d < Math.abs(best.at - pos))) best = e;
  }
  return best;
}

/**
 * `box` with the sides that `moving` names pulled onto nearby borders. With `whole`, the box
 * moves as one: whichever side is nearest a border, on each axis, takes it there. With
 * `pointer` (a dragged corner), a side only takes a border that passes within `reach` of the
 * pointer, so a border far along the side, away from where you are looking, doesn't pull it.
 */
export function snapBox(
  box: Box,
  moving: { l: boolean; r: boolean; t: boolean; b: boolean },
  edges: Edges,
  tol: number,
  whole: boolean,
  img: { w: number; h: number },
  pointer?: { x: number; y: number; reach: number },
): { box: Box; guides: Guide[] } {
  let l = box.x;
  let t = box.y;
  let r = box.x + box.w;
  let b = box.y + box.h;
  const guides: Guide[] = [];
  if (whole) {
    const sx = [nearest(edges.v, l, t, b, tol), nearest(edges.v, r, t, b, tol)];
    const dx = sx.map((e, i) => (e ? e.at - (i ? r : l) : Infinity));
    const ix = Math.abs(dx[0]) <= Math.abs(dx[1]) ? 0 : 1;
    if (sx[ix] && l + dx[ix] >= 0 && r + dx[ix] <= img.w) {
      l += dx[ix];
      r += dx[ix];
      guides.push({ axis: "v", edge: sx[ix]! });
    }
    const sy = [nearest(edges.h, t, l, r, tol), nearest(edges.h, b, l, r, tol)];
    const dy = sy.map((e, i) => (e ? e.at - (i ? b : t) : Infinity));
    const iy = Math.abs(dy[0]) <= Math.abs(dy[1]) ? 0 : 1;
    if (sy[iy] && t + dy[iy] >= 0 && b + dy[iy] <= img.h) {
      t += dy[iy];
      b += dy[iy];
      guides.push({ axis: "h", edge: sy[iy]! });
    }
    return { box: { x: l, y: t, w: r - l, h: b - t }, guides };
  }
  const side = (on: boolean, pos: number, axis: "v" | "h", lo: number, hi: number, ok: (at: number) => boolean) => {
    if (!on) return pos;
    const e = nearest(axis === "v" ? edges.v : edges.h, pos, lo, hi, tol);
    if (!e || !ok(e.at)) return pos;
    guides.push({ axis, edge: e });
    return e.at;
  };
  const MIN = 16;
  // Where along a side a border must pass: the whole side, or the stretch near the pointer.
  const [vLo, vHi] = pointer ? [pointer.y - pointer.reach, pointer.y + pointer.reach] : [t, b];
  const [hLo, hHi] = pointer ? [pointer.x - pointer.reach, pointer.x + pointer.reach] : [l, r];
  l = side(moving.l, l, "v", vLo, vHi, (at) => at <= r - MIN);
  r = side(moving.r, r, "v", vLo, vHi, (at) => at >= l + MIN);
  t = side(moving.t, t, "h", hLo, hHi, (at) => at <= b - MIN);
  b = side(moving.b, b, "h", hLo, hHi, (at) => at >= t + MIN);
  return { box: { x: l, y: t, w: r - l, h: b - t }, guides };
}

/**
 * `p` pulled onto the borders near it, on each axis on its own: where a new frame starts. A
 * border counts if it runs past `p` or ends within `tol` of it, so a card's corner catches a
 * press just outside it.
 */
export function snapPoint(p: { x: number; y: number }, edges: Edges, tol: number): { p: { x: number; y: number }; guides: Guide[] } {
  const guides: Guide[] = [];
  const v = nearest(edges.v, p.x, p.y - tol, p.y + tol, tol);
  const h = nearest(edges.h, p.y, p.x - tol, p.x + tol, tol);
  if (v) guides.push({ axis: "v", edge: v });
  if (h) guides.push({ axis: "h", edge: h });
  return { p: { x: v ? v.at : p.x, y: h ? h.at : p.y }, guides };
}
