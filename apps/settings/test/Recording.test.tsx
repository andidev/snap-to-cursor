import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Ready from "../src/recording/Ready";
import RecPill from "../src/recording/RecPill";
import Outline from "../src/recording/Outline";

type Handler = (e: { payload: unknown }) => void;
let handlers: Record<string, Handler[]> = {};
let current: object | null = null;

const state = (over: object = {}) => ({
  phase: "ready",
  elapsed_ms: 0,
  disk_warning: false,
  mic: false,
  mic_wanted: false,
  mic_permission: "allowed",
  computer_audio: false,
  show_clicks: true,
  clicks: true,
  video_label: "MP4",
  start: "now",
  countdown_s: 3,
  source: { area: { display: 1, rect: { x: 340, y: 196, w: 560, h: 420 } } },
  frame: { x: 340, y: 196, w: 560, h: 420 },
  overlay: { x: 100, y: 100, w: 1280, h: 800 },
  ...over,
});

beforeEach(() => {
  handlers = {};
  current = state();
  vi.mocked(listen).mockImplementation(async (event: string, h: unknown) => {
    (handlers[event] ??= []).push(h as Handler);
    return () => {};
  });
  vi.mocked(invoke).mockImplementation(async (cmd: string) => (cmd === "recording_state" ? current : null));
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

async function mount(ui: React.ReactElement) {
  render(ui);
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

async function push(payload: object) {
  await act(async () => {
    for (const h of handlers["recording://state"] ?? []) h({ payload });
  });
}

const calls = (cmd: string) => vi.mocked(invoke).mock.calls.filter(([c]) => c === cmd);

describe("ready control", () => {
  it("a_window_pick_has_the_corners_and_the_whole_screen_none", async () => {
    await mount(<Ready />);
    expect(screen.getAllByTestId("handle")).toHaveLength(4);
    await push(state({ source: { window: { id: 7, title: "Acme Projects" } }, display: 1 }));
    expect(screen.getAllByTestId("handle")).toHaveLength(4);
    expect(screen.getByText(/Acme Projects/)).toBeTruthy();
    await push(state({ source: { display: { id: 1 } } }));
    expect(screen.queryAllByTestId("handle")).toHaveLength(0);
  });

  it("a_resized_area_becomes_the_recorded_area", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    // The south-east corner: the frame ends at (800, 516) in this window's points.
    fireEvent.mouseDown(screen.getAllByTestId("handle")[3]);
    fireEvent.mouseMove(window, { clientX: 900, clientY: 600 });
    fireEvent.mouseUp(window);
    expect(calls("recording_ready")).toEqual([
      ["recording_ready", { source: { area: { display: 1, rect: { x: 340, y: 196, w: 660, h: 504 } } } }],
    ]);
    expect(screen.getByTestId("ready-frame").style.width).toBe("660px");
  });

  it("the_next_pick_shows_its_own_frame_not_the_last_resize", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    fireEvent.mouseDown(screen.getAllByTestId("handle")[3]);
    fireEvent.mouseMove(window, { clientX: 900, clientY: 600 });
    fireEvent.mouseUp(window);
    // The key starts the take: Rust passes through Ready too fast for the page to see it.
    await push(state({ phase: "recording" }));
    await push(state({ phase: "idle", source: null, frame: null }));
    await push(
      state({
        phase: "countdown",
        start: "key",
        source: { window: { id: 7, title: "Acme" } },
        frame: { x: 100, y: 130, w: 1280, h: 770 },
        display: 1,
      }),
    );
    const frame = screen.getByTestId("ready-frame");
    expect([frame.style.left, frame.style.top, frame.style.width, frame.style.height]).toEqual([
      "0px",
      "30px",
      "1280px",
      "770px",
    ]);
  });

  it("the_countdown_sits_in_the_area_or_next_to_a_small_one", async () => {
    const box = () => {
      const c = screen.getByTestId("countdown");
      return [c.dataset.inside, c.style.left, c.style.top];
    };
    await mount(<Ready />);
    // 560 × 420 at (240, 96) in the window: in its middle.
    await push(state({ phase: "countdown" }));
    expect(box()).toEqual(["true", `${240 + 280 - 130}px`, `${96 + 210 - 100}px`]);
    // 100 × 60 at (500, 400): above it, centred on it.
    await push(state({ phase: "countdown", frame: { x: 600, y: 500, w: 100, h: 60 } }));
    expect(box()).toEqual(["false", `${550 - 130}px`, `${400 - 14 - 200}px`]);
    // At the top of the display: below it.
    await push(state({ phase: "countdown", frame: { x: 600, y: 110, w: 100, h: 60 } }));
    expect(box()).toEqual(["false", `${550 - 130}px`, `${10 + 60 + 14}px`]);
    // As tall as the display and narrow: to its right.
    await push(state({ phase: "countdown", frame: { x: 600, y: 100, w: 100, h: 800 } }));
    expect(box()).toEqual(["false", `${500 + 100 + 14}px`, `${400 - 100}px`]);
  });

  it("before_a_key_start_it_says_what_the_take_will_hear", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", mic: true, mic_wanted: true, computer_audio: false }));
    // The picker's toggles, lit when on and dimmed when off, without its keys.
    expect(screen.getByTestId("ready-sound").textContent).toBe("MicComputer audioShow clicks");
    // The mic's icon shows the live level, as in the picker (Rust meters it before the take).
    expect(screen.getByRole("button", { name: "Mic" }).querySelector('[data-testid="mic-level"]')).not.toBeNull();
    expect(screen.getByRole("button", { name: "Computer audio" }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: "Computer audio" }).className).toMatch(/text-hud-dim/);
    // A click changes them (keys can't: any key starts the take).
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Computer audio" }));
    });
    expect(vi.mocked(invoke).mock.calls.some(([c]) => c === "recording_toggle_computer_audio")).toBe(true);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Mic" }));
    });
    expect(vi.mocked(invoke).mock.calls.some(([c]) => c === "recording_toggle_mic")).toBe(true);
    expect(vi.mocked(invoke).mock.calls.some(([c]) => c === "recording_record")).toBe(false);
  });

  it("before_a_take_the_sound_toggles_sit_where_the_pickers_were", async () => {
    await mount(<Ready />);
    // Screen center, bottom: the picker's options row.
    await push(state({ phase: "countdown", start: "key", mic: true, computer_audio: true }));
    const stack = () => screen.getByTestId("ready-sound");
    expect(stack().style.left).toBe("640px");
    expect(stack().style.bottom).toBe("44px");
    // The key's hint stays under the key, in the area.
    expect(screen.getByTestId("countdown").textContent).toContain("Any key starts");
    expect(stack().textContent).not.toContain("Any key");
    // With a Dock: the toggles 6 pt above where it starts (a full-height window's bottom edge).
    await push(state({ phase: "countdown", start: "key", dock: 70, mic: true, computer_audio: true }));
    expect(stack().style.bottom).toBe("76px");
  });

  it("the_wait_shows_the_size_and_that_corners_resize", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    expect(screen.getByTestId("ready-label").textContent).toBe("560 × 420 · drag to move, a corner to resize");
    // A small area has the countdown above it: the label goes under it.
    await push(state({ phase: "countdown", start: "key", frame: { x: 600, y: 500, w: 100, h: 60 } }));
    expect(screen.getByTestId("ready-label").style.top).toBe(`${400 + 60 + 14}px`);
    // A window says a corner makes it an area; the whole screen has no label while it waits.
    await push(state({ phase: "countdown", start: "key", source: { window: { id: 7, title: "Acme" } }, display: 1 }));
    expect(screen.getByTestId("ready-label").textContent).toBe("Acme · follows the window · drag it or a corner for an area");
    await push(state({ phase: "countdown", start: "key", source: { display: { id: 1 } } }));
    expect(screen.queryByTestId("ready-label")).toBeNull();
  });

  it("a_timed_countdown_waits_while_a_corner_is_held_and_starts_again_on_release", async () => {
    vi.useFakeTimers();
    try {
      await mount(<Ready />);
      await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
      await act(async () => {
        vi.advanceTimersByTime(2000);
      });
      expect(screen.getByTestId("count").textContent).toBe("1");
      fireEvent.mouseDown(screen.getAllByTestId("handle")[3]);
      fireEvent.mouseMove(window, { clientX: 900, clientY: 600 });
      await act(async () => {
        vi.advanceTimersByTime(5000);
      });
      expect(calls("recording_record")).toHaveLength(0);
      fireEvent.mouseUp(window);
      expect(screen.getByTestId("count").textContent).toBe("3");
      await act(async () => {
        vi.advanceTimersByTime(2500);
      });
      expect(calls("recording_record")).toHaveLength(0);
      await act(async () => {
        vi.advanceTimersByTime(1000);
      });
      expect(calls("recording_record")).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_key_right_after_a_resize_records_once_rust_has_the_new_area", async () => {
    let settle = () => {};
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_ready") await new Promise<void>((r) => (settle = r));
      return null;
    });
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    fireEvent.mouseDown(screen.getAllByTestId("handle")[3]);
    fireEvent.mouseMove(window, { clientX: 900, clientY: 600 });
    // A key while the corner is held does nothing: the area isn't settled.
    fireEvent.keyDown(window, { key: "a" });
    fireEvent.mouseUp(window);
    fireEvent.keyDown(window, { key: "b" });
    await act(async () => {
      await Promise.resolve();
    });
    expect(calls("recording_record")).toHaveLength(0);
    await act(async () => {
      settle();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(calls("recording_record")).toHaveLength(1);
  });

  it("the_area_moves_when_held_inside_and_stays_on_the_display", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    // 560 × 420 at (240, 96) in a 1280 × 800 window.
    fireEvent.mouseDown(screen.getByTestId("move"), { clientX: 400, clientY: 300, button: 0 });
    fireEvent.mouseMove(window, { clientX: 450, clientY: 280 });
    expect(screen.getByTestId("ready-frame").style.left).toBe("290px");
    // Past the display's right edge: it stops there.
    fireEvent.mouseMove(window, { clientX: 1400, clientY: 280 });
    fireEvent.mouseUp(window);
    expect(calls("recording_ready")).toEqual([
      ["recording_ready", { source: { area: { display: 1, rect: { x: 100 + 1280 - 560, y: 176, w: 560, h: 420 } } } }],
    ]);
  });

  it("the_countdown_button_moves_the_area_when_dragged_and_starts_when_clicked", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key" }));
    const button = screen.getByRole("button", { name: "Start recording" });
    fireEvent.mouseDown(button, { clientX: 520, clientY: 306, button: 0 });
    fireEvent.mouseMove(window, { clientX: 540, clientY: 306 });
    fireEvent.mouseUp(window);
    fireEvent.click(button);
    expect(calls("recording_ready")).toHaveLength(1);
    expect(calls("recording_record")).toHaveLength(0);
    fireEvent.mouseDown(button, { clientX: 540, clientY: 306, button: 0 });
    fireEvent.mouseUp(window);
    fireEvent.click(button);
    // It waits for Rust to have the moved area.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(calls("recording_record")).toHaveLength(1);
  });

  it("a_press_inside_without_a_move_changes_nothing", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", source: { window: { id: 7, title: "Acme" } }, display: 1 }));
    fireEvent.mouseDown(screen.getByTestId("move"), { clientX: 400, clientY: 300, button: 0 });
    fireEvent.mouseUp(window);
    fireEvent.mouseDown(screen.getAllByTestId("handle")[0]);
    fireEvent.mouseUp(window);
    expect(calls("recording_ready")).toHaveLength(0);
    expect(screen.getByTestId("ready-frame").style.borderRadius).toBe("12px");
  });

  it("a_moved_window_becomes_that_area", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", source: { window: { id: 7, title: "Acme" } }, display: 2 }));
    fireEvent.mouseDown(screen.getByTestId("move"), { clientX: 400, clientY: 300, button: 0 });
    fireEvent.mouseMove(window, { clientX: 350, clientY: 310 });
    fireEvent.mouseUp(window);
    expect(calls("recording_ready")).toEqual([
      ["recording_ready", { source: { area: { display: 2, rect: { x: 290, y: 206, w: 560, h: 420 } } } }],
    ]);
  });

  it("a_resized_window_becomes_that_area_on_its_display", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", source: { window: { id: 7, title: "Acme" } }, display: 2 }));
    expect(screen.getByTestId("ready-frame").style.borderRadius).toBe("12px");
    // The north-west corner moves in; the south-east one stays.
    fireEvent.mouseDown(screen.getAllByTestId("handle")[0]);
    fireEvent.mouseMove(window, { clientX: 300, clientY: 150 });
    expect(screen.getByTestId("ready-frame").style.borderRadius).toBe("0px");
    fireEvent.mouseUp(window);
    expect(calls("recording_ready")).toEqual([
      ["recording_ready", { source: { area: { display: 2, rect: { x: 400, y: 250, w: 500, h: 366 } } } }],
    ]);
  });

  it("draws_the_frame_at_frame_minus_overlay", async () => {
    await mount(<Ready />);
    const frame = screen.getByTestId("ready-frame");
    expect(frame.style.left).toBe("240px");
    expect(frame.style.top).toBe("96px");
    expect(frame.style.width).toBe("560px");
  });

  it("computer_audio_toggle_shows_off_and_flips", async () => {
    // The owner's bug: computer audio was off and only Settings said so, so a call recorded
    // only their own voice. The ready control now shows it next to Mic, and turns it on.
    let on = false;
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_toggle_computer_audio") return (on = !on);
      return null;
    });
    await mount(<Ready />);
    const btn = () => screen.getByRole("button", { name: /Computer audio/ });
    expect(btn().getAttribute("aria-pressed")).toBe("false");
    expect(btn().className).toMatch(/text-hud-dim/);
    await act(async () => {
      fireEvent.click(btn());
      await Promise.resolve();
    });
    expect(btn().getAttribute("aria-pressed")).toBe("true");
    expect(btn().className).not.toMatch(/text-hud-dim/);
    expect(calls("recording_toggle_computer_audio")).toHaveLength(1);
  });

  it("enter_records_and_esc_cancels", async () => {
    await mount(<Ready />);
    fireEvent.keyDown(window, { key: "Enter" });
    expect(calls("recording_record")).toHaveLength(1);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(calls("recording_discard")).toHaveLength(1);
  });

  it("the_countdown_takes_keys_as_the_key_start_does", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
    expect(screen.getByTestId("count").textContent).toBe("3");
    expect(screen.getByText("Any key starts · Esc cancels")).toBeTruthy();
    // A modifier alone waits on; any other key starts at once, without waiting for the end.
    fireEvent.keyDown(window, { key: "Shift" });
    expect(calls("recording_record")).toHaveLength(0);
    fireEvent.keyDown(window, { key: "a" });
    expect(calls("recording_record")).toHaveLength(1);
    expect(calls("recording_cancel_countdown")).toHaveLength(0);
    // Esc cancels.
    await push(state({ phase: "idle" }));
    await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(calls("recording_cancel_countdown")).toHaveLength(1);
  });

  it("waiting_for_a_key_starts_on_any_key_and_esc_cancels", async () => {
    vi.useFakeTimers();
    try {
      await mount(<Ready />);
      await push(state({ phase: "countdown", start: "key", countdown_s: 3 }));
      // A keyboard in the circle, not a number.
      const circle = screen.getByTestId("count");
      expect(circle.textContent).toBe("");
      expect(circle.querySelector("svg")).not.toBeNull();
      expect(screen.getByText("Any key starts · Esc cancels")).toBeTruthy();
      // No timer: nothing starts on its own.
      await act(async () => {
        vi.advanceTimersByTime(4000);
      });
      expect(calls("recording_record")).toHaveLength(0);
      // A modifier alone, or a repeat, does nothing.
      for (const key of ["Shift", "Meta", "Alt", "Control", "AltGraph"]) fireEvent.keyDown(window, { key });
      fireEvent.keyDown(window, { key: "a", repeat: true });
      expect(calls("recording_record")).toHaveLength(0);
      expect(calls("recording_cancel_countdown")).toHaveLength(0);
      // A click on the circle starts.
      fireEvent.click(screen.getByRole("button", { name: "Start recording" }));
      expect(calls("recording_record")).toHaveLength(1);
      // Another key or click while that start is under way asks no second time.
      fireEvent.keyDown(window, { key: "a" });
      fireEvent.keyDown(window, { key: "b" });
      expect(calls("recording_record")).toHaveLength(1);
      // Esc cancels.
      fireEvent.keyDown(window, { key: "Escape" });
      expect(calls("recording_cancel_countdown")).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("any_key_starts_the_wait_and_a_failed_start_can_be_tried_again", async () => {
    let fail = true;
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_record" && fail) throw "busy";
      return null;
    });
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", countdown_s: 3 }));
    await act(async () => {
      fireEvent.keyDown(window, { key: "a" });
      await Promise.resolve();
    });
    fail = false;
    fireEvent.keyDown(window, { key: "a" });
    expect(calls("recording_record")).toHaveLength(2);
  });

  it("an_open_wait_keeps_how_it_began_when_settings_change", async () => {
    vi.useFakeTimers();
    try {
      await mount(<Ready />);
      await push(state({ phase: "countdown", start: "key", countdown_s: 3 }));
      // Settings switched to the countdown meanwhile: this wait still waits for the key.
      await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
      expect(screen.getByText("Any key starts · Esc cancels")).toBeTruthy();
      await act(async () => {
        vi.advanceTimersByTime(4000);
      });
      expect(calls("recording_record")).toHaveLength(0);
      // And a running countdown stays one when Settings switches to the key.
      await push(state({ phase: "idle" }));
      await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
      await push(state({ phase: "countdown", start: "key", countdown_s: 3 }));
      expect(screen.getByTestId("count").textContent).toBe("3");
      await act(async () => {
        vi.advanceTimersByTime(3500);
      });
      expect(calls("recording_record")).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("the_wait_says_when_the_keys_went_to_another_app", async () => {
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", countdown_s: 3 }));
    await act(async () => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(screen.getByText("Keys go to another app · click here")).toBeTruthy();
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(screen.getByText("Any key starts · Esc cancels")).toBeTruthy();
  });

  it("a_denied_mic_shows_at_once", async () => {
    current = state({ mic: false, mic_wanted: true, mic_permission: "denied" });
    await mount(<Ready />);
    expect(screen.getByText(/Microphone is off for SnapToCursor/)).toBeTruthy();
    // The mic that is on but not denied: no popover.
    await push(state({ mic: true, mic_wanted: true, mic_permission: "allowed" }));
    expect(screen.queryByText(/Microphone is off for SnapToCursor/)).toBeNull();
  });

  it("a_mic_that_is_not_connected_shows_as_not_recorded", async () => {
    current = state({ mic: false, mic_wanted: true, mic_missing: true });
    await mount(<Ready />);
    const b = screen.getByTitle("Mic isn't connected · recording starts without it");
    expect(b.className).toContain("!text-hud-warn");
    expect(screen.queryByText(/Microphone is off for SnapToCursor/)).toBeNull();
    // Connected again, or the mic off: the plain titles.
    await push(state({ mic: true, mic_wanted: true, mic_missing: false }));
    expect(screen.getByTitle("Microphone on (click for off)").className).not.toContain("!text-hud-warn");
    await push(state({ mic: false, mic_wanted: false, mic_missing: false }));
    expect(screen.getByTitle("Microphone off (click to turn on)")).toBeTruthy();
  });

  it("a_missing_mic_shows_a_box_up_front_that_not_now_hides_until_it_goes_missing_again", async () => {
    current = state({ mic: false, mic_wanted: true, mic_missing: true });
    await mount(<Ready />);
    expect(screen.getByText(/Your mic isn't connected\./)).toBeTruthy();
    expect(screen.getByText(/The recording still works without it\./)).toBeTruthy();
    expect(screen.queryByText(/Microphone is off for SnapToCursor/)).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Not now" }));
    });
    expect(screen.queryByText(/Your mic isn't connected\./)).toBeNull();
    // Connected, then gone again: the box shows again.
    await push(state({ mic: true, mic_wanted: true, mic_missing: false }));
    await push(state({ mic: false, mic_wanted: true, mic_missing: true }));
    expect(screen.getByText(/Your mic isn't connected\./)).toBeTruthy();
    // The mic off: no box.
    await push(state({ mic: false, mic_wanted: false, mic_missing: true }));
    expect(screen.queryByText(/Your mic isn't connected\./)).toBeNull();
  });

  it("a_denied_mic_wins_over_a_missing_one", async () => {
    current = state({ mic: false, mic_wanted: true, mic_permission: "denied", mic_missing: true });
    await mount(<Ready />);
    expect(screen.getByText(/Microphone is off for SnapToCursor/)).toBeTruthy();
    expect(screen.queryByText(/Your mic isn't connected\./)).toBeNull();
  });

  it("the_mic_boxes_show_while_waiting_for_the_start_key_but_not_in_a_timed_countdown", async () => {
    const missing = { mic: false, mic_wanted: true, mic_missing: true };
    await mount(<Ready />);
    await push(state({ phase: "countdown", start: "key", ...missing }));
    expect(screen.getByText(/Your mic isn't connected\./)).toBeTruthy();
    await push(state({ phase: "countdown", start: "key", ...missing, mic_permission: "denied" }));
    expect(screen.getByText(/Microphone is off for SnapToCursor/)).toBeTruthy();
    expect(screen.queryByText(/Your mic isn't connected\./)).toBeNull();
    await push(state({ phase: "ready" }));
    await push(state({ phase: "countdown", start: "countdown", ...missing }));
    expect(screen.queryByText(/Your mic isn't connected\./)).toBeNull();
    await push(state({ phase: "ready" }));
    await push(state({ phase: "countdown", start: "countdown", ...missing, mic_permission: "denied" }));
    expect(screen.queryByText(/Microphone is off for SnapToCursor/)).toBeNull();
  });

  it("the_mic_box_stays_inside_the_window_when_the_bar_is_near_the_bottom", async () => {
    const low = { mic: false, mic_wanted: true, mic_missing: true, frame: { x: 340, y: 200, w: 560, h: 600 }, dock: 70 };
    await mount(<Ready />);
    for (const over of [{ phase: "ready" }, { phase: "countdown", start: "key" }]) {
      await push(state({ phase: "ready" }));
      await push(state({ ...low, ...over }));
      const top = parseFloat(screen.getByTestId("mic-box").style.top);
      // The box (about 100 tall) ends above the Dock's edge and the window's.
      expect(top + 100).toBeLessThanOrEqual(800 - 70);
      expect(top).toBeGreaterThanOrEqual(8);
    }
  });

  it("no_show_clicks_when_the_recorder_cannot_see_clicks", async () => {
    current = state({ clicks: false });
    await mount(<Ready />);
    expect(screen.queryByRole("button", { name: /Show clicks/ })).toBeNull();
    expect(screen.getByRole("button", { name: /Record/ })).toBeTruthy();
  });

  it("a_record_that_fails_says_why", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_record") throw "the window isn't available any more";
      return null;
    });
    await mount(<Ready />);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Record/ }));
      await Promise.resolve();
    });
    expect(screen.getByRole("alert").textContent).toMatch(/the window isn't available any more/);
  });

  it("enter_on_a_focused_button_and_auto_repeat_do_nothing_more", async () => {
    await mount(<Ready />);
    const btn = screen.getByRole("button", { name: /Show clicks/ });
    btn.focus();
    fireEvent.keyDown(btn, { key: "Enter" });
    fireEvent.keyDown(btn, { key: " " });
    expect(calls("recording_record")).toHaveLength(0);
    // A held Enter repeats: one record only.
    fireEvent.keyDown(window, { key: "Enter" });
    fireEvent.keyDown(window, { key: "Enter", repeat: true });
    expect(calls("recording_record")).toHaveLength(1);
    // Auto-repeat never cancels the countdown it started.
    await push(state({ phase: "countdown", start: "countdown", countdown_s: 3 }));
    fireEvent.keyDown(window, { key: "Enter", repeat: true });
    expect(calls("recording_cancel_countdown")).toHaveLength(0);
  });

  it("clicks_toggle_calls_the_command", async () => {
    await mount(<Ready />);
    fireEvent.click(screen.getByRole("button", { name: /Show clicks/ }));
    expect(calls("recording_toggle_clicks")).toHaveLength(1);
  });

  it("show_clicks_off_looks_off_even_under_the_mouse", async () => {
    // The owner's bug: On was the hover colour, so under the mouse a click changed nothing
    // visible. Lit has its own, lighter hover, and off is dimmed.
    let on = true;
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_toggle_clicks") return (on = !on);
      return null;
    });
    await mount(<Ready />);
    const btn = () => screen.getByRole("button", { name: /Show clicks/ });
    expect(btn().getAttribute("aria-pressed")).toBe("true");
    expect(btn().className).toContain("hover:!bg-hud-lit-hover");
    expect(btn().className).not.toMatch(/text-hud-dim/);
    await act(async () => {
      fireEvent.click(btn());
      await Promise.resolve();
    });
    expect(btn().getAttribute("aria-pressed")).toBe("false");
    expect(btn().className).not.toContain("bg-hud-lit");
    expect(btn().className).toMatch(/text-hud-dim/);
  });
  it("ready_control_stays_above_the_dock", async () => {
    // The hands-on test: for a whole screen the control sat on the Dock's icons.
    const bar = () => screen.getByRole("button", { name: /Record/ }).parentElement as HTMLElement;
    const whole = { frame: { x: 100, y: 100, w: 1280, h: 800 }, source: { display: { id: 1 } } };
    current = state(whole);
    await mount(<Ready />);
    // No Dock: at the display's bottom, inside it.
    expect(bar().style.top).toBe("750px");
    await push(state({ ...whole, dock: 70 }));
    expect(bar().style.top).toBe(`${800 - 70 - 50}px`);
    // An area with room below it and above the Dock: under it, as before.
    await push(state({ dock: 70 }));
    expect(bar().style.top).toBe(`${96 + 420 + 14}px`);
  });

  it("show_clicks_follows_every_new_state_from_rust", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "recording_state") return current;
      if (cmd === "recording_toggle_clicks") return false;
      return null;
    });
    await mount(<Ready />);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Show clicks/ }));
      await Promise.resolve();
    });
    expect(screen.getByRole("button", { name: /Show clicks/ }).getAttribute("aria-pressed")).toBe("false");
    // Settings turned it back on: Rust's next state wins, even with the same value as before.
    await push(state({ show_clicks: true }));
    expect(screen.getByRole("button", { name: /Show clicks/ }).getAttribute("aria-pressed")).toBe("true");
  });

  it("no_control_button_has_two_backgrounds", async () => {
    // Two plain bg-* classes on one element: the one later in the built CSS wins, not the one
    // meant. DARK_BTN's bg-transparent came after bg-danger and bg-[#3b3f48], so Record was
    // red only on hover and Show clicks On looked like Off.
    current = state({ mic_wanted: true, mic_permission: "denied" });
    await mount(<Ready />);
    for (const b of screen.getAllByRole("button")) {
      const bgs = b.className.split(/\s+/).filter((c) => /^!?bg-/.test(c));
      expect(bgs.length, `${b.textContent}: ${bgs.join(" ")}`).toBeLessThanOrEqual(1);
    }
  });

  it("record_is_red_all_the_time", async () => {
    await mount(<Ready />);
    const rec = screen.getByRole("button", { name: /Record/ });
    const classes = rec.className.split(/\s+/);
    expect(classes).toContain("bg-danger");
    expect(classes.filter((c) => /^!?bg-/.test(c))).toEqual(["bg-danger"]);
    // Hover is a slightly darker red, and wins over the other buttons' grey hover.
    expect(classes).toContain("hover:!bg-[#c02418]");
  });
});

