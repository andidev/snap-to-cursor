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
