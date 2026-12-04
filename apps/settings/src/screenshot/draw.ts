// Painting marks onto a canvas, in image pixels. Shared by the editor's live
// canvas and the final flatten.
import { COLORS, normalizeBox, type Color, type Mark, type Pt } from "./marks";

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

type Pass = { style: string; extra: number };

function passes(color: Color, w: number): Pass[] {
  return [
    { style: outlineOf(color), extra: w },
    { style: COLORS[color], extra: 0 },
  ];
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
    const filter = `blur(${amount}px)`;
    ctx.filter = filter;
    if (ctx.filter === filter) {
      ctx.drawImage(img, 0, 0);
      ctx.drawImage(img, 0, 0); // twice, so the blur is too strong to read through
    } else {
      // No canvas filter here: pixelate instead, so redaction never silently fails.
      const sw = Math.max(1, r.w / amount);
      const sh = Math.max(1, r.h / amount);
      ctx.drawImage(img, r.x, r.y, r.w, r.h, r.x, r.y, sw, sh);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(ctx.canvas, r.x, r.y, sw, sh, r.x, r.y, r.w, r.h);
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
    const g = arrowGeometry(m.from, m.to, w, m.both);
    for (const p of passes(m.color, w)) {
      ctx.strokeStyle = p.style;
      ctx.lineWidth = w + p.extra;
      ctx.beginPath();
      ctx.moveTo(g.shaft[0].x, g.shaft[0].y);
      ctx.lineTo(g.shaft[1].x, g.shaft[1].y);
      for (const h of g.heads) {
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
