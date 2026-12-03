import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Picker from "../src/screenshot/Picker";

type Handler = (e: { payload: unknown }) => void;
let handlers: Handler[] = [];

beforeEach(() => {
  handlers = [];
  vi.mocked(listen).mockImplementation(async (_event: string, h: unknown) => {
    handlers.push(h as Handler);
    return () => {};
  });
  vi.mocked(invoke).mockImplementation(async () => null);
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

const FRAME = { x: 0, y: 0, w: 1512, h: 982 };

async function renderPicker() {
  render(<Picker display={1} />);
  await act(async () => {
    await Promise.resolve();
  });
  await act(async () => {
    for (const h of handlers) h({ payload: { display: 1, frame: FRAME, image: "frozen://1?s=1" } });
  });
  return screen.getByTestId("picker");
}

function finishCalls() {
  return vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "picker_finish");
}

describe("picker overlay", () => {
  it("drag_reports_a_drag_in_local_points", async () => {
    const el = await renderPicker();
    fireEvent.mouseMove(el, { clientX: 10, clientY: 20 });
    fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
    fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
    fireEvent.mouseUp(el, { clientX: 110, clientY: 70, button: 0 });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "drag", x: 10, y: 20, x2: 110, y2: 70 } }],
    ]);
  });

  it("click_reports_a_click", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 50, clientY: 60, button: 0 });
    fireEvent.mouseUp(el, { clientX: 52, clientY: 61, button: 0 });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "click", x: 52, y: 61 } }],
    ]);
  });

  it("enter_reports_enter_at_the_mouse", async () => {
    const el = await renderPicker();
    fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
    fireEvent.keyDown(window, { key: "Enter" });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40 } }],
    ]);
  });

  it("escape_cancels", async () => {
    await renderPicker();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_cancel");
    expect(finishCalls()).toEqual([]);
  });

  it("shows_size_while_dragging", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 300, clientY: 200, button: 0 });
    fireEvent.mouseMove(el, { clientX: 100, clientY: 100 });
    expect(screen.getByText("200 × 100")).toBeTruthy();
  });

  it("shows the frozen image for its own display only", async () => {
    await renderPicker();
    const img = screen.getByTestId("frozen") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe("frozen://1?s=1");
    await act(async () => {
      for (const h of handlers) h({ payload: { display: 2, frame: FRAME, image: "frozen://2?s=2" } });
    });
    expect(screen.getByTestId("frozen").getAttribute("src")).toBe("frozen://1?s=1");
  });

  it("finishes once per session", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.mouseUp(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.keyDown(window, { key: "Enter" });
    expect(finishCalls().length).toBe(1);
  });
});
