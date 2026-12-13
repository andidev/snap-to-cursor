import { describe, expect, it } from "vitest";
import { blendFor, boxBlend, boxBlendOf, groundLightness, blendOf, groundBlend, groundFor, samplePoints } from "../src/screenshot/marker";
import type { BoxMark, PencilMark } from "../src/screenshot/marks";

const identity = () => ({ a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 });
const stroke = (pts: { x: number; y: number }[]): PencilMark => ({ id: "h", kind: "pencil", points: pts, color: "yellow", highlighter: true });

/** The `w`×`h` rectangle at (x, y) of a `width`-wide RGBA buffer, as `getImageData` gives it. */
function crop(data: Uint8ClampedArray, width: number, x: number, y: number, w: number, h: number) {
  const out = new Uint8ClampedArray(w * h * 4);
  for (let r = 0; r < h; r++) out.set(data.subarray(((y + r) * width + x) * 4, ((y + r) * width + x + w) * 4), r * w * 4);
  return { data: out, width: w, height: h };
}

describe("marker blend", () => {
  it("samples_the_ends_and_spreads_the_rest", () => {
    const s = samplePoints([{ x: 0, y: 0 }, { x: 100, y: 0 }], 5);
    expect(s.map((p) => p.x)).toEqual([0, 25, 50, 75, 100]);
  });

  it("light_ground_multiplies_dark_ground_screens", () => {
    expect(blendFor(0.9)).toBe("multiply");
    expect(blendFor(0.1)).toBe("screen");
    expect(blendFor(null)).toBe("multiply");
  });

  it("transparent_pixels_do_not_count", () => {
    const px = [0, 0, 0, 255, 255, 255, 255, 0]; // one black pixel, one transparent white
    expect(groundLightness(px)).toBe(0);
    expect(groundLightness(px.slice(4))).toBeNull();
  });

  it("the_ground_is_the_median_so_a_few_letters_do_not_sway_it", () => {
    // Three dark pixels, two white ones (letters): the ground is dark.
    const px = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255];
    expect(groundLightness(px)).toBe(0);
  });

  it("a_canvas_that_cannot_read_pixels_falls_back_to_multiply", () => {
    const ctx = {
      getImageData: () => {
        throw new Error("tainted");
      },
      getTransform: identity,
    } as unknown as CanvasRenderingContext2D;
    expect(groundBlend(ctx, stroke([{ x: 0, y: 0 }, { x: 9, y: 0 }]), { w: 10, h: 10 })).toBe("multiply");
  });

  it("reads_dark_ground_as_screen_and_ignores_the_part_off_the_image", () => {
    // A 10×10 black image; the stroke runs from inside it to well outside (x 5 → 40).
    const data = new Uint8ClampedArray(10 * 10 * 4).map((_, i) => (i % 4 === 3 ? 255 : 0));
    const ctx = {
      getImageData: (x: number, y: number, w: number, h: number) => crop(data, 10, x, y, w, h),
      getTransform: identity,
    } as unknown as CanvasRenderingContext2D;
    expect(groundBlend(ctx, stroke([{ x: 5, y: 5 }, { x: 40, y: 5 }]), { w: 10, h: 10 })).toBe("screen");
  });

  it("a_band_over_the_edge_reads_the_edge_its_centre_line_is_off", () => {
    // A 10×10 black image; the centre line runs 3 px above it, the band (reach 5) overlaps it.
    const data = new Uint8ClampedArray(10 * 10 * 4).map((_, i) => (i % 4 === 3 ? 255 : 0));
    const ctx = {
      getImageData: (x: number, y: number, w: number, h: number) => crop(data, 10, x, y, w, h),
    } as unknown as CanvasRenderingContext2D;
    const m = stroke([{ x: 1, y: -3 }, { x: 8, y: -3 }]);
    expect(groundBlend(ctx, m, { w: 10, h: 10 }, 5)).toBe("screen");
    // A band that does not reach the image reads nothing: multiply.
    expect(groundBlend(ctx, m, { w: 10, h: 10 }, 2)).toBe("multiply");
  });

  /** A 40×20 ground in `bg` with a line of text in `fg` on rows 8–12, as getImageData gives it. */
  function textGround(bg: number, fg: number) {
    const data = new Uint8ClampedArray(40 * 20 * 4);
    for (let i = 0; i < 40 * 20; i++) {
      const v = Math.floor(i / 40) >= 8 && Math.floor(i / 40) <= 12 ? fg : bg;
      data.set([v, v, v, 255], i * 4);
    }
    return { getImageData: (x: number, y: number, w: number, h: number) => crop(data, 40, x, y, w, h) } as unknown as CanvasRenderingContext2D;
  }
  // The centre line runs through the letters (row 10); the band (reach 6) covers rows 4–16.
  const throughText = stroke([{ x: 2, y: 10 }, { x: 37, y: 10 }]);

  it("light_text_on_dark_ground_screens_even_when_the_centre_line_runs_through_it", () => {
    expect(groundBlend(textGround(0x1f, 0xe8), throughText, { w: 40, h: 20 }, 6)).toBe("screen");
  });

  it("dark_text_on_light_ground_multiplies_even_when_the_centre_line_runs_through_it", () => {
    expect(groundBlend(textGround(0xff, 0x15), throughText, { w: 40, h: 20 }, 6)).toBe("multiply");
  });

  it("reads_light_ground_as_multiply", () => {
    const data = new Uint8ClampedArray(10 * 10 * 4).fill(255);
    const ctx = {
      getImageData: (x: number, y: number, w: number, h: number) => crop(data, 10, x, y, w, h),
      getTransform: identity,
    } as unknown as CanvasRenderingContext2D;
    expect(groundBlend(ctx, stroke([{ x: 1, y: 1 }, { x: 8, y: 8 }]), { w: 10, h: 10 })).toBe("multiply");
  });
});

