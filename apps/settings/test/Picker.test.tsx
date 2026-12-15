import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Picker from "../src/screenshot/Picker";
import { setPickerMargin } from "../src/screenshot/edge";

type Handler = (e: { payload: unknown }) => void;
let handlers: Record<string, Handler[]> = {};

beforeEach(() => {
  localStorage.clear();
  handlers = {};
  vi.mocked(listen).mockImplementation(async (event: string, h: unknown) => {
    (handlers[event] ??= []).push(h as Handler);
    return () => {};
  });
  vi.mocked(invoke).mockImplementation(async () => null);
});
afterEach(() => {
  cleanup();
  setPickerMargin(null);
  vi.resetAllMocks();
});

const FRAME = { x: 0, y: 0, w: 1512, h: 982 };

async function send(event: string, payload: unknown) {
  await act(async () => {
    for (const h of handlers[event] ?? []) h({ payload });
  });
}

function show(session: number, image: string | null, display = 1, style = "glow") {
  return send("picker:show", { display, session, frame: FRAME, image, style });
}

/** A key on the window, then Rust's answer to `picker_key_elsewhere`. */
async function key(k: string, opts: object = {}) {
  await act(async () => {
    fireEvent.keyDown(window, { key: k, ...opts });
    await Promise.resolve();
  });
}

async function renderPicker() {
  render(<Picker display={1} />);
  await act(async () => {
    await Promise.resolve();
  });
  await show(1, "frozen://1?s=1");
  return screen.getByTestId("picker");
}

