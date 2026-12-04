import { describe, expect, it } from "vitest";
import { arrowGeometry, drawDoc, strokeWidth } from "../src/screenshot/draw";
import type { Mark } from "../src/screenshot/marks";

function fakeCtx(width = 3000) {
  const log: string[] = [];
  const styles: string[] = [];
  const target: Record<string, unknown> = { canvas: { width, height: 2000 } };
  const ctx = new Proxy(target, {
    get(t, k: string) {
      if (k in t) return t[k];
      return (...args: unknown[]) => {
        log.push(k === "drawImage" ? "image" : k === "strokeText" || k === "fillText" ? `${k}:${args[0]}` : k);
        if (k === "stroke" || k === "strokeRect" || k === "strokeText") styles.push(String(t.strokeStyle));
      };
    },
    set(t, k: string, v) {
      t[k] = v;
      if (k === "filter") log.push(`filter:${v}`);
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, log, styles };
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
    const first = (s: string) => log.findIndex((e) => e === s || e.startsWith(s));
    const order = [first("image"), first("filter:blur"), first("strokeRect"), first("stroke"), first("strokeText:hello")];
    expect(order.every((i) => i >= 0)).toBe(true);
    expect([...order].sort((x, y) => x - y)).toEqual(order);
    expect(log.filter((e) => e === "image")).toHaveLength(3); // base + blur drawn twice
    expect(log.find((e) => e.startsWith("filter:"))).toBe("filter:blur(12px)") // max(12, w/40) for a 100px-wide region;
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
