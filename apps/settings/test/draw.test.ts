import { describe, expect, it } from "vitest";
import { arrowGeometry, clampToCanvas, drawDoc, exportRect, fontSize, strokeWidth, textFont } from "../src/screenshot/draw";
import type { Mark } from "../src/screenshot/marks";

/**
 * `filter`: "supported" has a real canvas filter (on the context's prototype); "ignored" has none
 * and drops the assignment; "sticky" has none either, but keeps what is assigned as a plain
 * property, like WebKit (Safari, the macOS web view), so reading it back still matches.
 */
function fakeCtx(width = 3000, filter: "supported" | "ignored" | "sticky" = "supported") {
  const filterSupported = filter === "supported";
  const log: string[] = [];
  const calls: { k: string; args: unknown[] }[] = [];
  const styles: string[] = [];
  const target: Record<string, unknown> = Object.create(filterSupported ? { filter: "none" } : {});
  target.canvas = { width, height: 2000 };
  target.measureText = (s: string) => ({ width: s.length * 10 });
  const ctx = new Proxy(target, {
    get(t, k: string) {
      if (k === "filter" && !filterSupported) return filter === "sticky" ? t.filter ?? undefined : "none";
      if (k in t) return t[k];
      return (...args: unknown[]) => {
        log.push(k === "drawImage" ? "image" : k);
        calls.push({ k, args });
        if (k === "stroke" || k === "strokeRect" || k === "strokeText") styles.push(String(t.strokeStyle));
      };
    },
    set(t, k: string, v) {
      if (k === "filter" && filter === "ignored") return true;
      t[k] = v;
      if (k === "filter" && filterSupported) log.push(`filter:${v}`);
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, log, styles, calls };
}

const img = {} as CanvasImageSource;

describe("geometry", () => {
  it("sizes_marks_in_points_whatever_the_capture_s_size", () => {
    // Medium: 5.6 pt lines and 28 pt text, twice the pixels on Retina (2 px per point).
    expect(strokeWidth(1)).toBe(5.6);
    expect(strokeWidth(2)).toBe(11.2);
    expect(fontSize(1)).toBe(28);
    expect(fontSize(2)).toBe(56);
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
      { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 50, y: 50 }, heads: "end", color: "red" },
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
    expect(log.filter((e) => e === "image")).toHaveLength(2); // base + the blurred image once
    expect(log.find((e) => e.startsWith("filter:"))).toBe("filter:blur(12px)"); // max(12, w/40) for a 100px-wide region
  });

  it("text_draws_each_line_in_the_middle_of_its_line_height", () => {
    // Retina (2 px per point): 56 px font, 70 px lines; 10 px letters in fakeCtx.
    const { ctx, calls } = fakeCtx();
    drawDoc(ctx, img, [{ id: "t", kind: "text", at: { x: 5, y: 100 }, text: "aa bb\ncc", width: 50, color: "red" }], undefined, 2);
    const filled = calls.filter((c) => c.k === "fillText").map((c) => c.args);
    expect(filled).toEqual([
      ["aa bb", 5, 107],
      ["cc", 5, 177],
    ]);
  });

  it("pencil_is_smoothed_through_the_midpoints_and_outlined_like_arrows", () => {
    const { ctx, calls, styles } = fakeCtx();
    const points = [
      { x: 0, y: 0 },
      { x: 10, y: 0 },
      { x: 20, y: 10 },
      { x: 30, y: 10 },
    ];
    drawDoc(ctx, img, [{ id: "p", kind: "pencil", points, color: "red" }]);
    const path = calls.filter((c) => ["moveTo", "quadraticCurveTo", "lineTo"].includes(c.k)).slice(0, 4);
    expect(path).toEqual([
      { k: "moveTo", args: [0, 0] },
      { k: "quadraticCurveTo", args: [10, 0, 15, 5] },
      { k: "quadraticCurveTo", args: [20, 10, 25, 10] },
      { k: "lineTo", args: [30, 10] },
    ]);
    // Two passes: an outline, then the colour.
    expect(styles.length).toBe(2);
  });

  it("a_mark_s_size_scales_its_line_width_and_text_its_letters", () => {
    // Retina (2 px per point): 11.2 px lines, so small 6 (3 pt), large 16.8 (8.4 pt); text 56 px,
    // small 30 px (15 pt), large 84 px (42 pt).
    const widths = (size?: "s" | "l") => {
      const { ctx } = fakeCtx();
      const seen: number[] = [];
      const t = ctx as unknown as Record<string, unknown>;
      drawDoc(new Proxy(t, {
        set(o, k: string, v) {
          if (k === "lineWidth") seen.push(v as number);
          o[k] = v;
          return true;
        },
      }) as unknown as CanvasRenderingContext2D, img, [{ id: "b", kind: "box", rect: { x: 0, y: 0, w: 10, h: 10 }, color: "red", size }], undefined, 2);
      return seen;
    };
    // Outline pass (twice the width), then the colour pass.
    expect(widths()).toEqual([22.4, 11.2]);
    expect(widths("s")).toEqual([12, 6]);
    expect(widths("l")).toEqual([33.6, 16.8]);
    expect(fontSize(2, "l")).toBe(84);
    expect(textFont(2, "s")).toContain("bold 30px");
  });

  it("blur uses max(12, w/40) px and scales with the region", () => {
    const { ctx, log } = fakeCtx();
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 800, y: 0, w: -800, h: 50 } }]); // dragged right to left
    expect(log).toContain("filter:blur(20px)");
  });

  it("falls back to a soft scaled blur when the canvas has no filter", () => {
    const { ctx, log, calls } = fakeCtx(3000, "ignored");
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 } }]);
    expect(log.some((e) => e.startsWith("filter:"))).toBe(false);
    const draws = calls.filter((c) => c.k === "drawImage");
    expect(draws).toHaveLength(3); // base, downscale, upscale
    expect(draws[1].args.slice(5)).toEqual([10, 20, 400 / 12, 200 / 12]);
    expect(draws[2].args.slice(5)).toEqual([10, 20, 400, 200]);
  });

  it("webkit_keeps_an_unsupported_filter_value_but_the_region_is_still_blurred", () => {
    // WebKit has no canvas filter, yet reading back what was assigned matches: that must not
    // count as support, or the region is drawn sharp.
    const { ctx, calls } = fakeCtx(3000, "sticky");
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 } }]);
    const draws = calls.filter((c) => c.k === "drawImage");
    expect(draws).toHaveLength(3); // base, downscale, upscale
    expect(draws[1].args.slice(5)).toEqual([10, 20, 400 / 12, 200 / 12]);
  });

  it("the fallback scales smoothly, so it reads as a blur rather than a mosaic", () => {
    const { ctx } = fakeCtx(3000, "sticky");
    const t = ctx as unknown as Record<string, unknown>;
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 } }]);
    expect(t.imageSmoothingEnabled).toBe(true);
    expect(t.imageSmoothingQuality).toBe("high");
  });

  it("the fallback reads only inside the image", () => {
    // A 3000×2000 canvas; the region reaches past the right and bottom edges.
    const { ctx, calls } = fakeCtx(3000, "ignored");
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 2800, y: 1900, w: 400, h: 200 } }]);
    const draws = calls.filter((c) => c.k === "drawImage");
    expect(draws).toHaveLength(3);
    // The amount still comes from the region's width (max(12, 400/40)); the source is clamped.
    expect(draws[1].args.slice(1)).toEqual([2800, 1900, 200, 100, 2800, 1900, 200 / 12, 100 / 12]);
    expect(draws[2].args.slice(1)).toEqual([2800, 1900, 200 / 12, 100 / 12, 2800, 1900, 200, 100]);
    expect(clampToCanvas({ x: -10, y: -5, w: 30, h: 20 }, 100, 100)).toEqual({ x: 0, y: 0, w: 20, h: 15 });
    expect(clampToCanvas({ x: 120, y: 0, w: 30, h: 20 }, 100, 100)).toBeNull();
  });

  it("white_marks_get_a_dark_outline", () => {
    const { ctx, styles } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "white" }]);
    expect(styles[0]).toBe("#15171c");
    expect(styles[1]).toBe("#ffffff");
  });

  it("yellow_marks_get_a_white_outline_like_the_other_colours", () => {
    // The owner's pick, comparing both in the app: white, though yellow is fainter on a light page.
    const { ctx, styles } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "yellow" }]);
    expect(styles[0]).toBe("#ffffff");
    expect(styles[1]).toBe("#f5c400");
  });

  it("other marks get a white outline", () => {
    const { ctx, styles } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red" }]);
    expect(styles[0]).toBe("#ffffff");
    expect(styles[1]).toBe("#e5484d");
  });
});

