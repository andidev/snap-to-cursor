import { describe, expect, it } from "vitest";
import { SPOTLIGHT_DIM, arrowGeometry, clampToCanvas, drawDoc, exportRect, outputRect, fontSize, stepBox, stepFont, strokeWidth, textFont, drawPreview } from "../src/screenshot/draw";
import { HIDE_BOX } from "../src/screenshot/hide";
import type { Mark, StepMark } from "../src/screenshot/marks";

/**
 * `filter`: "supported" has a real canvas filter (on the context's prototype); "ignored" has none
 * and drops the assignment; "sticky" has none either, but keeps what is assigned as a plain
 * property, like WebKit (Safari, the macOS web view), so reading it back still matches.
 */
function fakeCtx(width = 3000, filter: "supported" | "ignored" | "sticky" = "supported") {
  const filterSupported = filter === "supported";
  const log: string[] = [];
  const calls: { k: string; args: unknown[] }[] = [];
  // The paint state at each call, parallel to `calls`.
  const states: { fill: unknown; stroke: unknown; alpha: unknown; op: unknown; cap: unknown; width: unknown }[] = [];
  const styles: string[] = [];
  const target: Record<string, unknown> = Object.create(filterSupported ? { filter: "none" } : {});
  target.canvas = { width, height: 2000 };
  target.measureText = (s: string) => ({ width: s.length * 10 });
  // save/restore keep the paint state like a real context, so a test can see what is left set.
  const kept = ["globalCompositeOperation", "globalAlpha", "lineCap", "lineJoin", "lineWidth", "strokeStyle", "fillStyle"];
  const stack: Record<string, unknown>[] = [];
  target.save = () => {
    log.push("save");
    stack.push(Object.fromEntries(kept.map((k) => [k, target[k]])));
  };
  target.restore = () => {
    log.push("restore");
    Object.assign(target, stack.pop() ?? {});
  };
  const ctx = new Proxy(target, {
    get(t, k: string) {
      if (k === "filter" && !filterSupported) return filter === "sticky" ? t.filter ?? undefined : "none";
      if (k in t) return t[k];
      return (...args: unknown[]) => {
        log.push(k === "drawImage" ? "image" : k);
        calls.push({ k, args });
        states.push({ fill: t.fillStyle, stroke: t.strokeStyle, alpha: t.globalAlpha, op: t.globalCompositeOperation, cap: t.lineCap, width: t.lineWidth });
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
  return { ctx: ctx as unknown as CanvasRenderingContext2D, log, styles, calls, states };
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
    const order = [at("image"), at("fillRect"), at("strokeRect"), at("stroke"), at("strokeText")];
    expect(order.every((i) => i >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((x, y) => x - y));
    expect(new Set(order).size).toBe(5);
    // The image only as the base: Hide paints over it from nothing.
    expect(log.filter((e) => e === "image")).toHaveLength(1);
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

  it("hide_never_reads_the_hidden_pixels_whatever_its_look", () => {
    for (const look of [undefined, "erase", "box"] as const) {
      const { ctx, calls } = fakeCtx(3000, "ignored");
      drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 }, ...(look ? { look } : {}) }]);
      // The image is drawn once, as the base: nothing is drawn from it, or from the canvas, after.
      const draws = calls.filter((c) => c.k === "drawImage");
      expect(draws.filter((c) => c.args[0] === img)).toHaveLength(1);
      expect(draws.filter((c) => c.args[0] === (ctx as unknown as { canvas: unknown }).canvas)).toHaveLength(0);
    }
  });

  it("hide_covers_only_its_part_on_the_image", () => {
    const { ctx, calls } = fakeCtx(3000, "ignored");
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 2800, y: 1900, w: 400, h: 200 }, look: "erase" }]);
    expect(calls.find((c) => c.k === "fillRect")?.args).toEqual([2800, 1900, 200, 100]);
    expect(clampToCanvas({ x: -10, y: -5, w: 30, h: 20 }, 100, 100)).toEqual({ x: 0, y: 0, w: 20, h: 15 });
    expect(clampToCanvas({ x: 120, y: 0, w: 30, h: 20 }, 100, 100)).toBeNull();
  });

  it("hide_box_is_a_solid_rounded_box_in_the_ink", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [{ id: "u", kind: "blur", rect: { x: 10, y: 20, w: 400, h: 200 }, look: "box" }]);
    expect(calls.some((c) => c.k === "roundRect" || c.k === "rect")).toBe(true);
    const fill = calls.findIndex((c) => c.k === "fill");
    expect(fill).toBeGreaterThanOrEqual(0);
    // The ink at the fill itself (the fake now restores state on restore(), like a real context).
    expect(states[fill].fill).toBe(HIDE_BOX);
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

  it("outputRect_is_the_crop_even_with_marks_past_the_edges", () => {
    const marks: Mark[] = [{ id: "b", kind: "box", rect: { x: -200, y: 10, w: 400, h: 100 }, color: "red" }];
    const crop = { x: 100, y: 50, w: 300, h: 200 };
    expect(outputRect(marks, 3000, 2000, measure, 1, crop)).toEqual(crop);
    expect(outputRect(marks, 3000, 2000, measure, 1)).toEqual(exportRect(marks, 3000, 2000, measure, 1));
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

describe("step badges", () => {
  const step = (id: string, style: "number" | "letter" = "number", color: StepMark["color"] = "red"): StepMark => ({
    id,
    kind: "step",
    at: { x: 100, y: 100 },
    style,
    color,
  });
  const glyphs = (calls: { k: string; args: unknown[] }[]) => calls.filter((c) => c.k === "fillText").map((c) => c.args[0]);

  it("a_step_is_a_filled_circle_with_a_ring_and_its_number", () => {
    const { ctx, log, calls } = fakeCtx();
    drawDoc(ctx, img, [step("s")]);
    expect(log).toEqual(expect.arrayContaining(["arc", "fill", "stroke", "fillText"]));
    expect(glyphs(calls)).toEqual(["1"]);
  });

  it("steps_are_labelled_by_their_order_per_style", () => {
    const { ctx, calls } = fakeCtx();
    drawDoc(ctx, img, [step("a"), step("b", "letter"), step("c")]);
    expect(glyphs(calls)).toEqual(["1", "A", "2"]);
  });

  it("a_white_step_gets_a_dark_ring_and_glyph", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [step("w", "number", "white")]);
    expect(states[calls.findIndex((c) => c.k === "stroke")].stroke).toBe("#15171c");
    expect(states[calls.findIndex((c) => c.k === "fillText")].fill).toBe("#15171c");
  });

  it("a_coloured_step_gets_a_white_ring_and_glyph", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [step("r")]);
    expect(states[calls.findIndex((c) => c.k === "stroke")].stroke).toBe("#ffffff");
    expect(states[calls.findIndex((c) => c.k === "fillText")].fill).toBe("#ffffff");
  });

  it("two_characters_shrink_the_font_not_the_circle", () => {
    const m = step("s");
    expect(stepBox(m, 1).w).toBe(40);
    const px = (f: string) => Number(/(\d+(?:\.\d+)?)px/.exec(f)![1]);
    expect(px(stepFont(1, m, "10"))).toBeLessThan(px(stepFont(1, m, "9")));
    expect(px(stepFont(1, m, "9"))).toBeCloseTo(22);
    expect(px(stepFont(1, m, "10"))).toBeCloseTo(16.8);
    expect(px(stepFont(1, m, "100"))).toBeCloseTo(13.2);
  });

  it("the_preview_is_drawn_faint_with_the_next_number", () => {
    const { ctx, calls, states } = fakeCtx();
    drawPreview(ctx, [step("a"), step("b")], step("p"));
    const at = calls.flatMap((c, i) => (c.k === "fillText" ? [i] : []));
    expect(at).toHaveLength(1);
    expect(calls[at[0]].args[0]).toBe("3");
    expect(states[at[0]].alpha).toBe(0.45);
  });

  it("the_preview_canvas_is_only_cleared_without_a_preview", () => {
    const { ctx, calls } = fakeCtx();
    drawPreview(ctx, [step("a")], undefined);
    expect(calls.map((c) => c.k)).toEqual(["clearRect"]);
  });

  it("export_grows_to_take_in_a_step_past_the_edge", () => {
    const measure = (m: Extract<Mark, { kind: "text" } | { kind: "step" }>) =>
      m.kind === "step" ? stepBox(m, 1) : { x: m.at.x, y: m.at.y, w: 100, h: 50 };
    const r = exportRect([{ ...step("s"), at: { x: 0, y: 0 } }], 100, 100, measure, 1);
    expect(r.x).toBeLessThanOrEqual(-20);
    expect(r.y).toBeLessThanOrEqual(-20);
  });
});

