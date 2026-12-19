import { describe, expect, it } from "vitest";
import { edgesFromLuma, snapBox, snapPoint, type Edges } from "../src/screenshot/cropSnap";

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
  it("snapBox_with_a_pointer_snaps_only_to_borders_that_pass_near_it", () => {
    // The bottom-right corner dragged to (604, 700): the card's right border (x 600) runs only
    // from y 200 to 500, far from the pointer, so the right side stays where it was dragged.
    const far = snapBox({ x: 150, y: 50, w: 454, h: 650 }, { ...none, r: true, b: true }, edges, 6, false, img, { x: 604, y: 700, reach: 40 });
    expect(far.box.x + far.box.w).toBe(604);
    // Without the pointer the same border catches it anywhere along the side.
    expect(snapBox({ x: 150, y: 50, w: 454, h: 650 }, { ...none, r: true, b: true }, edges, 6, false, img).box.x).toBe(150);
    expect(snapBox({ x: 150, y: 50, w: 454, h: 650 }, { ...none, r: true, b: true }, edges, 6, false, img).box.w).toBe(450);
    // The corner at (604, 530): the border ends 30 below… above it, within reach: it snaps.
    const near = snapBox({ x: 150, y: 50, w: 454, h: 480 }, { ...none, r: true, b: true }, edges, 6, false, img, { x: 604, y: 530, reach: 40 });
    expect(near.box.x + near.box.w).toBe(600);
  });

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

describe("edgesFromLuma", () => {
  /** A w×h brightness image: `fill(x, y)` gives each pixel. */
  const image = (w: number, h: number, fill: (x: number, y: number) => number) => {
    const lum = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) lum[y * w + x] = fill(x, y);
    return lum;
  };

  it("finds_a_border_that_runs_to_the_far_edge_of_the_image", () => {
    // A dark sidebar (x < 40) beside a lighter pane, top to bottom, and a line under a header
    // (y = 30) from the sidebar to the right edge: both reach the image's edges.
    const lum = image(200, 120, (x, y) => (x < 40 ? 40 : y < 30 ? 120 : 70));
    const e = edgesFromLuma(lum, 200, 120);
    expect(e.v).toContainEqual({ at: 40, from: 0, to: 120 });
    expect(e.h).toContainEqual({ at: 30, from: 40, to: 200 });
  });

  it("a_two_pixel_line_counts_once", () => {
    // A 2 px line across the image at y 60–61: its top and bottom are both steps, 2 px apart.
    const lum = image(200, 120, (_x, y) => (y === 60 || y === 61 ? 200 : 100));
    const e = edgesFromLuma(lum, 200, 120);
    expect(e.h.filter((x) => x.at >= 58 && x.at <= 64)).toHaveLength(1);
  });

  it("ignores_short_edges_like_text", () => {
    // A 20 px tall mark: shorter than a border must be.
    const lum = image(200, 120, (x, y) => (x >= 100 && x < 102 && y >= 50 && y < 70 ? 255 : 0));
    const e = edgesFromLuma(lum, 200, 120);
    expect(e.v.filter((x) => x.at === 100 || x.at === 102)).toEqual([]);
  });
});
