// Painting marks onto a canvas, in image pixels. Shared by the editor's live
// canvas and the final flatten.
import { paintHide } from "./hide";
import { curveSegments, headFrom } from "./curve";
import { markBounds } from "./gesture";
import { blendOf, boxBlendOf, groundFor, MARKER_ALPHA } from "./marker";
import { arrowPoints, COLORS, isHighlight, MARKER_COLORS, markerWidth, normalizeBox, SIZE_SCALE, stepLabel, stepLabels, type ArrowMark, type Box, type Color, type Mark, type Measure, type Pt, type Size, type StepMark } from "./marks";
import { layoutText, LINE_HEIGHT } from "./text";

const OUTLINE_DARK = "#15171c";
const OUTLINE_LIGHT = "#ffffff";

/** Rounded to a hundredth of a pixel, so 0.6 × 6 is 3.6 and not 3.5999999999999996. */
const hundredths = (v: number) => Math.round(v * 100) / 100;

/** A medium mark's line width and letter size, in points: bold enough to read in a shared screenshot. */
export const STROKE_PT = 5.6;
export const TEXT_PT = 28;
/** A medium step badge's diameter, in points. */
export const STEP_PT = 40;

/** The square a step badge fills, centred on its `at`, for its size and the capture's density. */
export function stepBox(m: StepMark, density: number): Box {
  const d = STEP_PT * density * SIZE_SCALE[m.size ?? "m"];
  return { x: m.at.x - d / 2, y: m.at.y - d / 2, w: d, h: d };
}

/** A step badge's canvas font: the glyph shrinks as it gets longer, the circle stays the same. */
export function stepFont(density: number, m: StepMark, glyph: string): string {
  const k = glyph.length <= 1 ? 0.55 : glyph.length === 2 ? 0.42 : 0.33;
  return `bold ${hundredths(stepBox(m, density).w * k)}px -apple-system, "Segoe UI", system-ui, sans-serif`;
}

/**
 * A medium line's width in image pixels. Marks are sized in points, so they look the same on any
 * display and whatever area was picked: `density` is the capture's pixels per point (2 on Retina).
 */
export function strokeWidth(density: number): number {
  return STROKE_PT * density;
}

/** A text mark's letter size in image pixels, for its size (medium by default). */
export function fontSize(density: number, size: Size = "m"): number {
  return hundredths(TEXT_PT * density * SIZE_SCALE[size]);
}

/** The canvas font for text marks; the editor measures with this too. */
export function textFont(density: number, size: Size = "m"): string {
  return `bold ${fontSize(density, size)}px -apple-system, "Segoe UI", system-ui, sans-serif`;
}

/** A mark's line width: a medium line's, times its size. */
const widthOf = (m: { size?: Size }, w: number) => hundredths(w * SIZE_SCALE[m.size ?? "m"]);

/** The outline that keeps a mark readable on any image: dark around white, white around the rest. */
const outlineOf = (c: Color) => (c === "white" ? OUTLINE_DARK : OUTLINE_LIGHT);

/**
 * How much of its colour a tinted rectangle shows: more for yellow, faint on a light page. White only
 * shows on a dark image (it is screened there and multiplied, so unseen, on a light one).
 */
const TINT_ALPHA: Record<Color, number> = { red: 0.2, yellow: 0.32, blue: 0.2, green: 0.2, black: 0.2, white: 0.25 };

