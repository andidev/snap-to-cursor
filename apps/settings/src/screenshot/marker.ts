// The Marker's look: each highlight picks multiply (light ground) or screen (dark ground) from the
// pixels under it, so text stays readable on light and dark screenshots alike. Nothing is stored:
// the choice is made each time the highlight is drawn, the same way in the editor and the export.
import type { Box, BoxMark, Color, PencilMark, Pt } from "./marks";

export type MarkerBlend = "multiply" | "screen";

/** How strong each highlight colour is drawn, per blend (tuned by eye; black and white unused). */
export const MARKER_ALPHA: Record<MarkerBlend, Record<Color, number>> = {
  multiply: { yellow: 0.6, green: 0.45, blue: 0.4, red: 0.45, black: 0, white: 0 },
  screen: { yellow: 0.55, green: 0.5, blue: 0.6, red: 0.55, black: 0, white: 0 },
};

/** Below this lightness (0–1) the ground counts as dark. */
const DARK_BELOW = 0.45;

/** Up to `max` points spread evenly along the polyline, both ends included. */
export function samplePoints(points: Pt[], max = 64): Pt[] {
  if (points.length < 2 || max < 2) return points.slice(0, Math.max(1, max));
  const lengths = [0];
  for (let i = 1; i < points.length; i++) lengths.push(lengths[i - 1] + Math.hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y));
  const total = lengths[lengths.length - 1];
  if (total === 0) return [points[0]];
  const out: Pt[] = [];
  let seg = 1;
  for (let k = 0; k < max; k++) {
    const at = (total * k) / (max - 1);
    while (seg < points.length - 1 && lengths[seg] < at) seg++;
    const a = points[seg - 1];
    const b = points[seg];
    const span = lengths[seg] - lengths[seg - 1];
    const t = span === 0 ? 0 : (at - lengths[seg - 1]) / span;
    out.push({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
  }
  return out;
}

/**
 * The ground's lightness (0–1): the median relative luminance of the RGBA `pixels`, see-through ones
 * skipped. The median follows the background, so letters crossing the band don't sway it.
 */
export function groundLightness(pixels: ArrayLike<number>): number | null {
  const ls: number[] = [];
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] === 0) continue;
    ls.push((0.2126 * pixels[i] + 0.7152 * pixels[i + 1] + 0.0722 * pixels[i + 2]) / 255);
  }
  if (!ls.length) return null;
  ls.sort((x, y) => x - y);
  const mid = ls.length >> 1;
  return ls.length % 2 ? ls[mid] : (ls[mid - 1] + ls[mid]) / 2;
}

/** Screen on dark ground, multiply on light ground (and when nothing could be read). */
export function blendFor(lightness: number | null): MarkerBlend {
  return lightness !== null && lightness < DARK_BELOW ? "screen" : "multiply";
}

/** Where across the band each sampled point is read, as fractions of half the band. */
const ACROSS = [-0.8, -0.4, 0, 0.4, 0.8];

/**
 * The blend for highlight `m`, read from `ground`: the image and any Hide, in image pixels (see
 * `groundFor`). Each sampled point is read at five places across the band, out to most of `reach`
 * (half the band), so the background between and around letters counts, not just the centre line.
 * Places off the `image` (w×h) don't count. Any failure gives multiply.
 */
export function groundBlend(
  ground: CanvasRenderingContext2D,
  m: PencilMark,
  image: { w: number; h: number },
  reach = 0,
): MarkerBlend {
  try {
    const pts = samplePoints(m.points);
    const pixels: number[] = [];
    for (let i = 0; i < pts.length; i++) {
      // Across the stroke here: perpendicular to its direction between the neighbouring samples.
      const a = pts[Math.max(0, i - 1)];
      const b = pts[Math.min(pts.length - 1, i + 1)];
      const len = Math.hypot(b.x - a.x, b.y - a.y);
      const nx = len ? -(b.y - a.y) / len : 0;
      const ny = len ? (b.x - a.x) / len : 1;
      for (const f of reach > 0 ? ACROSS : [0]) {
        const x = pts[i].x + nx * f * reach;
        const y = pts[i].y + ny * f * reach;
        if (x < 0 || y < 0 || x >= image.w || y >= image.h) continue;
        const data = ground.getImageData(Math.floor(x), Math.floor(y), 1, 1)?.data;
        if (!data) return "multiply";
        pixels.push(data[0], data[1], data[2], data[3]);
      }
    }
    return blendFor(groundLightness(pixels));
  } catch {
    return "multiply";
  }
}

