import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import VideoEditor from "../src/recording/VideoEditor";
import { BAR_ROOM_PT, TITLE_PT } from "../src/screenshot/FrostedBar";

type Handler = (e: { payload: unknown }) => void;
let handlers: Record<string, Handler[]> = {};

const INIT = {
  id: "abc",
  take: "/data/captures/rec_abc/take.mov",
  duration_ms: 21_400,
  trim: { start_ms: 3_100, end_ms: 18_600 },
  reopened: false,
  mic: false,
  gif: true,
  video_url: "rec://localhost/rec_abc/take.mov",
  width: 1120,
  height: 840,
  take_bytes: 4_280_000,
  format: "mp4",
  folder_name: "Downloads",
  failed: null as string | null,
};
let init: typeof INIT = INIT;
let escAnswer = "esc_again";
let doneError: string | null = null;
let mutedError: string | null = null;

beforeEach(() => {
  handlers = {};
  init = { ...INIT };
  escAnswer = "esc_again";
  doneError = null;
  mutedError = null;
  vi.mocked(listen).mockImplementation(async (event: string, h: unknown) => {
    (handlers[event] ??= []).push(h as Handler);
    return () => {};
  });
  vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === "recording_editor_init") return init;
    if (cmd === "recording_esc") return escAnswer;
    if (cmd === "recording_set_trim") {
      const a = args as { startMs: number; endMs: number };
      return { start_ms: a.startMs, end_ms: a.endMs };
    }
    if (cmd === "recording_done" && doneError) throw doneError;
    if (cmd === "recording_set_muted") {
      if (mutedError) throw mutedError;
      return args;
    }
    return null;
  });
  // jsdom has no media playback: play and pause fire their events.
  let paused = true;
  vi.spyOn(HTMLMediaElement.prototype, "paused", "get").mockImplementation(() => paused);
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (this: HTMLMediaElement) {
    paused = false;
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  });
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(function (this: HTMLMediaElement) {
    paused = true;
    this.dispatchEvent(new Event("pause"));
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

async function mount() {
  render(<VideoEditor />);
  await settle();
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 4; i++) await Promise.resolve();
  });
}

async function key(k: string, target: Element | Window = window, opts: object = {}) {
  await act(async () => {
    fireEvent.keyDown(target, { key: k, ...opts });
  });
  await settle();
}

/** A play or pause sign is faded in (it stays in the page, faded out, when hidden). */
const shown = (id: string) => screen.getByTestId(id).getAttribute("data-shown") === "true";

const calls = (cmd: string) => vi.mocked(invoke).mock.calls.filter(([c]) => c === cmd);

