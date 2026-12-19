import { describe, expect, it } from "vitest";
import { History, hitTest, reduce, stepLabel, stepLabels, type Box, type Doc, type Mark } from "../src/screenshot/marks";
import { bendSpots, curveSegments, headFrom, sampleCurve } from "../src/screenshot/curve";

const empty: Doc = { marks: [], selected: [], lastColor: "red" };
const arrow: Mark = { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 100, y: 0 }, heads: "end", color: "red" };
const box: Mark = { id: "b", kind: "box", rect: { x: 0, y: 0, w: 100, h: 100 }, color: "red" };
const text: Mark = { id: "t", kind: "text", at: { x: 10, y: 10 }, text: "hi", color: "red" };
const measure = (m: Extract<Mark, { kind: "text" }>): Box => ({ x: m.at.x, y: m.at.y, w: 40, h: 20 });

describe("reduce", () => {
  it("add_selects_the_new_mark", () => {
    const d = reduce(empty, { type: "add", mark: arrow });
    expect(d.marks).toEqual([arrow]);
    expect(d.selected).toEqual(["a"]);
  });

  it("flip_swaps_from_and_to", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "flip", id: "a" });
    expect(d.marks[0]).toMatchObject({ from: { x: 100, y: 0 }, to: { x: 0, y: 0 } });
  });

  it("heads_sets_where_the_arrow_has_heads", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "heads", id: "a", heads: "both" });
    expect(d.marks[0]).toMatchObject({ heads: "both" });
    expect(reduce(d, { type: "heads", id: "a", heads: "none" }).marks[0]).toMatchObject({ heads: "none" });
  });

  it("flip_reverses_the_bends_too", () => {
    const bent: Mark = { ...arrow, via: [{ x: 30, y: 10 }, { x: 60, y: 20 }] } as Mark;
    const d = reduce(reduce(empty, { type: "add", mark: bent }), { type: "flip", id: "a" });
    expect(d.marks[0]).toMatchObject({ from: { x: 100, y: 0 }, to: { x: 0, y: 0 }, via: [{ x: 60, y: 20 }, { x: 30, y: 10 }] });
  });

  it("a_bent_arrow_is_hit_along_its_curve_not_its_chord", () => {
    // Bent up to y=-80 in the middle: the straight line between the ends is far from it.
    const bent = { ...arrow, via: [{ x: 50, y: -80 }] } as Mark;
    expect(hitTest([bent], { x: 50, y: -80 }, 4, measure)).toBe("a");
    expect(hitTest([bent], { x: 50, y: 0 }, 4, measure)).toBeNull();
  });

  it("color_sets_last_color", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "color", id: "a", color: "blue" });
    expect(d.marks[0]).toMatchObject({ color: "blue" });
    expect(d.lastColor).toBe("blue");
  });

  it("delete_clears_selection", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "delete", id: "a" });
    expect(d.marks).toEqual([]);
    expect(d.selected).toEqual([]);
  });

  it("undo_redo_skip_selection", () => {
    const h = new History(empty);
    h.apply({ type: "add", mark: arrow });
    h.apply({ type: "select", ids: [] });
    expect(h.doc.selected).toEqual([]);
    expect(h.undo().marks).toEqual([]); // one undo removes the add, not the select
    expect(h.redo().marks).toEqual([arrow]);
  });
});

