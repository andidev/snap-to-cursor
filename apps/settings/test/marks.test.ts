import { describe, expect, it } from "vitest";
import { History, hitTest, reduce, type Box, type Doc, type Mark } from "../src/screenshot/marks";

const empty: Doc = { marks: [], selected: null, lastColor: "red" };
const arrow: Mark = { id: "a", kind: "arrow", from: { x: 0, y: 0 }, to: { x: 100, y: 0 }, both: false, color: "red" };
const box: Mark = { id: "b", kind: "box", rect: { x: 0, y: 0, w: 100, h: 100 }, color: "red" };
const text: Mark = { id: "t", kind: "text", at: { x: 10, y: 10 }, text: "hi", color: "red" };
const measure = (m: Extract<Mark, { kind: "text" }>): Box => ({ x: m.at.x, y: m.at.y, w: 40, h: 20 });

describe("reduce", () => {
  it("add_selects_the_new_mark", () => {
    const d = reduce(empty, { type: "add", mark: arrow });
    expect(d.marks).toEqual([arrow]);
    expect(d.selected).toBe("a");
  });

  it("flip_swaps_from_and_to", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "flip", id: "a" });
    expect(d.marks[0]).toMatchObject({ from: { x: 100, y: 0 }, to: { x: 0, y: 0 } });
  });

  it("toggle_both_flips_both", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "toggleBoth", id: "a" });
    expect(d.marks[0]).toMatchObject({ both: true });
    expect(reduce(d, { type: "toggleBoth", id: "a" }).marks[0]).toMatchObject({ both: false });
  });

  it("color_sets_last_color", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "color", id: "a", color: "blue" });
    expect(d.marks[0]).toMatchObject({ color: "blue" });
    expect(d.lastColor).toBe("blue");
  });

  it("delete_clears_selection", () => {
    const d = reduce(reduce(empty, { type: "add", mark: arrow }), { type: "delete", id: "a" });
    expect(d.marks).toEqual([]);
    expect(d.selected).toBeNull();
  });

  it("undo_redo_skip_selection", () => {
    const h = new History(empty);
    h.apply({ type: "add", mark: arrow });
    h.apply({ type: "select", id: null });
    expect(h.doc.selected).toBeNull();
    expect(h.undo().marks).toEqual([]); // one undo removes the add, not the select
    expect(h.redo().marks).toEqual([arrow]);
  });
});

describe("hitTest", () => {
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