describe("drawing outside the image", () => {
  const measure = (m: Extract<Mark, { kind: "text" }>) => ({ x: m.at.x, y: m.at.y, w: 100, h: 50 });

  it("the_export_is_the_capture_when_every_mark_is_inside", () => {
    const marks: Mark[] = [{ id: "a", kind: "arrow", from: { x: 100, y: 100 }, to: { x: 500, y: 400 }, heads: "end", color: "red" }];
    expect(exportRect(marks, 3000, 2000, measure)).toEqual({ x: 0, y: 0, w: 3000, h: 2000 });
  });

  it("the_export_grows_to_fit_marks_past_the_edges", () => {
    // An arrow from left of the image into it, and text below it. Room: 3 × the stroke (on
    // Retina 11.2 px, so 33.6 px, rounded out to whole pixels).
    const marks: Mark[] = [
      { id: "a", kind: "arrow", from: { x: -200, y: 100 }, to: { x: 300, y: 100 }, heads: "end", color: "red" },
      { id: "t", kind: "text", at: { x: 100, y: 2050 }, text: "Hi", color: "red" },
      // A blur past the edge doesn't grow it: only the image is ever blurred.
      { id: "u", kind: "blur", rect: { x: 2900, y: 0, w: 500, h: 100 } },
    ];
    expect(exportRect(marks, 3000, 2000, measure, 2)).toEqual({ x: -234, y: 0, w: 3234, h: 2134 });
  });

  it("draws_the_image_at_its_frame_on_a_larger_transparent_canvas", () => {
    const { ctx, calls } = fakeCtx(3460, "supported");
    drawDoc(ctx, img, [], { x: 230, y: 0, w: 3000, h: 2000 });
    const ks = calls.map((c) => c.k);
    expect(ks.indexOf("clearRect")).toBeLessThan(ks.indexOf("drawImage"));
    expect(calls.find((c) => c.k === "translate")?.args).toEqual([230, 0]);
  });
});
