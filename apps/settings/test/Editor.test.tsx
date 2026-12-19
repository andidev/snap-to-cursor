import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("../src/screenshot/draw", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../src/screenshot/draw")>()),
  drawDoc: vi.fn(),
  drawPreview: vi.fn(),
  flatten: vi.fn(),
}));
import type { ReactElement } from "react";
import { Translator } from "@snaptocursor/i18n";
import enSettings from "../../../locales/en/settings.ftl?raw";
import { Provider } from "../src/i18n";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { drawDoc, drawPreview, flatten } from "../src/screenshot/draw";
import { stepLabels, type Mark } from "../src/screenshot/marks";
import Editor from "../src/screenshot/Editor";

type Handler = (e: { payload: unknown }) => void;
let handlers: Record<string, Handler[]> = {};

// 800×600 px in a 1024×800 window at density 1 (jsdom's is 768 tall: too short for the room the
// bar keeps under the image): shown 1:1 at the top-left, so client
// coordinates are image pixels. The capture is from a Retina display (2 px per point), so a
// medium line is 11.2 px and medium text 56 px (70 px lines).
const INIT = {
  image: "frozen://capture",
  width: 800,
  height: 600,
  scale: 2,
  mark_color: null as string | null,
  mark_size: null as string | null,
  folder_name: "Downloads",
  finish_requested: false,
};
const BITMAP = { width: 800, height: 600, close() {} };
const PNG = new Uint8Array([137, 80, 78, 71]);
let doneResult: unknown = "copied";

const fakeCtx = {
  font: "",
  measureText: (s: string) => ({ width: s.length * 10 }),
};

beforeEach(() => {
  vi.stubGlobal("innerHeight", 800);
  handlers = {};
  doneResult = "copied";
  vi.mocked(listen).mockImplementation(async (event: string, h: unknown) => {
    (handlers[event] ??= []).push(h as Handler);
    return () => {};
  });
  vi.mocked(flatten).mockResolvedValue(PNG);
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: true, blob: async () => new Blob([PNG]) })),
  );
  vi.stubGlobal("createImageBitmap", vi.fn(async () => BITMAP));
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    () => fakeCtx as unknown as CanvasRenderingContext2D,
  );
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function flush() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  });
}

async function renderEditor(init: Partial<typeof INIT> = {}, wrap: (e: ReactElement) => ReactElement = (e) => e) {
  vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === "screenshot_current") return { ...INIT, ...init };
    if (cmd === "screenshot_done" || cmd === "screenshot_done_unmarked") return doneResult;
    return null;
  });
  render(wrap(<Editor />));
  await flush();
  return screen.getByTestId("editor-stage");
}

/** The marks last painted on the editor's canvas. */
function painted(): Mark[] {
  const calls = vi.mocked(drawDoc).mock.calls;
  return calls.length ? (calls[calls.length - 1][2] as Mark[]) : [];
}

function drag(
  stage: HTMLElement,
  from: [number, number],
  to: [number, number],
  opts: { shiftKey?: boolean; altKey?: boolean } = {},
) {
  fireEvent.mouseDown(stage, { clientX: from[0], clientY: from[1], button: 0, ...opts });
  fireEvent.mouseMove(window, { clientX: (from[0] + to[0]) / 2, clientY: (from[1] + to[1]) / 2, ...opts });
  fireEvent.mouseMove(window, { clientX: to[0], clientY: to[1], ...opts });
  fireEvent.mouseUp(window, { clientX: to[0], clientY: to[1], button: 0, ...opts });
}

function click(stage: HTMLElement, x: number, y: number) {
  fireEvent.mouseDown(stage, { clientX: x, clientY: y, button: 0 });
  fireEvent.mouseUp(window, { clientX: x, clientY: y, button: 0 });
}

function key(k: string, mods: { metaKey?: boolean; shiftKey?: boolean } = {}) {
  fireEvent.keyDown(window, { key: k, ...mods });
}

function calls(cmd: string) {
  return vi.mocked(invoke).mock.calls.filter(([c]) => c === cmd);
}

const menu = () => screen.queryByRole("toolbar", { name: "Mark" });