describe("several marks", () => {
  it("all_applies_its_actions_as_one_undo_step", () => {
    const h = new History(empty);
    h.apply({ type: "add", mark: arrow });
    h.apply({ type: "add", mark: box });
    h.apply({ type: "select", ids: ["a", "b"] });
    h.apply({
      type: "all",
      actions: [
        { type: "color", id: "a", color: "green" },
        { type: "color", id: "b", color: "green" },
      ],
    });
    expect(h.doc.marks.map((m) => (m.kind === "blur" ? null : m.color))).toEqual(["green", "green"]);
    expect(h.doc.selected).toEqual(["a", "b"]);
    expect(h.undo().marks.map((m) => (m.kind === "blur" ? null : m.color))).toEqual(["red", "red"]);
    // Selecting, even grouped, is not an undo step.
    h.apply({ type: "all", actions: [{ type: "select", ids: [] }] });
    expect(h.undo().marks).toEqual([arrow]);
  });

  it("deleting_one_keeps_the_others_selected_and_undo_keeps_what_still_exists", () => {
    const h = new History(empty);
    h.apply({ type: "add", mark: arrow });
    h.apply({ type: "add", mark: box });
    h.apply({ type: "select", ids: ["a", "b"] });
    expect(h.apply({ type: "delete", id: "a" }).selected).toEqual(["b"]);
    h.apply({ type: "select", ids: ["b"] });
    // Undoing the delete brings "a" back, unselected: only "b" was selected.
    expect(h.undo().selected).toEqual(["b"]);
  });
});

describe("hitTest", () => {
  it("a_spotlight_is_hit_on_its_outline_not_inside", () => {
    const spot = { id: "s", kind: "box", rect: { x: 0, y: 0, w: 100, h: 60 }, color: "red", fill: "spotlight" } as Mark;
    expect(hitTest([spot], { x: 50, y: 30 }, 4, measure)).toBeNull();
    expect(hitTest([spot], { x: 0, y: 30 }, 4, measure)).toBe("s");
  });

  it("hit_test_prefers_the_topmost", () => {
    const inner: Mark = { id: "i", kind: "blur", rect: { x: 10, y: 10, w: 20, h: 20 } };
    expect(hitTest([box, inner], { x: 15, y: 15 }, 4, measure)).toBe("i");
    expect(hitTest([inner, box], { x: 0, y: 50 }, 4, measure)).toBe("b");
  });

  it("hit_test_arrow_within_tolerance_of_the_shaft", () => {
    expect(hitTest([arrow], { x: 50, y: 3 }, 4, measure)).toBe("a");
    expect(hitTest([arrow], { x: 50, y: 9 }, 4, measure)).toBeNull();
    expect(hitTest([arrow], { x: 120, y: 0 }, 4, measure)).toBeNull();
  });

  it("hits boxes and blurs dragged backwards", () => {
    const rb: Mark = { id: "r", kind: "box", rect: { x: 100, y: 100, w: -100, h: -100 }, color: "red" };
    const ru: Mark = { id: "u", kind: "blur", rect: { x: 100, y: 100, w: -100, h: -100 } };
    expect(hitTest([rb], { x: 0, y: 50 }, 4, measure)).toBe("r");
    expect(hitTest([ru], { x: 50, y: 50 }, 4, measure)).toBe("u");
  });

  it("hits text by its measured box", () => {
    expect(hitTest([text], { x: 30, y: 20 }, 2, measure)).toBe("t");
    expect(hitTest([text], { x: 80, y: 20 }, 2, measure)).toBeNull();
  });
});

describe("curve", () => {
  const A = { x: 0, y: 0 };
  const B = { x: 100, y: 0 };
  const M = { x: 50, y: -80 };

  it("two_points_make_a_straight_line", () => {
    const [seg] = curveSegments([A, B]);
    expect(seg.c1.y).toBe(0);
    expect(seg.c2.y).toBe(0);
    for (const p of sampleCurve([A, B], 4)) expect(p.y).toBeCloseTo(0);
  });

  it("the_curve_passes_through_every_point", () => {
    const pts = sampleCurve([A, M, B], 8);
    expect(pts[0]).toEqual(A);
    expect(pts[8]).toEqual(M);
    expect(pts[16]).toEqual(B);
  });

  it("bend_spots_sit_in_the_middle_of_each_stretch_on_the_curve", () => {
    expect(bendSpots([A, B])).toEqual([{ x: 50, y: 0 }]);
    const spots = bendSpots([A, M, B]);
    expect(spots).toHaveLength(2);
    // On the curve, so above the straight chord between A and M.
    expect(spots[0].y).toBeLessThan(-40);
  });

  it("the_head_follows_the_curve_at_the_end", () => {
    // Coming down from the bend, the head points along that slope, not along A→B.
    const from = headFrom([A, M, B], true);
    expect(from.y).toBeLessThan(0);
    expect(from.x).toBeLessThan(100);
  });
});

