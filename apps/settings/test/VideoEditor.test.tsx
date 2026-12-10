import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import VideoEditor from "../src/recording/VideoEditor";

type Handler = (e: { payload: unknown }) => void;
let handlers: Record<string, Handler[]> = {};

const INIT = {
  id: "abc",
  take: "/data/captures/rec_abc/take.mov",
  duration_ms: 21_400,
  trim: { start_ms: 3_100, end_ms: 18_600 },
  reopened: false,
  mic: false,
  video_url: "rec://localhost/rec_abc/take.mov",
  width: 1120,
  height: 840,
  take_bytes: 4_280_000,
  format: "mp4",
  goes_to: "clipboard",
  folder_name: "Downloads",
  failed: null as string | null,
};
let init: typeof INIT = INIT;
let escAnswer = "esc_again";
let doneError: string | null = null;

beforeEach(() => {
  handlers = {};
  init = { ...INIT };
  escAnswer = "esc_again";
  doneError = null;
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

const calls = (cmd: string) => vi.mocked(invoke).mock.calls.filter(([c]) => c === cmd);

describe("video editor", () => {
  it("shows the take, its kept range and the bar", async () => {
    await mount();
    const video = screen.getByTestId("video") as HTMLVideoElement;
    expect(video.getAttribute("src")).toBe(INIT.video_url);
    expect(screen.getByText("0:03.1 – 0:18.6")).toBeTruthy();
    expect(screen.getByText(/15\.5 s/)).toBeTruthy();
    expect(screen.getByText("of 0:21.4")).toBeTruthy();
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
    expect(screen.getByTestId("play-big")).toBeTruthy();
    await key(" ");
    expect(HTMLMediaElement.prototype.play).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId("play-big")).toBeNull();
    // Playing starts at the kept range's start.
    expect(video.currentTime).toBeCloseTo(3.1);
    await act(async () => {
      fireEvent.click(screen.getByTestId("video-box"));
    });
    expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled();
    expect(screen.getByTestId("play-big")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByTestId("video-box"));
    });
    expect(HTMLMediaElement.prototype.play).toHaveBeenCalledTimes(2);
  });

  it("gif_disabled_past_thirty_seconds_with_hint", async () => {
    init = { ...INIT, duration_ms: 42_000, trim: { start_ms: 0, end_ms: 42_000 }, format: "gif" };
    await mount();
    const gif = screen.getByRole("button", { name: "GIF" }) as HTMLButtonElement;
    expect(gif.disabled).toBe(true);
    expect(gif.title).toBe("GIFs are kept under 30 s; trim to enable");
    expect(screen.getByText("GIFs are kept under 30 s; trim to enable")).toBeTruthy();
    // A saved GIF choice falls back to MP4 while it can't be one.
    expect(screen.getByRole("button", { name: "MP4" }).getAttribute("aria-pressed")).toBe("true");
    await act(async () => {
      fireEvent.click(gif);
    });
    expect(gif.getAttribute("aria-pressed")).toBe("false");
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
    // No mic, so nothing to say about sound.
    expect(screen.queryByText("GIF has no sound")).toBeNull();
  });

  it("gif_with_mic_says_no_sound", async () => {
    init = { ...INIT, mic: true };
    await mount();
    expect(screen.queryByText("GIF has no sound")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "GIF" }));
    });
    expect(screen.getByText("GIF has no sound")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "MP4" }));
    });
    expect(screen.queryByText("GIF has no sound")).toBeNull();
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

  it("done_sends_format_and_goes_to_then_closes", async () => {
    await mount();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "GIF" }));
      fireEvent.click(screen.getByRole("radio", { name: /Downloads/ }));
    });
    await key("Enter");
    expect(calls("recording_done")).toEqual([["recording_done", { format: "gif", goesTo: "folder" }]]);
    // Rust closes the window; the page goes quiet at once.
    expect(screen.queryByRole("button", { name: /Done/ })).toBeNull();
    await key("Enter");
    expect(calls("recording_done")).toHaveLength(1);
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
    expect(screen.getByText("0:03.2 – 0:18.6")).toBeTruthy();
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
    const order = vi.mocked(invoke).mock.calls.map(([c]) => c).filter((c) => c !== "recording_editor_init");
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
    expect(start.getAttribute("aria-valuenow")).toBe("0");
  });

  it("done_waits_for_the_trim_to_be_saved", async () => {
    await mount();
    await key("ArrowRight", screen.getByRole("slider", { name: "Trim start" }));
    await key("Enter");
    const order = vi.mocked(invoke).mock.calls.map(([c]) => c).filter((c) => c !== "recording_editor_init");
    expect(order).toEqual(["recording_set_trim", "recording_done"]);
  });
});