describe("screenshot editor", () => {
  it("Editor toolbar renders in en-XA", async () => {
    await renderEditor({}, (e) => <Provider translator={new Translator("en-XA", enSettings)}>{e}</Provider>);
    expect(screen.queryByRole("button", { name: "Pencil" })).toBeNull();
    expect(screen.getAllByRole("button").some((b) => b.getAttribute("aria-label")?.startsWith("⟦"))).toBe(true);
  });

  it("the_box_the_pointer_maps_through_sits_where_the_image_is_drawn", async () => {
    // The image is drawn above the bar's room, not centred in the window; the box over it (which
    // the pointer and the selection handles go by) must be at the same spot, or marks land off
    // the cursor.
    await renderEditor();
    const frame = vi.mocked(drawDoc).mock.calls.at(-1)![3] as { x: number; y: number };
    const box = screen.getByTestId("editor-image");
    // Shown 1:1, so the frame's image pixels are points.
    expect(box.style.left).toBe(`${frame.x}px`);
    expect(box.style.top).toBe(`${frame.y}px`);
    expect(getComputedStyle(box).position).toBe("absolute");
  });

  it("drag_draws_an_arrow_and_opens_its_menu", async () => {
    const stage = await renderEditor();
    expect(menu()).toBeNull();
    fireEvent.mouseDown(stage, { clientX: 100, clientY: 100, button: 0 });
    fireEvent.mouseMove(window, { clientX: 200, clientY: 150 });
    // While dragging the arrow is drawn live, without a menu.
    expect(painted()).toMatchObject([{ kind: "arrow", from: { x: 100, y: 100 }, to: { x: 200, y: 150 } }]);
    expect(menu()).toBeNull();
    fireEvent.mouseMove(window, { clientX: 300, clientY: 200 });
    fireEvent.mouseUp(window, { clientX: 300, clientY: 200, button: 0 });
    expect(painted()).toEqual([
      expect.objectContaining({
        kind: "arrow",
        from: { x: 100, y: 100 },
        to: { x: 300, y: 200 },
        heads: "end",
        color: "red",
      }),
    ]);
    expect(menu()).not.toBeNull();
    // The whole drag is one undo step.
    key("z", { metaKey: true });
    expect(painted()).toEqual([]);
  });

  it("rectangle_dragged_up_left_is_stored_the_right_way_round", async () => {
    const stage = await renderEditor();
    key("r");
    drag(stage, [300, 200], [100, 100]);
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "box", rect: { x: 100, y: 100, w: 200, h: 100 }, color: "red" }),
    ]);
    expect(menu()).not.toBeNull();
  });

  it("shift_while_drawing_keeps_arrows_at_45_degrees_and_rectangles_square", async () => {
    const stage = await renderEditor();
    // Arrow: (100,100) → (300,120) is nearly level, so it snaps level at the same length.
    drag(stage, [100, 100], [300, 120], { shiftKey: true });
    const len = Math.hypot(200, 20);
    expect(painted()[0]).toMatchObject({ kind: "arrow", from: { x: 100, y: 100 }, to: { x: Math.round((100 + len) * 1000) / 1000, y: 100 } });
    // Rectangle: the larger side wins.
    key("r");
    drag(stage, [400, 300], [500, 340], { shiftKey: true });
    expect(painted()[1]).toMatchObject({ kind: "box", rect: { x: 400, y: 300, w: 100, h: 100 } });
  });

  it("alt_while_drawing_draws_from_the_center", async () => {
    const stage = await renderEditor();
    key("r");
    fireEvent.mouseDown(stage, { clientX: 300, clientY: 300, button: 0 });
    fireEvent.mouseMove(window, { clientX: 350, clientY: 320, button: 0 });
    // Pressing ⌥ mid-drag reshapes at once, without moving the mouse.
    fireEvent.keyDown(window, { key: "Alt", altKey: true });
    fireEvent.mouseUp(window, { clientX: 350, clientY: 320, button: 0, altKey: true });
    expect(painted()).toEqual([expect.objectContaining({ kind: "box", rect: { x: 250, y: 280, w: 100, h: 40 } })]);
  });

  it("shift_resizing_keeps_proportions_and_alt_resizes_from_the_center", async () => {
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]); // 200 × 100, selected
    drag(stage, [300, 200], [500, 220], { shiftKey: true });
    expect(painted()[0]).toMatchObject({ rect: { x: 100, y: 100, w: 400, h: 200 } });
    // ⌥: the center (300, 200) stays put.
    drag(stage, [500, 300], [450, 260], { altKey: true });
    expect(painted()[0]).toMatchObject({ rect: { x: 150, y: 140, w: 300, h: 120 } });
  });

  it("shift_moving_keeps_to_one_axis_and_alt_drag_moves_a_copy", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]); // a selected level arrow
    // (Not the middle, (200, 100): that is the spot that bends it.)
    drag(stage, [150, 100], [210, 110], { shiftKey: true });
    expect(painted()).toMatchObject([{ from: { x: 160, y: 100 }, to: { x: 360, y: 100 } }]);
    drag(stage, [200, 100], [200, 200], { altKey: true });
    expect(painted()).toMatchObject([
      { from: { x: 160, y: 100 }, to: { x: 360, y: 100 } },
      { from: { x: 160, y: 200 }, to: { x: 360, y: 200 } },
    ]);
    expect(painted()[0].id).not.toBe(painted()[1].id);
    // One undo step takes the copy away.
    key("z", { metaKey: true });
    expect(painted()).toHaveLength(1);
  });

  it("arrow_keys_nudge_the_selection_and_cmd_d_duplicates_it", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    key("ArrowRight");
    key("ArrowDown", { shiftKey: true });
    expect(painted()).toMatchObject([{ from: { x: 101, y: 110 }, to: { x: 301, y: 110 } }]);
    key("d", { metaKey: true });
    // 16 points down and right (1 point is 1 pixel here), and the copy is selected.
    expect(painted()).toMatchObject([{ from: { x: 101, y: 110 } }, { from: { x: 117, y: 126 } }]);
    key("ArrowLeft");
    expect(painted()).toMatchObject([{ from: { x: 101, y: 110 } }, { from: { x: 116, y: 126 } }]);
  });

  it("dragging_with_the_text_tool_makes_a_box_that_wraps", async () => {
    const stage = await renderEditor();
    key("t");
    drag(stage, [100, 100], [180, 140]);
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "aa bb cc" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", at: { x: 100, y: 100 }, width: 80, text: "aa bb cc" })]);
    // A tiny drag still makes a box about a letter wide (the 56 px font).
    drag(stage, [400, 100], [405, 101]);
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "x" } });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Text" }), { key: "Escape" });
    expect(painted()[1]).toMatchObject({ width: 56 });
  });

  it("pencil_draws_the_path_of_the_drag_and_moves_like_any_mark", async () => {
    const stage = await renderEditor();
    key("p");
    expect(screen.getByRole("button", { name: "Pencil" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.mouseDown(stage, { clientX: 100, clientY: 100, button: 0 });
    for (const [x, y] of [[101, 100], [110, 105], [130, 120], [160, 110]]) fireEvent.mouseMove(window, { clientX: x, clientY: y });
    fireEvent.mouseUp(window, { clientX: 160, clientY: 110, button: 0 });
    // (101, 100) is under 2 points from the start, so it is skipped.
    expect(painted()).toEqual([
      expect.objectContaining({
        kind: "pencil",
        color: "red",
        points: [{ x: 100, y: 100 }, { x: 110, y: 105 }, { x: 130, y: 120 }, { x: 160, y: 110 }],
      }),
    ]);
    expect(menu()).not.toBeNull();
    // Selected, it moves when dragged by its line.
    drag(stage, [130, 120], [130, 220]);
    expect((painted()[0] as Extract<Mark, { kind: "pencil" }>).points[0]).toEqual({ x: 100, y: 200 });
  });

  it("n_picks_the_step_tool_and_its_button_sits_after_text", async () => {
    await renderEditor();
    key("n");
    expect(screen.getByRole("button", { name: "Step" }).getAttribute("aria-pressed")).toBe("true");
    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    const order = ["Arrow", "Rectangle", "Text", "Step", "Pencil", "Hide"];
    expect(names.filter((n) => order.includes(n ?? ""))).toEqual(order);
  });

  it("each_click_with_the_step_tool_adds_the_next_badge", async () => {
    const stage = await renderEditor({ mark_color: "blue", mark_size: "l" });
    key("n");
    click(stage, 100, 100);
    click(stage, 300, 100);
    click(stage, 500, 100);
    const marks = painted();
    expect(marks).toMatchObject([
      { kind: "step", at: { x: 100, y: 100 }, color: "blue", size: "l" },
      { kind: "step", at: { x: 300, y: 100 } },
      { kind: "step", at: { x: 500, y: 100 } },
    ]);
    expect([...stepLabels(marks).values()]).toEqual(["1", "2", "3"]);
  });

  it("a_click_on_a_mark_with_the_step_tool_selects_it", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    click(stage, 700, 500); // deselect
    expect(menu()).toBeNull();
    key("n");
    click(stage, 150, 100);
    expect(painted()).toHaveLength(1);
    expect(menu()).not.toBeNull();
  });

  it("alt_drag_copy_of_step_one_takes_the_next_number", async () => {
    const stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    click(stage, 300, 100);
    click(stage, 100, 100); // selects step 1
    drag(stage, [100, 100], [100, 300], { altKey: true });
    const marks = painted();
    expect(marks).toHaveLength(3);
    expect(marks[2]).toMatchObject({ kind: "step", at: { x: 100, y: 300 } });
    expect(stepLabels(marks).get(marks[2].id)).toBe("3");
  });

  it("the_preview_follows_the_pointer_only_with_the_step_tool", async () => {
    const stage = await renderEditor();
    const preview = () => {
      const c = vi.mocked(drawPreview).mock.calls;
      return c[c.length - 1][2];
    };
    fireEvent.mouseMove(window, { clientX: 200, clientY: 200 });
    expect(preview()).toBeUndefined();
    key("n");
    fireEvent.mouseMove(window, { clientX: 220, clientY: 240 });
    expect(preview()).toMatchObject({ kind: "step", at: { x: 220, y: 240 }, style: "number" });
    fireEvent.mouseLeave(stage);
    expect(preview()).toBeUndefined();
    fireEvent.mouseMove(window, { clientX: 220, clientY: 240 });
    key("a");
    expect(preview()).toBeUndefined();
  });

  it("moving_the_step_preview_never_repaints_the_image", async () => {
    await renderEditor();
    key("n");
    fireEvent.mouseMove(window, { clientX: 220, clientY: 240 });
    const before = vi.mocked(drawDoc).mock.calls.length;
    fireEvent.mouseMove(window, { clientX: 260, clientY: 280 });
    fireEvent.mouseMove(window, { clientX: 300, clientY: 320 });
    expect(vi.mocked(drawDoc).mock.calls.length).toBe(before);
    const c = vi.mocked(drawPreview).mock.calls;
    expect(c[c.length - 1][2]).toMatchObject({ at: { x: 300, y: 320 } });
  });

  it("the_step_preview_stays_off_the_bar_and_the_mark_menu", async () => {
    const stage = await renderEditor();
    const preview = () => {
      const c = vi.mocked(drawPreview).mock.calls;
      return c[c.length - 1][2];
    };
    key("n");
    fireEvent.mouseMove(screen.getByRole("button", { name: "Step" }), { clientX: 400, clientY: 570 });
    expect(preview()).toBeUndefined();
    click(stage, 100, 100); // a badge, selected: its menu opens
    fireEvent.mouseMove(menu()!, { clientX: 300, clientY: 300 });
    expect(preview()).toBeUndefined();
    fireEvent.mouseMove(stage, { clientX: 500, clientY: 400 });
    expect(preview()).toMatchObject({ kind: "step", at: { x: 500, y: 400 } });
  });

  it("the_step_preview_stays_off_the_title_bar_strip", async () => {
    await renderEditor();
    const preview = () => {
      const c = vi.mocked(drawPreview).mock.calls;
      return c[c.length - 1][2];
    };
    key("n");
    const strip = document.createElement("div");
    strip.setAttribute("data-tauri-drag-region", "");
    document.body.appendChild(strip);
    fireEvent.mouseMove(strip, { clientX: 300, clientY: 5 });
    strip.remove();
    expect(preview()).toBeUndefined();
  });

  it("the_step_preview_stays_hidden_while_a_text_is_edited", async () => {
    const stage = await renderEditor();
    const preview = () => {
      const c = vi.mocked(drawPreview).mock.calls;
      return c[c.length - 1][2];
    };
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Text" }), { key: "Escape" });
    key("n");
    const at = (painted()[0] as Extract<Mark, { kind: "text" }>).at;
    fireEvent.doubleClick(stage, { clientX: at.x + 5, clientY: at.y + 5 }); // edits the text again
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    fireEvent.mouseMove(stage, { clientX: 600, clientY: 500 });
    expect(preview()).toBeUndefined();
  });

  it("a_double_click_with_the_step_tool_places_a_badge_and_opens_no_text_field", async () => {
    const stage = await renderEditor();
    key("n");
    fireEvent.doubleClick(stage, { clientX: 300, clientY: 300 });
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
  });

  it("a_single_selected_step_shows_the_dashed_outline_a_selected_pencil_mark_does", async () => {
    const stage = await renderEditor();
    key("p");
    drag(stage, [100, 200], [200, 260]);
    expect(document.querySelector(".border-dashed")).not.toBeNull();
    click(stage, 600, 500); // deselect
    expect(document.querySelector(".border-dashed")).toBeNull();
    key("n");
    click(stage, 400, 100); // a badge, selected
    expect(document.querySelector(".border-dashed")).not.toBeNull();
  });

  it("l_picks_the_arrow_tool_like_figma", async () => {
    await renderEditor();
    key("r");
    key("l");
    expect(screen.getByRole("button", { name: "Arrow" }).getAttribute("aria-pressed")).toBe("true");
    key("r");
    key("L", { shiftKey: true });
    expect(screen.getByRole("button", { name: "Arrow" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("a_click_without_a_drag_draws_nothing", async () => {
    const stage = await renderEditor();
    click(stage, 100, 100);
    expect(painted()).toEqual([]);
  });

  it("double_click_adds_text_in_edit_mode", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    expect(document.activeElement).toBe(input);
    fireEvent.change(input, { target: { value: "Hi" } });
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi", color: "red" })]);
    expect((painted()[0] as Extract<Mark, { kind: "text" }>).at.x).toBe(50);
    // Typing is one undo step, taken when the edit ends.
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    key("z", { metaKey: true });
    expect(painted()).toEqual([]);
  });

  it("a_drag_from_empty_space_while_typing_keeps_the_text_and_draws", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 50 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    // No click elsewhere first: the drag both ends the typing and draws the arrow.
    drag(stage, [300, 200], [500, 300]);
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "text", text: "Hi" }),
      expect.objectContaining({ kind: "arrow", from: { x: 300, y: 200 }, to: { x: 500, y: 300 } }),
    ]);
  });

  it("with_the_text_tool_a_press_while_typing_only_ends_the_typing", async () => {
    const stage = await renderEditor();
    key("t");
    click(stage, 50, 50);
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    click(stage, 300, 200);
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi" })]);
  });

  it("double_click_on_text_edits_it_again", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Text" }), { key: "Escape" });
    const at = (painted()[0] as Extract<Mark, { kind: "text" }>).at;
    fireEvent.doubleClick(stage, { clientX: at.x + 5, clientY: at.y + 5 });
    const input = screen.getByRole("textbox", { name: "Text" }) as HTMLTextAreaElement;
    expect(input.value).toBe("Hi");
    fireEvent.change(input, { target: { value: "Hi there" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi there" })]);
  });

  it("enter_is_a_new_line_and_cmd_enter_finishes_the_screenshot", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" }) as HTMLTextAreaElement;
    // The field gets Enter: the text has a line break and the field grows a line.
    const before = parseFloat(input.style.height);
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.change(input, { target: { value: "Hi\nthere" } });
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi\nthere" })]);
    expect(parseFloat(input.style.height)).toBe(2 * before);
    // Removing the line shrinks it back.
    fireEvent.change(input, { target: { value: "Hi" } });
    expect(parseFloat(input.style.height)).toBe(before);
    fireEvent.keyDown(input, { key: "Enter", metaKey: true });
    await flush();
    expect(calls("screenshot_done")).toHaveLength(1);
  });

  it("typing_shows_the_text_menu_and_a_colour_applies_while_typing_goes_on", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    // A new, empty text already has its menu.
    expect(menu()).not.toBeNull();
    fireEvent.change(input, { target: { value: "Hi" } });
    const blue = screen.getByRole("button", { name: "Blue" });
    // Pressing the menu keeps the focus in the text.
    expect(fireEvent.mouseDown(blue)).toBe(false);
    fireEvent.click(blue);
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi", color: "blue" })]);
    fireEvent.keyDown(input, { key: "Escape" });
    // One undo step for the whole text, and blue is the colour for what comes next.
    drag(stage, [300, 300], [500, 300]);
    expect(painted()).toMatchObject([{ kind: "text", color: "blue" }, { kind: "arrow", color: "blue" }]);
    key("z", { metaKey: true });
    key("z", { metaKey: true });
    expect(painted()).toEqual([]);
  });

  it("marks_start_in_the_last_screenshot_s_colour_and_size_and_changes_are_saved", async () => {
    const saves = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "set_screenshot_mark_style");
    const stage = await renderEditor({ mark_color: "blue", mark_size: "l" });
    drag(stage, [100, 100], [300, 100]);
    expect(painted()[0]).toMatchObject({ kind: "arrow", color: "blue", size: "l" });
    // Starting from them saves nothing; picking another colour or size saves both.
    expect(saves()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Green" }));
    expect(saves()).toEqual([["set_screenshot_mark_style", { color: "green", size: "l" }]]);
    fireEvent.click(screen.getByRole("button", { name: "Small" }));
    expect(saves()[1]).toEqual(["set_screenshot_mark_style", { color: "green", size: "s" }]);
  });

  it("an_unknown_remembered_colour_or_size_starts_red_and_medium", async () => {
    const stage = await renderEditor({ mark_color: "toString", mark_size: "xl" });
    drag(stage, [100, 100], [300, 100]);
    expect(painted()[0]).toMatchObject({ kind: "arrow", color: "red" });
    expect(painted()[0]).not.toHaveProperty("size");
  });

  it("cmd_a_selects_every_mark_and_the_menu_changes_what_each_has", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    key("r");
    drag(stage, [100, 200], [300, 300]);
    fireEvent.doubleClick(stage, { clientX: 500, clientY: 450 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Text" }), { key: "Escape" });
    key("a", { metaKey: true });
    expect(screen.getByRole("toolbar", { name: "3 marks" })).not.toBeNull();
    // Text and lines together: the sizes show as S, M and L.
    expect(screen.getByRole("button", { name: "Small" }).textContent).toBe("S");
    // A colour for all of them, as one undo step.
    fireEvent.click(screen.getByRole("button", { name: "Green" }));
    expect(painted().map((m) => (m.kind === "blur" ? null : m.color))).toEqual(["green", "green", "green"]);
    key("z", { metaKey: true });
    expect(painted().map((m) => (m.kind === "blur" ? null : m.color))).toEqual(["red", "red", "red"]);
    // The size too; the heads only change the arrow.
    fireEvent.click(screen.getByRole("button", { name: "Large" }));
    expect(painted().map((m) => (m.kind === "blur" ? null : m.size))).toEqual(["l", "l", "l"]);
    expect(screen.getByRole("button", { name: "Large" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "No arrowheads (a line)" }));
    expect(painted()[0]).toMatchObject({ kind: "arrow", heads: "none" });
    // Delete takes them all.
    fireEvent.click(screen.getByRole("button", { name: "Delete all" }));
    expect(painted()).toEqual([]);
  });

  it("shift_click_adds_and_removes_marks_and_the_selected_ones_move_together", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    key("r");
    drag(stage, [100, 200], [300, 300]);
    const shiftClick = (x: number, y: number) => {
      fireEvent.mouseDown(stage, { clientX: x, clientY: y, button: 0, shiftKey: true });
      fireEvent.mouseUp(window, { clientX: x, clientY: y, button: 0, shiftKey: true });
    };
    // The rectangle is selected; ⇧-click the arrow too.
    shiftClick(200, 100);
    expect(screen.getByRole("toolbar", { name: "2 marks" })).not.toBeNull();
    // The menu shows a colour as chosen only when they share it.
    fireEvent.click(screen.getByRole("button", { name: "Blue" }));
    expect(screen.getByRole("button", { name: "Blue" }).getAttribute("aria-pressed")).toBe("true");
    // Dragging one drags both, and the arrow keys nudge both.
    drag(stage, [100, 250], [100, 270]);
    expect(painted()).toMatchObject([
      { kind: "arrow", from: { x: 100, y: 120 } },
      { kind: "box", rect: { x: 100, y: 220 } },
    ]);
    key("ArrowLeft");
    expect(painted()).toMatchObject([
      { kind: "arrow", from: { x: 99, y: 120 } },
      { kind: "box", rect: { x: 99, y: 220 } },
    ]);
    // ⌘D copies both and selects the copies.
    key("d", { metaKey: true });
    expect(painted()).toHaveLength(4);
    expect(screen.getByRole("toolbar", { name: "2 marks" })).not.toBeNull();
    key("Escape");
    // ⇧-clicking a selected mark takes it out again.
    click(stage, 200, 120);
    shiftClick(99, 250);
    expect(screen.getByRole("toolbar", { name: "2 marks" })).not.toBeNull();
    shiftClick(99, 250);
    expect(menu()).not.toBeNull(); // just the arrow
    // A plain click on one of several selected marks selects just that one.
    shiftClick(99, 250);
    click(stage, 99, 250);
    expect(menu()).not.toBeNull();
  });

  it("sizes_show_as_lines_for_shapes_and_letters_for_text", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    // An arrow: lines that get thicker, no letters.
    const large = screen.getByRole("button", { name: "Large" });
    expect(large.textContent).toBe("");
    const thickness = (name: string) =>
      parseFloat((screen.getByRole("button", { name }).firstElementChild as HTMLElement).style.height);
    expect(thickness("Small")).toBeLessThan(thickness("Medium"));
    expect(thickness("Medium")).toBeLessThan(thickness("Large"));
    // Text: letters that get bigger.
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 400 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    const letter = (name: string) => screen.getByRole("button", { name }).firstElementChild as HTMLElement;
    expect(letter("Small").textContent).toBe("A");
    expect(parseFloat(letter("Small").style.fontSize)).toBeLessThan(parseFloat(letter("Large").style.fontSize));
  });

  it("sizes_in_the_menu_and_cmd_shift_angle_brackets_resize_and_are_remembered", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    const pressedSize = () =>
      ["Small", "Medium", "Large"].filter((n) => screen.getByRole("button", { name: n }).getAttribute("aria-pressed") === "true");
    expect(pressedSize()).toEqual(["Medium"]);
    expect(painted()[0]).not.toHaveProperty("size"); // medium is the default, left out
    fireEvent.click(screen.getByRole("button", { name: "Large" }));
    expect(painted()[0]).toMatchObject({ size: "l" });
    // ⌘⇧< and ⌘⇧> step down and up, and stop at the ends.
    fireEvent.keyDown(window, { key: "<", code: "Comma", metaKey: true, shiftKey: true });
    expect(painted()[0]).not.toHaveProperty("size");
    fireEvent.keyDown(window, { key: "<", code: "Comma", metaKey: true, shiftKey: true });
    fireEvent.keyDown(window, { key: "<", code: "Comma", metaKey: true, shiftKey: true });
    expect(painted()[0]).toMatchObject({ size: "s" });
    expect(pressedSize()).toEqual(["Small"]);
    // The next mark gets the last size picked.
    key("r");
    drag(stage, [400, 300], [500, 400]);
    expect(painted()[1]).toMatchObject({ kind: "box", size: "s" });
    // Each change is one undo step (the extra ⌘⇧< at small made none).
    key("z", { metaKey: true });
    key("z", { metaKey: true });
    expect(painted()).toHaveLength(1);
    expect(painted()[0]).not.toHaveProperty("size");
  });

  // The system font spaces its letters tighter the bigger it is, so a field laid out at the
  // shrunk on-screen size runs wider than the canvas's letters and the caret drifts past the
  // text. The field uses the canvas's own letter size and is shrunk as the image is, on any
  // screen: a capture bigger than the window is shrunk on a 1× display too.
  it.each([
    { screen: "Retina", scale: 2, fontPx: 56 },
    { screen: "non-Retina", scale: 1, fontPx: 28 },
  ])("the_text_field_lays_out_at_the_canvas_letter_size_on_$screen", async ({ scale, fontPx }) => {
    vi.stubGlobal("devicePixelRatio", scale);
    // 1600×1200 px in the 1024×800 window: shown at half size.
    vi.stubGlobal("createImageBitmap", vi.fn(async () => ({ width: 1600, height: 1200, close() {} })));
    const stage = await renderEditor({ width: 1600, height: 1200, scale });
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "askjdhlkjashdljkahsdkjhaslkjdhaslkjdhalskjdhalks" } });
    expect(input.style.fontSize).toBe(`${fontPx}px`);
    expect(input.style.lineHeight).toBe(`${fontPx * 1.25}px`);
    expect(parseFloat(input.style.transform.replace("scale(", ""))).toBeCloseTo(0.5, 2);
    expect(input.style.transformOrigin).toBe("0px 0px");
  });

  it("text_size_changes_while_typing_and_the_field_follows", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "Hi" } });
    const before = parseFloat(input.style.lineHeight);
    fireEvent.keyDown(input, { key: ">", code: "Period", metaKey: true, shiftKey: true });
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    expect(painted()).toEqual([expect.objectContaining({ text: "Hi", size: "l" })]);
    expect(parseFloat(input.style.lineHeight)).toBeCloseTo(before * 1.5);
    fireEvent.click(screen.getByRole("button", { name: "Small" }));
    expect(painted()).toEqual([expect.objectContaining({ text: "Hi", size: "s" })]);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "Hi", size: "s" })]);
  });

  it("delete_in_the_menu_while_typing_drops_the_text", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    fireEvent.change(screen.getByRole("textbox", { name: "Text" }), { target: { value: "Hi" } });
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(painted()).toEqual([]);
  });

  it("dragging_a_text_side_fixes_its_width_and_double_click_lets_it_go", async () => {
    const stage = await renderEditor();
    // Text at (50, 25): 56 px font, 70 px lines, 10 px letters in the test's measure.
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "one two three" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.getAllByTestId("text-side")).toHaveLength(2);
    // The right side is at x 180 (13 letters), mid-height y 60.
    fireEvent.mouseMove(window, { clientX: 180, clientY: 60 });
    expect(stage.style.cursor).toBe("ew-resize");
    drag(stage, [180, 60], [150, 60]);
    expect(painted()).toEqual([expect.objectContaining({ kind: "text", text: "one two three", width: 100, at: { x: 50, y: 25 } })]);
    // Now two lines ("one two ", "three"): 140 px tall, sides at mid-height y 95.
    // The left side moves the box's start; the right side stays where it is.
    drag(stage, [50, 95], [60, 95]);
    expect(painted()).toEqual([expect.objectContaining({ width: 90, at: { x: 60, y: 25 } })]);
    // Never narrower than about a letter (the font size).
    drag(stage, [60, 95], [200, 95]);
    expect(painted()).toEqual([expect.objectContaining({ width: 56, at: { x: 94, y: 25 } })]);
    // Double-clicking a side: back to the width of its longest line. Three lines now ("one ",
    // "two ", "three"), so mid-height is y 130.
    fireEvent.doubleClick(stage, { clientX: 150, clientY: 130 });
    expect((painted()[0] as Extract<Mark, { kind: "text" }>).width).toBeUndefined();
  });

  it("rectangle_tool_drag_draws_a_box", async () => {
    const stage = await renderEditor();
    fireEvent.click(screen.getByRole("button", { name: "Rectangle" }));
    expect(screen.getByRole("button", { name: "Rectangle" }).getAttribute("aria-pressed")).toBe("true");
    drag(stage, [300, 200], [100, 100]);
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "box", rect: { x: 100, y: 100, w: 200, h: 100 }, color: "red" }),
    ]);
  });

  it("rectangles_pick_no_fill_or_tint_and_the_next_one_and_screenshot_keep_it", async () => {
    localStorage.removeItem("snaptocursor.editor.box-fill");
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    // The menu over it: No fill chosen, Tint saying what it does.
    expect(screen.getByRole("button", { name: "No fill" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Tint" }).getAttribute("title")).toContain("see-through");
    fireEvent.click(screen.getByRole("button", { name: "Tint" }));
    expect(painted()[0]).toMatchObject({ kind: "box", fill: "tint" });
    expect(screen.getByRole("button", { name: "Tint" }).getAttribute("aria-pressed")).toBe("true");
    // One undo step.
    key("z", { metaKey: true });
    expect(painted()[0]).not.toHaveProperty("fill");
    key("z", { metaKey: true, shiftKey: true });
    // The next rectangle is tinted too, and so is the next screenshot's.
    drag(stage, [400, 300], [500, 360]);
    expect(painted()[1]).toMatchObject({ kind: "box", fill: "tint" });
    expect(localStorage.getItem("snaptocursor.editor.box-fill")).toBe("tint");
    // Back to No fill: the default leaves no fill on the mark.
    fireEvent.click(screen.getByRole("button", { name: "No fill" }));
    expect(painted()[1]).not.toHaveProperty("fill");
    localStorage.removeItem("snaptocursor.editor.box-fill");
  });

  it("only_rectangles_show_the_fill_choices", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    expect(screen.queryByRole("button", { name: "Tint" })).toBeNull();
  });

  it("a_wide_menu_stays_inside_the_window_by_its_real_width", async () => {
    // jsdom lays nothing out: give the menu the width a rectangle's menu has.
    const real = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetWidth");
    Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
      configurable: true,
      get() {
        return (this as HTMLElement).getAttribute("role") === "toolbar" ? 360 : 0;
      },
    });
    try {
      const stage = await renderEditor();
      key("r");
      drag(stage, [10, 100], [60, 150]);
      const menu = screen.getAllByRole("toolbar").find((el) => el.hasAttribute("data-editor-ui") && el.style.left)!;
      // Centred on `left`: its left edge (left − 180) stays on screen.
      expect(parseFloat(menu.style.left) - 180).toBeGreaterThanOrEqual(0);
    } finally {
      if (real) Object.defineProperty(HTMLElement.prototype, "offsetWidth", real);
    }
  });

  it("solid_is_the_third_fill_choice", async () => {
    localStorage.removeItem("snaptocursor.editor.box-fill");
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    const solid = screen.getByRole("button", { name: "Solid" });
    expect(solid.getAttribute("title")).toContain("covers");
    fireEvent.click(solid);
    expect(painted()[0]).toMatchObject({ kind: "box", fill: "solid" });
    expect(solid.getAttribute("aria-pressed")).toBe("true");
    expect(localStorage.getItem("snaptocursor.editor.box-fill")).toBe("solid");
    localStorage.removeItem("snaptocursor.editor.box-fill");
  });

  it("spotlight_is_the_fourth_fill_choice", async () => {
    localStorage.removeItem("snaptocursor.editor.box-fill");
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    const spot = screen.getByRole("button", { name: "Spotlight" });
    expect(spot.getAttribute("title")).toContain("outside");
    fireEvent.click(spot);
    expect(painted()[0]).toMatchObject({ kind: "box", fill: "spotlight" });
    expect(spot.getAttribute("aria-pressed")).toBe("true");
    expect(localStorage.getItem("snaptocursor.editor.box-fill")).toBe("spotlight");
    // The next rectangle is a spotlight too.
    drag(stage, [400, 300], [500, 360]);
    expect(painted()[1]).toMatchObject({ kind: "box", fill: "spotlight" });
    localStorage.removeItem("snaptocursor.editor.box-fill");
  });

  it("a_new_screenshot_starts_rectangles_in_spotlight_when_it_was_last_picked", async () => {
    localStorage.setItem("snaptocursor.editor.box-fill", "spotlight");
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    expect(painted()[0]).toMatchObject({ kind: "box", fill: "spotlight" });
    localStorage.removeItem("snaptocursor.editor.box-fill");
  });

  it("a_new_screenshot_starts_rectangles_in_the_last_fill_picked", async () => {
    localStorage.setItem("snaptocursor.editor.box-fill", "tint");
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    expect(painted()[0]).toMatchObject({ kind: "box", fill: "tint" });
    localStorage.removeItem("snaptocursor.editor.box-fill");
  });

  it("letter_keys_pick_the_tool_and_the_buttons_show_them", async () => {
    await renderEditor();
    const pressed = () => screen.getAllByRole("button", { pressed: true }).map((b) => b.getAttribute("aria-label"));
    for (const [k, name] of [
      ["r", "Rectangle"],
      ["t", "Text"],
      ["h", "Hide"],
      ["a", "Arrow"],
      ["R", "Rectangle"],
    ] as const) {
      key(k);
      expect(pressed()).toEqual([name]);
      const button = screen.getByRole("button", { name });
      // Arrow also answers to Figma's L.
      expect(button.getAttribute("aria-keyshortcuts")).toBe(name === "Arrow" ? "A L" : name[0]);
      expect(button.textContent).toContain(name[0]);
    }
    // With ⌘ (or another modifier) a letter is not a tool.
    key("h", { metaKey: true });
    expect(pressed()).toEqual(["Rectangle"]);
  });

  it("letter_keys_type_while_editing_text", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 50 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.keyDown(input, { key: "b" });
    expect(screen.getByRole("button", { name: "Arrow" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("corner_handles_show_a_resize_pointer_and_keep_it_while_resizing", async () => {
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]); // a selected box 100,100 → 300,200
    const hover = (x: number, y: number) => fireEvent.mouseMove(window, { clientX: x, clientY: y });
    hover(100, 100);
    expect(stage.style.cursor).toBe("nwse-resize");
    hover(300, 100);
    expect(stage.style.cursor).toBe("nesw-resize");
    hover(200, 100); // on the outline, between the corners
    expect(stage.style.cursor).toBe("move");
    // Dragging the bottom-right corner keeps the resize pointer, even off the handle.
    fireEvent.mouseDown(stage, { clientX: 300, clientY: 200, button: 0 });
    hover(400, 260);
    expect(stage.style.cursor).toBe("nwse-resize");
    // Past the opposite corner on one side only, the box flips: so does the pointer.
    hover(50, 260);
    expect(stage.style.cursor).toBe("nesw-resize");
    fireEvent.mouseUp(window, { clientX: 50, clientY: 260, button: 0 });
    hover(600, 400);
    expect(stage.style.cursor).toBe("crosshair");
  });

  it("arrow_ends_show_a_resize_pointer_along_the_arrow_and_keep_it_while_resizing", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 300], [500, 300]); // a selected level arrow
    const hover = (x: number, y: number) => fireEvent.mouseMove(window, { clientX: x, clientY: y });
    hover(100, 300);
    expect(stage.style.cursor).toBe("ew-resize");
    hover(500, 300);
    expect(stage.style.cursor).toBe("ew-resize");
    // Dragging the head: the pointer follows the arrow's new direction.
    fireEvent.mouseDown(stage, { clientX: 500, clientY: 300, button: 0 });
    hover(100, 500); // straight down from the tail
    expect(stage.style.cursor).toBe("ns-resize");
    hover(300, 500); // down and right
    expect(stage.style.cursor).toBe("nwse-resize");
    hover(300, 100); // up and right
    expect(stage.style.cursor).toBe("nesw-resize");
    fireEvent.mouseUp(window, { clientX: 300, clientY: 100, button: 0 });
  });

  it("dragging_a_bend_spot_bends_the_arrow_and_double_click_straightens_it", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 300], [500, 300]); // a selected straight arrow
    expect(screen.getAllByTestId("bend-spot")).toHaveLength(1);
    // Its middle (300, 300) pulled up to (300, 150): one bend, as one undo step.
    drag(stage, [300, 300], [300, 150]);
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "arrow", from: { x: 100, y: 300 }, to: { x: 500, y: 300 }, via: [{ x: 300, y: 150 }] }),
    ]);
    // Two stretches now, each with its own spot to bend further.
    expect(screen.getAllByTestId("bend-spot")).toHaveLength(2);
    // The bend point is a handle: dragging it moves the bend.
    drag(stage, [300, 150], [320, 120]);
    expect(painted()[0]).toMatchObject({ via: [{ x: 320, y: 120 }] });
    // Double-clicking it removes the bend.
    fireEvent.doubleClick(stage, { clientX: 320, clientY: 120 });
    expect(painted()[0]).toMatchObject({ via: [] });
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    key("z", { metaKey: true });
    expect(painted()[0]).toMatchObject({ via: [{ x: 320, y: 120 }] });
  });

  it("marks_can_be_drawn_past_the_image_up_to_the_window_edge", async () => {
    // The image is 800×600 at scale 1 in a 1024×800 window: x 850–1100 is outside it.
    const stage = await renderEditor();
    drag(stage, [700, 100], [950, 200]);
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "arrow", from: { x: 700, y: 100 }, to: { x: 950, y: 200 } }),
    ]);
    // Past the window's edge it stops at the edge.
    drag(stage, [100, 700], [1100, 700]);
    expect(painted()[1]).toMatchObject({ to: { x: window.innerWidth, y: 700 } });
  });

  it("pressing_on_the_bar_never_draws", async () => {
    const stage = await renderEditor();
    const bar = screen.getByRole("button", { name: "Done" }).parentElement!;
    fireEvent.mouseDown(bar, { clientX: 500, clientY: 740, button: 0 });
    fireEvent.mouseMove(window, { clientX: 600, clientY: 700 });
    fireEvent.mouseUp(window, { clientX: 600, clientY: 700, button: 0 });
    expect(painted()).toEqual([]);
    expect(stage).toBeTruthy();
  });

  it("hide_tool_drag_adds_a_hide_mark", async () => {
    localStorage.removeItem("snaptocursor.editor.hide-look");
    const stage = await renderEditor();
    const tool = screen.getByRole("button", { name: "Hide" });
    fireEvent.click(tool);
    expect(tool.getAttribute("aria-pressed")).toBe("true");
    // Its label says it is safe.
    fireEvent.mouseOver(tool);
    expect(screen.getByRole("tooltip").textContent).toContain("can't be unblurred");
    fireEvent.mouseLeave(tool.closest("[data-editor-ui]")!);
    drag(stage, [10, 20], [110, 70]);
    expect(painted()).toEqual([{ id: expect.any(String), kind: "blur", rect: { x: 10, y: 20, w: 100, h: 50 } }]);
  });

  it("a_new_screenshot_starts_hide_in_the_last_look_picked", async () => {
    // Picked in an earlier screenshot (the editor window is reused for the next one).
    localStorage.setItem("snaptocursor.editor.hide-look", "box");
    const stage = await renderEditor();
    key("h");
    drag(stage, [10, 20], [110, 70]);
    expect(painted()[0]).toMatchObject({ kind: "blur", look: "box" });
    expect(screen.getByRole("button", { name: "Box" }).getAttribute("aria-pressed")).toBe("true");
    localStorage.removeItem("snaptocursor.editor.hide-look");
  });

  it("hide_marks_pick_blur_erase_or_box_and_the_next_one_and_screenshot_keep_it", async () => {
    localStorage.removeItem("snaptocursor.editor.hide-look");
    const stage = await renderEditor();
    key("h");
    drag(stage, [10, 20], [110, 70]);
    // The menu over it: the looks, Blur chosen, each saying what it does; no colours or sizes.
    const blur = screen.getByRole("button", { name: "Blur" });
    expect(blur.getAttribute("aria-pressed")).toBe("true");
    expect(blur.getAttribute("title")).toContain("made from nothing under it");
    expect(screen.queryByRole("button", { name: "Red" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Erase" }));
    expect(painted()[0]).toMatchObject({ kind: "blur", look: "erase" });
    expect(screen.getByRole("button", { name: "Erase" }).getAttribute("aria-pressed")).toBe("true");
    // One undo step.
    key("z", { metaKey: true });
    expect(painted()[0]).not.toHaveProperty("look");
    key("z", { metaKey: true, shiftKey: true });
    // The next Hide mark is an Erase too, and so is the next screenshot's.
    drag(stage, [200, 200], [300, 260]);
    expect(painted()[1]).toMatchObject({ kind: "blur", look: "erase" });
    expect(localStorage.getItem("snaptocursor.editor.hide-look")).toBe("erase");
    fireEvent.click(screen.getByRole("button", { name: "Box" }));
    expect(painted()[1]).toMatchObject({ look: "box" });
    // Back to Blur: the default leaves no look on the mark.
    fireEvent.click(screen.getByRole("button", { name: "Blur" }));
    expect(painted()[1]).not.toHaveProperty("look");
    localStorage.removeItem("snaptocursor.editor.hide-look");
  });

  it("a_selected_step_shows_1_and_a_and_a_switches_it", async () => {
    localStorage.removeItem("snaptocursor.editor.step-style");
    const stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    const numbers = screen.getByRole("button", { name: "Numbers: 1, 2, 3" });
    expect(numbers.getAttribute("aria-pressed")).toBe("true");
    expect(numbers.textContent).toBe("1");
    expect(screen.getByRole("button", { name: "Letters: A, B, C" }).textContent).toBe("A");
    fireEvent.click(screen.getByRole("button", { name: "Letters: A, B, C" }));
    expect(stepLabels(painted()).get(painted()[0].id)).toBe("A");
    expect(screen.getByRole("button", { name: "Letters: A, B, C" }).getAttribute("aria-pressed")).toBe("true");
    click(stage, 300, 100);
    const marks = painted();
    expect([...stepLabels(marks).values()]).toEqual(["A", "B"]);
    localStorage.removeItem("snaptocursor.editor.step-style");
  });

  it("the_style_switch_applies_only_to_the_selected_steps", async () => {
    localStorage.removeItem("snaptocursor.editor.step-style");
    const stage = await renderEditor();
    drag(stage, [100, 400], [300, 400]);
    expect(screen.queryByRole("button", { name: "Letters: A, B, C" })).toBeNull();
    key("n");
    click(stage, 100, 100);
    click(stage, 300, 100);
    key("a", { metaKey: true });
    fireEvent.click(screen.getByRole("button", { name: "Letters: A, B, C" }));
    expect(painted()).toMatchObject([{ kind: "arrow" }, { style: "letter" }, { style: "letter" }]);
    expect(painted()[0]).not.toHaveProperty("style");
    localStorage.removeItem("snaptocursor.editor.step-style");
  });

  it("mixed_number_and_letter_steps_show_no_style_pressed", async () => {
    localStorage.removeItem("snaptocursor.editor.step-style");
    const stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    fireEvent.click(screen.getByRole("button", { name: "Letters: A, B, C" }));
    // The next one starts in the style just picked; make it a number again.
    click(stage, 300, 100);
    fireEvent.click(screen.getByRole("button", { name: "Numbers: 1, 2, 3" }));
    key("a", { metaKey: true });
    expect(screen.getByRole("button", { name: "Numbers: 1, 2, 3" }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: "Letters: A, B, C" }).getAttribute("aria-pressed")).toBe("false");
    localStorage.removeItem("snaptocursor.editor.step-style");
  });

  it("a_new_screenshot_starts_steps_in_the_last_style_picked", async () => {
    localStorage.removeItem("snaptocursor.editor.step-style");
    let stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    fireEvent.click(screen.getByRole("button", { name: "Letters: A, B, C" }));
    expect(localStorage.getItem("snaptocursor.editor.step-style")).toBe("letter");
    cleanup();
    stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    expect(stepLabels(painted()).get(painted()[0].id)).toBe("A");
    // Something unknown in storage starts at numbers.
    cleanup();
    localStorage.setItem("snaptocursor.editor.step-style", "roman");
    stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    expect(stepLabels(painted()).get(painted()[0].id)).toBe("1");
    localStorage.removeItem("snaptocursor.editor.step-style");
  });

  it("steps_show_sizes_as_s_m_l", async () => {
    const stage = await renderEditor();
    key("n");
    click(stage, 100, 100);
    expect(screen.getByRole("button", { name: "Small" }).textContent).toBe("S");
    expect(screen.getByRole("button", { name: "Large" }).textContent).toBe("L");
    localStorage.removeItem("snaptocursor.editor.step-style");
  });

  it("backspace_deletes_the_selected_mark", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    key("Backspace");
    expect(painted()).toEqual([]);
    expect(calls("screenshot_discard")).toEqual([]);
    // Clicking a mark selects it; clicking nothing deselects it.
    drag(stage, [100, 300], [300, 300]);
    click(stage, 600, 500);
    expect(menu()).toBeNull();
    key("Delete");
    expect(painted()).toHaveLength(1);
    click(stage, 200, 301);
    expect(menu()).not.toBeNull();
    key("Delete");
    expect(painted()).toEqual([]);
  });

  it("cmd_z_undoes", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    drag(stage, [100, 300], [300, 300]);
    expect(painted()).toHaveLength(2);
    key("z", { metaKey: true });
    expect(painted()).toHaveLength(1);
    key("Z", { metaKey: true, shiftKey: true });
    expect(painted()).toHaveLength(2);
  });

  it("dragging_a_selected_mark_moves_it_and_its_handles_reshape_it", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    // Grab the shaft (off its middle, which is the bend spot) and move it down 50.
    drag(stage, [150, 100], [150, 150]);
    expect(painted()).toMatchObject([{ kind: "arrow", from: { x: 100, y: 150 }, to: { x: 300, y: 150 } }]);
    // Grab its head and pull it.
    drag(stage, [300, 150], [400, 250]);
    expect(painted()).toMatchObject([{ kind: "arrow", from: { x: 100, y: 150 }, to: { x: 400, y: 250 } }]);
    // A box's corner.
    key("r");
    drag(stage, [500, 300], [600, 400]);
    key("a");
    drag(stage, [600, 400], [700, 450]);
    expect(painted()[1]).toMatchObject({ kind: "box", rect: { x: 500, y: 300, w: 200, h: 150 } });
    // Each gesture was one undo step.
    key("z", { metaKey: true });
    expect(painted()[1]).toMatchObject({ kind: "box", rect: { x: 500, y: 300, w: 100, h: 100 } });
    key("z", { metaKey: true });
    key("z", { metaKey: true });
    expect(painted()).toMatchObject([{ kind: "arrow", from: { x: 100, y: 150 }, to: { x: 300, y: 150 } }]);
  });

  it("menu_flip_and_both_and_color", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    fireEvent.click(screen.getByRole("button", { name: "Flip direction" }));
    expect(painted()).toMatchObject([{ from: { x: 300, y: 200 }, to: { x: 100, y: 100 }, heads: "end" }]);
    fireEvent.click(screen.getByRole("button", { name: "Arrowheads on both ends" }));
    expect(painted()).toMatchObject([{ heads: "both" }]);
    // No heads: a plain line.
    fireEvent.click(screen.getByRole("button", { name: "No arrowheads (a line)" }));
    expect(painted()).toMatchObject([{ heads: "none" }]);
    expect(screen.getByRole("button", { name: "No arrowheads (a line)" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Blue" }));
    expect(painted()).toMatchObject([{ color: "blue" }]);
    // The colour picked last is the next mark's.
    drag(stage, [100, 400], [300, 400]);
    expect(painted()[1]).toMatchObject({ kind: "arrow", color: "blue" });
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(painted()).toHaveLength(1);
  });

  it("enter_flattens_and_calls_screenshot_done", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    const marks = painted();
    doneResult = { failed: "Couldn't copy the screenshot: busy" };
    key("Enter");
    await flush();
    // No crop: the whole capture, grown to fit the marks.
    expect(flatten).toHaveBeenCalledWith(BITMAP, marks, 2, undefined);
    expect(calls("screenshot_done")).toEqual([["screenshot_done", PNG]]);
    // A failure keeps the editor open with the message in the bar.
    expect(screen.getByRole("alert").textContent).toBe("Couldn't copy the screenshot: busy");
    doneResult = "copied";
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await flush();
    expect(calls("screenshot_done")).toHaveLength(2);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(calls("screenshot_discard")).toEqual([]);
  });

  it("done_with_no_marks_finishes_unmarked", async () => {
    await renderEditor();
    key("Enter");
    await flush();
    // The image as saved, not the canvas's re-encode: clipboard history sees the pick's bytes.
    expect(flatten).not.toHaveBeenCalled();
    expect(calls("screenshot_done_unmarked")).toEqual([["screenshot_done_unmarked"]]);
    expect(calls("screenshot_done")).toEqual([]);
  });

  it("done_after_deleting_every_mark_finishes_unmarked", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(painted()).toEqual([]);
    vi.mocked(flatten).mockClear();
    key("Enter");
    await flush();
    expect(calls("screenshot_done_unmarked")).toHaveLength(1);
    expect(calls("screenshot_done")).toEqual([]);
  });

  it("undo_and_redo_buttons_step_through_the_marks", async () => {
    const stage = await renderEditor();
    const undo = () => screen.getByRole("button", { name: "Undo" }) as HTMLButtonElement;
    const redo = () => screen.getByRole("button", { name: "Redo" }) as HTMLButtonElement;
    expect(undo().disabled).toBe(true);
    expect(redo().disabled).toBe(true);
    drag(stage, [100, 100], [300, 200]);
    expect(undo().disabled).toBe(false);
    fireEvent.click(undo());
    expect(painted()).toEqual([]);
    expect(redo().disabled).toBe(false);
    fireEvent.click(redo());
    expect(painted()).toHaveLength(1);
  });

  it("the_discard_button_is_a_trash_can_and_always_asks_first", async () => {
    vi.useFakeTimers();
    try {
      await renderEditor();
      const button = () => screen.getByRole("button", { name: "Discard" });
      expect(button().querySelector("path")?.getAttribute("d")).toMatch(/^M4.5 7h15/);
      // Nothing drawn: still asks.
      fireEvent.click(button());
      expect(calls("screenshot_discard")).toEqual([]);
      expect(button().textContent).toBe("Discard?");
      // Unanswered, it goes back to the trash can.
      act(() => {
        vi.advanceTimersByTime(3100);
      });
      expect(button().textContent).toBe("");
      fireEvent.click(button());
      fireEvent.click(button());
      expect(calls("screenshot_discard")).toEqual([["screenshot_discard"]]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("tools_are_icons_with_their_keys_and_names_in_tooltips", async () => {
    await renderEditor();
    const arrow = screen.getByRole("button", { name: "Arrow" });
    expect(arrow.querySelector("svg")).not.toBeNull();
    expect(arrow.textContent).toBe("A");
    // No slow system tooltip: the bar shows its own label at once.
    expect(arrow.getAttribute("title")).toBeNull();
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.mouseOver(arrow);
    // The key is on the button already, so the label is the name alone.
    const tip = screen.getByRole("tooltip");
    expect(tip.textContent).toBe("Arrow");
    expect(tip.querySelector("kbd")).toBeNull();
    // A button without its key shown gets it in the label.
    fireEvent.mouseOver(screen.getByRole("button", { name: "Discard" }));
    expect(screen.getByRole("tooltip").textContent).toBe("DiscardEsc");
    expect(screen.getByRole("tooltip").querySelector("kbd")!.textContent).toBe("Esc");
    // Undo is disabled with nothing drawn, and still says what it is.
    const undo = screen.getByRole("button", { name: "Undo" }) as HTMLButtonElement;
    expect(undo.disabled).toBe(true);
    fireEvent.mouseOver(undo);
    expect(screen.getByRole("tooltip").textContent).toMatch(/^Undo(Ctrl\+|⌘)Z$/);
    // Off the bar, it goes.
    fireEvent.mouseLeave(arrow.closest("[data-editor-ui]")!);
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("escape_calls_screenshot_discard", async () => {
    await renderEditor();
    key("Escape");
    expect(calls("screenshot_discard")).toEqual([["screenshot_discard"]]);
    expect(calls("screenshot_done")).toEqual([]);
  });

  it("escape_first_deselects_then_asks_again_before_losing_marks", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]); // a selected arrow
    expect(menu()).not.toBeNull();
    key("Escape");
    // Deselected, nothing discarded.
    expect(menu()).toBeNull();
    expect(calls("screenshot_discard")).toEqual([]);
    // With marks drawn, Esc only warns.
    key("Escape");
    expect(calls("screenshot_discard")).toEqual([]);
    expect(screen.getByRole("status").textContent).toContain("Press Esc again");
    // A second Esc discards.
    key("Escape");
    expect(calls("screenshot_discard")).toEqual([["screenshot_discard"]]);
  });

  it("the_discard_warning_goes_away_and_esc_warns_again", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    key("Escape"); // deselect
    vi.useFakeTimers();
    try {
      key("Escape");
      expect(screen.queryByRole("status")).not.toBeNull();
      act(() => vi.advanceTimersByTime(4000));
      expect(screen.queryByRole("status")).toBeNull();
      key("Escape");
      expect(calls("screenshot_discard")).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("says_how_to_draw_for_the_first_seconds_or_until_the_first_mark", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const stage = await renderEditor();
      const hint = screen.getByTestId("start-hint");
      expect(hint.textContent).toBe("Drag: an arrow · Double-click: text");
      act(() => vi.advanceTimersByTime(3100));
      expect(screen.queryByTestId("start-hint")).toBeNull();
      expect(stage).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
    // Drawing hides it sooner.
    cleanup();
    const stage = await renderEditor();
    expect(screen.getByTestId("start-hint")).toBeTruthy();
    drag(stage, [100, 100], [300, 200]);
    expect(screen.queryByTestId("start-hint")).toBeNull();
  });

  it("a_press_on_the_title_strip_drags_the_window_and_draws_nothing", async () => {
    const stage = await renderEditor();
    // The Mac's see-through window: the strip over the title bar drags it.
    const strip = document.querySelector("[data-tauri-drag-region]")!;
    expect(strip).not.toBeNull();
    fireEvent.mouseDown(strip, { button: 0, clientX: 100, clientY: 10 });
    fireEvent.mouseMove(window, { clientX: 300, clientY: 12 });
    fireEvent.mouseUp(window, { clientX: 300, clientY: 12 });
    fireEvent.doubleClick(strip, { clientX: 100, clientY: 10 });
    // No arrow (it would be selected, with its menu) and no text box.
    expect(menu()).toBeNull();
    expect(document.querySelectorAll("textarea").length).toBe(0);
    // The same drag on the stage draws one.
    drag(stage, [100, 100], [300, 200]);
    expect(menu()).not.toBeNull();
  });

  it("cmd_w_discards", async () => {
    await renderEditor();
    key("w", { metaKey: true });
    expect(calls("screenshot_discard")).toEqual([["screenshot_discard"]]);
  });

  it("keys_while_typing_edit_the_text", async () => {
    const stage = await renderEditor();
    // A committed, selected arrow: Backspace while typing must not delete it.
    drag(stage, [500, 500], [700, 500]);
    expect(menu()).not.toBeNull();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    let input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "Hix" } });
    // Backspace edits the text (the field deletes the character) and keeps the marks.
    fireEvent.keyDown(input, { key: "Backspace" });
    fireEvent.change(input, { target: { value: "Hi" } });
    expect(painted()).toEqual([
      expect.objectContaining({ kind: "arrow" }),
      expect.objectContaining({ kind: "text", text: "Hi" }),
    ]);
    // Enter is the field's (a new line): it neither ends the edit nor is Done.
    fireEvent.keyDown(input, { key: "Enter" });
    await flush();
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    expect(calls("screenshot_done")).toEqual([]);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(painted()).toHaveLength(2);
    // Esc ends the edit, without discarding.
    fireEvent.doubleClick(stage, { clientX: 400, clientY: 300 });
    input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "Yo" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(calls("screenshot_discard")).toEqual([]);
    expect(painted()).toMatchObject([{ kind: "arrow" }, { text: "Hi" }, { text: "Yo" }]);
    // Then the keys are the editor's again: Esc lets go of the selected text, then (with
    // marks drawn) asks for a second Esc before discarding.
    key("Escape");
    key("Escape");
    expect(calls("screenshot_discard")).toHaveLength(0);
    key("Escape");
    expect(calls("screenshot_discard")).toHaveLength(1);
  });

  it("a_drag_starting_on_an_unselected_mark_draws_instead_of_moving_it", async () => {
    const stage = await renderEditor();
    key("r");
    drag(stage, [100, 100], [300, 200]);
    fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    drag(stage, [400, 300], [600, 400]);
    fireEvent.click(screen.getByRole("button", { name: "Arrow" }));
    click(stage, 750, 550); // deselect
    // From the box's outline: an arrow, and the box stays put.
    drag(stage, [100, 150], [50, 300]);
    expect(painted()[0]).toMatchObject({ kind: "box", rect: { x: 100, y: 100, w: 200, h: 100 } });
    expect(painted()[2]).toMatchObject({ kind: "arrow", from: { x: 100, y: 150 }, to: { x: 50, y: 300 } });
    // From inside the blur: an arrow, and the blur stays put.
    click(stage, 750, 550);
    drag(stage, [500, 350], [700, 500]);
    expect(painted()[1]).toMatchObject({ kind: "blur", rect: { x: 400, y: 300, w: 200, h: 100 } });
    expect(painted()[3]).toMatchObject({ kind: "arrow", from: { x: 500, y: 350 }, to: { x: 700, y: 500 } });
    // A click (no drag) on an unselected mark selects it; then a drag moves it.
    click(stage, 750, 550);
    expect(menu()).toBeNull();
    click(stage, 200, 100);
    expect(menu()).not.toBeNull();
    expect(painted()).toHaveLength(4);
    drag(stage, [200, 100], [210, 110]);
    expect(painted()[0]).toMatchObject({ kind: "box", rect: { x: 110, y: 110, w: 200, h: 100 } });
    expect(painted()).toHaveLength(4);
  });

  it("double_click_on_a_non_text_mark_adds_text", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 100]);
    fireEvent.doubleClick(stage, { clientX: 200, clientY: 100 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "Here" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(painted()).toMatchObject([{ kind: "arrow" }, { kind: "text", text: "Here" }]);
  });

  it("cmd_w_while_typing_discards", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "Hi" } });
    fireEvent.keyDown(input, { key: "w", metaKey: true });
    expect(calls("screenshot_discard")).toEqual([["screenshot_discard"]]);
  });

  it("esc_cancelling_an_input_method_keeps_typing", async () => {
    const stage = await renderEditor();
    fireEvent.doubleClick(stage, { clientX: 50, clientY: 60 });
    const input = screen.getByRole("textbox", { name: "Text" });
    fireEvent.change(input, { target: { value: "にほん" } });
    fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    fireEvent.keyDown(input, { key: "Escape", keyCode: 229 });
    expect(screen.queryByRole("textbox", { name: "Text" })).not.toBeNull();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(painted()).toMatchObject([{ kind: "text", text: "にほん" }]);
  });

  it("a_failed_discard_shows_the_error_and_keeps_the_editor_working", async () => {
    await renderEditor();
    const base = vi.mocked(invoke).getMockImplementation()!;
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "screenshot_discard") throw "screenshots are not available";
      return base(cmd, args as never);
    });
    key("Escape");
    await flush();
    expect(screen.getByRole("alert").textContent).toBe("screenshots are not available");
    key("Enter");
    await flush();
    expect(calls("screenshot_done_unmarked")).toHaveLength(1);
  });

  it("has_no_goes_to_and_done_says_it_copies_and_saves", async () => {
    await renderEditor();
    expect(screen.queryByRole("radio", { name: /Downloads|Clipboard/ })).toBeNull();
    fireEvent.mouseOver(screen.getByRole("button", { name: /Done/ }));
    expect(screen.getByRole("tooltip").textContent).toMatch(/^Copies it and saves it to /);
  });

  it("finish_request_event_runs_done", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    await act(async () => {
      for (const h of handlers["screenshot:finish-request"] ?? []) h({ payload: null });
    });
    await flush();
    expect(flatten).toHaveBeenCalledTimes(1);
    expect(calls("screenshot_done")).toEqual([["screenshot_done", PNG]]);
  });

  it("finish_requested_at_load_runs_done", async () => {
    await renderEditor({ finish_requested: true });
    await flush();
    expect(fetch).toHaveBeenCalledWith("frozen://capture");
    // No marks: the image as saved.
    expect(flatten).not.toHaveBeenCalled();
    expect(calls("screenshot_done_unmarked")).toEqual([["screenshot_done_unmarked"]]);
  });
});