describe("marker blend caching", () => {
  /** A ground that counts its pixel reads: every pixel black. */
  function countingGround() {
    let reads = 0;
    const ctx = {
      canvas: { width: 10, height: 10 },
      getImageData: (_x: number, _y: number, w: number, h: number) => {
        reads++;
        return { data: new Uint8ClampedArray(w * h * 4).map((_, i) => (i % 4 === 3 ? 255 : 0)), width: w, height: h };
      },
    } as unknown as CanvasRenderingContext2D;
    return { ctx, reads: () => reads };
  }

  it("blendOf_reads_a_highlight_once_until_it_changes", () => {
    const g = countingGround();
    const m = stroke([{ x: 1, y: 1 }, { x: 8, y: 1 }]);
    expect(blendOf(g.ctx, m)).toBe("screen");
    const first = g.reads();
    expect(first).toBeGreaterThan(0);
    expect(blendOf(g.ctx, m)).toBe("screen");
    expect(g.reads()).toBe(first);
    blendOf(g.ctx, { ...m });
    expect(g.reads()).toBeGreaterThan(first);
  });

  it("blendOf_without_a_ground_is_multiply", () => {
    expect(blendOf(null, stroke([{ x: 1, y: 1 }, { x: 8, y: 1 }]))).toBe("multiply");
  });

  it("groundFor_paints_once_per_image_and_hide_set", () => {
    const img = {};
    let made = 0;
    let painted = 0;
    const make = () => {
      made++;
      return { canvas: { width: 10, height: 10 } } as unknown as CanvasRenderingContext2D;
    };
    const paint = () => {
      painted++;
    };
    const a = groundFor(img, "hides-a", 10, 10, paint, make);
    expect(groundFor(img, "hides-a", 10, 10, paint, make)).toBe(a);
    expect([made, painted]).toEqual([1, 1]);
    groundFor(img, "hides-b", 10, 10, paint, make);
    expect(painted).toBe(2);
  });
});

describe("tinted rectangle blend", () => {
  /** A 40×20 ground in `bg` with two lines of text in `fg` (rows 4–6 and 12–14), as getImageData gives it. */
  function textGround(bg: number, fg: number) {
    const data = new Uint8ClampedArray(40 * 20 * 4);
    for (let i = 0; i < 40 * 20; i++) {
      const row = Math.floor(i / 40);
      const v = (row >= 4 && row <= 6) || (row >= 12 && row <= 14) ? fg : bg;
      data.set([v, v, v, 255], i * 4);
    }
    return {
      canvas: { width: 40, height: 20 },
      getImageData: (x: number, y: number, w: number, h: number) => crop(data, 40, x, y, w, h),
    } as unknown as CanvasRenderingContext2D;
  }
  const box = (rect: BoxMark["rect"]): BoxMark => ({ id: "b", kind: "box", rect, color: "red", fill: "tint" });

  it("a_rectangle_over_light_text_on_dark_ground_screens", () => {
    expect(boxBlend(textGround(0x1f, 0xe8), { x: 2, y: 2, w: 36, h: 16 }, { w: 40, h: 20 })).toBe("screen");
  });

  it("a_rectangle_over_dark_text_on_light_ground_multiplies", () => {
    expect(boxBlend(textGround(0xff, 0x15), { x: 2, y: 2, w: 36, h: 16 }, { w: 40, h: 20 })).toBe("multiply");
  });

  it("a_reverse_drag_reads_the_same_pixels", () => {
    expect(boxBlend(textGround(0x1f, 0xe8), { x: 38, y: 18, w: -36, h: -16 }, { w: 40, h: 20 })).toBe("screen");
  });

  it("the_part_off_the_image_does_not_count_and_none_on_it_multiplies", () => {
    expect(boxBlend(textGround(0x1f, 0xe8), { x: 20, y: 0, w: 400, h: 400 }, { w: 40, h: 20 })).toBe("screen");
    expect(boxBlend(textGround(0x1f, 0xe8), { x: 100, y: 100, w: 10, h: 10 }, { w: 40, h: 20 })).toBe("multiply");
  });

  it("boxBlendOf_reads_a_rectangle_once_until_it_changes_and_needs_a_ground", () => {
    const g = textGround(0x1f, 0xe8);
    let reads = 0;
    const read = g.getImageData.bind(g);
    (g as unknown as { getImageData: typeof read }).getImageData = (...a: Parameters<typeof read>) => (reads++, read(...a));
    const m = box({ x: 2, y: 2, w: 36, h: 16 });
    expect(boxBlendOf(g, m)).toBe("screen");
    const first = reads;
    expect(boxBlendOf(g, m)).toBe("screen");
    expect(reads).toBe(first);
    boxBlendOf(g, { ...m });
    expect(reads).toBeGreaterThan(first);
    expect(boxBlendOf(null, m)).toBe("multiply");
  });
});