/** A tinted rectangle's inside: its colour, seen through. */
export function tintOf(c: Color): string {
  const n = parseInt(COLORS[c].slice(1), 16);
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${TINT_ALPHA[c]})`;
}

/** What a spotlight lays over the image outside it. */
export const SPOTLIGHT_DIM = "rgba(0, 0, 0, 0.55)";

const HEAD_ANGLE = Math.PI / 7;

function head(tip: Pt, from: Pt, len: number): Pt[] {
  const back = Math.atan2(from.y - tip.y, from.x - tip.x);
  const wing = (a: number): Pt => ({ x: tip.x + len * Math.cos(a), y: tip.y + len * Math.sin(a) });
  return [wing(back + HEAD_ANGLE), tip, wing(back - HEAD_ANGLE)];
}

/** A shaft plus open chevron heads (wing, tip, wing); the tip sits exactly on the endpoint. */
export function arrowGeometry(from: Pt, to: Pt, width: number, both: boolean): { shaft: [Pt, Pt]; heads: Pt[][] } {
  const len = width * 4;
  const heads = [head(to, from, len)];
  if (both) heads.push(head(from, to, len));
  return { shaft: [from, to], heads };
}

/** The open chevron heads of an arrow with any bends, each pointing along the curve's end. */
export function arrowHeads(m: ArrowMark, width: number): Pt[][] {
  if (m.heads === "none") return [];
  const pts = arrowPoints(m);
  const len = width * 4;
  const out = [head(m.to, headFrom(pts, true), len)];
  if (m.heads === "both") out.push(head(m.from, headFrom(pts, false), len));
  return out;
}

type Pass = { style: string; extra: number };

function passes(color: Color, w: number): Pass[] {
  return [
    { style: outlineOf(color), extra: w },
    { style: COLORS[color], extra: 0 },
  ];
}

/** The part of `r` inside a `width`×`height` image; `null` when none of it is. */
export function clampToCanvas(
  r: { x: number; y: number; w: number; h: number },
  width: number,
  height: number,
): { x: number; y: number; w: number; h: number } | null {
  const x = Math.max(0, r.x);
  const y = Math.max(0, r.y);
  const w = Math.min(width, r.x + r.w) - x;
  const h = Math.min(height, r.y + r.h) - y;
  return w > 0 && h > 0 ? { x, y, w, h } : null;
}

/** Where the image sits on the canvas, in canvas pixels: marks may reach past it. */
export type Frame = { x: number; y: number; w: number; h: number };

/**
 * Paints the image and the marks. Marks are in image pixels; `frame` puts the image on a larger
 * canvas (the editor's room around it, or an export grown to fit marks drawn outside it),
 * which is transparent outside the image. Without `frame` the canvas is the image. `density` is
 * the capture's pixels per point, which sizes the marks.
 */
export function drawDoc(
  ctx: CanvasRenderingContext2D,
  img: CanvasImageSource,
  marks: Mark[],
  frame: Frame = { x: 0, y: 0, w: ctx.canvas.width, h: ctx.canvas.height },
  density = 1,
): void {
  const w = strokeWidth(density);
  const grown = frame.x !== 0 || frame.y !== 0 || frame.w !== ctx.canvas.width || frame.h !== ctx.canvas.height;
  ctx.save();
  if (grown) {
    ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
    ctx.translate(frame.x, frame.y);
  }
  ctx.drawImage(img, 0, 0);

  for (const m of marks) {
    if (m.kind !== "blur") continue;
    // Only the image is hidden: the part of a mark outside it stays as it is. Drawn from nothing
    // under it (see hide.ts), never from the hidden pixels.
    const r = clampToCanvas(normalizeBox(m.rect), frame.w, frame.h);
    if (r) paintHide(ctx, img, m.id, m.look ?? "blur", r, frame.w, frame.h, density);
  }

  // Spotlights: one dim over the image, with a hole for each. Each clip keeps the image minus one
  // spotlight; clips intersect, so together they keep the image minus all of them, and overlaps
  // are lit once, never dimmed twice. Under every other mark, so no mark is dimmed.
  const spots = marks.filter((m) => m.kind === "box" && m.fill === "spotlight");
  if (spots.length) {
    ctx.save();
    for (const m of spots) {
      if (m.kind !== "box") continue;
      const r = normalizeBox(m.rect);
      ctx.beginPath();
      ctx.rect(0, 0, frame.w, frame.h);
      ctx.rect(r.x, r.y, r.w, r.h);
      ctx.clip("evenodd");
    }
    ctx.fillStyle = SPOTLIGHT_DIM;
    ctx.fillRect(0, 0, frame.w, frame.h);
    ctx.restore();
  }

  // Highlights: right after Hide, under every other mark. Each picks its blend from the image and
  // Hide under it, all before any is painted, so one highlight never sways another.
  // The ground they read is kept apart from this canvas (see marker.ts), so a redraw reads nothing
  // for highlights that have not changed.
  const highlights = marks.filter(isHighlight).filter((m) => MARKER_COLORS.includes(m.color));
  const hides = marks.filter((m) => m.kind === "blur");
  const tintedBoxes = marks.some((m) => m.kind === "box" && m.fill === "tint");
  const ground = highlights.length || tintedBoxes
    ? groundFor(img, JSON.stringify(hides), frame.w, frame.h, (g) => {
        g.drawImage(img, 0, 0);
        for (const m of hides) {
          if (m.kind !== "blur") continue;
          const r = clampToCanvas(normalizeBox(m.rect), frame.w, frame.h);
          if (r) paintHide(g, img, m.id, m.look ?? "blur", r, frame.w, frame.h, density);
        }
      })
    : null;
  const blends = highlights.map((m) => blendOf(ground, m, markerWidth(density, m.size) / 2));
  highlights.forEach((m, i) => {
    ctx.save();
    ctx.globalCompositeOperation = blends[i];
    ctx.globalAlpha = MARKER_ALPHA[blends[i]][m.color];
    ctx.strokeStyle = COLORS[m.color];
    ctx.lineWidth = markerWidth(density, m.size);
    ctx.lineCap = "butt";
    ctx.lineJoin = "round";
    ctx.beginPath();
    smoothPath(ctx, m.points);
    ctx.stroke();
    ctx.restore();
  });

  ctx.lineJoin = "round";
  ctx.lineCap = "round";

  for (const m of marks) {
    if (m.kind !== "box") continue;
    const mw = widthOf(m, w);
    // Filled (tint or solid): the outline stays outside, and the fill goes between it and the line.
    // A spotlight is clear inside, so it keeps its outline on both sides like a plain one.
    const tinted = m.fill === "tint" || m.fill === "solid";
    const r = normalizeBox(m.rect);
    passes(m.color, mw).forEach((p, i) => {
      // A tinted box's outline stays outside it: the tint is see-through, so an outline under it
      // would show as a pale band on a dark image. The tint then meets the line with nothing
      // between them.
      if (i === 0 && tinted) {
        const pad = 2 * mw + 1;
        ctx.save();
        ctx.beginPath();
        ctx.rect(r.x - pad, r.y - pad, r.w + 2 * pad, r.h + 2 * pad);
        ctx.rect(r.x, r.y, r.w, r.h);
        ctx.clip("evenodd");
      }
      if (i === 1 && tinted) {
        ctx.restore();
        // Like a highlight: multiply on a light image, so dark text under it stays dark; screen
        // on a dark one, so light text stays light.
        ctx.globalCompositeOperation = m.fill === "solid" ? "source-over" : boxBlendOf(ground, m);
        ctx.fillStyle = m.fill === "solid" ? COLORS[m.color] : tintOf(m.color);
        ctx.fillRect(r.x, r.y, r.w, r.h);
        ctx.globalCompositeOperation = "source-over";
      }
      ctx.strokeStyle = p.style;
      ctx.lineWidth = mw + p.extra;
      ctx.strokeRect(m.rect.x, m.rect.y, m.rect.w, m.rect.h);
    });
  }

  for (const m of marks) {
    if (m.kind !== "arrow") continue;
    const mw = widthOf(m, w);
    const heads = arrowHeads(m, mw);
    const segs = m.via?.length ? curveSegments(arrowPoints(m)) : [];
    for (const p of passes(m.color, mw)) {
      ctx.strokeStyle = p.style;
      ctx.lineWidth = mw + p.extra;
      ctx.beginPath();
      ctx.moveTo(m.from.x, m.from.y);
      if (segs.length) for (const s of segs) ctx.bezierCurveTo(s.c1.x, s.c1.y, s.c2.x, s.c2.y, s.b.x, s.b.y);
      else ctx.lineTo(m.to.x, m.to.y);
      for (const h of heads) {
        ctx.moveTo(h[0].x, h[0].y);
        ctx.lineTo(h[1].x, h[1].y);
        ctx.lineTo(h[2].x, h[2].y);
      }
      ctx.stroke();
    }
  }

  for (const m of marks) {
    if (m.kind !== "pencil" || isHighlight(m)) continue;
    const mw = widthOf(m, w);
    for (const p of passes(m.color, mw)) {
      ctx.strokeStyle = p.style;
      ctx.lineWidth = mw + p.extra;
      ctx.beginPath();
      smoothPath(ctx, m.points);
      ctx.stroke();
    }
  }

  ctx.textBaseline = "top";
  ctx.lineJoin = "round";
  for (const m of marks) {
    if (m.kind !== "text") continue;
    ctx.font = textFont(density, m.size);
    const fontPx = fontSize(density, m.size);
    const lineH = fontPx * LINE_HEIGHT;
    ctx.strokeStyle = outlineOf(m.color);
    ctx.lineWidth = widthOf(m, w);
    ctx.fillStyle = COLORS[m.color];
    // Each line sits in the middle of its line height, as in the typing field.
    layoutText(m, fontPx, (s) => ctx.measureText(s).width).lines.forEach((line, i) => {
      const y = m.at.y + i * lineH + (lineH - fontPx) / 2;
      ctx.strokeText(line, m.at.x, y);
      ctx.fillText(line, m.at.x, y);
    });
  }

  // Badges go last so nothing hides a number; among themselves they keep mark order.
  const labels = stepLabels(marks);
  for (const m of marks) if (m.kind === "step") paintStep(ctx, m, labels.get(m.id) ?? "", density, w);
  ctx.restore();
}

/**
 * Paints the Step tool's preview, a faint copy of the next badge numbered as if it were added to
 * `marks`, on its own canvas laid over the editor's: a pointer move redraws only this, never the
 * image and its hidden parts. Without `preview` the canvas is just cleared.
 */
export function drawPreview(
  ctx: CanvasRenderingContext2D,
  marks: Mark[],
  preview: StepMark | undefined,
  frame: Frame = { x: 0, y: 0, w: ctx.canvas.width, h: ctx.canvas.height },
  density = 1,
): void {
  ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  if (!preview) return;
  const next = marks.filter((m) => m.kind === "step" && m.style === preview.style).length + 1;
  ctx.save();
  ctx.translate(frame.x, frame.y);
  ctx.globalAlpha = 0.45;
  paintStep(ctx, preview, stepLabel(preview.style, next), density, strokeWidth(density));
  ctx.restore();
}

/** One badge: a filled circle with a ring and its glyph, both white (dark on a white badge). */
function paintStep(ctx: CanvasRenderingContext2D, m: StepMark, glyph: string, density: number, w: number): void {
  const box = stepBox(m, density);
  const ink = outlineOf(m.color);
  ctx.beginPath();
  ctx.arc(m.at.x, m.at.y, box.w / 2, 0, Math.PI * 2);
  ctx.fillStyle = COLORS[m.color];
  ctx.fill();
  ctx.strokeStyle = ink;
  ctx.lineWidth = widthOf(m, w) * 0.5;
  ctx.stroke();
  ctx.font = stepFont(density, m, glyph);
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = ink;
  ctx.fillText(glyph, m.at.x, m.at.y);
  ctx.textAlign = "start";
}

/**
 * A freehand path, smoothed: straight to the first midpoint, then a curve through each midpoint
 * with the recorded point as its control, so a shaky hand draws a soft line. One point is a dot.
 */
function smoothPath(ctx: CanvasRenderingContext2D, pts: Pt[]): void {
  ctx.moveTo(pts[0].x, pts[0].y);
  if (pts.length === 1) {
    ctx.lineTo(pts[0].x, pts[0].y);
    return;
  }
  for (let i = 1; i < pts.length - 1; i++) {
    const mid = { x: (pts[i].x + pts[i + 1].x) / 2, y: (pts[i].y + pts[i + 1].y) / 2 };
    ctx.quadraticCurveTo(pts[i].x, pts[i].y, mid.x, mid.y);
  }
  const last = pts[pts.length - 1];
  ctx.lineTo(last.x, last.y);
}

/**
 * The area the finished image covers, in image pixels: the capture, grown to take in every mark
 * drawn past its edges (with room for strokes, outlines and heads). Whole pixels.
 */
export function exportRect(
  marks: Mark[],
  width: number,
  height: number,
  measureText: Measure,
  density = 1,
): Box {
  const w = strokeWidth(density);
  let x0 = 0;
  let y0 = 0;
  let x1 = width;
  let y1 = height;
  for (const m of marks) {
    if (m.kind === "blur") continue; // only ever blurs the image itself
    const b = markBounds(m, measureText, density);
    // A highlight's bounds already hold its band; it has no outline or heads to make room for.
    const pad = isHighlight(m) ? 0 : widthOf(m, w) * 3;
    x0 = Math.min(x0, b.x - pad);
    y0 = Math.min(y0, b.y - pad);
    x1 = Math.max(x1, b.x + b.w + pad);
    y1 = Math.max(y1, b.y + b.h + pad);
  }
  x0 = Math.floor(x0);
  y0 = Math.floor(y0);
  return { x: x0, y: y0, w: Math.ceil(x1) - x0, h: Math.ceil(y1) - y0 };
}

/**
 * The area the finished image covers: exactly the crop when there is one (marks outside it are
 * cut off), else the capture grown to fit the marks (`exportRect`).
 */
export function outputRect(marks: Mark[], width: number, height: number, measureText: Measure, density = 1, crop?: Box): Box {
  return crop ?? exportRect(marks, width, height, measureText, density);
}

/**
 * Paints image + marks on an offscreen canvas and returns PNG bytes. Cropped, it is the crop's
 * pixels; else the canvas grows past the capture to fit marks drawn outside it, and that extra
 * area is transparent.
 */
export async function flatten(img: ImageBitmap, marks: Mark[], density = 1, crop?: Box): Promise<Uint8Array> {
  const make = (w: number, h: number) => {
    if (typeof OffscreenCanvas !== "undefined") {
      const c = new OffscreenCanvas(w, h);
      return {
        ctx: c.getContext("2d") as unknown as CanvasRenderingContext2D | null,
        toBlob: () => c.convertToBlob({ type: "image/png" }),
      };
    }
    if (typeof document !== "undefined") {
      const c = document.createElement("canvas");
      c.width = w;
      c.height = h;
      return {
        ctx: c.getContext("2d"),
        toBlob: () =>
          new Promise<Blob>((resolve, reject) =>
            c.toBlob((b) => (b ? resolve(b) : reject(new Error("PNG encoding failed"))), "image/png"),
          ),
      };
    }
    throw new Error("no canvas available to flatten the screenshot");
  };
  // Text is measured with the font it is drawn in, on a scratch canvas.
  const probe = make(1, 1).ctx;
  const measure: Measure = (m) => {
    if (m.kind === "step") return stepBox(m, density);
    const fontPx = fontSize(density, m.size);
    if (probe) probe.font = textFont(density, m.size);
    return layoutText(m, fontPx, (s) => (probe ? probe.measureText(s).width : s.length * fontPx * 0.6)).box;
  };
  const r = outputRect(marks, img.width, img.height, measure, density, crop);
  const { ctx, toBlob } = make(r.w, r.h);
  if (!ctx) throw new Error("no 2d context");
  drawDoc(ctx, img, marks, { x: -r.x, y: -r.y, w: img.width, h: img.height }, density);
  return new Uint8Array(await (await toBlob()).arrayBuffer());
}