describe("highlights", () => {
  const hl: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 5 }, { x: 50, y: 5 }, { x: 100, y: 5 }], color: "yellow", highlighter: true };
  const measure = (m: Extract<Mark, { kind: "text" } | { kind: "step" }>) => ({ x: m.at.x, y: m.at.y, w: 100, h: 50 });

  it("a_highlight_is_one_stroke_with_no_halo_flat_ends_and_its_band_width", () => {
    const f = fakeCtx();
    drawDoc(f.ctx, img, [hl], undefined, 2);
    const strokes = f.calls.filter((c) => c.k === "stroke");
    expect(strokes).toHaveLength(1);
    const s = f.states[f.calls.findIndex((c) => c.k === "stroke")];
    expect(s).toMatchObject({ stroke: "#f5c400", op: "multiply", cap: "butt", width: 40 });
  });

  it("highlights_are_painted_before_every_other_mark_but_after_hide", () => {
    const f = fakeCtx();
    const arrowFirst: Mark = { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 10, y: 0 }, heads: "end", color: "red" };
    drawDoc(f.ctx, img, [arrowFirst, hl], undefined, 1);
    const firstStroke = f.states[f.calls.findIndex((c) => c.k === "stroke")];
    expect(firstStroke.stroke).toBe("#f5c400");
  });

  it("the_context_is_left_as_it_was_after_a_highlight", () => {
    const f = fakeCtx();
    drawDoc(f.ctx, img, [hl], undefined, 1);
    expect(f.ctx.globalCompositeOperation ?? "source-over").toBe("source-over");
    expect(f.ctx.globalAlpha ?? 1).toBe(1);
  });

  it("a_black_highlight_is_not_painted", () => {
    const f = fakeCtx();
    drawDoc(f.ctx, img, [{ ...hl, color: "black" } as Mark], undefined, 1);
    expect(f.calls.filter((c) => c.k === "stroke")).toHaveLength(0);
  });

  it("the_export_grows_to_take_in_a_band_drawn_past_the_edge", () => {
    const off: Mark = { ...hl, points: [{ x: 0, y: 0 }, { x: 100, y: 0 }], size: "l" } as Mark;
    expect(exportRect([off], 100, 100, measure, 1).y).toBeLessThanOrEqual(-14);
  });
});