describe("steps", () => {
  const step = (id: string, style: "number" | "letter" = "number", x = 0): Mark => ({ id, kind: "step", at: { x, y: 0 }, style, color: "red" });

  it("labels_count_each_style_in_mark_order", () => {
    const labels = stepLabels([step("a"), step("b", "letter"), step("c"), step("d", "letter")]);
    expect([labels.get("a"), labels.get("b"), labels.get("c"), labels.get("d")]).toEqual(["1", "A", "2", "B"]);
  });

  it("letters_go_past_z", () => {
    expect([26, 27, 28, 52, 53].map((n) => stepLabel("letter", n))).toEqual(["Z", "AA", "AB", "AZ", "BA"]);
  });

  it("deleting_closes_the_gap_and_undo_brings_it_back", () => {
    const h = new History({ ...empty, marks: [step("s1"), step("s2"), step("s3")] });
    h.apply({ type: "delete", id: "s2" });
    const after = stepLabels(h.doc.marks);
    expect([after.get("s1"), after.get("s3")]).toEqual(["1", "2"]);
    const back = stepLabels(h.undo().marks);
    expect([back.get("s1"), back.get("s2"), back.get("s3")]).toEqual(["1", "2", "3"]);
  });

  it("style_switches_the_mark_and_sets_last_step", () => {
    const d = reduce(empty, { type: "add", mark: step("s") });
    expect(d.lastStep).toBe("number");
    const e = reduce(d, { type: "style", id: "s", style: "letter" });
    expect(e.marks[0]).toMatchObject({ style: "letter" });
    expect(e.lastStep).toBe("letter");
    expect(reduce(empty, { type: "add", mark: step("l", "letter") }).lastStep).toBe("letter");
  });

  it("style_leaves_other_kinds_alone", () => {
    const d = reduce(empty, { type: "add", mark: arrow });
    expect(reduce(d, { type: "style", id: "a", style: "letter" }).marks[0]).toEqual(arrow);
  });

  it("hit_test_hits_a_step_inside_its_circle", () => {
    const s = { ...step("s"), at: { x: 100, y: 100 } } as Mark;
    const m = (): Box => ({ x: 80, y: 80, w: 40, h: 40 });
    expect(hitTest([s], { x: 115, y: 100 }, 2, m)).toBe("s");
    expect(hitTest([s], { x: 130, y: 100 }, 2, m)).toBeNull();
  });
});

describe("highlights", () => {
  const hl: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 50 }, { x: 100, y: 50 }], color: "yellow", highlighter: true };

  it("adding_a_highlight_sets_last_marker_not_last_color", () => {
    const d = reduce({ ...empty, lastColor: "red" }, { type: "add", mark: { ...hl, color: "green" } as Mark });
    expect(d.lastMarker).toBe("green");
    expect(d.lastColor).toBe("red");
  });

  it("recolouring_a_highlight_sets_last_marker_only", () => {
    const d = reduce({ ...empty, marks: [hl, arrow] }, { type: "color", id: "h", color: "blue" });
    expect(d.marks[0]).toMatchObject({ color: "blue" });
    expect(d.lastMarker).toBe("blue");
    expect(d.lastColor).toBe("red");
  });

  it("a_highlight_ignores_black_and_white", () => {
    const d = reduce({ ...empty, marks: [hl] }, { type: "all", actions: [{ type: "color", id: "h", color: "black" }] });
    expect(d.marks[0]).toMatchObject({ color: "yellow" });
    expect(d.lastMarker).toBeUndefined();
    expect(d.lastColor).toBe("red");
  });

  it("a_highlight_is_hit_within_half_its_band", () => {
    // Medium band at density 2 is 40 px: hit at 20 + tolerance from the line, missed beyond.
    expect(hitTest([hl], { x: 50, y: 50 + 22 }, 4, measure, 2)).toBe("h");
    expect(hitTest([hl], { x: 50, y: 50 + 25 }, 4, measure, 2)).toBeNull();
  });

  it("other_marks_win_over_a_highlight_and_a_highlight_wins_over_hide", () => {
    const hide: Mark = { id: "x", kind: "blur", rect: { x: 0, y: 0, w: 100, h: 100 } };
    const a: Mark = { ...arrow, from: { x: 0, y: 50 }, to: { x: 100, y: 50 } } as Mark;
    expect(hitTest([a, hl], { x: 50, y: 50 }, 4, measure)).toBe("a");
    expect(hitTest([hl, hide], { x: 50, y: 50 }, 4, measure)).toBe("h");
  });
});