describe("marker", () => {
  const KEY = "snaptocursor.editor.marker-color";
  beforeEach(() => localStorage.removeItem(KEY));
  afterEach(() => localStorage.removeItem(KEY));
  // The mark menu, named "Mark" for one mark and "N marks" for several.
  const swatchNames = () =>
    within(screen.getByRole("toolbar", { name: /mark/i }))
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label"))
      .filter((n) => ["Red", "Yellow", "Blue", "Green", "Black", "White"].includes(n ?? ""));

  it("marker_is_on_the_bar_with_key_m_between_pencil_and_hide", async () => {
    await renderEditor();
    key("m");
    expect(screen.getByRole("button", { name: "Marker" }).getAttribute("aria-pressed")).toBe("true");
    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    const order = ["Arrow", "Rectangle", "Text", "Step", "Pencil", "Marker", "Hide"];
    expect(names.filter((n) => order.includes(n ?? ""))).toEqual(order);
  });

  it("a_marker_drag_adds_a_yellow_highlight", async () => {
    const stage = await renderEditor({ mark_color: "red" });
    key("m");
    drag(stage, [100, 100], [300, 100]);
    expect(painted()).toEqual([expect.objectContaining({ kind: "pencil", highlighter: true, color: "yellow" })]);
  });

  it("a_marker_click_adds_nothing", async () => {
    const stage = await renderEditor();
    key("m");
    click(stage, 500, 500);
    expect(painted()).toEqual([]);
  });

  it("a_shift_drag_back_to_its_start_adds_nothing", async () => {
    // A straight band of no length paints nothing (flat ends), so it is not added.
    const stage = await renderEditor();
    key("m");
    fireEvent.mouseDown(stage, { clientX: 300, clientY: 300, button: 0, shiftKey: true });
    fireEvent.mouseMove(window, { clientX: 500, clientY: 300, shiftKey: true });
    fireEvent.mouseMove(window, { clientX: 300, clientY: 300, shiftKey: true });
    fireEvent.mouseUp(window, { clientX: 300, clientY: 300, button: 0, shiftKey: true });
    expect(painted()).toEqual([]);
  });

  it("the_marker_remembers_its_own_colour", async () => {
    let stage = await renderEditor();
    key("m");
    drag(stage, [100, 100], [300, 100]);
    fireEvent.click(screen.getByRole("button", { name: "Blue" }));
    expect(painted()[0]).toMatchObject({ color: "blue" });
    expect(localStorage.getItem(KEY)).toBe("blue");
    key("a");
    drag(stage, [100, 400], [300, 400]);
    expect(painted()[1]).toMatchObject({ kind: "arrow", color: "red" });
    cleanup();
    stage = await renderEditor();
    key("m");
    drag(stage, [100, 100], [300, 100]);
    expect(painted()[0]).toMatchObject({ highlighter: true, color: "blue" });
  });

  it("a_highlight_s_menu_shows_four_colours", async () => {
    const stage = await renderEditor();
    key("m");
    drag(stage, [100, 100], [300, 100]);
    expect(swatchNames().sort()).toEqual(["Blue", "Green", "Red", "Yellow"]);
  });

  it("black_on_a_mixed_selection_leaves_the_highlight", async () => {
    const stage = await renderEditor();
    key("m");
    drag(stage, [100, 100], [300, 100]);
    key("a");
    drag(stage, [100, 400], [300, 400]);
    key("a", { metaKey: true });
    expect(swatchNames()).toContain("Black");
    fireEvent.click(screen.getByRole("button", { name: "Black" }));
    expect(painted()).toMatchObject([{ highlighter: true, color: "yellow" }, { kind: "arrow", color: "black" }]);
  });
});