describe("box tint", () => {
  const tinted = (color: Mark extends infer M ? (M extends { kind: "box"; color: infer C } ? C : never) : never): Mark =>
    ({ id: "b", kind: "box", rect: { x: 10, y: 20, w: -8, h: 30 }, color, fill: "tint" }) as Mark;

  it("the_tint_goes_between_the_halo_and_the_line_so_no_white_shows_inside", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [tinted("red")]);
    const order = calls.map((c, i) => ({ ...c, i })).filter((c) => c.k === "strokeRect" || c.k === "fillRect");
    expect(order.map((c) => c.k)).toEqual(["strokeRect", "fillRect", "strokeRect"]);
    expect(states[order[0].i].stroke).toBe("#ffffff");
    expect(states[order[2].i].stroke).toBe("#e5484d");
    // The whole rectangle, reverse drags included, up to the middle of the line.
    expect(order[1].args).toEqual([2, 20, 8, 30]);
  });

  it("the_outline_of_a_tinted_box_is_kept_outside_it_so_it_never_shows_through_the_tint", () => {
    // The tint is see-through: an outline under it would show as a pale band on a dark image.
    const { ctx, calls } = fakeCtx();
    drawDoc(ctx, img, [tinted("red")]);
    const at = (k: string) => calls.findIndex((c) => c.k === k);
    const halo = at("strokeRect");
    const clip = calls.findIndex((c, i) => c.k === "clip" && i < halo);
    expect(clip).toBeGreaterThan(-1);
    expect(calls[clip].args).toContain("evenodd");
    // The hole is the rectangle itself, reverse drags included.
    expect(calls.slice(0, clip).filter((c) => c.k === "rect").map((c) => c.args)).toContainEqual([2, 20, 8, 30]);
    // Unclipped again before the tint and the line.
    const restore = calls.findIndex((c, i) => c.k === "restore" && i > halo);
    expect(restore).toBeLessThan(at("fillRect"));
  });

  it("a_box_with_no_fill_keeps_its_outline_on_both_sides", () => {
    const { ctx, calls } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red" }]);
    expect(calls.some((c) => c.k === "clip")).toBe(false);
  });

  it("the_tint_is_the_marks_colour_seen_through", () => {
    const alpha = (color: "red" | "yellow" | "white") => {
      const { ctx, calls, states } = fakeCtx();
      drawDoc(ctx, img, [tinted(color)]);
      return String(states[calls.findIndex((c) => c.k === "fillRect")].fill);
    };
    expect(alpha("red")).toBe("rgba(229, 72, 77, 0.2)");
    // Yellow and white are faint on a light page, so they get more.
    expect(alpha("yellow")).toBe("rgba(245, 196, 0, 0.32)");
    // White only shows on a dark image (screen), where a light tint is plenty.
    expect(alpha("white")).toBe("rgba(255, 255, 255, 0.25)");
  });

  it("the_tint_multiplies_on_a_light_image_so_dark_text_under_it_stays_dark", () => {
    // No ground to read here, which counts as light.
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [tinted("red")]);
    const fill = calls.findIndex((c) => c.k === "fillRect");
    expect(states[fill].op).toBe("multiply");
    // The line after it is painted normally.
    const line = calls.findIndex((c, i) => c.k === "strokeRect" && i > fill);
    expect(states[line].op ?? "source-over").toBe("source-over");
  });

  it("a_solid_box_is_filled_with_its_colour_fully_under_its_line_with_the_outline_kept_outside", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 10, y: 20, w: -8, h: 30 }, color: "blue", fill: "solid" } as Mark]);
    const order = calls.map((c, i) => ({ ...c, i })).filter((c) => c.k === "strokeRect" || c.k === "fillRect");
    expect(order.map((c) => c.k)).toEqual(["strokeRect", "fillRect", "strokeRect"]);
    expect(states[order[1].i]).toMatchObject({ fill: "#3b5bff" });
    expect(states[order[1].i].op ?? "source-over").toBe("source-over");
    expect(order[1].args).toEqual([2, 20, 8, 30]);
    expect(calls.some((c) => c.k === "clip")).toBe(true);
  });

  it("a_box_with_no_fill_paints_nothing_inside", () => {
    const { ctx, calls } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red" }]);
    expect(calls.some((c) => c.k === "fillRect")).toBe(false);
  });
});

