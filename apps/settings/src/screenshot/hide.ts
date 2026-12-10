/**
 * The Hide tool's looks, all drawn from nothing under the mark: a blur of the hidden pixels can be
 * undone for short text (render guesses in the same font, blur them alike, compare), so the
 * hidden area is never read at all. Only a thin ring just outside it is, for its colour.
 *
 * - Blur: random fake lines in that colour's contrast, blurred: it looks like blurred text.
 * - Erase: the ring's colour, as if nothing had been there.
 * - Box: a solid dark box, hidden on purpose.
 */
import type { Box } from "./marks";

export type HideLook = "blur" | "erase" | "box";
export const HIDE_LOOKS: { look: HideLook; label: string; title: string }[] = [
  { look: "blur", label: "Blur", title: "Blur: fake blurred text, made from nothing under it, so it can't be unblurred" },
  { look: "erase", label: "Erase", title: "Erase: filled with the colour around it, as if nothing was there" },
  { look: "box", label: "Box", title: "Box: a solid box, hidden on purpose" },
];

/** The Box look's colour: the app's ink. */
export const HIDE_BOX = "#1f2328";
/** When there is no ring to read (the area covers the whole image). */
const NO_RING = "#808080";
/** How thick the ring read for the colour is, in image pixels. */
const RING_PX = 2;

/** The strips just outside `r` (within a `width`×`height` image), never any of `r` itself. */
export function ringStrips(r: Box, width: number, height: number, t = RING_PX): Box[] {
  const x0 = Math.max(0, r.x - t);
  const x1 = Math.min(width, r.x + r.w + t);
  const strips: Box[] = [
    { x: x0, y: r.y - t, w: x1 - x0, h: t }, // above
    { x: x0, y: r.y + r.h, w: x1 - x0, h: t }, // below
    { x: r.x - t, y: r.y, w: t, h: r.h }, // left
    { x: r.x + r.w, y: r.y, w: t, h: r.h }, // right
  ];
  return strips
    .map((s) => {
      const x = Math.max(0, s.x);
      const y = Math.max(0, s.y);
      return { x, y, w: Math.min(width, s.x + s.w) - x, h: Math.min(height, s.y + s.h) - y };
    })
    .filter((s) => s.w > 0 && s.h > 0);
}

/**
 * The most common colour in RGBA `pixels` (to 4 bits a channel, then the average of those), so
 * a ring crossing a letter or two still gets the page's colour. Null for none.
 */
export function commonColor(pixels: ArrayLike<number>): [number, number, number] | null {
  const buckets = new Map<number, [number, number, number, number]>();
  let best: [number, number, number, number] | null = null;
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const key = ((pixels[i] >> 4) << 8) | ((pixels[i + 1] >> 4) << 4) | (pixels[i + 2] >> 4);
    const b = buckets.get(key) ?? [0, 0, 0, 0];
    b[0] += pixels[i];
    b[1] += pixels[i + 1];
    b[2] += pixels[i + 2];
    b[3] += 1;
    buckets.set(key, b);
    if (!best || b[3] > best[3]) best = b;
  }
  return best ? [Math.round(best[0] / best[3]), Math.round(best[1] / best[3]), Math.round(best[2] / best[3])] : null;
}

const hex = ([r, g, b]: [number, number, number]) => `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
const lum = ([r, g, b]: [number, number, number]) => (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;

function newCanvas(w: number, h: number): CanvasRenderingContext2D | null {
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

/** Each image's ring colours, by area: the editor redraws every frame. */
const ringCache = new WeakMap<object, Map<string, [number, number, number] | null>>();

/** The colour around `r` in `img`, read from the ring only. */
export function colorAround(img: CanvasImageSource, r: Box, width: number, height: number): [number, number, number] | null {
  const key = `${r.x},${r.y},${r.w},${r.h}`;
  let cache = ringCache.get(img as object);
  if (!cache) ringCache.set(img as object, (cache = new Map()));
  if (cache.has(key)) return cache.get(key) ?? null;
  const parts: number[] = [];
  for (const s of ringStrips(r, width, height)) {
    const ctx = newCanvas(s.w, s.h);
    if (!ctx) break;
    try {
      ctx.drawImage(img, s.x, s.y, s.w, s.h, 0, 0, s.w, s.h);
      const d = ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height).data;
      for (let i = 0; i < d.length; i++) parts.push(d[i]);
    } catch {
      break;
    }
  }
  const c = commonColor(parts);
  cache.set(key, c);
  return c;
}

/** A small seeded random (mulberry32): the same mark gets the same fake lines on every frame. */
export function seeded(text: string): () => number {
  let s = 0;
  for (let i = 0; i < text.length; i++) s = (Math.imul(s ^ text.charCodeAt(i), 2654435761) + 1) | 0;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Fake words in rows, in `w`×`h` (from 0,0): text-like, about one line per 22 pt. */
export function fakeLines(seed: string, w: number, h: number, density: number): { blocks: Box[]; band: number } {
  const rnd = seeded(seed);
  const rows = Math.max(1, Math.round(h / (22 * density)));
  const band = h / rows;
  const tall = band * 0.42;
  const blocks: Box[] = [];
  for (let row = 0; row < rows; row++) {
    const y = row * band + (band - tall) / 2;
    const end = w * (row === rows - 1 && rows > 1 ? 0.45 + rnd() * 0.4 : 0.8 + rnd() * 0.2);
    let x = band * 0.15;
    while (x < end) {
      const bw = Math.min(end - x, band * (0.5 + rnd() * 1.4));
      if (bw > band * 0.15) blocks.push({ x, y, w: bw, h: tall });
      x += bw + band * (0.18 + rnd() * 0.12);
    }
  }
  return { blocks, band };
}

/**
 * Paints the Hide mark `look` over `r` (its part on the image, in image pixels; `ctx` already
 * has the image drawn and any translation set). Never reads the hidden pixels.
 */
export function paintHide(
  ctx: CanvasRenderingContext2D,
  img: CanvasImageSource,
  id: string,
  look: HideLook,
  r: Box,
  width: number,
  height: number,
  density: number,
): void {
  ctx.save();
  if (look === "box") {
    ctx.fillStyle = HIDE_BOX;
    ctx.beginPath();
    const radius = Math.min(6 * density, r.w / 4, r.h / 4);
    if (typeof ctx.roundRect === "function") ctx.roundRect(r.x, r.y, r.w, r.h, radius);
    else ctx.rect(r.x, r.y, r.w, r.h);
    ctx.fill();
    ctx.restore();
    return;
  }
  const around = colorAround(img, r, width, height);
  const page = around ? hex(around) : NO_RING;
  ctx.fillStyle = page;
  ctx.fillRect(r.x, r.y, r.w, r.h);
  if (look === "blur") {
    // The fake lines, drawn small and stretched back smoothly: a soft blur of nothing.
    const { blocks, band } = fakeLines(id, r.w, r.h, density);
    const k = Math.max(3, band * 0.3);
    const small = newCanvas(r.w / k, r.h / k);
    if (small) {
      small.fillStyle = page;
      small.fillRect(0, 0, small.canvas.width, small.canvas.height);
      small.fillStyle = around && lum(around) < 0.5 ? "rgba(232,234,237,0.7)" : "rgba(31,35,40,0.7)";
      for (const b of blocks) small.fillRect(b.x / k, b.y / k, b.w / k, b.h / k);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(small.canvas, 0, 0, small.canvas.width, small.canvas.height, r.x, r.y, r.w, r.h);
    }
  }
  ctx.restore();
}
