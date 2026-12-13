// The Marker's look: each highlight picks multiply (light ground) or screen (dark ground) from the
// pixels under it, so text stays readable on light and dark screenshots alike. Nothing is stored:
// the choice is made each time the highlight is drawn, the same way in the editor and the export.
import type { Color, PencilMark, Pt } from "./marks";

export type MarkerBlend = "multiply" | "screen";

/** How strong each highlight colour is drawn, per blend (tuned by eye; black and white unused). */
export const MARKER_ALPHA: Record<MarkerBlend, Record<Color, number>> = {
  multiply: { yellow: 0.6, green: 0.45, blue: 0.4, red: 0.45, black: 0, white: 0 },
  screen: { yellow: 0.55, green: 0.5, blue: 0.6, red: 0.55, black: 0, white: 0 },
};

/** Below this average lightness (0–1) the ground counts as dark. */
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

/** The mean relative luminance (0–1) of the RGBA pixels at byte offsets `at`; see-through ones skipped. */
export function averageLightness(pixels: ArrayLike<number>, at: number[]): number | null {
  let sum = 0;
  let n = 0;
  for (const i of at) {
    if (pixels[i + 3] === 0) continue;
    sum += (0.2126 * pixels[i] + 0.7152 * pixels[i + 1] + 0.0722 * pixels[i + 2]) / 255;
    n++;
  }
  return n ? sum / n : null;
}

/** Screen on dark ground, multiply on light ground (and when nothing could be read). */
export function blendFor(lightness: number | null): MarkerBlend {
  return lightness !== null && lightness < DARK_BELOW ? "screen" : "multiply";
}

/**
 * The blend for highlight `m`, from what `ctx` holds under it now (the image and any Hide). Only
 * points inside the `image` (w×h, in the marks' pixels) count. Any failure gives multiply.
 */
export function groundBlend(ctx: CanvasRenderingContext2D, m: PencilMark, image: { w: number; h: number }): MarkerBlend {
  try {
    const t = ctx.getTransform?.() ?? { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 };
    const device = samplePoints(m.points)
      .filter((p) => p.x >= 0 && p.y >= 0 && p.x < image.w && p.y < image.h)
      .map((p) => ({ x: Math.floor(t.a * p.x + t.c * p.y + t.e), y: Math.floor(t.b * p.x + t.d * p.y + t.f) }));
    if (!device.length) return "multiply";
    const x0 = Math.min(...device.map((p) => p.x));
    const y0 = Math.min(...device.map((p) => p.y));
    const w = Math.max(...device.map((p) => p.x)) - x0 + 1;
    const h = Math.max(...device.map((p) => p.y)) - y0 + 1;
    const data = ctx.getImageData(x0, y0, w, h)?.data;
    if (!data) return "multiply";
    return blendFor(averageLightness(data, device.map((p) => ((p.y - y0) * w + (p.x - x0)) * 4)));
  } catch {
    return "multiply";
  }
}
