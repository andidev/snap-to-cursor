import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setPickerMargin, toDisplay } from "../src/screenshot/edge";

const W = 1280;
const H = 720;

function size(w: number, h: number, dpr: number) {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: w });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: h });
  Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: dpr });
}

describe("toDisplay", () => {
  beforeEach(() => size(W, H, 1.5));
  afterEach(() => setPickerMargin(null));

  it("counts the last pixel on the right and bottom as the edge (Windows stops the pointer there)", () => {
    // At 150 % the last pixel column starts 1/1.5 pt before the edge.
    const p = toDisplay(W - 1 / 1.5, H - 1 / 1.5);
    expect(p.x).toBeGreaterThan(W - 0.02);
    expect(p.y).toBeGreaterThan(H - 0.02);
    // Still on this display, not the next one.
    expect(p.x).toBeLessThan(W);
    expect(p.y).toBeLessThan(H);
  });

  it("counts a pixel in from the left and top as the edge", () => {
    expect(toDisplay(1 / 1.5, 1 / 1.5)).toEqual({ x: 0, y: 0 });
  });

  it("leaves points further in where they are", () => {
    expect(toDisplay(5, 6)).toEqual({ x: 5, y: 6 });
    expect(toDisplay(W - 5, H - 6)).toEqual({ x: W - 5, y: H - 6 });
  });

  it("measures the edge inside the margin", () => {
    size(W + 16, H + 16, 2);
    setPickerMargin({ left: 8, top: 8, right: 8, bottom: 8 });
    expect(toDisplay(8.5, 8.5)).toEqual({ x: 0, y: 0 });
    expect(toDisplay(2, 2)).toEqual({ x: 0, y: 0 });
    expect(toDisplay(8 + 20, 8 + 30)).toEqual({ x: 20, y: 30 });
    expect(toDisplay(8 + W - 0.5, 8 + H - 0.5).x).toBeGreaterThan(W - 0.02);
  });
});
