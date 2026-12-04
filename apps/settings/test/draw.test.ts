import { describe, expect, it } from "vitest";
import { arrowGeometry, drawDoc, strokeWidth } from "../src/screenshot/draw";
import type { Mark } from "../src/screenshot/marks";

function fakeCtx(width = 3000, filterSupported = true) {
  const log: string[] = [];
  const calls: { k: string; args: unknown[] }[] = [];
  const styles: string[] = [];
  const target: Record<string, unknown> = { canvas: { width, height: 2000 } };
  const ctx = new Proxy(target, {
    get(t, k: string) {
      if (k === "filter" && !filterSupported) return "none";
      if (k in t) return t[k];
      return (...args: unknown[]) => {
        log.push(k === "drawImage" ? "image" : k);
        calls.push({ k, args });
        if (k === "stroke" || k === "strokeRect" || k === "strokeText") styles.push(String(t.strokeStyle));
      };
    },
    set(t, k: string, v) {
      if (k === "filter" && !filterSupported) return true;
      t[k] = v;
      if (k === "filter") log.push(`filter:${v}`);
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, log, styles, calls };
}

const img = {} as CanvasImageSource;

describe("geometry", () => {
  it("scales the stroke with the capture", () => {
    expect(strokeWidth(1000)).toBe(4);
    expect(strokeWidth(3000)).toBe(10);
  });

  it("arrow_head_points_at_to", () => {
    const g = arrowGeometry({ x: 0, y: 0 }, { x: 100, y: 0 }, 6, false);
    expect(g.shaft[1]).toEqual({ x: 100, y: 0 });
    expect(g.heads).toHaveLength(1);
    const [a, tip, b] = g.heads[0];
    expect(tip).toEqual({ x: 100, y: 0 });
    expect(a.x).toBeLessThan(100);
    expect(b.x).toBeLessThan(100);
    expect(a.y).toBeCloseTo(-b.y);
  });

  it("both_has_two_heads", () => {
    const g = arrowGeometry({ x: 0, y: 0 }, { x: 100, y: 0 }, 6, true);
    expect(g.heads).toHaveLength(2);
    expect(g.heads[1][1]).toEqual({ x: 0, y: 0 });
  });
});

describe("drawDoc", () => {
  it("draw_order_is_image_blur_box_arrow_text", () => {
    const marks: Mark[] = [
      { id: "t", kind: "text", at: { x: 5, y: 5 }, text: "hello", color: "red" },
      { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 50, y: 50 }, both: false, color: "red" },
      { id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red" },
      { id: "u", kind: "blur", rect: { x: 2, y: 2, w: 100, h: 100 } },
    ];
    const { ctx, log } = fakeCtx();
    drawDoc(ctx, img, marks);
    const at = (s: string) => log.indexOf(s);
    const order = [at("image"), log.findIndex((e) => e.startsWith("filter:blur")), at("strokeRect"), at("stroke"), at("strokeText")];
    expect(order.every((i) => i >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((x, y) => x - y));
    expect(new Set(order).size).toBe(5);
    expect(log.filter((e) => e === "image")).toHaveLength(3); // base + blur drawn twice
    expect(log.find((e) => e.startsWith("filter:"))).toBe("filter:blur(12px)"); // max(12, w/40) for a 100px-wide region
  });

  it("blur uses max(12, w/40) px and scales with the region", () => {
    const { ctx, log } = fakeCtx();
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 0, y: 0, w: -800, h: 50 } }]);
    expect(log).toContain("filter:blur(20px)");
  });

  it("falls back to a pixelate mosaic when the canvas has no filter", () => {
    const { ctx, log, calls } = fakeCtx(3000, false);
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 } }]);
    expect(log.some((e) => e.startsWith("filter:"))).toBe(false);
    const draws = calls.filter((c) => c.k === "drawImage");
    expect(draws).toHaveLength(3); // base, downscale, upscale
    expect(draws[1].args.slice(5)).toEqual([10, 20, 400 / 12, 200 / 12]);
    expect(draws[2].args.slice(5)).toEqual([10, 20, 400, 200]);
  });

  it("white_marks_get_a_dark_outline", () => {
    const { ctx, styles } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "white" }]);
    expect(styles[0]).toBe("#15171c");
    expect(styles[1]).toBe("#ffffff");
  });

  it("other marks get a white outline", () => {
    const { ctx, styles } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red" }]);
    expect(styles[0]).toBe("#ffffff");
    expect(styles[1]).toBe("#e5484d");
  });
});