describe("crop", () => {
  const handles = () => screen.queryAllByTestId("crop-handle");
  const mask = () => screen.queryByTestId("crop-mask");
  /** Drags one of the frame's handles (0 top-left … 4 bottom-right, clockwise) to an image point. */
  function dragHandle(i: number, to: [number, number], mods: { metaKey?: boolean } = {}) {
    fireEvent.mouseDown(handles()[i], { clientX: 0, clientY: 0, button: 0, ...mods });
    fireEvent.mouseMove(window, { clientX: to[0], clientY: to[1], ...mods });
    fireEvent.mouseUp(window, { clientX: to[0], clientY: to[1], button: 0, ...mods });
  }

  it("C_opens_crop_with_eight_handles_and_hides_the_start_hint", async () => {
    await renderEditor();
    expect(screen.getByTestId("start-hint")).toBeTruthy();
    key("c");
    await flush();
    expect(handles()).toHaveLength(8);
    expect(screen.queryByTestId("start-hint")).toBeNull();
    expect(screen.getByRole("button", { name: "Crop", pressed: true })).toBeTruthy();
    key("c");
    await flush();
    expect(handles()).toHaveLength(0);
  });

  it("while_dragging_with_snap_on_the_size_label_says_cmd_drags_freely_until_it_was_used", async () => {
    localStorage.removeItem("snaptocursor.editor.crop-free-known");
    localStorage.removeItem("snaptocursor.editor.crop-snap");
    await renderEditor();
    key("c");
    await flush();
    expect(screen.queryByText("⌘ free")).toBeNull();
    fireEvent.mouseDown(handles()[4], { clientX: 0, clientY: 0, button: 0 });
    fireEvent.mouseMove(window, { clientX: 500, clientY: 400 });
    expect(screen.getByText("⌘ free")).toBeTruthy();
    // Using ⌘ once teaches it: the hint stays away after that.
    fireEvent.mouseMove(window, { clientX: 450, clientY: 350, metaKey: true });
    fireEvent.mouseUp(window, { clientX: 450, clientY: 350, button: 0, metaKey: true });
    expect(screen.queryByText("⌘ free")).toBeNull();
    fireEvent.mouseDown(handles()[4], { clientX: 0, clientY: 0, button: 0 });
    fireEvent.mouseMove(window, { clientX: 400, clientY: 300 });
    expect(screen.queryByText("⌘ free")).toBeNull();
    fireEvent.mouseUp(window, { clientX: 400, clientY: 300, button: 0 });
    expect(localStorage.getItem("snaptocursor.editor.crop-free-known")).toBe("1");
  });

  it("a_side_can_be_dragged_anywhere_along_it_not_only_at_its_handle", async () => {
    await renderEditor();
    key("c");
    await flush();
    // Top, right, bottom, left: each a strip the length of its side, with a resize pointer.
    const sides = screen.getAllByTestId("crop-side");
    expect(sides.map((el) => el.style.cursor)).toEqual(["ns-resize", "ew-resize", "ns-resize", "ew-resize"]);
    // The top side, grabbed near its left end, far from its handle in the middle.
    fireEvent.mouseDown(sides[0], { clientX: 60, clientY: 0, button: 0, metaKey: true });
    fireEvent.mouseMove(window, { clientX: 70, clientY: 100, metaKey: true });
    fireEvent.mouseUp(window, { clientX: 70, clientY: 100, button: 0, metaKey: true });
    expect(screen.getByText("800 × 500")).toBeTruthy();
    // The left side, grabbed near its bottom.
    fireEvent.mouseDown(sides[3], { clientX: 0, clientY: 550, button: 0, metaKey: true });
    fireEvent.mouseMove(window, { clientX: 200, clientY: 540, metaKey: true });
    fireEvent.mouseUp(window, { clientX: 200, clientY: 540, button: 0, metaKey: true });
    expect(screen.getByText("600 × 500")).toBeTruthy();
  });

  it("backspace_resets_the_frame_to_the_whole_image", async () => {
    await renderEditor();
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    expect(screen.getByText("400 × 300")).toBeTruthy();
    key("Backspace");
    await flush();
    expect(screen.getByText("800 × 600")).toBeTruthy();
    expect(handles()).toHaveLength(8);
  });

  it("crop_strings_come_from_the_locale", async () => {
    await renderEditor();
    key("c");
    await flush();
    const bar = screen.getByRole("toolbar", { name: "Crop" });
    for (const name of ["Snap to borders", "Reset ⌫", "Cancel Esc", "✓ Crop ↵"]) expect(within(bar).getByRole("button", { name })).toBeTruthy();
    expect(screen.getByText("800 × 600")).toBeTruthy();
  });

  it("dragging_a_corner_then_enter_applies_one_undo_step", async () => {
    await renderEditor();
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    expect(screen.getByText("400 × 300")).toBeTruthy();
    key("Enter");
    await flush();
    expect(handles()).toHaveLength(0);
    expect(mask()).toBeTruthy();
    key("z", { metaKey: true });
    await flush();
    expect(mask()).toBeNull();
    key("z", { metaKey: true, shiftKey: true });
    await flush();
    expect(mask()).toBeTruthy();
  });

  it("reopening_starts_from_the_applied_crop_and_reset_brings_back_the_whole_image", async () => {
    await renderEditor();
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    key("Enter");
    await flush();
    key("c");
    await flush();
    expect(screen.getByText("400 × 300")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Reset ⌫" }));
    key("Enter");
    await flush();
    expect(mask()).toBeNull();
  });

  it("esc_while_cropping_cancels_without_arming_discard", async () => {
    const stage = await renderEditor();
    drag(stage, [100, 100], [300, 200]);
    key("Escape"); // lets go of the new arrow
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    key("Escape");
    await flush();
    expect(handles()).toHaveLength(0);
    expect(mask()).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(calls("screenshot_discard")).toEqual([]);
  });

  it("done_with_only_a_crop_flattens_with_it", async () => {
    await renderEditor();
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    key("Enter");
    await flush();
    key("Enter");
    await flush();
    expect(flatten).toHaveBeenCalledWith(BITMAP, [], 2, { x: 0, y: 0, w: 400, h: 300 });
    expect(calls("screenshot_done")).toHaveLength(1);
    expect(calls("screenshot_done_unmarked")).toEqual([]);
  });

  it("done_while_cropping_applies_the_frame_first", async () => {
    await renderEditor();
    key("c");
    await flush();
    dragHandle(4, [400, 300], { metaKey: true });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await flush();
    expect(flatten).toHaveBeenCalledWith(BITMAP, [], 2, { x: 0, y: 0, w: 400, h: 300 });
  });

  it("dragging_inside_a_full_image_frame_draws_a_new_one", async () => {
    await renderEditor();
    key("c");
    await flush();
    const frame = screen.getByTestId("crop-frame");
    // A frame that fills the image can't move: the pointer says a drag draws instead.
    expect(frame.style.cursor).toBe("crosshair");
    fireEvent.mouseDown(frame, { clientX: 100, clientY: 100, button: 0, metaKey: true });
    fireEvent.mouseMove(window, { clientX: 300, clientY: 250, metaKey: true });
    fireEvent.mouseUp(window, { clientX: 300, clientY: 250, button: 0, metaKey: true });
    expect(screen.getByText("200 × 150")).toBeTruthy();
    // Smaller than the image, the frame moves when dragged from inside.
    expect(screen.getByTestId("crop-frame").style.cursor).toBe("move");
    fireEvent.mouseDown(screen.getByTestId("crop-frame"), { clientX: 150, clientY: 150, button: 0, metaKey: true });
    fireEvent.mouseMove(window, { clientX: 200, clientY: 170, metaKey: true });
    fireEvent.mouseUp(window, { clientX: 200, clientY: 170, button: 0, metaKey: true });
    expect(screen.getByText("200 × 150")).toBeTruthy();
    key("Enter");
    await flush();
    key("Enter");
    await flush();
    expect(flatten).toHaveBeenCalledWith(BITMAP, [], 2, { x: 150, y: 120, w: 200, h: 150 });
  });

  it("a_click_inside_a_full_image_frame_keeps_it", async () => {
    await renderEditor();
    key("c");
    await flush();
    fireEvent.mouseDown(screen.getByTestId("crop-frame"), { clientX: 100, clientY: 100, button: 0 });
    fireEvent.mouseUp(window, { clientX: 100, clientY: 100, button: 0 });
    expect(screen.getByText("800 × 600")).toBeTruthy();
  });

  it("another_tools_key_leaves_crop_and_picks_it", async () => {
    await renderEditor();
    key("c");
    await flush();
    key("r");
    await flush();
    expect(handles()).toHaveLength(0);
    expect(screen.getByRole("button", { name: "Rectangle", pressed: true })).toBeTruthy();
  });
});