describe("recording pill", () => {
  it("pill_asks_inline_past_ten_seconds", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000 });
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === "recording_state" ? current : cmd === "recording_discard" ? "confirm_discard" : null,
    );
    await mount(<RecPill />);
    expect(screen.getByText("0:42")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getByText("Discard 0:42?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    expect(calls("recording_confirm")).toHaveLength(1);
  });

  it("pill_counts_each_second_itself_between_the_apps_updates", async () => {
    vi.useFakeTimers();
    try {
      current = state({ phase: "recording", elapsed_ms: 1_900 });
      await mount(<RecPill />);
      const time = () => screen.getByTestId("rec-time").textContent;
      expect(time()).toBe("0:01");
      // On the second, with no update from the app.
      await act(async () => vi.advanceTimersByTime(100));
      expect(time()).toBe("0:02");
      await act(async () => vi.advanceTimersByTime(999));
      expect(time()).toBe("0:02");
      await act(async () => vi.advanceTimersByTime(1));
      expect(time()).toBe("0:03");
      // An update a little behind (it was on its way) doesn't step the time back.
      await push(state({ phase: "recording", elapsed_ms: 2_950 }));
      expect(time()).toBe("0:03");
      // Paused, it stands still.
      await push(state({ phase: "paused", elapsed_ms: 3_100 }));
      await act(async () => vi.advanceTimersByTime(5_000));
      expect(time()).toBe("0:03");
      // Restarted: back to 0.
      await push(state({ phase: "recording", elapsed_ms: 0 }));
      expect(time()).toBe("0:00");
      await act(async () => vi.advanceTimersByTime(1_000));
      expect(time()).toBe("0:01");
    } finally {
      vi.useRealTimers();
    }
  });

  it("pill_says_esc_goes_back_only_in_the_first_seconds", async () => {
    current = state({ phase: "recording", elapsed_ms: 1_200, pill_tip: "below" });
    await mount(<RecPill />);
    // In the tip's place, Esc as a key cap; not in the pill.
    const note = screen.getByTestId("esc-note");
    expect(note.getAttribute("role")).toBe("tooltip");
    expect(note.querySelector("kbd")?.textContent).toBe("Esc");
    expect(note.textContent).toBe("Esc back to picking the area");
    // A button's tip takes its place while the pointer is on it.
    fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }));
    expect(screen.queryByTestId("esc-note")).toBeNull();
    expect(screen.getByRole("tooltip").firstChild?.textContent).toBe("Pause");
    fireEvent.mouseLeave(screen.getByTestId("recpill"));
    expect(screen.getByTestId("esc-note")).toBeTruthy();
    await push(state({ phase: "recording", elapsed_ms: 3_000, pill_tip: "below" }));
    expect(screen.queryByTestId("esc-note")).toBeNull();
    // Paused in the first seconds: Esc is still held, but the note is about recording.
    await push(state({ phase: "paused", elapsed_ms: 1_000 }));
    expect(screen.queryByTestId("esc-note")).toBeNull();
  });

  it("pill_asks_before_going_back_when_a_key_asks", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000 });
    await mount(<RecPill />);
    await act(async () => {
      for (const h of handlers["recording://ask"] ?? []) h({ payload: "confirm_back" });
    });
    expect(screen.getByText("Throw away 0:42?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Go back" }));
    expect(calls("recording_confirm")).toHaveLength(1);
  });

  it("pill_buttons_show_their_keys", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000, mic: true, shortcut: "CmdOrCtrl+Shift+2" });
    await mount(<RecPill />);
    const tip = (name: string) => {
      const b = screen.getByRole("button", { name });
      return [b.getAttribute("data-tip"), b.getAttribute("data-keys")];
    };
    expect(tip("Stop")[1]).toMatch(/^(⌘⇧2|Ctrl\+Shift\+1)$/);
    expect(tip("Pause")).toEqual(["Pause", expect.stringMatching(/^(⌃⌘P|Ctrl\+Alt\+Shift\+P)$/)]);
    expect(tip("Restart")[1]).toMatch(/^(⌃⌘R|Ctrl\+Alt\+Shift\+R)$/);
    expect(tip("Discard")[1]).toMatch(/^(⌃⌘⌫|Ctrl\+Alt\+Shift\+Backspace)$/);
    expect(tip("Mute microphone")).toEqual(["Mute microphone", expect.stringMatching(/^(⌃⌘M|Ctrl\+Alt\+Shift\+M)$/)]);
  });

  it("pill_tip_is_the_name_with_its_key_cap_and_stays_across_gaps", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000, pill_tip: "below" });
    await mount(<RecPill />);
    act(() => {
      fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }));
    });
    const tip = screen.getByRole("tooltip");
    expect(tip.firstChild?.textContent).toBe("Pause");
    expect(tip.querySelector("kbd")?.textContent).toMatch(/^(⌃⌘P|Ctrl\+Alt\+Shift\+P)$/);
    // The gap or divider between buttons keeps it.
    act(() => {
      fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }).parentElement!);
    });
    expect(screen.getByRole("tooltip").firstChild?.textContent).toBe("Pause");
    act(() => {
      fireEvent.mouseLeave(screen.getByTestId("recpill"));
    });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("pill_tip_follows_the_pointer_rust_reports", async () => {
    vi.useFakeTimers();
    try {
      current = state({ phase: "recording", elapsed_ms: 42_000, pill_tip: "below" });
      await mount(<RecPill />);
      const restart = screen.getByRole("button", { name: "Restart" });
      const was = document.elementFromPoint;
      document.elementFromPoint = () => restart;
      try {
        await act(async () => {
          for (const h of handlers["recording://pill-pointer"] ?? []) h({ payload: [200, 20] });
          vi.advanceTimersByTime(500);
        });
        expect(screen.getByRole("tooltip").firstChild?.textContent).toBe("Restart");
        await act(async () => {
          for (const h of handlers["recording://pill-pointer"] ?? []) h({ payload: null });
        });
        expect(screen.queryByRole("tooltip")).toBeNull();
      } finally {
        document.elementFromPoint = was;
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("pill_draws_its_tip_in_the_room_kept_without_resizing", async () => {
    vi.useFakeTimers();
    try {
      current = state({ phase: "recording", elapsed_ms: 42_000, pill_tip: "below" });
      await mount(<RecPill />);
      // The room is there before any hover: nothing moves when a tip shows.
      const pill = screen.getByTestId("recpill");
      expect(pill.style.paddingBottom).toBe("34px");
      // At once, no wait.
      act(() => {
        fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }));
      });
      const tip = screen.getByRole("tooltip");
      expect(tip.firstChild?.textContent).toBe("Pause");
      expect(tip.className).toContain("top-[calc(100%+6px)]");
      expect(pill.style.paddingBottom).toBe("34px");
      // The next button switches at once.
      act(() => {
        fireEvent.mouseOver(screen.getByRole("button", { name: "Restart" }));
      });
      expect(screen.getByRole("tooltip").firstChild?.textContent).toBe("Restart");
      act(() => {
        fireEvent.mouseLeave(pill);
      });
      expect(screen.queryByRole("tooltip")).toBeNull();
      expect(calls("recording_pill_tip")).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("pill_tip_goes_above_when_rust_kept_the_room_there", async () => {
    vi.useFakeTimers();
    try {
      current = state({ phase: "recording", elapsed_ms: 42_000, pill_tip: "above" });
      await mount(<RecPill />);
      expect(screen.getByTestId("recpill").style.paddingTop).toBe("34px");
      fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }));
      await act(async () => {
        vi.advanceTimersByTime(500);
      });
      expect(screen.getByRole("tooltip").className).toContain("bottom-[calc(100%+6px)]");
    } finally {
      vi.useRealTimers();
    }
  });

  it("pill_drags_from_a_button_without_clicking_it", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000, pill_tip: "below" });
    await mount(<RecPill />);
    const pause = screen.getByRole("button", { name: "Pause" });
    fireEvent.mouseDown(pause, { button: 0, screenX: 100, screenY: 100 });
    // Under the slop: nothing moves yet.
    fireEvent.mouseMove(window, { screenX: 102, screenY: 101 });
    expect(calls("recording_pill_drag")).toHaveLength(0);
    fireEvent.mouseMove(window, { screenX: 160, screenY: 40 });
    fireEvent.mouseUp(window, { screenX: 170, screenY: 30 });
    fireEvent.click(pause);
    expect(calls("recording_pill_drag").map((c) => c[1])).toEqual([
      { step: "start", dx: 60, dy: -60 },
      { step: "move", dx: 60, dy: -60 },
      { step: "end", dx: 70, dy: -70 },
    ]);
    expect(calls("recording_pause")).toHaveLength(0);
    // The next press without a move is a click again.
    fireEvent.mouseDown(pause, { button: 0, screenX: 100, screenY: 100 });
    fireEvent.mouseUp(window, { screenX: 100, screenY: 100 });
    fireEvent.click(pause);
    expect(calls("recording_pause")).toHaveLength(1);
    expect(calls("recording_pill_drag")).toHaveLength(3);
  });

  it("pill_does_not_drag_on_linux_where_rust_places_it", async () => {
    current = state({ phase: "recording", elapsed_ms: 42_000, pill: { x: 10, y: 10, w: 320, h: 52 } });
    await mount(<RecPill />);
    fireEvent.mouseDown(screen.getByRole("button", { name: "Pause" }), { button: 0, screenX: 0, screenY: 0 });
    fireEvent.mouseMove(window, { screenX: 80, screenY: 80 });
    fireEvent.mouseUp(window, { screenX: 80, screenY: 80 });
    expect(calls("recording_pill_drag")).toHaveLength(0);
  });

  it("pill_asks_when_the_tray_asks", async () => {
    current = state({ phase: "recording", elapsed_ms: 12_000 });
    await mount(<RecPill />);
    await act(async () => {
      for (const h of handlers["recording://ask"] ?? []) h({ payload: "confirm_restart" });
    });
    expect(screen.getByText("Restart 0:12?")).toBeTruthy();
  });

  it("linux_pill_sits_where_rust_puts_it_and_does_not_drag", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, pill: { x: 220, y: 383, w: 320, h: 52 } });
    await mount(<RecPill />);
    const box = screen.getByTestId("recpill");
    expect(box.style.left).toBe("220px");
    expect(box.style.top).toBe("383px");
    expect(box.style.width).toBe("320px");
    expect(document.querySelector("[data-tauri-drag-region]")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(calls("recording_stop")).toHaveLength(1);
  });

  it("pill_drags_in_its_own_window", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000 });
    await mount(<RecPill />);
    // Its own window, moved by the page's drag (`recording_pill_drag`), not the OS's.
    expect(document.querySelector("[data-tauri-drag-region]")).toBeNull();
    expect(screen.getByTestId("recpill").style.left).toBe("");
  });

  it("pill_shows_disk_warning", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, disk_warning: true });
    await mount(<RecPill />);
    expect(screen.getByText(/Low disk/)).toBeTruthy();
  });

  it("pill_stops_and_pauses", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000 });
    await mount(<RecPill />);
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(calls("recording_pause")).toHaveLength(1);
    await push(state({ phase: "paused", elapsed_ms: 5000 }));
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(calls("recording_resume")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: /Stop/ }));
    expect(calls("recording_stop")).toHaveLength(1);
  });

  it("pill_mic_shows_the_live_level_and_mutes", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true });
    await mount(<RecPill />);
    const mute = screen.getByRole("button", { name: "Mute microphone" });
    expect(mute.getAttribute("aria-pressed")).toBe("false");
    // The level fills the icon from the bottom.
    await act(async () => {
      for (const h of handlers["recording://mic-level"] ?? []) h({ payload: 0.5 });
    });
    expect(Number(screen.getByTestId("mic-level").querySelector("rect")!.getAttribute("height"))).toBeCloseTo(6);
    fireEvent.click(mute);
    expect(calls("recording_toggle_mic_mute")).toHaveLength(1);
    // Muted: the crossed-out mic, no level, and a click unmutes.
    await push(state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true, mic_muted: true }));
    const unmute = screen.getByRole("button", { name: "Unmute microphone" });
    expect(unmute.getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByTestId("mic-level")).toBeNull();
    fireEvent.click(unmute);
    expect(calls("recording_toggle_mic_mute")).toHaveLength(2);
  });

  it("pill_mutes_and_unmutes_computer_audio", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true, computer_audio: true });
    await mount(<RecPill />);
    const mute = screen.getByRole("button", { name: "Mute computer audio" });
    expect(mute.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(mute);
    expect(calls("recording_toggle_computer_audio_mute")).toHaveLength(1);
    // The mic is its own: not touched.
    expect(calls("recording_toggle_mic_mute")).toHaveLength(0);
    await push(state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true, computer_audio: true, computer_audio_muted: true }));
    const unmute = screen.getByRole("button", { name: "Unmute computer audio" });
    expect(unmute.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
    fireEvent.click(unmute);
    expect(calls("recording_toggle_computer_audio_mute")).toHaveLength(2);
  });

  it("pill_mute_shows_at_once_and_goes_back_if_it_fails", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true, computer_audio: true });
    let fail: (e: unknown) => void = () => {};
    let done: (v: unknown) => void = () => {};
    vi.mocked(invoke).mockImplementation((cmd: string) =>
      cmd === "recording_state"
        ? Promise.resolve(current)
        : cmd === "recording_toggle_mic_mute"
          ? new Promise((_, no) => (fail = no))
          : cmd === "recording_toggle_computer_audio_mute"
            ? new Promise((yes) => (done = yes))
            : Promise.resolve(null),
    );
    await mount(<RecPill />);
    // The app is still switching: the icons say the new state already.
    fireEvent.click(screen.getByRole("button", { name: "Mute microphone" }));
    fireEvent.click(screen.getByRole("button", { name: "Mute computer audio" }));
    expect(screen.getByRole("button", { name: "Unmute microphone" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByTestId("mic-level")).toBeNull();
    expect(screen.getByRole("button", { name: "Unmute computer audio" })).toBeTruthy();
    // A state from before the press doesn't flip it back.
    await push(state({ phase: "recording", elapsed_ms: 5200, mic: true, mic_wanted: true, computer_audio: true }));
    expect(screen.getByRole("button", { name: "Unmute microphone" })).toBeTruthy();
    // The app refused the mic: back as it was. Computer audio went through: the app's state shows it.
    await act(async () => {
      fail("no");
      await push(state({ phase: "recording", elapsed_ms: 5300, mic: true, mic_wanted: true, computer_audio: true, computer_audio_muted: true }));
      done("muted");
    });
    expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Unmute computer audio" })).toBeTruthy();
  });

  it("pill_says_saving_at_once_when_stopped", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true });
    vi.mocked(invoke).mockImplementation((cmd: string) =>
      cmd === "recording_state" ? Promise.resolve(current) : cmd === "recording_stop" ? new Promise(() => {}) : Promise.resolve(null),
    );
    await mount(<RecPill />);
    fireEvent.click(screen.getByRole("button", { name: /Stop/ }));
    expect(screen.getByTestId("saving").textContent).toBe("Saving…");
    expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
    // A second press does nothing more.
    expect(calls("recording_stop")).toHaveLength(1);
  });

  it("pill_says_saving_when_the_app_stops_the_take", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000 });
    await mount(<RecPill />);
    const stopping = async (on: boolean) =>
      act(async () => {
        for (const h of handlers["recording://stopping"] ?? []) h({ payload: on });
      });
    // The shortcut, the tray or a lost source stopped it.
    await stopping(true);
    expect(screen.getByTestId("saving")).toBeTruthy();
    // The file is closed, but the pill hears that before it hears the take has ended: it
    // keeps saying so rather than showing the take's buttons again.
    await stopping(false);
    expect(screen.getByTestId("saving")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
    // A stop always ends the take: the phase leaves recording and the pill goes.
    await act(async () => void (await push(state({ phase: "editing", elapsed_ms: 5000 }))));
    expect(screen.queryByTestId("saving")).toBeNull();
    expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
  });

  it("pill_shows_the_take_again_if_its_stop_is_refused", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true });
    let refuse = (_: string) => {};
    vi.mocked(invoke).mockImplementation((cmd: string) =>
      cmd === "recording_state"
        ? Promise.resolve(current)
        : cmd === "recording_stop"
          ? new Promise((_, no) => (refuse = no))
          : Promise.resolve(null),
    );
    await mount(<RecPill />);
    fireEvent.click(screen.getByRole("button", { name: /Stop/ }));
    expect(screen.getByTestId("saving")).toBeTruthy();
    // The take is still recording and the stop was refused: its buttons come back.
    await act(async () => refuse("no"));
    expect(screen.queryByTestId("saving")).toBeNull();
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  });

  it("pill_shows_an_off_mic_crossed_out_and_turns_it_on", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: false, mic_wanted: false });
    await mount(<RecPill />);
    const off = screen.getByRole("button", { name: "Mic off · click to turn on" });
    expect(off.className).toContain("!text-hud-warn");
    expect(off.getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByTestId("mic-level")).toBeNull();
    fireEvent.click(off);
    expect(calls("recording_toggle_mic_mute")).toHaveLength(1);
    await push(state({ phase: "recording", elapsed_ms: 5000, mic: true }));
    expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
  });

  it("pill_shows_off_computer_audio_and_turns_it_on", async () => {
    current = state({ phase: "recording", elapsed_ms: 5000, mic: true, mic_wanted: true, computer_audio: false });
    await mount(<RecPill />);
    const off = screen.getByRole("button", { name: "Computer audio off · click to turn on" });
    expect(off.className).toContain("!text-hud-warn");
    fireEvent.click(off);
    expect(calls("recording_toggle_computer_audio_mute")).toHaveLength(1);
    expect(calls("recording_toggle_mic_mute")).toHaveLength(0);
    await push(state({ phase: "recording", elapsed_ms: 5000, mic: true, computer_audio: true }));
    expect(screen.getByRole("button", { name: "Mute computer audio" })).toBeTruthy();
  });

  it("pill_start_hint_names_what_is_off", async () => {
    const hint = async (over: object) => {
      await push(state({ phase: "recording", elapsed_ms: 9_000, pill_tip: "below" }));
      await push(state({ phase: "recording", elapsed_ms: 4_000, pill_tip: "below", ...over }));
    };
    current = state({ phase: "recording", elapsed_ms: 4_000, pill_tip: "below", mic: false, computer_audio: true });
    await mount(<RecPill />);
    const h = screen.getByTestId("start-hint");
    expect(h.getAttribute("role")).toBe("tooltip");
    expect(h.textContent).toBe("Mic off · click to turn on");
    expect(screen.queryByTestId("esc-note")).toBeNull();
    await hint({ mic: true, computer_audio: false });
    expect(screen.getByTestId("start-hint").textContent).toBe("Computer audio off · click to turn on");
    await hint({ mic: false, computer_audio: false });
    expect(screen.getByTestId("start-hint").textContent).toBe("Mic and computer audio off");
    // Turned on while the hint shows: it goes.
    await push(state({ phase: "recording", elapsed_ms: 4_500, pill_tip: "below", mic: true, computer_audio: true }));
    expect(screen.queryByTestId("start-hint")).toBeNull();
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("pill_shows_the_esc_note_then_the_start_hint_one_after_the_other", async () => {
    const at = (elapsed_ms: number, over: object = {}) =>
      push(state({ phase: "recording", elapsed_ms, pill_tip: "below", ...over }));
    // A default take (mic and computer audio off): the Esc note for its 3 s, then the hint for 4 s.
    current = state({ phase: "recording", elapsed_ms: 0, pill_tip: "below" });
    await mount(<RecPill />);
    expect(screen.getByTestId("esc-note")).toBeTruthy();
    expect(screen.queryByTestId("start-hint")).toBeNull();
    await at(2_999);
    expect(screen.getByTestId("esc-note")).toBeTruthy();
    expect(screen.queryByTestId("start-hint")).toBeNull();
    await at(3_000);
    expect(screen.queryByTestId("esc-note")).toBeNull();
    expect(screen.getByTestId("start-hint").textContent).toBe("Mic and computer audio off");
    await at(6_999);
    expect(screen.getByTestId("start-hint")).toBeTruthy();
    await at(7_000);
    expect(screen.queryByRole("tooltip")).toBeNull();
    // Both on: only the Esc note.
    await at(0, { mic: true, computer_audio: true });
    expect(screen.getByTestId("esc-note")).toBeTruthy();
    await at(3_000, { mic: true, computer_audio: true });
    expect(screen.queryByRole("tooltip")).toBeNull();
    await at(5_000, { mic: true, computer_audio: true });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("pill_start_hint_goes_on_its_own_and_yields_to_a_hover_tip", async () => {
    current = state({ phase: "recording", elapsed_ms: 4_000, pill_tip: "below", mic: false, computer_audio: true });
    await mount(<RecPill />);
    expect(screen.getByTestId("start-hint")).toBeTruthy();
    expect(screen.queryByTestId("esc-note")).toBeNull();
    fireEvent.mouseOver(screen.getByRole("button", { name: "Pause" }));
    expect(screen.queryByTestId("start-hint")).toBeNull();
    expect(screen.getByRole("tooltip").firstChild?.textContent).toBe("Pause");
    fireEvent.mouseLeave(screen.getByTestId("recpill"));
    expect(screen.getByTestId("start-hint")).toBeTruthy();
    await push(state({ phase: "recording", elapsed_ms: 7_000, pill_tip: "below", mic: false, computer_audio: true }));
    expect(screen.queryByTestId("start-hint")).toBeNull();
    await push(state({ phase: "paused", elapsed_ms: 4_000, pill_tip: "below", mic: false, computer_audio: true }));
    expect(screen.queryByTestId("start-hint")).toBeNull();
  });

  it("pill_shows_the_audio_note_in_the_tip_slot", async () => {
    const base = { phase: "recording", elapsed_ms: 4_000, pill_tip: "below", mic: false, computer_audio: true };
    current = state({ ...base, elapsed_ms: 1_200, audio_note: "mic_failed" });
    await mount(<RecPill />);
    // Over the Esc note.
    expect(screen.getByTestId("audio-note").textContent).toBe("Couldn't turn on the mic");
    expect(screen.queryByTestId("esc-note")).toBeNull();
    await push(state({ ...base, audio_note: "mic_failed" }));
    // Over the start hint.
    expect(screen.getByTestId("audio-note").textContent).toBe("Couldn't turn on the mic");
    expect(screen.getByTestId("audio-note").getAttribute("role")).toBe("tooltip");
    expect(screen.queryByTestId("start-hint")).toBeNull();
    await push(state({ ...base, audio_note: "computer_failed" }));
    expect(screen.getByTestId("audio-note").textContent).toBe("Couldn't turn on computer audio");
    await push(state({ ...base, audio_note: "mic_denied" }));
    expect(screen.getByTestId("audio-note").textContent).toBe("Mic access is off in System Settings");
    await push(state({ ...base, audio_note: null }));
    expect(screen.queryByTestId("audio-note")).toBeNull();
    expect(screen.getByTestId("start-hint")).toBeTruthy();
  });

  it("pill_names_windows_settings_for_a_denied_mic_on_a_pc", async () => {
    const ua = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
    try {
      current = state({ phase: "recording", elapsed_ms: 9_000, pill_tip: "below", mic: false, audio_note: "mic_denied" });
      await mount(<RecPill />);
      expect(screen.getByTestId("audio-note").textContent).toBe("Mic access is off in Windows Settings");
    } finally {
      ua.mockRestore();
    }
  });

});

describe("outline", () => {
  it("outline_is_dashed_red_and_grey_when_paused", async () => {
    current = state({ phase: "recording" });
    await mount(<Outline />);
    const o = screen.getByTestId("outline");
    expect(o.style.left).toBe("240px");
    expect(o.style.outlineColor).toBe("rgb(217, 45, 32)");
    await push(state({ phase: "paused" }));
    expect(screen.getByTestId("outline").style.outlineColor).toBe("rgb(138, 143, 152)");
  });
});
