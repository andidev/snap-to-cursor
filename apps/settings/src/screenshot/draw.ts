// Painting marks onto a canvas, in image pixels. Shared by the editor's live
// canvas and the final flatten.
import { curveSegments, headFrom } from "./curve";
import { arrowPoints, COLORS, normalizeBox, type ArrowMark, type Color, type Mark, type Pt } from "./marks";

const OUTLINE_DARK = "#15171c";
const OUTLINE_LIGHT = "#ffffff";

/** Line width scales with the capture so marks look the same on any display. */
export function strokeWidth(imageWidth: number): number {
  return Math.max(4, Math.round(imageWidth / 300));
}

/** The canvas font for text marks; the editor measures with this too. */
export function textFont(imageWidth: number): string {
  return `bold ${strokeWidth(imageWidth) * 5}px -apple-system, "Segoe UI", system-ui, sans-serif`;
}

const outlineOf = (c: Color) => (c === "white" ? OUTLINE_DARK : OUTLINE_LIGHT);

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

/**
 * Whether the context really has a canvas `filter`. Assigning one and reading it back is no test:
 * WebKit has none, keeps the assigned string as a plain property, and draws unfiltered.
 */
function hasCanvasFilter(ctx: CanvasRenderingContext2D): boolean {
  const proto = Object.getPrototypeOf(ctx);
  return proto != null && "filter" in proto;
}

export function drawDoc(ctx: CanvasRenderingContext2D, img: CanvasImageSource, marks: Mark[]): void {
  const width = ctx.canvas.width;
  const w = strokeWidth(width);
  ctx.drawImage(img, 0, 0);

  for (const m of marks) {
    if (m.kind !== "blur") continue;
    const r = normalizeBox(m.rect);
    const amount = Math.max(12, r.w / 40);
    ctx.save();
    ctx.beginPath();
    ctx.rect(r.x, r.y, r.w, r.h);
    ctx.clip();
    if (hasCanvasFilter(ctx)) {
      ctx.filter = `blur(${amount}px)`;
      // Once: drawing the same blurred image again over itself changes nothing.
      ctx.drawImage(img, 0, 0);
    } else {
      // No canvas filter (WebKit, so every Mac): shrink the region by `amount` and stretch it back
      // smoothly. The detail is gone either way, so redaction never silently fails. The source
      // rect is kept within the image (the region may reach past its edge).
      const c = clampToCanvas(r, ctx.canvas.width, ctx.canvas.height);
      if (c) {
        const sw = Math.max(1, c.w / amount);
        const sh = Math.max(1, c.h / amount);
        ctx.imageSmoothingEnabled = true;
        ctx.imageSmoothingQuality = "high";
        ctx.drawImage(img, c.x, c.y, c.w, c.h, c.x, c.y, sw, sh);
        ctx.drawImage(ctx.canvas, c.x, c.y, sw, sh, c.x, c.y, c.w, c.h);
      }
    }
    ctx.restore();
  }

  ctx.lineJoin = "round";
  ctx.lineCap = "round";

  for (const m of marks) {
    if (m.kind !== "box") continue;
    for (const p of passes(m.color, w)) {
      ctx.strokeStyle = p.style;
      ctx.lineWidth = w + p.extra;
      ctx.strokeRect(m.rect.x, m.rect.y, m.rect.w, m.rect.h);
    }
  }

  for (const m of marks) {
    if (m.kind !== "arrow") continue;
    const heads = arrowHeads(m, w);
    const segs = m.via?.length ? curveSegments(arrowPoints(m)) : [];
    for (const p of passes(m.color, w)) {
      ctx.strokeStyle = p.style;
      ctx.lineWidth = w + p.extra;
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

  ctx.font = textFont(width);
  ctx.textBaseline = "top";
  ctx.lineJoin = "round";
  for (const m of marks) {
    if (m.kind !== "text") continue;
    ctx.strokeStyle = outlineOf(m.color);
    ctx.lineWidth = w;
    ctx.strokeText(m.text, m.at.x, m.at.y);
    ctx.fillStyle = COLORS[m.color];
    ctx.fillText(m.text, m.at.x, m.at.y);
  }
}

/** Paint image + marks on an offscreen canvas and return PNG bytes. */
export async function flatten(img: ImageBitmap, marks: Mark[]): Promise<Uint8Array> {
  let ctx: CanvasRenderingContext2D | null;
  let toBlob: () => Promise<Blob>;
  if (typeof OffscreenCanvas !== "undefined") {
    const c = new OffscreenCanvas(img.width, img.height);
    ctx = c.getContext("2d") as unknown as CanvasRenderingContext2D | null;
    toBlob = () => c.convertToBlob({ type: "image/png" });
  } else if (typeof document !== "undefined") {
    const c = document.createElement("canvas");
    c.width = img.width;
    c.height = img.height;
    ctx = c.getContext("2d");
    toBlob = () =>
      new Promise((resolve, reject) =>
        c.toBlob((b) => (b ? resolve(b) : reject(new Error("PNG encoding failed"))), "image/png"),
      );
  } else {
    throw new Error("no canvas available to flatten the screenshot");
  }
  if (!ctx) throw new Error("no 2d context");
  drawDoc(ctx, img, marks);
  return new Uint8Array(await (await toBlob()).arrayBuffer());
}