function frozenSrc() {
  return screen.queryByTestId("frozen")?.getAttribute("src") ?? null;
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
      ["picker_finish", { display: 1, gesture: { kind: "drag", x: 10, y: 20, x2: 110, y2: 70, skipEditor: false } }],
    ]);
  });

  it("a_drag_onto_another_display_keeps_going_and_stops_at_this_one_s_edge", async () => {
    // Past the web view's edge (onto the next display) the moves and the release reach the
    // page, not the picker: the drag still follows them, held to this display.
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 900, clientY: 20, button: 0 });
    fireEvent.mouseMove(document.documentElement, { clientX: 1100, clientY: 70 });
    expect(screen.getByText(/× 50/)).toBeTruthy();
    fireEvent.mouseUp(document.documentElement, { clientX: 1200, clientY: 90, button: 0 });
    expect(finishCalls()).toEqual([
      [
        "picker_finish",
        { display: 1, gesture: { kind: "drag", x: 900, y: 20, x2: window.innerWidth - 0.01, y2: 90, skipEditor: false } },
      ],
    ]);
  });

  it("click_reports_a_click", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 50, clientY: 60, button: 0 });
    fireEvent.mouseUp(el, { clientX: 52, clientY: 61, button: 0 });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "click", x: 52, y: 61, skipEditor: false } }],
    ]);
  });

  it("a_click_in_the_overlay_s_margin_is_on_the_screen_s_edge", async () => {
    // The app makes the overlay reach past its display on the sides with no display next to it
    // (here all but the right), so the very edge is well inside the page: macOS gave a click
    // there to the menu bar, and the web view ignores clicks at its window's edge.
    const margin = { left: 8, top: 8, right: 0, bottom: 8 };
    // jsdom's window is 1024×768: the display is 1016×752, 8 points in from the left and top.
    const clickAt = async (x: number, y: number) => {
      cleanup();
      vi.mocked(invoke).mockClear();
      const el = await renderPicker();
      await send("picker:show", { display: 1, session: 2, frame: FRAME, image: null, style: "glow", margin });
      fireEvent.mouseDown(el, { clientX: x, clientY: y, button: 0 });
      fireEvent.mouseUp(el, { clientX: x, clientY: y, button: 0 });
      return finishCalls()[0]?.[1];
    };
    // The top-left corner of the window, in the margin: the display's corner.
    expect(await clickAt(0, 0)).toEqual({ display: 1, gesture: { kind: "click", x: 0, y: 0, skipEditor: false } });
    // Inside, points move by the margin.
    expect(await clickAt(508, 308)).toEqual({ display: 1, gesture: { kind: "click", x: 500, y: 300, skipEditor: false } });
    // The far edges: kept just inside the display (its right and bottom edges are the next one's).
    expect(await clickAt(1024, 768)).toEqual({ display: 1, gesture: { kind: "click", x: 1015.99, y: 751.99, skipEditor: false } });
    // The right side has no margin: a click near it is a click there.
    expect(await clickAt(1020, 400)).toEqual({ display: 1, gesture: { kind: "click", x: 1012, y: 392, skipEditor: false } });
  });

  it("a_page_that_loads_after_its_show_asks_for_it", async () => {
    // A display connected since launch: its overlay showed before the page listened, and
    // stayed blank. Once listening, the page asks Rust what to show.
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
      cmd === "picker_current" && (args as { display: number }).display === 1
        ? { display: 1, session: 7, frame: FRAME, image: "frozen://1?s=7", style: "glow", mouse: true }
        : null,
    );
    render(<Picker display={1} />);
    await act(async () => {
      for (let i = 0; i < 4; i++) await Promise.resolve();
    });
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_current", { display: 1 });
    expect(frozenSrc()).toBe("frozen://1?s=7");
    // The toolbar shows too: the mouse is on this display.
    expect(screen.getByRole("button", { name: /Full screen/ })).toBeTruthy();
  });

  it("enter_reports_enter_at_the_mouse", async () => {
    const el = await renderPicker();
    fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
    await key("Enter");
    // Rust is asked even with the mouse here (it says this overlay: picker_key_elsewhere false).
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_key_elsewhere", { display: 1, key: "Enter", alt: false });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40, skipEditor: false } }],
    ]);
  });

  it("f_takes_the_whole_screen_at_the_mouse", async () => {
    const el = await renderPicker();
    fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
    await key("f", { metaKey: true });
    expect(finishCalls()).toEqual([]);
    await key("F", { shiftKey: true });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40, skipEditor: false } }],
    ]);
  });

  it("f_with_the_mouse_on_another_display_is_handed_to_its_overlay", async () => {
    // The hands-on test: the keyboard was in the main display's overlay, the mouse on the
    // other display, and F took the main one.
    vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_key_elsewhere" ? true : null));
    await renderPicker();
    await act(async () => {
      fireEvent.keyDown(window, { key: "f" });
      await Promise.resolve();
    });
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_key_elsewhere", { display: 1, key: "f", alt: false });
    expect(finishCalls()).toEqual([]);
  });

  it("f_with_the_mouse_seen_here_still_asks_rust_and_a_handed_key_takes_this_display", async () => {
    // No mouseleave: a page that missed one still asks.
    const el = await renderPicker();
    fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
    vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_key_elsewhere" ? true : null));
    await act(async () => {
      fireEvent.keyDown(window, { key: "Enter" });
      await Promise.resolve();
    });
    expect(finishCalls()).toEqual([]);
    // The overlay under the mouse gets the key from Rust.
    await send("picker:key", { key: "f", alt: false });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40, skipEditor: false } }],
    ]);
  });

  it("f_does_nothing_while_dragging", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
    fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
    fireEvent.keyDown(window, { key: "f" });
    expect(finishCalls()).toEqual([]);
  });

  it("space_moves_the_area_while_dragging", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
    fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
    const space = fireEvent.keyDown(window, { key: " ", code: "Space" });
    expect(space).toBe(false); // the page doesn't scroll
    fireEvent.mouseMove(el, { clientX: 160, clientY: 100 });
    // The whole area moved with the mouse: same size, new place.
    let area = screen.getByTestId("area");
    expect([area.style.left, area.style.top, area.style.width, area.style.height]).toEqual([
      "60px",
      "50px",
      "100px",
      "50px",
    ]);
    fireEvent.keyUp(window, { key: " ", code: "Space" });
    // Without Space the far corner follows the mouse again.
    fireEvent.mouseMove(el, { clientX: 200, clientY: 120 });
    area = screen.getByTestId("area");
    expect([area.style.left, area.style.width]).toEqual(["60px", "140px"]);
    fireEvent.mouseUp(el, { clientX: 200, clientY: 120, button: 0 });
    expect(finishCalls()).toEqual([
      ["picker_finish", { display: 1, gesture: { kind: "drag", x: 60, y: 50, x2: 200, y2: 120, skipEditor: false } }],
    ]);
  });

  it("hint_by_the_cursor_says_what_a_click_or_drag_does", async () => {
    let over: object | null = null;
    vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_hover" ? over : null));
    const el = await renderPicker();
    // Before the mouse moves there is nowhere to put it.
    expect(screen.queryByTestId("hint")).toBeNull();
    const moveTo = async (x: number, y: number) => {
      fireEvent.mouseMove(el, { clientX: x, clientY: y });
      await act(async () => {
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        await Promise.resolve();
      });
    };
    await moveTo(200, 100);
    let hint = screen.getByTestId("hint");
    // The same words as the toolbar's F.
    expect(hint.textContent).toContain("Click: full screen");
    expect(hint.style.left).toBe("216px");
    over = { x: 100, y: 50, w: 400, h: 300 };
    await moveTo(210, 100);
    hint = screen.getByTestId("hint");
    expect(hint.textContent).toContain("this window");
    // The keys are in the toolbar, not by the cursor.
    expect(hint.textContent).not.toContain("Esc");
    // While dragging it says how to move the area, next to the size.
    fireEvent.mouseDown(el, { clientX: 210, clientY: 100, button: 0 });
    fireEvent.mouseMove(el, { clientX: 300, clientY: 200 });
    expect(screen.queryByTestId("hint")).toBeNull();
    expect(screen.getByText(/Hold Space to move/)).toBeTruthy();
  });

  it("escape_cancels", async () => {
    await renderPicker();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_cancel");
    expect(finishCalls()).toEqual([]);
  });

  it("hover_keeps_the_window_clear_and_shades_the_rest", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === "picker_hover" ? { x: 100, y: 50, w: 400, h: 300 } : null,
    );
    const el = await renderPicker();
    // Over the desktop nothing is shaded: the whole display would be taken, and the viewfinder
    // corners sit just inside the display's edges.
    expect(screen.queryByTestId("hover")).toBeNull();
    const vf = screen.getByTestId("viewfinder");
    expect(vf.style.left).toBe("6px");
    expect(vf.style.top).toBe("6px");
    expect(vf.style.width).toBe(`${window.innerWidth - 12}px`);
    expect(vf.style.height).toBe(`${window.innerHeight - 12}px`);
    fireEvent.mouseMove(el, { clientX: 200, clientY: 100 });
    await act(async () => {
      await new Promise((r) => requestAnimationFrame(() => r(null)));
      await Promise.resolve();
    });
    const spot = screen.getByTestId("hover");
    expect(spot.style.left).toBe("100px");
    expect(spot.style.width).toBe("400px");
    expect(spot.style.boxShadow).toContain("100000px");
    // The window shows in its own colours: no tint over it.
    expect(spot.className).not.toMatch(/bg-/);
    expect(spot.dataset.style).toBe("glow");
    expect(screen.getByTestId("viewfinder")).toBeTruthy();
    expect(spot.style.borderRadius).toBe("12px");
    expect(spot.style.transition).toContain("width");
  });

  it("viewfinder_is_cropped_at_the_edge_for_a_wide_window_but_inside_at_full_screen", async () => {
    const W = window.innerWidth;
    const H = window.innerHeight;
    let frame = { x: 0, y: 25, w: W, h: H - 25 };
    vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_hover" ? frame : null));
    const el = await renderPicker();
    const hoverAt = async (x: number) => {
      fireEvent.mouseMove(el, { clientX: x, clientY: 100 });
      await act(async () => {
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        await Promise.resolve();
      });
    };
    // A window as wide as the display: the corners go outside it and the display crops them.
    await hoverAt(200);
    let vf = screen.getByTestId("viewfinder");
    expect(vf.style.left).toBe("-8px");
    expect(vf.style.top).toBe("17px");
    // A full-screen window: the corners move inside the display's edges.
    frame = { x: 0, y: 0, w: W, h: H };
    await hoverAt(210);
    vf = screen.getByTestId("viewfinder");
    expect(vf.style.left).toBe("6px");
    expect(vf.style.top).toBe("6px");
  });

  it("always_draws_glow_even_when_an_old_app_sends_frosted", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === "picker_hover" ? { x: 100, y: 50, w: 400, h: 300 } : null,
    );
    render(<Picker display={1} />);
    await act(async () => {
      await Promise.resolve();
    });
    await show(1, "frozen://1?s=1", 1, "frosted");
    const el = screen.getByTestId("picker");
    fireEvent.mouseMove(el, { clientX: 200, clientY: 100 });
    await act(async () => {
      await new Promise((r) => requestAnimationFrame(() => r(null)));
      await Promise.resolve();
    });
    expect(screen.getByTestId("hover").dataset.style).toBe("glow");
    expect(screen.queryByTestId("frosted")).toBeNull();
  });

  it("drag_keeps_the_area_clear_and_shades_the_rest", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
    fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
    const spot = screen.getByTestId("area");
    expect(spot.style.width).toBe("100px");
    expect(spot.style.boxShadow).toContain("100000px");
    expect(spot.className).not.toMatch(/bg-/);
    // A dragged area is square and follows the mouse without easing.
    expect(parseFloat(spot.style.borderRadius)).toBe(0);
    expect(spot.style.transition).toBe("none");
  });

  it("shows_size_while_dragging", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 300, clientY: 200, button: 0 });
    fireEvent.mouseMove(el, { clientX: 100, clientY: 100 });
    expect(screen.getByText("200 × 100")).toBeTruthy();
  });

  it("shows the frozen image for its own display only", async () => {
    await renderPicker();
    expect(frozenSrc()).toBe("frozen://1?s=1");
    await show(2, "frozen://2?s=2", 2);
    expect(frozenSrc()).toBe("frozen://1?s=1");
  });

  it("ignores a late null for a session whose image it already has", async () => {
    await renderPicker();
    await show(1, null);
    expect(frozenSrc()).toBe("frozen://1?s=1");
  });

  it("ignores payloads of an older session", async () => {
    await renderPicker();
    await show(2, null);
    expect(frozenSrc()).toBe(null);
    await show(1, "frozen://1?s=1");
    expect(frozenSrc()).toBe(null);
    await show(2, "frozen://1?s=2");
    expect(frozenSrc()).toBe("frozen://1?s=2");
  });

  it("hide clears the image and a late image of that session is ignored", async () => {
    await renderPicker();
    await send("picker:hide", { display: 1, session: 1 });
    expect(frozenSrc()).toBe(null);
    await show(1, "frozen://1?s=1");
    expect(frozenSrc()).toBe(null);
    // The next session starts clean and works.
    await show(2, null);
    await show(2, "frozen://1?s=2");
    expect(frozenSrc()).toBe("frozen://1?s=2");
  });

  it("clears its image as soon as it finishes", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.mouseUp(el, { clientX: 5, clientY: 5, button: 0 });
    expect(frozenSrc()).toBe(null);
  });

  it("a_failed_finish_or_cancel_is_caught", async () => {
    // Vitest's mock adds its own `.then` to every promise it returns, so an unhandled rejection
    // never surfaces here: check that the overlay itself catches.
    const failed: Promise<unknown>[] = [];
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd !== "picker_finish" && cmd !== "picker_cancel") return Promise.resolve(null);
      const p = Promise.reject(new Error("no picker is open"));
      p.catch(() => {});
      vi.spyOn(p, "catch");
      failed.push(p);
      return p;
    });
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.mouseUp(el, { clientX: 5, clientY: 5, button: 0 });
    await show(2, "frozen://1?s=2");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(vi.mocked(invoke).mock.calls.map(([cmd]) => cmd)).toEqual(
      expect.arrayContaining(["picker_finish", "picker_cancel"]),
    );
    expect(failed.length).toBe(2);
    for (const p of failed) expect(p.catch).toHaveBeenCalled();
  });

  it("finishes once per session", async () => {
    const el = await renderPicker();
    fireEvent.mouseDown(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.mouseUp(el, { clientX: 5, clientY: 5, button: 0 });
    fireEvent.keyDown(window, { key: "Enter" });
    expect(finishCalls().length).toBe(1);
  });

  describe("video mode", () => {
    const SHORTCUTS = { photo: "CmdOrCtrl+Shift+1", video: "CmdOrCtrl+Shift+2" };
    const showVideo = (session: number, mode: "photo" | "video", video = true, shortcuts: object = SHORTCUTS) =>
      send("picker:show", {
        display: 1, session, frame: FRAME, image: "frozen://1?s=1", style: "glow", mode, video, shortcuts,
      });
    const hoverHint = async (el: HTMLElement) => {
      fireEvent.mouseMove(el, { clientX: 200, clientY: 100 });
      await act(async () => {
        await Promise.resolve();
      });
      return screen.getByTestId("hint");
    };
    const pressed = (name: string) =>
      screen.getByRole("button", { name: new RegExp(`^${name}`) }).getAttribute("aria-pressed");

    const mount = async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
    };
    const setModeCalls = () => vi.mocked(invoke).mock.calls.filter(([c]) => c === "picker_set_mode");

    it("toolbar_shows_photo_video_and_the_keys_every_time", async () => {
      // Seen before (the old first-use flag): the keys still show.
      localStorage.setItem("snaptocursor.picker.hint-seen", "1");
      await mount();
      await showVideo(1, "photo");
      const el = screen.getByTestId("picker");
      const hint = await hoverHint(el);
      expect(hint.textContent).toContain("Click:");
      expect(hint.textContent).toContain("Drag:");
      const bar = screen.getByTestId("toolbar");
      expect(pressed("Photo")).toBe("true");
      expect(pressed("Video")).toBe("false");
      // Each mode with its global shortcut, as the tray menu writes it.
      expect(screen.getByRole("button", { name: /^Photo/ }).textContent).toBe("Photo⌘⇧1");
      expect(screen.getByRole("button", { name: /^Video/ }).textContent).toBe("Video⌘⇧2");
      expect(bar.textContent).toContain("F");
      expect(bar.textContent).toContain("Full screen");
      expect(bar.textContent).not.toContain("whole screen");
      expect(bar.textContent).toContain("Esc");
      expect(bar.textContent).toContain("Cancel");
      // It takes clicks; the cursor hint doesn't.
      expect(bar.className).not.toContain("pointer-events-none");
      expect(bar.className).toContain("pointer-events-auto");
    });

    const REC = {
      phase: "idle", elapsed_ms: 0, disk_warning: false, mic: false, mic_wanted: false,
      mic_permission: "allowed", computer_audio: false, show_clicks: true, clicks: true,
      start: "countdown", countdown_s: 3, source: null, frame: null, overlay: null,
    };
    const calls = (cmd: string) => vi.mocked(invoke).mock.calls.filter(([c]) => c === cmd);

    it("video_mode_shows_mic_clicks_and_the_countdown_with_their_keys", async () => {
      await mount();
      await showVideo(1, "video");
      await send("recording://state", REC);
      // The pick starts the recording: the hint says so.
      expect((await hoverHint(screen.getByTestId("picker"))).textContent).toContain("then it records");
      const bar = screen.getByTestId("toolbar");
      const options = screen.getByTestId("toolbar-options");
      // In their own row under the toolbar, which keeps only the mode, Full screen and cancel.
      expect(options.textContent).toContain("Mic");
      expect(bar.textContent).not.toContain("Mic");
      expect(screen.getByRole("button", { name: /^Mic/ }).textContent).toBe("MicM");
      expect(pressed("Mic")).toBe("false");
      expect(screen.getByRole("button", { name: /^Show clicks/ }).textContent).toBe("Show clicksC");
      expect(pressed("Show clicks")).toBe("true");
      expect(screen.getByRole("button", { name: /^Start/ }).textContent).toBe("Start: 3 sT");
      // Photo mode has none of them.
      fireEvent.keyDown(window, { key: "p" });
      expect(screen.queryByTestId("toolbar-options")).toBeNull();
      expect(screen.queryByRole("button", { name: /^Mic/ })).toBeNull();
    });

    it("the_toolbar_stays_put_when_the_mode_changes", async () => {
      await mount();
      await showVideo(1, "photo");
      await send("recording://state", REC);
      await hoverHint(screen.getByTestId("picker"));
      const bottom = screen.getByTestId("toolbar").style.bottom;
      fireEvent.keyDown(window, { key: "v" });
      await send("picker:mode", { session: 1, mode: "video" });
      expect(screen.getByTestId("toolbar").style.bottom).toBe(bottom);
      // The options row sits under it, with room under it for the echo note.
      expect(screen.getByTestId("toolbar-options").style.bottom).toBe("44px");
    });

    it("m_a_c_and_t_toggle_in_video_mode_only", async () => {
      await mount();
      await showVideo(1, "photo");
      await send("recording://state", REC);
      await hoverHint(screen.getByTestId("picker"));
      // Photo: the keys do nothing.
      for (const k of ["m", "a", "c", "t"]) fireEvent.keyDown(window, { key: k });
      expect(
        calls("recording_toggle_mic").length +
          calls("recording_toggle_computer_audio").length +
          calls("recording_toggle_clicks").length,
      ).toBe(0);
      fireEvent.keyDown(window, { key: "v" });
      fireEvent.keyDown(window, { key: "m" });
      fireEvent.keyDown(window, { key: "A" });
      fireEvent.keyDown(window, { key: "C" });
      fireEvent.keyDown(window, { key: "t" });
      // Held, or with ⌘: once, and not at all.
      fireEvent.keyDown(window, { key: "m", repeat: true });
      fireEvent.keyDown(window, { key: "c", metaKey: true });
      expect(calls("recording_toggle_mic")).toHaveLength(1);
      expect(calls("recording_toggle_computer_audio")).toHaveLength(1);
      expect(calls("recording_toggle_clicks")).toHaveLength(1);
      expect(calls("set_recording_start")).toEqual([["set_recording_start", { start: "key" }]]);
    });

    it("t_and_the_timer_cycle_now_countdown_key", async () => {
      await mount();
      await showVideo(1, "video");
      await hoverHint(screen.getByTestId("picker"));
      const label = async (start: string) => {
        await send("recording://state", { ...REC, start, countdown_s: 5 });
        return screen.getByRole("button", { name: /^Start/ }).textContent;
      };
      // Never lit like an on/off toggle; the label and icon say which.
      expect(await label("now")).toBe("Start: Right awayT");
      expect(screen.getByRole("button", { name: /^Start/ }).getAttribute("aria-pressed")).toBeNull();
      expect(await label("countdown")).toBe("Start: 5 sT");
      expect(await label("key")).toBe("Start: On a keyT");
      expect(screen.getByRole("button", { name: /^Start/ }).querySelector("svg")).not.toBeNull();
      // T and a click each send the next one: key → now, then (once Rust says now) now → countdown.
      fireEvent.keyDown(window, { key: "t" });
      await send("recording://state", { ...REC, start: "now" });
      fireEvent.click(screen.getByRole("button", { name: /^Start/ }));
      expect(calls("set_recording_start")).toEqual([
        ["set_recording_start", { start: "now" }],
        ["set_recording_start", { start: "countdown" }],
      ]);
    });

    it("a_recorder_that_cant_see_clicks_offers_no_show_clicks", async () => {
      await mount();
      await showVideo(1, "video");
      await send("recording://state", { ...REC, clicks: false });
      await hoverHint(screen.getByTestId("picker"));
      expect(screen.getByRole("button", { name: /^Mic/ })).toBeTruthy();
      expect(screen.queryByRole("button", { name: /^Show clicks/ })).toBeNull();
      fireEvent.keyDown(window, { key: "c" });
      expect(calls("recording_toggle_clicks")).toHaveLength(0);
    });

    it("the_mic_icon_fills_with_the_live_input_level_while_mic_is_on_and_allowed", async () => {
      await mount();
      await showVideo(1, "video");
      await send("recording://state", { ...REC, mic: true, mic_wanted: true });
      await hoverHint(screen.getByTestId("picker"));
      const meter = screen.getByTestId("mic-level");
      const fill = () => Number(meter.querySelector("rect")!.getAttribute("height"));
      // Nothing until Rust's meter sends a level.
      expect(meter.dataset.level).toBe("");
      expect(fill()).toBe(0);
      await send("recording://mic-level", 0.25);
      expect(fill()).toBeCloseTo(3);
      await send("recording://mic-level", 1);
      expect(fill()).toBeCloseTo(12);
      // From the bottom of the capsule up.
      expect(Number(meter.querySelector("rect")!.getAttribute("y"))).toBeCloseTo(3);
      // The meter stopped: empty again.
      await send("recording://mic-level", null);
      expect(fill()).toBe(0);
    });

    it("the_mic_toggle_warns_when_the_mic_is_not_connected", async () => {
      await mount();
      await showVideo(1, "video");
      await send("recording://state", { ...REC, mic_wanted: true, mic_missing: true });
      await hoverHint(screen.getByTestId("picker"));
      const b = screen.getByTitle(/Mic isn't connected · recording starts without it/);
      expect(b.className).toContain("!text-hud-warn");
      // Denied wins; with the mic off, nothing.
      await send("recording://state", { ...REC, mic_wanted: true, mic_permission: "denied", mic_missing: true });
      expect(screen.queryByTitle(/Mic isn't connected/)).toBeNull();
      await send("recording://state", { ...REC, mic_wanted: false, mic_missing: true });
      expect(screen.queryByTitle(/Mic isn't connected/)).toBeNull();
    });

    it("a_missing_mic_is_said_in_a_note_under_the_video_bar", async () => {
      await mount();
      await showVideo(1, "video");
      await send("recording://state", { ...REC, mic_wanted: true, mic_missing: true });
      await hoverHint(screen.getByTestId("picker"));
      const note = screen.getByTestId("mic-missing-note");
      expect(note.textContent).toBe("Mic isn't connected · recording starts without it");
      await send("recording://state", { ...REC, mic_wanted: true, mic_permission: "denied", mic_missing: true });
      expect(screen.queryByTestId("mic-missing-note")).toBeNull();
      await send("recording://state", { ...REC, mic_wanted: false, mic_missing: true });
      expect(screen.queryByTestId("mic-missing-note")).toBeNull();
      await send("recording://state", { ...REC, mic_wanted: true });
      expect(screen.queryByTestId("mic-missing-note")).toBeNull();
    });

    it("no_level_when_mic_is_off_denied_or_not_asked", async () => {
      await mount();
      await showVideo(1, "video");
      await hoverHint(screen.getByTestId("picker"));
      for (const st of [
        REC,
        { ...REC, mic_wanted: true, mic_permission: "denied" },
        { ...REC, mic_wanted: true, mic_permission: "not_asked" },
      ]) {
        await send("recording://state", st);
        await send("recording://mic-level", 0.8);
        expect(screen.getByRole("button", { name: /^Mic/ })).toBeTruthy();
        expect(screen.queryByTestId("mic-level")).toBeNull();
      }
    });

    it("p_and_v_each_flip_the_mode", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      // V on Photo: Video. V on Video: Photo.
      fireEvent.keyDown(window, { key: "v" });
      expect(pressed("Video")).toBe("true");
      fireEvent.keyDown(window, { key: "V" });
      expect(pressed("Photo")).toBe("true");
      // P on Photo: Video. P on Video: Photo.
      fireEvent.keyDown(window, { key: "p" });
      expect(pressed("Video")).toBe("true");
      fireEvent.keyDown(window, { key: "P" });
      expect(pressed("Photo")).toBe("true");
      // ⌘V and the like are not V.
      fireEvent.keyDown(window, { key: "v", metaKey: true });
      expect(pressed("Photo")).toBe("true");
      // Rust hears each change, so the other overlays and the shortcuts follow it.
      expect(setModeCalls()).toEqual([
        ["picker_set_mode", { session: 1, mode: "video" }],
        ["picker_set_mode", { session: 1, mode: "photo" }],
        ["picker_set_mode", { session: 1, mode: "video" }],
        ["picker_set_mode", { session: 1, mode: "photo" }],
      ]);
    });

    it("a_held_p_or_v_flips_once", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      fireEvent.keyDown(window, { key: "v" });
      fireEvent.keyDown(window, { key: "v", repeat: true });
      fireEvent.keyDown(window, { key: "v", repeat: true });
      expect(pressed("Video")).toBe("true");
      fireEvent.keyDown(window, { key: "p" });
      fireEvent.keyDown(window, { key: "p", repeat: true });
      expect(pressed("Photo")).toBe("true");
      expect(setModeCalls()).toEqual([
        ["picker_set_mode", { session: 1, mode: "video" }],
        ["picker_set_mode", { session: 1, mode: "photo" }],
      ]);
    });

    it("the_segments_are_named_without_their_keys", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      // Screen readers say "Photo", not the shortcut's symbols.
      expect(screen.getByRole("button", { name: "Photo" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "Video" })).toBeTruthy();
    });

    it("the_segment_shows_the_shortcuts_settings_has_now", async () => {
      await mount();
      await showVideo(1, "photo", true, { photo: "Alt+Shift+S", video: "CmdOrCtrl+Alt+R" });
      await hoverHint(screen.getByTestId("picker"));
      expect(screen.getByRole("button", { name: /^Photo/ }).textContent).toBe("Photo⌥⇧S");
      expect(screen.getByRole("button", { name: /^Video/ }).textContent).toBe("Video⌘⌥R");
      // Changed in Settings since: the next picker shows the new keys.
      await showVideo(2, "photo", true, { photo: "CmdOrCtrl+Shift+3", video: "CmdOrCtrl+Shift+2" });
      await hoverHint(screen.getByTestId("picker"));
      expect(screen.getByRole("button", { name: /^Photo/ }).textContent).toBe("Photo⌘⇧3");
    });

    it("clicking_the_segment_switches_and_picks_nothing", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      const video = screen.getByRole("button", { name: /Video/ });
      fireEvent.mouseDown(video, { clientX: 700, clientY: 940, button: 0 });
      fireEvent.mouseUp(video, { clientX: 700, clientY: 940, button: 0 });
      fireEvent.click(video);
      expect(pressed("Video")).toBe("true");
      expect(finishCalls()).toHaveLength(0);
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toHaveLength(0);
      expect(setModeCalls()).toEqual([["picker_set_mode", { session: 1, mode: "video" }]]);
    });

    it("picker_mode_from_rust_switches_the_open_picker", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      // ⌘⇧2 while the picker is open: Rust sends the new mode.
      await send("picker:mode", { session: 1, mode: "video" });
      expect(pressed("Video")).toBe("true");
      // Another session's is ignored.
      await send("picker:mode", { session: 0, mode: "photo" });
      expect(pressed("Video")).toBe("true");
      await send("picker:mode", { session: 1, mode: "photo" });
      expect(pressed("Photo")).toBe("true");
    });

    it("a_mode_that_arrives_before_its_show_is_kept", async () => {
      await mount();
      // ⌘⇧1 then ⌘⇧2 at once: the switch can reach the page before the show it follows.
      await send("picker:mode", { session: 1, mode: "video" });
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      expect(pressed("Video")).toBe("true");
    });

    it("the_toolbar_shows_on_the_display_under_the_mouse_before_it_moves", async () => {
      await mount();
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: null, style: "glow", mode: "photo", video: true, mouse: true,
      });
      expect(screen.getByTestId("toolbar")).toBeTruthy();
      // The mouse leaves for another display: the toolbar goes with it.
      fireEvent.mouseLeave(screen.getByTestId("picker"));
      expect(screen.queryByTestId("toolbar")).toBeNull();
    });

    it("no_toolbar_on_another_display_until_the_mouse_comes", async () => {
      await mount();
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: null, style: "glow", mode: "photo", video: true, mouse: false,
      });
      expect(screen.queryByTestId("toolbar")).toBeNull();
      await hoverHint(screen.getByTestId("picker"));
      expect(screen.getByTestId("toolbar")).toBeTruthy();
    });

    it("over_the_toolbar_nothing_is_highlighted_and_no_hint_shows", async () => {
      vi.mocked(invoke).mockImplementation(async (cmd: string) =>
        cmd === "picker_hover" ? { x: 100, y: 50, w: 1200, h: 900 } : null,
      );
      await mount();
      await showVideo(1, "photo");
      const el = screen.getByTestId("picker");
      const moveTo = async (target: HTMLElement, x: number, y: number) => {
        fireEvent.mouseMove(target, { clientX: x, clientY: y });
        await act(async () => {
          await new Promise((r) => requestAnimationFrame(() => r(null)));
          await Promise.resolve();
        });
      };
      await moveTo(el, 700, 500);
      expect(screen.getByTestId("hover")).toBeTruthy();
      expect(screen.getByTestId("hint").textContent).toContain("this window");
      const bar = screen.getByTestId("toolbar");
      fireEvent.mouseEnter(bar);
      await moveTo(bar, 700, 940);
      expect(screen.queryByTestId("hover")).toBeNull();
      expect(screen.queryByTestId("hint")).toBeNull();
      // Off the toolbar again: back to normal.
      fireEvent.mouseLeave(bar);
      await moveTo(el, 700, 500);
      expect(screen.getByTestId("hover")).toBeTruthy();
      expect(screen.getByTestId("hint")).toBeTruthy();
    });

    it("f_and_esc_in_the_toolbar_are_clickable", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      const whole = screen.getByRole("button", { name: /Full screen/ });
      fireEvent.mouseDown(whole, { button: 0 });
      fireEvent.click(whole);
      expect(finishCalls()).toEqual([["picker_finish", { display: 1, gesture: { kind: "enter", x: 200, y: 100, skipEditor: false } }]]);
    });

    it("the_toolbar_full_screen_uses_the_clicks_cmd", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      // ⌘ seen earlier but let go where this overlay didn't hear it: the click decides.
      await key("Meta", { metaKey: true });
      const whole = screen.getByRole("button", { name: /Full screen/ });
      fireEvent.click(whole, { metaKey: false });
      expect(finishCalls()).toEqual([["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "enter", skipEditor: false }) }]]);
    });

    it("the_toolbar_full_screen_with_cmd_skips_the_editor", async () => {
      await mount();
      await showVideo(1, "photo");
      await hoverHint(screen.getByTestId("picker"));
      const whole = screen.getByRole("button", { name: /Full screen/ });
      fireEvent.click(whole, { metaKey: true });
      expect(finishCalls()).toEqual([["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "enter", skipEditor: true }) }]]);
    });

    it("esc_in_the_toolbar_cancels", async () => {
      await mount();
      await showVideo(1, "video");
      await hoverHint(screen.getByTestId("picker"));
      const cancel = screen.getByRole("button", { name: /Cancel/ });
      fireEvent.mouseDown(cancel, { button: 0 });
      fireEvent.click(cancel);
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "picker_cancel")).toHaveLength(1);
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toHaveLength(0);
    });

    it("the_toolbar_sits_above_the_dock", async () => {
      await mount();
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: null, style: "glow", mode: "photo", video: true, mouse: true, dock: 70,
      });
      // With recording offered, Video mode's options row goes under it, 6 pt above the Dock, with
      // the echo note's place 6 pt below the Dock's top edge.
      expect(screen.getByTestId("toolbar").style.bottom).toBe("118px");
      // Without a Dock at the bottom: the echo note's place 6 pt above the display's edge.
      await send("picker:show", {
        display: 1, session: 2, frame: FRAME, image: null, style: "glow", mode: "photo", video: true, mouse: true,
      });
      expect(screen.getByTestId("toolbar").style.bottom).toBe("86px");
    });

    it("a_magnifier_follows_the_mouse_while_an_area_is_dragged", async () => {
      await mount();
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: "data:image/png;base64,AAAA", style: "glow", mode: "photo", video: false, mouse: true,
      });
      const picker = screen.getByTestId("picker");
      expect(screen.queryByTestId("loupe")).toBeNull();
      fireEvent.mouseDown(picker, { button: 0, clientX: 100, clientY: 100 });
      fireEvent.mouseMove(window, { clientX: 300, clientY: 250 });
      const loupe = screen.getByTestId("loupe");
      expect(loupe.textContent).toContain("300, 250");
      fireEvent.mouseUp(window, { button: 0, clientX: 300, clientY: 250 });
    });

    it("keys_after_the_pick_closed_or_with_modifiers_send_nothing", async () => {
      await mount();
      await showVideo(1, "photo");
      fireEvent.keyDown(window, { key: "p", altKey: true });
      fireEvent.keyDown(window, { key: "v", ctrlKey: true });
      expect(setModeCalls()).toHaveLength(0);
      fireEvent.keyDown(window, { key: "Escape" });
      fireEvent.keyDown(window, { key: "v" });
      fireEvent.keyDown(window, { key: "p" });
      expect(setModeCalls()).toHaveLength(0);
    });

    it("below_macos_15_there_is_no_video_segment", async () => {
      await mount();
      await showVideo(1, "photo", false);
      await hoverHint(screen.getByTestId("picker"));
      expect(screen.queryByRole("button", { name: /Video/ })).toBeNull();
      expect(screen.queryByRole("button", { name: /Photo/ })).toBeNull();
      const bar = screen.getByTestId("toolbar");
      expect(bar.textContent).toContain("Full screen");
      expect(bar.textContent).toContain("Cancel");
      // V and P do nothing then.
      fireEvent.keyDown(window, { key: "v" });
      fireEvent.keyDown(window, { key: "p" });
      expect(setModeCalls()).toHaveLength(0);
      await send("picker:mode", { session: 1, mode: "video" });
      fireEvent.mouseDown(screen.getByTestId("picker"), { clientX: 10, clientY: 20, button: 0 });
      fireEvent.mouseUp(screen.getByTestId("picker"), { clientX: 110, clientY: 70, button: 0 });
      expect(finishCalls()).toHaveLength(1);
    });

    it("video_finish_calls_recording_ready_with_the_area_in_global_points", async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await send("picker:show", {
        display: 1, session: 1, frame: { x: 100, y: 50, w: 1512, h: 982 }, image: "frozen://1?s=1",
        style: "glow", mode: "video", video: true,
      });
      const el = screen.getByTestId("picker");
      fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
      fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
      fireEvent.mouseUp(el, { clientX: 110, clientY: 70, button: 0 });
      expect(finishCalls()).toHaveLength(0);
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toEqual([
        ["recording_ready", { source: { area: { display: 1, rect: { x: 110, y: 70, w: 100, h: 50 } } }, frame: undefined, skipEditor: false }],
      ]);
    });

    const hoverWindow = async () => {
      const win = { id: 42, title: "Acme Projects", frame: { x: 90, y: 40, w: 420, h: 320 } };
      vi.mocked(invoke).mockImplementation(async (cmd: string) =>
        cmd === "picker_hover" ? { x: 100, y: 50, w: 400, h: 300, window: win } : null,
      );
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await showVideo(1, "video");
      const el = screen.getByTestId("picker");
      fireEvent.mouseMove(el, { clientX: 200, clientY: 100 });
      await act(async () => {
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        await Promise.resolve();
      });
      return { el, win };
    };

    it("video_click_on_a_window_records_the_area_it_covers", async () => {
      const { el } = await hoverWindow();
      fireEvent.mouseDown(el, { clientX: 200, clientY: 100, button: 0 });
      fireEvent.mouseUp(el, { clientX: 200, clientY: 100, button: 0 });
      // The highlighted rect, as an area (this display starts at 0, 0).
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toEqual([
        ["recording_ready", { source: { area: { display: 1, rect: { x: 100, y: 50, w: 400, h: 300 } } }, frame: undefined, skipEditor: false }],
      ]);
    });

    it("video_shift_click_on_a_window_is_a_window_source", async () => {
      const { el, win } = await hoverWindow();
      fireEvent.mouseDown(el, { clientX: 200, clientY: 100, button: 0, shiftKey: true });
      fireEvent.mouseUp(el, { clientX: 200, clientY: 100, button: 0, shiftKey: true });
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toEqual([
        ["recording_ready", { source: { window: { id: 42, title: "Acme Projects" } }, frame: win.frame, skipEditor: false }],
      ]);
    });

    it("the_video_hint_over_a_window_offers_shift_for_the_window_alone", async () => {
      await hoverWindow();
      expect(screen.getByTestId("hint").textContent).toContain("just this window, nothing on top");
    });

    it("the_hint_says_what_a_click_does_while_shift_is_down_and_goes_back_after", async () => {
      await hoverWindow();
      act(() => {
        fireEvent.keyDown(window, { key: "Shift", shiftKey: true });
      });
      expect(screen.getByTestId("hint").textContent).toContain("Click to record just this window");
      act(() => {
        fireEvent.keyUp(window, { key: "Shift", shiftKey: false });
      });
      expect(screen.getByTestId("hint").textContent).not.toContain("Click to record just this window");
      expect(screen.getByTestId("hint").textContent).toContain("just this window, nothing on top");
    });

    it("a_lone_alt_or_shift_stays_with_the_page", async () => {
      await hoverWindow();
      for (const key of ["Alt", "Shift"]) {
        const down = new KeyboardEvent("keydown", { key, cancelable: true });
        const up = new KeyboardEvent("keyup", { key, cancelable: true });
        act(() => {
          window.dispatchEvent(down);
          window.dispatchEvent(up);
        });
        // Not handed on to the window: Windows went into menu mode after a lone Alt.
        expect(down.defaultPrevented).toBe(true);
        expect(up.defaultPrevented).toBe(true);
      }
      expect(screen.getByTestId("hint").textContent).toContain("just this window, nothing on top");
    });

    it("a_video_drag_too_small_to_record_is_a_click", async () => {
      const win = { id: 42, title: "Acme Projects", frame: { x: 90, y: 40, w: 420, h: 320 } };
      vi.mocked(invoke).mockImplementation(async (cmd: string) =>
        cmd === "picker_hover" ? { x: 100, y: 50, w: 400, h: 300, window: win } : null,
      );
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await showVideo(1, "video");
      const el = screen.getByTestId("picker");
      fireEvent.mouseMove(el, { clientX: 200, clientY: 100 });
      await act(async () => {
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        await Promise.resolve();
      });
      // 31 × 4: a slip of the hand, not an area anyone means to record. ⇧ still means the window.
      fireEvent.mouseDown(el, { clientX: 200, clientY: 100, button: 0 });
      fireEvent.mouseMove(el, { clientX: 231, clientY: 104 });
      fireEvent.mouseUp(el, { clientX: 231, clientY: 104, button: 0, shiftKey: true });
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toEqual([
        ["recording_ready", { source: { window: { id: 42, title: "Acme Projects" } }, frame: win.frame, skipEditor: false }],
      ]);
    });

    it("video_whole_screen_is_a_display_source", async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await showVideo(1, "video");
      // No mouse move here yet: Rust is asked whether the mouse is elsewhere, and says no.
      await act(async () => {
        fireEvent.keyDown(window, { key: "f" });
        await Promise.resolve();
      });
      expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_key_elsewhere", { display: 1, key: "f", alt: false });
      expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready")).toEqual([
        ["recording_ready", { source: { display: { id: 1 } }, frame: undefined, skipEditor: false }],
      ]);
    });
  });

  describe("skipping the editor with ⌘ on the Mac", () => {
    const drag = (el: HTMLElement, up: object) => {
      fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
      fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
      fireEvent.mouseUp(el, { clientX: 110, clientY: 70, button: 0, ...up });
    };
    const recordingReady = () => vi.mocked(invoke).mock.calls.filter(([c]) => c === "recording_ready");

    it("sends_skipEditor_when_cmd_is_down_at_release", async () => {
      const el = await renderPicker();
      drag(el, { metaKey: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "drag", skipEditor: true }) }],
      ]);
    });

    it("opens_the_editor_when_cmd_is_released_before_the_mouse", async () => {
      const el = await renderPicker();
      fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
      await key("Meta", { metaKey: true });
      await act(async () => {
        fireEvent.keyUp(window, { key: "Meta", metaKey: false });
      });
      fireEvent.mouseUp(el, { clientX: 110, clientY: 70, button: 0, metaKey: false });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: expect.objectContaining({ skipEditor: false }) }],
      ]);
    });

    it("enter_with_cmd_skips_the_editor", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      await key("Enter", { metaKey: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40, skipEditor: true } }],
      ]);
    });

    it("passes_skipEditor_to_recording_ready_in_video_mode", async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: "frozen://1?s=1", style: "glow", mode: "video", video: true,
      });
      drag(screen.getByTestId("picker"), { metaKey: true });
      expect(finishCalls()).toHaveLength(0);
      expect(recordingReady()).toEqual([
        ["recording_ready", expect.objectContaining({ skipEditor: true })],
      ]);
    });

    it("shows_the_held_hint_while_cmd_is_down", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      const hint = () => screen.getByTestId("hint").textContent ?? "";
      expect(hint()).toContain("skip the editor");
      expect(hint()).not.toContain("Release to");
      await key("Meta", { metaKey: true });
      expect(hint()).toContain("Release to copy, no editor");
      expect(hint()).not.toContain("skip the editor");
      await act(async () => {
        fireEvent.keyUp(window, { key: "Meta", metaKey: false });
      });
      expect(hint()).toContain("skip the editor");
    });

    it("a_blur_resets_the_held_hint", async () => {
      // The window lost the keyboard with ⌘ down: its key-up never comes.
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      const hint = () => screen.getByTestId("hint").textContent ?? "";
      await key("Meta", { metaKey: true });
      expect(hint()).toContain("Release to copy, no editor");
      await act(async () => {
        fireEvent.blur(window);
      });
      expect(hint()).toContain("skip the editor");
      expect(hint()).not.toContain("Release to");
    });

    it("video_mode_says_release_to_record_with_cmd_down", async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: "frozen://1?s=1", style: "glow", mode: "video", video: true,
      });
      fireEvent.mouseMove(screen.getByTestId("picker"), { clientX: 30, clientY: 40 });
      await key("Meta", { metaKey: true });
      expect(screen.getByTestId("hint").textContent).toContain("Release to record, no editor after");
    });

    it("a_key_forwarded_from_another_overlay_keeps_cmd", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      // This overlay never saw the key press: ⌘ comes in the event.
      await send("picker:key", { key: "Enter", alt: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: { kind: "enter", x: 30, y: 40, skipEditor: true } }],
      ]);
    });

    it("alt_is_sent_with_a_key_handed_to_another_overlay", async () => {
      vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_key_elsewhere" ? true : null));
      await renderPicker();
      await key("Enter", { metaKey: true });
      expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_key_elsewhere", { display: 1, key: "Enter", alt: true });
    });

    it("a_forwarded_key_in_video_mode_passes_skipEditor_to_recording_ready", async () => {
      render(<Picker display={1} />);
      await act(async () => {
        await Promise.resolve();
      });
      await send("picker:show", {
        display: 1, session: 1, frame: FRAME, image: "frozen://1?s=1", style: "glow", mode: "video", video: true,
      });
      await send("picker:key", { key: "f", alt: true });
      expect(recordingReady()).toEqual([
        ["recording_ready", { source: { display: { id: 1 } }, frame: undefined, skipEditor: true }],
      ]);
    });

    it("the_hint_follows_cmd_from_mouse_moves", async () => {
      // ⌘ pressed while another overlay had the keyboard: only the mouse move tells this one.
      const el = await renderPicker();
      const hint = () => screen.getByTestId("hint").textContent ?? "";
      await act(async () => {
        fireEvent.mouseMove(el, { clientX: 30, clientY: 40, metaKey: true });
      });
      expect(hint()).toContain("Release to copy, no editor");
      await act(async () => {
        fireEvent.mouseMove(el, { clientX: 31, clientY: 40, metaKey: false });
      });
      expect(hint()).toContain("skip the editor");
    });

    it("the_hint_names_cmd", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      expect(screen.getByTestId("hint").textContent).toContain("⌘: skip the editor");
    });

    it("option_no_longer_skips_the_editor", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      await key("Alt", { altKey: true });
      expect(screen.getByTestId("hint").textContent).toContain("skip the editor");
      drag(el, { altKey: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "drag", skipEditor: false }) }],
      ]);
    });
  });

  describe("skipping the editor with Alt on Windows", () => {
    // Alt is where ⌘ is on the Mac: the screenshot shortcut is Alt+Shift+2 there.
    beforeEach(() => {
      vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
      );
    });
    afterEach(() => vi.restoreAllMocks());

    const drag = (el: HTMLElement, up: object) => {
      fireEvent.mouseDown(el, { clientX: 10, clientY: 20, button: 0 });
      fireEvent.mouseMove(el, { clientX: 110, clientY: 70 });
      fireEvent.mouseUp(el, { clientX: 110, clientY: 70, button: 0, ...up });
    };

    it("alt_at_release_skips_the_editor", async () => {
      const el = await renderPicker();
      drag(el, { altKey: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "drag", skipEditor: true }) }],
      ]);
    });

    it("the_windows_key_does_not_skip_the_editor", async () => {
      const el = await renderPicker();
      drag(el, { metaKey: true });
      expect(finishCalls()).toEqual([
        ["picker_finish", { display: 1, gesture: expect.objectContaining({ kind: "drag", skipEditor: false }) }],
      ]);
    });

    it("the_hint_names_alt_and_follows_it", async () => {
      const el = await renderPicker();
      fireEvent.mouseMove(el, { clientX: 30, clientY: 40 });
      const hint = () => screen.getByTestId("hint").textContent ?? "";
      expect(hint()).toContain("Alt: skip the editor");
      await key("Alt", { altKey: true });
      expect(hint()).toContain("Release to copy, no editor");
    });

    it("enter_with_alt_is_sent_on", async () => {
      vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "picker_key_elsewhere" ? true : null));
      await renderPicker();
      await key("Enter", { altKey: true });
      expect(vi.mocked(invoke)).toHaveBeenCalledWith("picker_key_elsewhere", { display: 1, key: "Enter", alt: true });
    });
  });
});