describe("video editor", () => {
  it("shows the take, its kept range and the bar", async () => {
    await mount();
    const video = screen.getByTestId("video") as HTMLVideoElement;
    expect(video.getAttribute("src")).toBe(INIT.video_url);
    // Each handle's time under it, the kept length on the top edge, no total.
    expect(screen.getByTestId("start-time").textContent).toBe("0:03.1");
    expect(screen.getByTestId("end-time").textContent).toBe("0:18.6");
    expect(screen.getByTestId("kept").textContent).toBe("15.5 s");
    expect(screen.queryByText(/^of /)).toBeNull();
    expect(screen.getByRole("button", { name: "MP4" }).getAttribute("aria-pressed")).toBe("true");
    // 15.5 s kept of a 21.4 s take of 4.28 MB.
    expect(screen.getByText("≈ 3.1 MB")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Done/ })).toBeTruthy();
    // No drawing tools.
    expect(screen.queryByRole("button", { name: "Arrow" })).toBeNull();
  });

  it("the_bar_says_webm_when_the_export_is_webm", async () => {
    init = { ...INIT, video_label: "WebM" } as typeof INIT;
    await mount();
    expect(screen.getByRole("button", { name: "WebM" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByRole("button", { name: "MP4" })).toBeNull();
  });

  it("space_and_click_toggle_play", async () => {
    await mount();
    const video = screen.getByTestId("video") as HTMLVideoElement;
    // Loaded, the video stands at the kept range's start.
    await act(async () => {
      fireEvent.loadedMetadata(video);
    });
    expect(shown("play-big")).toBe(true);
    await key(" ");
    expect(HTMLMediaElement.prototype.play).toHaveBeenCalledTimes(1);
    expect(shown("play-big")).toBe(false);
    expect(video.currentTime).toBeCloseTo(3.1);
    await act(async () => {
      fireEvent.click(screen.getByTestId("video-box"));
    });
    expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled();
    // Paused again: its sign flashes before the big play sign comes back (see below).
    expect(screen.getByTestId("play-flash").getAttribute("data-icon")).toBe("pause");
    await act(async () => {
      fireEvent.click(screen.getByTestId("video-box"));
    });
    expect(HTMLMediaElement.prototype.play).toHaveBeenCalledTimes(2);
  });

  it("the_bars_room_matches_the_window_rust_opens", () => {
    // Rust's EDITOR_BAR_ROOM sizes the screenshot editor's window with the same room.
    expect(BAR_ROOM_PT).toBe(134);
  });

  it("a_window_taller_than_the_take_centres_the_video_and_strip_between_title_and_bar", async () => {
    const tall = { innerWidth: 1600, innerHeight: 1400, devicePixelRatio: 1 };
    const was = Object.fromEntries(Object.keys(tall).map((k) => [k, (window as never)[k]]));
    Object.entries(tall).forEach(([k, v]) => Object.defineProperty(window, k, { value: v, configurable: true }));
    try {
      await mount();
      // 1120 × 840 at 1:1 leaves room above and below; it is shared out evenly.
      const box = screen.getByTestId("video-box");
      const strip = screen.getByTestId("track").parentElement!;
      const top = parseFloat(box.style.top);
      expect(parseFloat(box.style.height)).toBe(840);
      const groupBottom = parseFloat(strip.style.top) + parseFloat(strip.style.height);
      const above = top - (22 + TITLE_PT);
      // The bar keeps its room at the bottom: a pill above it, its labels under it.
      const below = 1400 - BAR_ROOM_PT - groupBottom;
      expect(above).toBeGreaterThan(100);
      expect(above).toBeCloseTo(below, 5);
    } finally {
      Object.entries(was).forEach(([k, v]) => Object.defineProperty(window, k, { value: v, configurable: true }));
    }
  });

  describe("play and pause signs", () => {
    afterEach(() => {
      vi.useRealTimers();
    });

    const box = () => screen.getByTestId("video-box");
    const flash = () => screen.queryByTestId("play-flash");

    async function loaded() {
      await mount();
      await act(async () => {
        fireEvent.loadedMetadata(screen.getByTestId("video"));
      });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    }

    async function after(ms: number) {
      await act(async () => {
        vi.advanceTimersByTime(ms);
      });
    }

    it("a_click_flashes_what_it_did_then_paused_shows_play", async () => {
      await loaded();
      expect(flash()).toBeNull();
      await act(async () => {
        fireEvent.click(box());
      });
      // Playing: a play sign flashes and goes; nothing stays on the picture.
      expect(flash()?.getAttribute("data-icon")).toBe("play");
      expect(shown("play-big")).toBe(false);
      await after(600);
      expect(flash()).toBeNull();
      await act(async () => {
        fireEvent.click(box());
      });
      // Paused: a pause sign flashes, then the play sign stays.
      expect(flash()?.getAttribute("data-icon")).toBe("pause");
      expect(shown("play-big")).toBe(false);
      await after(600);
      expect(flash()).toBeNull();
      expect(shown("play-big")).toBe(true);
    });

    it("space_flashes_like_a_click", async () => {
      await loaded();
      await key(" ");
      expect(flash()?.getAttribute("data-icon")).toBe("play");
      await after(600);
      await key(" ");
      expect(flash()?.getAttribute("data-icon")).toBe("pause");
    });

    it("hovering_while_playing_shows_pause_until_the_pointer_rests_or_leaves", async () => {
      await loaded();
      await act(async () => {
        fireEvent.click(box());
      });
      await after(600);
      expect(shown("pause-big")).toBe(false);
      await act(async () => {
        fireEvent.pointerMove(box(), { clientX: 100, clientY: 100 });
      });
      expect(shown("pause-big")).toBe(true);
      await after(1500);
      await act(async () => {
        fireEvent.pointerMove(box(), { clientX: 120, clientY: 100 });
      });
      await after(1500);
      expect(shown("pause-big")).toBe(true);
      await after(600);
      expect(shown("pause-big")).toBe(false);
      await act(async () => {
        fireEvent.pointerMove(box(), { clientX: 140, clientY: 100 });
      });
      expect(shown("pause-big")).toBe(true);
      await act(async () => {
        fireEvent.pointerLeave(box());
      });
      expect(shown("pause-big")).toBe(false);
    });

    it("hovering_while_paused_shows_no_pause_sign", async () => {
      await loaded();
      await act(async () => {
        fireEvent.pointerMove(box(), { clientX: 100, clientY: 100 });
      });
      expect(shown("pause-big")).toBe(false);
      expect(shown("play-big")).toBe(true);
    });

    it("skimming_the_strip_hides_the_play_sign", async () => {
      await loaded();
      const track = screen.getByTestId("track");
      await act(async () => {
        fireEvent.pointerMove(track, { clientX: 320 });
      });
      expect(shown("play-big")).toBe(false);
      await act(async () => {
        fireEvent.pointerLeave(track);
      });
      expect(shown("play-big")).toBe(true);
    });

    it("dragging_a_handle_keeps_the_play_sign_away_until_let_go", async () => {
      await loaded();
      const track = screen.getByTestId("track");
      const handle = screen.getByRole("slider", { name: /start/i });
      await act(async () => {
        fireEvent.pointerDown(handle, { clientX: 100, button: 0 });
      });
      expect(shown("play-big")).toBe(false);
      // Out over the frames and off the strip, still held: no sign.
      await act(async () => {
        fireEvent.pointerMove(track, { clientX: 150 });
        fireEvent.pointerLeave(track);
        fireEvent.pointerMove(window, { clientX: 20 });
      });
      expect(shown("play-big")).toBe(false);
      await act(async () => {
        fireEvent.pointerUp(window, { clientX: 20 });
      });
      expect(shown("play-big")).toBe(true);
    });

    it("hovering_a_handle_keeps_the_play_sign_away", async () => {
      await loaded();
      const handle = screen.getByRole("slider", { name: /start/i });
      await act(async () => {
        fireEvent.pointerMove(handle, { clientX: 100 });
      });
      expect(shown("play-big")).toBe(false);
      await act(async () => {
        fireEvent.pointerLeave(handle);
      });
      expect(shown("play-big")).toBe(true);
    });

    it("the_stage_is_a_button_named_for_what_a_click_does", async () => {
      await loaded();
      expect(box().getAttribute("role")).toBe("button");
      expect(box().getAttribute("aria-label")).toBe("Play");
      await act(async () => {
        fireEvent.click(box());
      });
      expect(box().getAttribute("aria-label")).toBe("Pause");
    });
  });

  it("gif_disabled_past_thirty_seconds_with_hint", async () => {
    init = { ...INIT, duration_ms: 42_000, trim: { start_ms: 0, end_ms: 42_000 }, format: "gif" };
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" }) as HTMLButtonElement;
    expect(gif.disabled).toBe(true);
    expect(gif.getAttribute("data-tip")).toBe("GIFs are kept under 30 s; trim to enable");
    expect(screen.getByText("GIFs are kept under 30 s; trim to enable")).toBeTruthy();
    // A saved GIF choice falls back to MP4 while it can't be one.
    expect(screen.getByRole("button", { name: "MP4" }).getAttribute("aria-pressed")).toBe("true");
    await act(async () => {
      fireEvent.click(gif);
    });
    expect(gif.getAttribute("aria-pressed")).toBe("false");
  });

  it("gif_disabled_for_a_video_that_is_not_a_screen_recording", async () => {
    init = { ...INIT, reopened: true, gif: false, format: "gif" };
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" }) as HTMLButtonElement;
    expect(gif.disabled).toBe(true);
    expect(gif.getAttribute("data-tip")).toBe("GIFs are made from screen recordings only");
    expect(screen.getByText("GIFs are made from screen recordings only")).toBeTruthy();
    // A saved GIF choice falls back to MP4.
    expect(screen.getByRole("button", { name: "MP4" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("gif_under_thirty_seconds_is_enabled_without_the_hint", async () => {
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" }) as HTMLButtonElement;
    expect(gif.disabled).toBe(false);
    expect(screen.queryByText("GIFs are kept under 30 s; trim to enable")).toBeNull();
    await act(async () => {
      fireEvent.click(gif);
    });
    expect(gif.getAttribute("aria-pressed")).toBe("true");
    // 233 frames (15.5 s at 15 fps) × 960 × 720 (1120 × 840 scaled to 960) × 0.2 bytes.
    expect(screen.getByText("≈ 32.2 MB")).toBeTruthy();
  });

  it("gif_with_mic_says_nothing_about_sound", async () => {
    init = { ...INIT, mic: true };
    await mount();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "GIF" }));
    });
    expect(screen.queryByText(/no sound/)).toBeNull();
  });

  it("esc_again_on_long_take", async () => {
    await mount();
    await key("Escape");
    expect(calls("recording_esc")).toHaveLength(1);
    expect(screen.getByRole("status").textContent).toBe("Press Esc again to discard this recording");
    // The second Esc goes to Rust too, which discards; the editor goes quiet.
    escAnswer = "none";
    await key("Escape");
    expect(calls("recording_esc")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
  });

  it("the_esc_again_warning_goes_away_after_3_s_as_in_the_screenshot_editor", async () => {
    await mount();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await key("Escape");
      expect(screen.queryByRole("status")).not.toBeNull();
      act(() => vi.advanceTimersByTime(2999));
      expect(screen.queryByRole("status")).not.toBeNull();
      act(() => vi.advanceTimersByTime(1));
      // Gone, as Rust's second-Esc window is: the next Esc asks again.
      expect(screen.queryByRole("status")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("the_discard_button_always_asks_then_discards_even_a_long_take", async () => {
    await mount();
    const button = () => screen.getByRole("button", { name: "Discard" });
    await act(async () => {
      fireEvent.click(button());
    });
    // Asked on the button; nothing sent yet.
    expect(calls("recording_esc")).toHaveLength(0);
    expect(button().textContent).toBe("Discard?");
    // Confirmed: Rust asks again on a long take ("esc_again"), so it is sent until it's gone.
    const base = vi.mocked(invoke).getMockImplementation()!;
    let first = true;
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "recording_esc") {
        const answer = first ? "esc_again" : "none";
        first = false;
        return answer;
      }
      return base(cmd, args as never);
    });
    await act(async () => {
      fireEvent.click(button());
    });
    expect(calls("recording_esc")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
  });

  it("esc_again_event_from_the_close_button_shows_the_warning", async () => {
    await mount();
    expect(screen.queryByRole("status")).toBeNull();
    await act(async () => {
      for (const h of handlers["recording://esc-again"] ?? []) h({ payload: null });
    });
    expect(screen.getByRole("status").textContent).toBe("Press Esc again to discard this recording");
  });

  it("reopened_esc_closes_quietly", async () => {
    init = { ...INIT, reopened: true };
    escAnswer = "none";
    await mount();
    await key("Escape");
    expect(calls("recording_esc")).toHaveLength(1);
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
  });

  it("done_sends_the_format_then_closes_and_there_is_no_goes_to", async () => {
    await mount();
    expect(screen.queryByRole("radio", { name: /Downloads|Clipboard/ })).toBeNull();
    fireEvent.mouseOver(screen.getByRole("button", { name: /Done/ }));
    expect(screen.getByRole("tooltip").textContent).toBe("Copies it and saves it to Downloads");
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "GIF" }));
    });
    await key("Enter");
    expect(calls("recording_done")).toEqual([["recording_done", { format: "gif" }]]);
    // Rust closes the window; the page goes quiet at once.
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
    await key("Enter");
    expect(calls("recording_done")).toHaveLength(1);
  });

  it("enter_after_a_mouse_click_on_a_button_is_still_done", async () => {
    // Chromium (Windows) and WebKitGTK focus a button a mouse click lands on, unless the
    // mousedown's default is prevented; WebKit on the Mac never does. Enter must be Done on all.
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" });
    await act(async () => {
      if (fireEvent.mouseDown(gif)) gif.focus();
      fireEvent.mouseUp(gif);
      fireEvent.click(gif);
    });
    await key("Enter", document.activeElement ?? window);
    expect(calls("recording_done")).toEqual([["recording_done", { format: "gif" }]]);
  });

  it("a_button_reached_with_tab_still_takes_enter_itself", async () => {
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" });
    gif.focus();
    await key("Enter", gif);
    expect(calls("recording_done")).toHaveLength(0);
  });

  it("the_record_shortcut_runs_done_and_asks_for_the_picker_after", async () => {
    await mount();
    await act(async () => {
      for (const h of handlers["recording://finish-request"] ?? []) h({ payload: null });
    });
    await settle();
    expect(calls("recording_done")).toEqual([
      ["recording_done", { format: "mp4", thenPick: true }],
    ]);
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
  });

  it("done_error_shows_the_red_pill_and_stays_open", async () => {
    doneError = "GIFs are kept under 30 s; trim to enable";
    await mount();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Done/ }));
    });
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("GIFs are kept under 30 s; trim to enable");
    expect(screen.getByRole("button", { name: /Done/ })).toBeTruthy();
  });

  it("trim_handles_send_the_clamped_trim", async () => {
    await mount();
    const start = screen.getByRole("slider", { name: "Trim start" });
    await key("ArrowRight", start);
    expect(calls("recording_set_trim").at(-1)).toEqual(["recording_set_trim", { startMs: 3_200, endMs: 18_600 }]);
    expect(screen.getByTestId("start-time").textContent).toBe("0:03.2");
    const end = screen.getByRole("slider", { name: "Trim end" });
    // Shift moves a whole second; the end never comes within 1 s of the start.
    for (let i = 0; i < 20; i++) await key("ArrowLeft", end, { shiftKey: true });
    const [, last] = calls("recording_set_trim").at(-1)!;
    expect(last).toEqual({ startMs: 3_200, endMs: 4_200 });
    // The handles' keys don't reach the editor (no play, no Done).
    expect(HTMLMediaElement.prototype.play).not.toHaveBeenCalled();
  });

  it("reopened_after_a_failed_export_shows_the_red_pill", async () => {
    init = { ...INIT, reopened: true, failed: "disk full" };
    await mount();
    expect(screen.getByRole("alert").textContent).toBe("Couldn't save the recording: disk full.");
  });

  it("format_buttons_are_a_group_of_toggles", async () => {
    await mount();
    const group = screen.getByRole("group", { name: "Format" });
    expect(group.querySelectorAll("[aria-pressed]")).toHaveLength(2);
    expect(screen.queryByRole("radiogroup", { name: "Format" })).toBeNull();
  });

  it("esc_waits_for_the_trim_to_be_saved", async () => {
    let answer: () => void = () => {};
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "recording_editor_init") return init;
      if (cmd === "recording_esc") return escAnswer;
      if (cmd === "recording_set_trim") {
        const a = args as { startMs: number; endMs: number };
        await new Promise<void>((r) => (answer = r));
        return { start_ms: a.startMs, end_ms: a.endMs };
      }
      return null;
    });
    await mount();
    await key("ArrowRight", screen.getByRole("slider", { name: "Trim start" }));
    await key("Escape");
    expect(calls("recording_esc")).toHaveLength(0);
    await act(async () => answer());
    await settle();
    const order = vi.mocked(invoke).mock.calls.map(([c]) => c).filter((c) => c !== "recording_editor_init" && c !== "recording_editor_sidecars");
    expect(order).toEqual(["recording_set_trim", "recording_esc"]);
  });

  it("a_late_trim_answer_never_undoes_a_drag", async () => {
    const answers: (() => void)[] = [];
    vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "recording_editor_init") return init;
      if (cmd === "recording_set_trim") {
        const a = args as { startMs: number; endMs: number };
        await new Promise<void>((r) => answers.push(r));
        return { start_ms: a.startMs, end_ms: a.endMs };
      }
      return null;
    });
    await mount();
    const start = screen.getByRole("slider", { name: "Trim start" });
    await key("ArrowRight", start);
    // A drag to the very start, still under way when the earlier answer comes back.
    await act(async () => {
      fireEvent.pointerDown(start, { clientX: 0 });
      fireEvent.pointerMove(window, { clientX: 0 });
    });
    expect(start.getAttribute("aria-valuenow")).toBe("0");
    await act(async () => answers[0]());
    await settle();
    expect(start.getAttribute("aria-valuenow")).toBe("0");    // The drag ends, so it doesn't reach the next test's window.
    await act(async () => {
      fireEvent.pointerUp(window, { clientX: 0 });
    });
  });

  it("done_waits_for_the_trim_to_be_saved", async () => {
    await mount();
    await key("ArrowRight", screen.getByRole("slider", { name: "Trim start" }));
    await key("Enter");
    const order = vi.mocked(invoke).mock.calls.map(([c]) => c).filter((c) => c !== "recording_editor_init" && c !== "recording_editor_sidecars");
    expect(order).toEqual(["recording_set_trim", "recording_done"]);
  });

  describe("timeline", () => {
    // The strip is 640 wide from x = 0 here: 1 px = 21 400 / 640 ms.
    beforeEach(() => {
      vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({
        left: 0, top: 0, right: 640, bottom: 84, width: 640, height: 84, x: 0, y: 0, toJSON: () => ({}),
      } as DOMRect);
    });
    const video = () => screen.getByTestId("video") as HTMLVideoElement;

    it("a_click_on_the_strip_moves_the_play_head", async () => {
      await mount();
      const track = screen.getByTestId("track");
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 320, button: 0 });
        fireEvent.pointerMove(window, { clientX: 322 });
        fireEvent.pointerUp(window, { clientX: 322 });
      });
      expect(video().currentTime).toBeCloseTo(10.7, 1);
      expect(screen.getByTestId("playhead-time").textContent).toBe("0:10.7");
      // No trim changed.
      expect(calls("recording_set_trim")).toHaveLength(0);
    });

    it("a_click_while_playing_goes_on_playing_from_there", async () => {
      await mount();
      await key(" ");
      expect(video().paused).toBe(false);
      await act(async () => {
        fireEvent.pointerDown(screen.getByTestId("track"), { clientX: 320, button: 0 });
        fireEvent.pointerUp(window, { clientX: 320 });
      });
      expect(video().paused).toBe(false);
      expect(video().currentTime).toBeCloseTo(10.7, 1);
    });

    it("play_starts_at_the_play_head_even_outside_the_kept_range", async () => {
      await mount();
      // Before the kept range (0:01.0): from there.
      await act(async () => {
        fireEvent.pointerDown(screen.getByTestId("track"), { clientX: (1_000 / 21_400) * 640, button: 0 });
        fireEvent.pointerUp(window, { clientX: (1_000 / 21_400) * 640 });
      });
      await key(" ");
      expect(video().paused).toBe(false);
      expect(video().currentTime).toBeCloseTo(1, 2);
      await key(" ");
      // Past it (0:20.0): from there too, on to the take's end.
      await act(async () => {
        fireEvent.pointerDown(screen.getByTestId("track"), { clientX: 598, button: 0 });
        fireEvent.pointerUp(window, { clientX: 598 });
      });
      await key(" ");
      expect(video().paused).toBe(false);
      expect(video().currentTime).toBeCloseTo(19.98, 1);
      await key(" ");
      // Stopped at the kept range's end: over again from its start.
      await act(async () => {
        fireEvent.pointerDown(screen.getByTestId("track"), { clientX: (18_600 / 21_400) * 640, button: 0 });
        fireEvent.pointerUp(window, { clientX: (18_600 / 21_400) * 640 });
      });
      await key(" ");
      expect(video().currentTime).toBeCloseTo(3.1, 2);
    });

    it("press_and_drag_on_the_strip_picks_the_kept_range_as_one_undo", async () => {
      await mount();
      const track = screen.getByTestId("track");
      // Right to left: from 0:16.0 back to 0:05.3.
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 480, button: 0 });
        fireEvent.pointerMove(window, { clientX: 300 });
        fireEvent.pointerMove(window, { clientX: 160 });
      });
      expect(screen.getByTestId("start-time").textContent).toBe("0:05.3");
      await act(async () => {
        fireEvent.pointerUp(window, { clientX: 160 });
      });
      await settle();
      expect(calls("recording_set_trim")).toHaveLength(1);
      expect(calls("recording_set_trim")[0][1]).toEqual({ startMs: 5_350, endMs: 16_050 });
      expect(screen.getByTestId("end-time").textContent).toBe("0:16.0");
      // The play head goes to the new start.
      expect(video().currentTime).toBeCloseTo(5.35, 2);
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.1");
      expect(screen.getByTestId("end-time").textContent).toBe("0:18.6");
    });

    it("a_tiny_dragged_range_is_kept_at_least_a_second_long", async () => {
      await mount();
      const track = screen.getByTestId("track");
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 639, button: 0 });
        fireEvent.pointerMove(window, { clientX: 645 });
        fireEvent.pointerUp(window, { clientX: 645 });
      });
      await settle();
      expect(calls("recording_set_trim")[0][1]).toEqual({ startMs: 20_400, endMs: 21_400 });
    });

    it("a_dragged_range_follows_the_pointer_and_the_play_head_stays_where_it_was_let_go", async () => {
      await mount();
      const track = screen.getByTestId("track");
      // Left to right, 0:10.0 to 0:10.3: under a second, shown as dragged, no jump.
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 300, button: 0 });
        fireEvent.pointerMove(window, { clientX: 310 });
      });
      expect(screen.getByTestId("kept").textContent).toBe("0.3 s");
      // The play head is the dragged end (on its handle, so the handle's time says it), and the
      // player shows it.
      expect(screen.queryByTestId("playhead-time")).toBeNull();
      expect(video().currentTime).toBeCloseTo(10.366, 2);
      await act(async () => {
        fireEvent.pointerMove(window, { clientX: 480 });
        fireEvent.pointerUp(window, { clientX: 480 });
      });
      await settle();
      expect(calls("recording_set_trim")).toHaveLength(1);
      expect(calls("recording_set_trim")[0][1]).toEqual({ startMs: 10_031, endMs: 16_050 });
      // It stays at the end let go, not back at the start.
      expect(video().currentTime).toBeCloseTo(16.05, 2);
    });

    it("a_range_let_go_under_a_second_grows_to_one_and_the_play_head_goes_with_its_end", async () => {
      await mount();
      const track = screen.getByTestId("track");
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 300, button: 0 });
        fireEvent.pointerMove(window, { clientX: 310 });
        fireEvent.pointerUp(window, { clientX: 310 });
      });
      await settle();
      expect(calls("recording_set_trim")[0][1]).toEqual({ startMs: 10_031, endMs: 11_031 });
      expect(video().currentTime).toBeCloseTo(11.031, 2);
    });

    it("a_double_click_outside_the_kept_range_keeps_the_whole_take_as_one_undo", async () => {
      await mount();
      const track = screen.getByTestId("track");
      // Inside the kept range (0:10.7): only the play head moves.
      await act(async () => {
        fireEvent.doubleClick(track, { clientX: 320 });
      });
      expect(calls("recording_set_trim")).toHaveLength(0);
      // Outside it (0:00.6): the whole take.
      await act(async () => {
        fireEvent.pointerDown(track, { clientX: 20, button: 0 });
        fireEvent.pointerUp(window, { clientX: 20 });
        fireEvent.doubleClick(track, { clientX: 20 });
      });
      await settle();
      expect(calls("recording_set_trim")).toHaveLength(1);
      expect(calls("recording_set_trim")[0][1]).toEqual({ startMs: 0, endMs: 21_400 });
      // The play head stays where the click put it.
      expect(video().currentTime).toBeCloseTo(0.669, 2);
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.1");
      expect(screen.getByTestId("end-time").textContent).toBe("0:18.6");
    });

    it("the_play_head_time_hides_on_a_handle_and_hovering_shows_where_a_click_goes", async () => {
      await mount();
      // Opened at the kept start: the handle's own time says it.
      expect(screen.queryByTestId("playhead-time")).toBeNull();
      const track = screen.getByTestId("track");
      await act(async () => {
        fireEvent.pointerMove(track, { clientX: 320 });
      });
      expect(screen.getByTestId("hover-time").textContent).toBe("0:10.7");
      // The player shows the hovered moment; the play head stays.
      expect(video().currentTime).toBeCloseTo(10.7, 1);
      await act(async () => {
        fireEvent.pointerLeave(track);
      });
      expect(screen.queryByTestId("hover-time")).toBeNull();
      // Off the strip: back to the play head's frame (the kept start).
      expect(video().currentTime).toBeCloseTo(3.1, 1);
    });

    it("arrows_step_a_frame_or_a_second_and_i_o_s_e_set_the_ends_at_the_play_head", async () => {
      await mount();
      await key("ArrowRight", window, { shiftKey: true });
      await key("ArrowRight");
      expect(video().currentTime).toBeCloseTo(4.133, 2);
      await key("i");
      expect(calls("recording_set_trim").at(-1)![1]).toEqual({ startMs: 4_133, endMs: 18_600 });
      await key("ArrowRight", window, { shiftKey: true });
      await key("e");
      expect(calls("recording_set_trim").at(-1)![1]).toEqual({ startMs: 4_133, endMs: 5_133 });
      await key("s");
      // Already there: nothing new is sent.
      expect(calls("recording_set_trim")).toHaveLength(2);
      // With ⌘ these are the app's, not the editor's.
      await key("o", window, { metaKey: true });
      expect(calls("recording_set_trim")).toHaveLength(2);
    });

    it("cmd_z_undoes_trims_and_shift_cmd_z_redoes_them", async () => {
      await mount();
      const start = screen.getByRole("slider", { name: "Trim start" });
      await key("ArrowRight", start);
      await key("ArrowRight", start);
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.3");
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.2");
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.1");
      expect(calls("recording_set_trim").at(-1)![1]).toEqual({ startMs: 3_100, endMs: 18_600 });
      // Nothing more to undo.
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.1");
      await key("z", window, { metaKey: true, shiftKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.2");
      // Ctrl+Y redoes too (Windows, Linux).
      await key("y", window, { ctrlKey: true });
      expect(screen.getByTestId("start-time").textContent).toBe("0:03.3");
    });

    it("a_handle_drag_is_one_undo", async () => {
      await mount();
      const end = screen.getByRole("slider", { name: "Trim end" });
      await act(async () => {
        fireEvent.pointerDown(end, { clientX: 556 });
        fireEvent.pointerMove(window, { clientX: 500 });
        fireEvent.pointerMove(window, { clientX: 480 });
        fireEvent.pointerUp(window, { clientX: 480 });
      });
      await settle();
      expect(screen.getByTestId("end-time").textContent).toBe("0:16.0");
      await key("z", window, { metaKey: true });
      expect(screen.getByTestId("end-time").textContent).toBe("0:18.6");
    });

    it("the_trim_hint_shows_while_the_whole_take_is_kept", async () => {
      init = { ...INIT, trim: { start_ms: 0, end_ms: 21_400 } };
      await mount();
      const hint = () => screen.queryByText("Drag the ends or select a range to trim");
      expect(hint()).toBeTruthy();
      await key("ArrowRight", screen.getByRole("slider", { name: "Trim start" }));
      expect(hint()).toBeNull();
      // Back to the whole take: it shows again, and on every take.
      await key("z", window, { metaKey: true });
      expect(hint()).toBeTruthy();
      cleanup();
      await mount();
      expect(hint()).toBeTruthy();
      // A trimmed take has no hint.
      cleanup();
      init = { ...INIT };
      await mount();
      expect(hint()).toBeNull();
    });

    it("the_mic_waveform_shows_under_the_frames_only_with_levels", async () => {
      await mount();
      expect(screen.queryByTestId("wave")).toBeNull();
      cleanup();
      // 21.4 s of levels: loud in the first second, silent after.
      init = { ...INIT, mic: true, levels: [...Array(20).fill(255), ...Array(408).fill(0)] } as typeof INIT;
      await mount();
      const bars = Array.from(screen.getByTestId("wave").querySelectorAll("rect"));
      expect(bars.length).toBe(213);
      expect(Number(bars[0].getAttribute("height"))).toBeGreaterThan(20);
      expect(Number(bars[100].getAttribute("height"))).toBe(1.5);
      // Outside the kept range: faint; inside: white.
      expect(bars[0].getAttribute("class")).toContain("fill-white/25");
      expect(bars[100].getAttribute("class")).toContain("fill-[#eef1f5]");
    });
  });

  describe("mic and computer audio lanes", () => {
    const SIDECARS = { mic: "rec://localhost/rec_abc/mic.m4a", computer: "rec://localhost/rec_abc/computer.m4a" };
    const both = (muted = { mic: false, computer: false }) =>
      ({ ...INIT, mic: true, levels: [...Array(20).fill(255), ...Array(408).fill(0)], sidecars: SIDECARS, muted }) as typeof INIT;
    const lane = (name: string) => screen.getByRole("img", { name });

    it("a_take_with_both_sidecars_has_two_lanes_each_with_its_mute", async () => {
      init = both();
      await mount();
      expect(screen.queryByTestId("wave")).toBeNull();
      // Mic on top, computer audio under it.
      const mic = lane("Mic");
      const computer = lane("Computer audio");
      expect(parseFloat(mic.style.top)).toBeLessThan(parseFloat(computer.style.top));
      expect(mic.getAttribute("data-muted")).toBe("false");
      expect(computer.getAttribute("data-muted")).toBe("false");
      // The track is two lanes tall.
      expect(parseFloat(screen.getByTestId("track").style.height)).toBe(52 + 2 * (4 + 28));
      expect(screen.getByRole("button", { name: "Mute microphone" }).hasAttribute("aria-pressed")).toBe(false);
      const mute = screen.getByRole("button", { name: "Mute computer audio" });
      await act(async () => {
        fireEvent.click(mute);
      });
      await settle();
      expect(calls("recording_set_muted")).toEqual([["recording_set_muted", { mic: false, computer: true }]]);
      expect(lane("Computer audio").getAttribute("data-muted")).toBe("true");
      expect(lane("Mic").getAttribute("data-muted")).toBe("false");
      // Greyed, still drawn.
      expect(lane("Computer audio").querySelectorAll("rect").length).toBeGreaterThan(0);
      const unmute = screen.getByRole("button", { name: "Unmute computer audio" });
      // The label carries the state: no toggle state beside it.
      expect(unmute.hasAttribute("aria-pressed")).toBe(false);
      // Pressing it doesn't move the play head or trim.
      expect(calls("recording_set_trim")).toHaveLength(0);
    });

    it("saved_mutes_show_on_open", async () => {
      init = both({ mic: true, computer: false });
      await mount();
      expect(lane("Mic").getAttribute("data-muted")).toBe("true");
      expect(lane("Computer audio").getAttribute("data-muted")).toBe("false");
      expect(screen.getByRole("button", { name: "Unmute microphone" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "Mute computer audio" })).toBeTruthy();
    });

    it("a_mute_the_app_refuses_flips_back", async () => {
      init = both();
      mutedError = "no sidecars";
      await mount();
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Mute microphone" }));
      });
      await settle();
      expect(calls("recording_set_muted")).toHaveLength(1);
      expect(lane("Mic").getAttribute("data-muted")).toBe("false");
      expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
      // The user is told, inline.
      expect(screen.getByText(/no sidecars/)).toBeTruthy();
    });

    it("two_refused_mutes_end_at_the_last_state_the_app_confirmed", async () => {
      init = both({ mic: false, computer: true });
      mutedError = "no sidecars";
      await mount();
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Mute microphone" }));
        fireEvent.click(screen.getByRole("button", { name: "Unmute computer audio" }));
      });
      await settle();
      await settle();
      expect(calls("recording_set_muted")).toHaveLength(2);
      expect(lane("Mic").getAttribute("data-muted")).toBe("false");
      expect(lane("Computer audio").getAttribute("data-muted")).toBe("true");
    });

    it("the_bar_has_mic_and_computer_audio_buttons_that_mute_as_the_lanes_do", async () => {
      init = both();
      await mount();
      const sound = screen.getByRole("group", { name: "Sound" });
      const mic = within(sound).getByRole("button", { name: "Mic" });
      const computer = within(sound).getByRole("button", { name: "Computer audio" });
      // Lit while in the video.
      expect(mic.getAttribute("aria-pressed")).toBe("true");
      expect(computer.getAttribute("aria-pressed")).toBe("true");
      expect(computer.title).toBe("Mute computer audio");
      await act(async () => {
        fireEvent.click(computer);
      });
      await settle();
      expect(calls("recording_set_muted")).toEqual([["recording_set_muted", { mic: false, computer: true }]]);
      // The bar and the lane agree.
      expect(computer.getAttribute("aria-pressed")).toBe("false");
      expect(computer.title).toBe("Unmute computer audio");
      expect(lane("Computer audio").getAttribute("data-muted")).toBe("true");
      expect(screen.getByRole("button", { name: "Unmute computer audio" })).toBeTruthy();
      // The lane's button unmutes, and the bar follows.
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Unmute computer audio" }));
      });
      await settle();
      expect(computer.getAttribute("aria-pressed")).toBe("true");
    });

    it("saved_mutes_show_on_the_bar_too", async () => {
      init = both({ mic: true, computer: false });
      await mount();
      const sound = screen.getByRole("group", { name: "Sound" });
      expect(within(sound).getByRole("button", { name: "Mic" }).getAttribute("aria-pressed")).toBe("false");
      expect(within(sound).getByRole("button", { name: "Computer audio" }).getAttribute("aria-pressed")).toBe("true");
    });

    it("without_sidecars_the_mic_lane_alone_and_no_mute_buttons", async () => {
      init = { ...INIT, mic: true, levels: [...Array(20).fill(255), ...Array(408).fill(0)], sidecars: null, muted: { mic: false, computer: false } } as typeof INIT;
      await mount();
      expect(screen.getByTestId("wave")).toBeTruthy();
      expect(screen.queryByRole("img", { name: "Mic" })).toBeNull();
      expect(screen.queryByRole("button", { name: /Mute|Unmute/ })).toBeNull();
      expect(screen.queryByRole("group", { name: "Sound" })).toBeNull();
      expect(parseFloat(screen.getByTestId("track").style.height)).toBe(52 + 4 + 28);
    });

    /** An audio engine that decodes anything and plays nothing. */
    class QuietCtx {
      destination = {};
      currentTime = 0;
      createGain() {
        return { gain: { value: 1 }, connect() {}, disconnect() {} };
      }
      createBufferSource() {
        return { buffer: null, connect() {}, disconnect() {}, start() {}, stop() {} };
      }
      async decodeAudioData() {
        return { duration: 21.4, length: 1, sampleRate: 48_000, numberOfChannels: 1, getChannelData: () => new Float32Array(1) };
      }
      async resume() {}
      async close() {}
    }

    it("with_sidecars_the_takes_own_sound_is_never_made", async () => {
      vi.stubGlobal("AudioContext", QuietCtx);
      vi.stubGlobal("fetch", vi.fn(async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) })));
      init = both({ mic: true, computer: false });
      try {
        await mount();
        await settle();
        expect(calls("recording_editor_audio")).toHaveLength(0);
        expect((screen.getByTestId("video") as HTMLVideoElement).muted).toBe(true);
      } finally {
        vi.unstubAllGlobals();
      }
    });

    it("while_the_sidecars_load_the_video_is_silent", async () => {
      vi.stubGlobal("AudioContext", QuietCtx);
      // The sidecars never come in this test.
      vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
      init = both({ mic: true, computer: false });
      try {
        await mount();
        await settle();
        // A saved mute: the take's whole mix (the muted mic in it) is never heard meanwhile.
        expect((screen.getByTestId("video") as HTMLVideoElement).muted).toBe(true);
        expect(calls("recording_editor_audio")).toHaveLength(0);
      } finally {
        vi.unstubAllGlobals();
      }
    });

    /** The page hears `recording://sidecars`; the app answers `recording_editor_sidecars` with `urls`. */
    const sidecarsArrive = async (urls: typeof SIDECARS | null) => {
      const base = vi.mocked(invoke).getMockImplementation()!;
      vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
        cmd === "recording_editor_sidecars" ? urls : base(cmd, args),
      );
      await act(async () => {
        for (const h of handlers["recording://sidecars"] ?? []) h({ payload: null });
      });
      await settle();
    };

    it("the_mute_buttons_appear_when_the_files_are_ready", async () => {
      init = { ...INIT, mic: true, levels: [...Array(20).fill(255), ...Array(408).fill(0)], sidecars: null, muted: { mic: false, computer: false } } as typeof INIT;
      await mount();
      expect(screen.queryByRole("button", { name: /Mute|Unmute/ })).toBeNull();
      const track = (screen.getByTestId("track") as HTMLElement).style.height;
      // Not yet there: nothing changes.
      await sidecarsArrive(null);
      expect(screen.queryByRole("button", { name: /Mute|Unmute/ })).toBeNull();
      // Once after the listener is set up, once for the event.
      expect(calls("recording_editor_sidecars")).toHaveLength(2);
      await sidecarsArrive(SIDECARS);
      expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "Mute computer audio" })).toBeTruthy();
      expect(lane("Mic")).toBeTruthy();
      expect(lane("Computer audio")).toBeTruthy();
      expect(parseFloat((screen.getByTestId("track") as HTMLElement).style.height)).toBeGreaterThan(parseFloat(track));
      // The trim and format are as they were.
      expect(calls("recording_set_trim")).toHaveLength(0);
      expect(calls("recording_editor_init")).toHaveLength(1);
    });

    it("files_ready_before_the_listener_was_set_up_still_bring_the_mute_buttons", async () => {
      init = { ...INIT, mic: true, levels: [...Array(20).fill(255), ...Array(408).fill(0)], sidecars: null, muted: { mic: false, computer: false } } as typeof INIT;
      // The job ended between the init read and the listener: no event ever comes.
      const base = vi.mocked(invoke).getMockImplementation()!;
      vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
        cmd === "recording_editor_sidecars" ? SIDECARS : base(cmd, args),
      );
      await mount();
      await settle();
      expect(screen.getByRole("button", { name: "Mute microphone" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "Mute computer audio" })).toBeTruthy();
      expect(calls("recording_editor_init")).toHaveLength(1);
    });

    it("sidecars_arriving_while_playing_switch_the_sound_once", async () => {
      const log: { tag: number; ev: "start" | "stop" }[] = [];
      let release!: () => void;
      const hold = new Promise<void>((r) => (release = r));
      class Ctx {
        destination = {};
        currentTime = 0;
        createGain() {
          return { gain: { value: 1 }, connect() {}, disconnect() {} };
        }
        createBufferSource() {
          return {
            buffer: null as { tag: number } | null,
            connect() {},
            disconnect() {},
            start() {
              log.push({ tag: this.buffer!.tag, ev: "start" });
            },
            stop() {
              log.push({ tag: this.buffer!.tag, ev: "stop" });
            },
          };
        }
        async decodeAudioData(b: ArrayBuffer) {
          // The sidecars' decode waits until the test lets it go.
          if (b.byteLength > 1) await hold;
          return { tag: b.byteLength, duration: 21.4, length: 1, sampleRate: 48_000, numberOfChannels: 1, getChannelData: () => new Float32Array(1) };
        }
        async resume() {}
        async close() {}
      }
      vi.stubGlobal("AudioContext", Ctx);
      // 1: the take's own sound, 2: the mic, 3: the computer audio.
      vi.stubGlobal(
        "fetch",
        vi.fn(async (url: string) => ({
          ok: true,
          arrayBuffer: async () => new ArrayBuffer(url.endsWith("/mic.m4a") ? 2 : url.endsWith("/computer.m4a") ? 3 : 1),
        })),
      );
      const base = vi.mocked(invoke).getMockImplementation()!;
      vi.mocked(invoke).mockImplementation(async (cmd: string, args?: unknown) =>
        cmd === "recording_editor_audio" ? "rec://localhost/rec_abc/audio.m4a" : base(cmd, args),
      );
      init = { ...INIT, mic: true, sidecars: null, muted: { mic: false, computer: false } } as typeof INIT;
      try {
        await mount();
        await settle();
        const v = screen.getByTestId("video") as HTMLVideoElement;
        await act(async () => {
          v.play();
          v.dispatchEvent(new Event("playing"));
        });
        expect(log).toEqual([{ tag: 1, ev: "start" }]);
        await sidecarsArrive(SIDECARS);
        await settle();
        // Still decoding: the take's sound plays on, the video stays muted, mutes wait.
        expect(log).toEqual([{ tag: 1, ev: "start" }]);
        expect(v.muted).toBe(true);
        expect((screen.getByRole("button", { name: "Mute microphone" }) as HTMLButtonElement).disabled).toBe(true);
        await act(async () => {
          release();
        });
        await settle();
        await settle();
        expect((screen.getByRole("button", { name: "Mute microphone" }) as HTMLButtonElement).disabled).toBe(false);
        const count = (tag: number, ev: "start" | "stop") => log.filter((l) => l.tag === tag && l.ev === ev).length;
        expect(count(1, "start")).toBe(1);
        expect(count(1, "stop")).toBe(1);
        expect(count(2, "start")).toBe(1);
        expect(count(3, "start")).toBe(1);
        expect(count(2, "stop") + count(3, "stop")).toBe(0);
        // The take's sound stopped before the sidecars began.
        expect(log.findIndex((l) => l.tag === 1 && l.ev === "stop")).toBeLessThan(log.findIndex((l) => l.tag !== 1));
        expect((v as HTMLVideoElement).muted).toBe(true);
      } finally {
        vi.unstubAllGlobals();
      }
    });

    it("sidecars_that_cant_be_played_fall_back_to_the_takes_sound_and_mutes_still_save", async () => {
      class Ctx {
        destination = {};
        currentTime = 0;
        createGain() {
          return { gain: { value: 1 }, connect() {}, disconnect() {} };
        }
        async decodeAudioData() {
          return { duration: 21.4, length: 1, sampleRate: 48_000, numberOfChannels: 1, getChannelData: () => new Float32Array(1) };
        }
        async resume() {}
        async close() {}
      }
      vi.stubGlobal("AudioContext", Ctx);
      vi.spyOn(console, "warn").mockImplementation(() => {});
      vi.stubGlobal("fetch", vi.fn(async (url: string) => (url.endsWith("/computer.m4a") ? { ok: false, status: 404 } : { ok: true, arrayBuffer: async () => new ArrayBuffer(8) })));
      init = both();
      try {
        await mount();
        await settle();
        // Today's sound: the take's own, beside the muted video.
        expect(calls("recording_editor_audio")).toHaveLength(1);
        await act(async () => {
          fireEvent.click(screen.getByRole("button", { name: "Mute computer audio" }));
        });
        await settle();
        expect(calls("recording_set_muted")).toEqual([["recording_set_muted", { mic: false, computer: true }]]);
        expect(lane("Computer audio").getAttribute("data-muted")).toBe("true");
      } finally {
        vi.unstubAllGlobals();
      }
    });
  });
});