describe("box fill", () => {
  const tinted = { ...box, fill: "tint" } as Mark;

  it("fill_tints_a_box_and_sets_last_fill", () => {
    const d = reduce(reduce(empty, { type: "add", mark: box }), { type: "fill", id: "b", fill: "tint" });
    expect(d.marks[0]).toMatchObject({ fill: "tint" });
    expect(d.lastFill).toBe("tint");
  });

  it("no_fill_leaves_the_field_out", () => {
    const d = reduce(reduce(empty, { type: "add", mark: tinted }), { type: "fill", id: "b", fill: "none" });
    expect(d.marks[0]).toEqual(box);
    expect(d.lastFill).toBe("none");
  });

  it("fill_leaves_other_kinds_alone", () => {
    const d = reduce(empty, { type: "add", mark: arrow });
    expect(reduce(d, { type: "fill", id: "a", fill: "tint" }).marks[0]).toEqual(arrow);
  });

  it("adding_a_box_makes_its_fill_the_next_ones", () => {
    expect(reduce(empty, { type: "add", mark: tinted }).lastFill).toBe("tint");
    expect(reduce({ ...empty, lastFill: "tint" }, { type: "add", mark: box }).lastFill).toBe("none");
    expect(reduce({ ...empty, lastFill: "tint" }, { type: "add", mark: arrow }).lastFill).toBe("tint");
  });

  it("a_tinted_box_is_hit_inside_a_plain_one_only_on_its_edge", () => {
    const inside = { x: 50, y: 50 };
    expect(hitTest([box], inside, 4, measure)).toBeNull();
    expect(hitTest([tinted], inside, 4, measure)).toBe("b");
  });

  it("solid_is_a_fill_kept_on_the_mark_and_hit_inside", () => {
    const d = reduce(reduce(empty, { type: "add", mark: box }), { type: "fill", id: "b", fill: "solid" });
    expect(d.marks[0]).toMatchObject({ fill: "solid" });
    expect(d.lastFill).toBe("solid");
    expect(hitTest(d.marks, { x: 50, y: 50 }, 4, measure)).toBe("b");
  });
});

describe("crop", () => {
  it("crop_action_sets_whole_pixel_crop_and_is_an_undo_step", () => {
    const h = new History(empty);
    const d = h.apply({ type: "crop", box: { x: 10.4, y: 20.6, w: 100.2, h: 50.5 } });
    // Each edge rounded: left 10, top 21, right 110.6 → 111, bottom 71.1 → 71.
    expect(d.crop).toEqual({ x: 10, y: 21, w: 101, h: 50 });
    expect(h.canUndo).toBe(true);
    expect(h.undo().crop).toBeUndefined();
    expect(h.redo().crop).toEqual({ x: 10, y: 21, w: 101, h: 50 });
  });

  it("crop_null_clears_it", () => {
    const d = reduce(reduce(empty, { type: "crop", box: { x: 0, y: 0, w: 50, h: 50 } }), { type: "crop", box: null });
    expect("crop" in d).toBe(false);
  });

  it("crop_to_same_box_is_not_an_undo_step", () => {
    const h = new History(empty);
    h.apply({ type: "crop", box: { x: 0, y: 0, w: 50, h: 50 } });
    h.apply({ type: "crop", box: { x: 0, y: 0, w: 50, h: 50 } });
    h.undo();
    expect(h.canUndo).toBe(false);
    h.apply({ type: "crop", box: null });
    expect(h.canUndo).toBe(false);
  });
});