/** Each highlight's blend, kept while the highlight and the ground under it stay the same. */
const blends = new WeakMap<PencilMark, { ground: CanvasRenderingContext2D; blend: MarkerBlend }>();

/**
 * The blend for highlight `m` on `ground`, read once per highlight: marks are replaced, never
 * changed, so an unchanged highlight is the same object on the next redraw. No ground: multiply.
 */
export function blendOf(ground: CanvasRenderingContext2D | null, m: PencilMark, reach = 0): MarkerBlend {
  if (!ground) return "multiply";
  const kept = blends.get(m);
  if (kept && kept.ground === ground) return kept.blend;
  const blend = groundBlend(ground, m, { w: ground.canvas.width, h: ground.canvas.height }, reach);
  blends.set(m, { ground, blend });
  return blend;
}

/** How many points a side a tinted rectangle's ground is read at. */
const GRID = 8;

/**
 * The blend for a tinted rectangle over `rect`, read from `ground` like a highlight's (see
 * `groundBlend`): a GRID×GRID spread of points over the part of it on the `image` (w×h), by their
 * median lightness, so text inside doesn't sway it. Nothing on the image, or any failure: multiply.
 */
export function boxBlend(ground: CanvasRenderingContext2D, rect: Box, image: { w: number; h: number }): MarkerBlend {
  try {
    // Only the part on the image, so a rectangle hanging off it is still read across what it covers.
    const x0 = Math.max(0, Math.min(rect.x, rect.x + rect.w));
    const y0 = Math.max(0, Math.min(rect.y, rect.y + rect.h));
    const x1 = Math.min(image.w, Math.max(rect.x, rect.x + rect.w));
    const y1 = Math.min(image.h, Math.max(rect.y, rect.y + rect.h));
    if (x1 <= x0 || y1 <= y0) return "multiply";
    const pixels: number[] = [];
    for (let i = 0; i < GRID; i++) {
      for (let j = 0; j < GRID; j++) {
        const x = x0 + ((x1 - x0) * (i + 0.5)) / GRID;
        const y = y0 + ((y1 - y0) * (j + 0.5)) / GRID;
        const data = ground.getImageData(Math.floor(x), Math.floor(y), 1, 1)?.data;
        if (!data) return "multiply";
        pixels.push(data[0], data[1], data[2], data[3]);
      }
    }
    return blendFor(groundLightness(pixels));
  } catch {
    return "multiply";
  }
}

/** Each tinted rectangle's blend, kept while the rectangle and the ground under it stay the same. */
const boxBlends = new WeakMap<BoxMark, { ground: CanvasRenderingContext2D; blend: MarkerBlend }>();

/** The blend for tinted rectangle `m` on `ground`, read once per rectangle, like `blendOf`. No ground: multiply. */
export function boxBlendOf(ground: CanvasRenderingContext2D | null, m: BoxMark): MarkerBlend {
  if (!ground) return "multiply";
  const kept = boxBlends.get(m);
  if (kept && kept.ground === ground) return kept.blend;
  const blend = boxBlend(ground, m.rect, { w: ground.canvas.width, h: ground.canvas.height });
  boxBlends.set(m, { ground, blend });
  return blend;
}

function scratchCanvas(w: number, h: number): CanvasRenderingContext2D | null {
  if (typeof document === "undefined") return null;
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  try {
    return c.getContext("2d", { willReadFrequently: true });
  } catch {
    return null;
  }
}

/** Each image's ground, for the Hide marks it was painted with (`key`). */
const grounds = new WeakMap<object, { key: string; ctx: CanvasRenderingContext2D | null }>();

/**
 * The image with its Hide marks painted on a w×h canvas kept for reading pixels, in image pixels,
 * whatever the editor's zoom or offset, so the editor and the export read the same pixels.
 * `paint` draws them; it runs again only when `img` or the Hide marks (`key`) change.
 */
export function groundFor(
  img: object,
  key: string,
  w: number,
  h: number,
  paint: (ground: CanvasRenderingContext2D) => void,
  make: (w: number, h: number) => CanvasRenderingContext2D | null = scratchCanvas,
): CanvasRenderingContext2D | null {
  const full = `${w}x${h}:${key}`;
  const kept = grounds.get(img);
  if (kept && kept.key === full) return kept.ctx;
  const ctx = make(w, h);
  if (ctx) paint(ctx);
  grounds.set(img, { key: full, ctx });
  return ctx;
}
