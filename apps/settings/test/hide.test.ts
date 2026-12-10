import { describe, expect, it } from "vitest";
import { commonColor, fakeLines, ringStrips, seeded } from "../src/screenshot/hide";
import { reduce, type Doc } from "../src/screenshot/marks";

const overlaps = (a: { x: number; y: number; w: number; h: number }, b: typeof a) =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

describe("hide", () => {
  it("reads its colour only from a ring outside the area, within the image", () => {
    const r = { x: 50, y: 40, w: 100, h: 30 };
    const strips = ringStrips(r, 400, 300);
    expect(strips).toHaveLength(4);
    for (const s of strips) {
      expect(overlaps(s, r)).toBe(false);
      expect(s.x).toBeGreaterThanOrEqual(0);
      expect(s.x + s.w).toBeLessThanOrEqual(400);
    }
    // At the image's corner only the inner sides are left; over the whole image, none.
    expect(ringStrips({ x: 0, y: 0, w: 100, h: 30 }, 400, 300)).toHaveLength(2);
    expect(ringStrips({ x: 0, y: 0, w: 400, h: 300 }, 400, 300)).toEqual([]);
  });

  it("takes the page's colour, not the few letters the ring crosses", () => {
    const px: number[] = [];
    for (let i = 0; i < 40; i++) px.push(250, 250, 252, 255); // the page
    for (let i = 0; i < 6; i++) px.push(20, 20, 24, 255); // a letter
    expect(commonColor(px)).toEqual([250, 250, 252]);
    expect(commonColor([])).toBeNull();
  });

  it("fakes text lines from the mark's id only: steady per mark, different between marks", () => {
    const a = fakeLines("m1", 400, 30, 1);
    expect(fakeLines("m1", 400, 30, 1)).toEqual(a);
    expect(fakeLines("m2", 400, 30, 1)).not.toEqual(a);
    expect(a.blocks.length).toBeGreaterThan(3);
    for (const b of a.blocks) {
      expect(b.x).toBeGreaterThanOrEqual(0);
      expect(b.x + b.w).toBeLessThanOrEqual(400);
      expect(b.y + b.h).toBeLessThanOrEqual(30);
    }
    // A taller area: more lines.
    const rows = new Set(fakeLines("m1", 400, 132, 1).blocks.map((b) => b.y));
    expect(rows.size).toBe(6);
    const r = seeded("x");
    expect(r()).toBeGreaterThanOrEqual(0);
    expect(r()).toBeLessThan(1);
  });

  it("a_look_is_one_step_and_the_next_hide_mark_gets_it", () => {
    const doc: Doc = { marks: [{ id: "h", kind: "blur", rect: { x: 0, y: 0, w: 10, h: 10 } }], selected: [], lastColor: "red" };
    const next = reduce(doc, { type: "look", id: "h", look: "box" });
    expect(next.marks[0]).toEqual({ id: "h", kind: "blur", rect: { x: 0, y: 0, w: 10, h: 10 }, look: "box" });
    expect(next.lastHide).toBe("box");
    expect(reduce(next, { type: "look", id: "h", look: "blur" }).marks[0]).not.toHaveProperty("look");
  });
});
