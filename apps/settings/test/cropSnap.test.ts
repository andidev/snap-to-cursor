import { describe, expect, it } from "vitest";
import { snapBox, snapPoint, type Edges } from "../src/screenshot/cropSnap";

// A 1000×800 image with a card from (100, 200) to (600, 500).
const edges: Edges = {
  v: [
    { at: 0, from: 0, to: 800 },
    { at: 1000, from: 0, to: 800 },
    { at: 100, from: 200, to: 500 },
    { at: 600, from: 200, to: 500 },
  ],
  h: [
    { at: 0, from: 0, to: 1000 },
    { at: 800, from: 0, to: 1000 },
    { at: 200, from: 100, to: 600 },
    { at: 500, from: 100, to: 600 },
  ],
};
const img = { w: 1000, h: 800 };
const none = { l: false, r: false, t: false, b: false };

describe("cropSnap", () => {
  it("snapBox_pulls_a_dragged_side_onto_a_border_within_tolerance", () => {
    const r = snapBox({ x: 104, y: 250, w: 400, h: 200 }, { ...none, l: true }, edges, 6, false, img);
    expect(r.box).toEqual({ x: 100, y: 250, w: 404, h: 200 });
    expect(r.guides).toEqual([{ axis: "v", edge: edges.v[2] }]);
    // Past the tolerance: left as dragged.
    expect(snapBox({ x: 110, y: 250, w: 400, h: 200 }, { ...none, l: true }, edges, 6, false, img).guides).toEqual([]);
  });

  it("snapBox_ignores_a_border_that_does_not_run_alongside", () => {
    // The card's left border runs y 200…500; a frame from y 600 to 700 doesn't touch it.
    const r = snapBox({ x: 103, y: 600, w: 300, h: 100 }, { ...none, l: true }, edges, 6, false, img);
    expect(r.box.x).toBe(103);
  });

  it("snapBox_moves_a_whole_frame_by_its_nearest_side", () => {
    const r = snapBox({ x: 297, y: 300, w: 300, h: 100 }, none, edges, 6, true, img);
    // The right side, 597, is 3 from the card's 600: the frame moves 3 right, keeping its size.
    expect(r.box).toEqual({ x: 300, y: 300, w: 300, h: 100 });
  });

  it("snapPoint_catches_a_corner_just_outside", () => {
    const r = snapPoint({ x: 96, y: 196 }, edges, 6);
    expect(r.p).toEqual({ x: 100, y: 200 });
    expect(r.guides).toHaveLength(2);
  });
});
