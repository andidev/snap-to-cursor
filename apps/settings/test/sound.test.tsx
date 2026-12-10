import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useSeparateSound } from "../src/recording/sound";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

/** What the fake audio engine did: sources started (at what offset) and stopped. */
let started: number[] = [];
let stopped = 0;
let resumed = 0;
let closed = 0;

class FakeSource {
  buffer: unknown = null;
  connect() {}
  disconnect() {}
  start(_when: number, offset: number) {
    started.push(offset);
  }
  stop() {
    stopped += 1;
  }
}
class FakeContext {
  destination = {};
  createBufferSource() {
    return new FakeSource();
  }
  async decodeAudioData() {
    return { duration: 10 };
  }
  async resume() {
    resumed += 1;
  }
  async close() {
    closed += 1;
  }
}

let video: HTMLVideoElement | null = null;
let paused = true;
function Editor({ wanted }: { wanted: boolean }) {
  const ref = useRef<HTMLVideoElement>(null);
  useSeparateSound(ref, wanted, "abc");
  return <video ref={(v) => { ref.current = v; video = v; }} />;
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 6; i++) await Promise.resolve();
  });
}
const fire = async (type: string) => {
  await act(async () => {
    video!.dispatchEvent(new Event(type));
  });
};

beforeEach(() => {
  started = [];
  stopped = resumed = closed = 0;
  paused = true;
  vi.stubGlobal("AudioContext", FakeContext);
  vi.stubGlobal("fetch", vi.fn(async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) })));
  vi.mocked(invoke).mockImplementation(async (cmd: string) =>
    cmd === "recording_editor_audio" ? "rec://localhost/rec_abc/audio.m4a" : null,
  );
  vi.spyOn(HTMLMediaElement.prototype, "paused", "get").mockImplementation(() => paused);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the editor's sound beside the muted video", () => {
  it("plays_from_the_videos_time_and_stops_on_pause_and_seek", async () => {
    render(<Editor wanted />);
    await settle();
    expect(fetch).toHaveBeenCalledWith("rec://localhost/rec_abc/audio.m4a");
    expect(video!.muted).toBe(true);
    paused = false;
    video!.currentTime = 2.5;
    await fire("playing");
    expect(started).toEqual([2.5]);
    expect(resumed).toBeGreaterThan(0);
    // A seek while playing: silent until the picture is there, then from the new time.
    await fire("seeking");
    expect(stopped).toBe(1);
    video!.currentTime = 6;
    await fire("seeked");
    expect(started).toEqual([2.5, 6]);
    paused = true;
    await fire("pause");
    expect(stopped).toBe(2);
    // A seek while paused starts nothing.
    await fire("seeked");
    expect(started).toHaveLength(2);
    cleanup();
    expect(closed).toBe(1);
  });

  it("without_the_mic_or_the_sound_file_the_video_plays_its_own", async () => {
    render(<Editor wanted={false} />);
    await settle();
    expect(invoke).not.toHaveBeenCalled();
    expect(video!.muted).toBe(false);
    cleanup();
    vi.mocked(invoke).mockResolvedValue(null);
    render(<Editor wanted />);
    await settle();
    expect(fetch).not.toHaveBeenCalled();
    expect(video!.muted).toBe(false);
    cleanup();
    // The sound can't be read: the video's own as well.
    vi.mocked(invoke).mockResolvedValue("rec://localhost/rec_abc/audio.m4a");
    vi.stubGlobal("fetch", vi.fn(async () => ({ ok: false, status: 404 })));
    vi.spyOn(console, "warn").mockImplementation(() => {});
    render(<Editor wanted />);
    await settle();
    expect(video!.muted).toBe(false);
  });
});