describe("spotlight", () => {
  const spot = (rect: { x: number; y: number; w: number; h: number }, id = "s"): Mark =>
    ({ id, kind: "box", rect, color: "red", fill: "spotlight" }) as Mark;
  const arrow: Mark = { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 50, y: 50 }, color: "blue", heads: "end" } as Mark;
  const dims = (calls: { k: string }[], states: { fill: unknown }[]) =>
    calls.map((c, i) => ({ ...c, i })).filter((c) => c.k === "fillRect" && states[c.i].fill === SPOTLIGHT_DIM);

  it("the_outside_of_a_spotlight_is_dimmed_once_over_the_image_before_other_marks", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [spot({ x: 10, y: 20, w: -8, h: 30 }), arrow]);
    expect(SPOTLIGHT_DIM).toBe("rgba(0, 0, 0, 0.55)");
    const dim = dims(calls, states);
    expect(dim).toHaveLength(1);
    expect(dim[0].args).toEqual([0, 0, 3000, 2000]);
    expect(dim[0].i).toBeGreaterThan(calls.findIndex((c) => c.k === "drawImage"));
    expect(dim[0].i).toBeLessThan(calls.findIndex((c) => c.k === "stroke"));
    const clip = calls.findIndex((c) => c.k === "clip");
    expect(clip).toBeLessThan(dim[0].i);
    expect(calls[clip].args).toContain("evenodd");
    const rects = calls.slice(0, clip).filter((c) => c.k === "rect").map((c) => c.args);
    expect(rects).toContainEqual([0, 0, 3000, 2000]);
    // Reverse drags included: the hole is the rectangle itself.
    expect(rects).toContainEqual([2, 20, 8, 30]);
  });

  it("several_spotlights_share_one_dim", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [spot({ x: 10, y: 10, w: 100, h: 100 }), spot({ x: 50, y: 50, w: 100, h: 100 }, "t")]);
    const dim = dims(calls, states);
    expect(dim).toHaveLength(1);
    // Clips intersect: one per spotlight leaves the image minus all of them, overlaps lit once.
    expect(calls.slice(0, dim[0].i).filter((c) => c.k === "clip" && c.args.includes("evenodd"))).toHaveLength(2);
  });

  it("a_spotlight_keeps_its_outline_on_both_sides_and_fills_nothing_inside", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [spot({ x: 10, y: 20, w: 40, h: 30 })]);
    const fills = calls.map((c, i) => ({ ...c, i })).filter((c) => c.k === "fillRect");
    expect(fills.map((c) => states[c.i].fill)).toEqual([SPOTLIGHT_DIM]);
    const strokes = calls.map((c, i) => ({ ...c, i })).filter((c) => c.k === "strokeRect");
    expect(strokes.map((c) => states[c.i].stroke)).toEqual(["#ffffff", "#e5484d"]);
    // Only the dim's clips: the halo is not kept outside.
    expect(calls.filter((c) => c.k === "clip")).toHaveLength(1);
  });

  it("no_spotlight_no_dim", () => {
    const { ctx, calls, states } = fakeCtx();
    drawDoc(ctx, img, [{ id: "b", kind: "box", rect: { x: 1, y: 1, w: 10, h: 10 }, color: "red", fill: "tint" } as Mark]);
    expect(dims(calls, states)).toHaveLength(0);
  });
});
