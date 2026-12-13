import { describe, expect, it } from "vitest";
import { averageLightness, blendFor, groundBlend, samplePoints } from "../src/screenshot/marker";
import type { PencilMark } from "../src/screenshot/marks";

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
    expect(averageLightness(px, [0, 4])).toBe(0);
    expect(averageLightness(px, [4])).toBeNull();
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

  it("reads_light_ground_as_multiply", () => {
    const data = new Uint8ClampedArray(10 * 10 * 4).fill(255);
    const ctx = {
      getImageData: (x: number, y: number, w: number, h: number) => crop(data, 10, x, y, w, h),
      getTransform: identity,
    } as unknown as CanvasRenderingContext2D;
    expect(groundBlend(ctx, stroke([{ x: 1, y: 1 }, { x: 8, y: 8 }]), { w: 10, h: 10 })).toBe("multiply");
  });
});
