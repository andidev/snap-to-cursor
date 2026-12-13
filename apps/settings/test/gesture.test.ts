import { describe, expect, it } from "vitest";
import { gestureMark, handles, markBounds, moveBy } from "../src/screenshot/gesture";
import type { Box, Mark } from "../src/screenshot/marks";

const measure = (m: { at: { x: number; y: number } }): Box => ({ x: m.at.x - 20, y: m.at.y - 20, w: 40, h: 40 });

describe("step gestures", () => {
  it("a_step_draw_places_the_badge_at_the_pointer", () => {
    const m = gestureMark({ kind: "draw", tool: "step", down: { x: 5, y: 5 }, id: "s", color: "blue", size: "l", style: "letter" }, { x: 50, y: 60 });
    expect(m).toEqual({ id: "s", kind: "step", at: { x: 50, y: 60 }, style: "letter", color: "blue", size: "l" });
  });

  it("a_step_moves_by_its_centre_and_has_no_handles", () => {
    const s: Mark = { id: "s", kind: "step", at: { x: 10, y: 10 }, style: "number", color: "red" };
    expect((moveBy(s, 3, 4) as { at: unknown }).at).toEqual({ x: 13, y: 14 });
    expect(handles(s, measure)).toEqual([]);
    expect(markBounds(s, measure)).toEqual(measure(s));
  });
});

describe("marker gestures", () => {
  const g = { kind: "draw" as const, tool: "marker" as const, down: { x: 0, y: 0 }, id: "h", color: "yellow" as const, points: [{ x: 10, y: 3 }, { x: 20, y: -2 }] };

  it("a_marker_drag_keeps_the_path_and_is_a_highlight", () => {
    expect(gestureMark(g, { x: 30, y: 1 })).toEqual({
      id: "h",
      kind: "pencil",
      highlighter: true,
      color: "yellow",
      points: [{ x: 0, y: 0 }, { x: 10, y: 3 }, { x: 20, y: -2 }, { x: 30, y: 1 }],
    });
  });

  it("shift_makes_it_a_straight_line_snapped_to_45_degrees", () => {
    expect((gestureMark(g, { x: 30, y: 2 }, { shift: true }) as { points: unknown }).points).toEqual([{ x: 0, y: 0 }, { x: 30.067, y: 0 }]);
  });

  it("alt_does_nothing_special", () => {
    expect(gestureMark(g, { x: 30, y: 1 }, { alt: true })).toEqual(gestureMark(g, { x: 30, y: 1 }));
  });

  it("a_highlight_s_bounds_take_in_its_band", () => {
    const h: Mark = { id: "h", kind: "pencil", points: [{ x: 0, y: 50 }, { x: 100, y: 50 }], color: "yellow", highlighter: true, size: "l" };
    expect(markBounds(h, measure, 2)).toEqual({ x: -28, y: 22, w: 156, h: 56 });
  });
});

describe("box gestures", () => {
  it("a_box_draw_takes_the_gestures_fill", () => {
    const g = { kind: "draw", tool: "box", down: { x: 0, y: 0 }, id: "b", color: "red" } as const;
    expect(gestureMark({ ...g, fill: "tint" }, { x: 40, y: 30 })).toEqual({ id: "b", kind: "box", rect: { x: 0, y: 0, w: 40, h: 30 }, color: "red", fill: "tint" });
    expect(gestureMark({ ...g, fill: "none" }, { x: 40, y: 30 })).toEqual({ id: "b", kind: "box", rect: { x: 0, y: 0, w: 40, h: 30 }, color: "red" });
  });
});
