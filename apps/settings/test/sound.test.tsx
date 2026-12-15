import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { levelsOf, levelsOfAsync, useSeparateSound, useSidecarSound } from "../src/recording/sound";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

/** What the fake audio engine did: sources started (at what offset) and stopped. */
let started: number[] = [];
/** The context time each source was told to start at. */
let whens: number[] = [];
let stopped = 0;
let resumed = 0;
let closed = 0;

/** The gain nodes made, in order, each with where its sources went. */
let gains: FakeGain[] = [];
class FakeGain {
  gain = { value: 1 };
  sources: FakeSource[] = [];
  connect() {}
  disconnect() {}
}
class FakeSource {
  buffer: unknown = null;
  connect(to: unknown) {
    if (to instanceof FakeGain) to.sources.push(this);
  }
  disconnect() {}
  start(when: number, offset: number) {
    whens.push(when);
    started.push(offset);
  }
  stop() {
    stopped += 1;
  }
}
class FakeContext {
  destination = {};
  currentTime = 0;
  createBufferSource() {
    return new FakeSource();
  }
  createGain() {
    const g = new FakeGain();
    gains.push(g);
    return g;
  }
  async decodeAudioData() {
    return fakeBuffer([new Float32Array(48_000 * 10)]);
  }
  async resume() {
    resumed += 1;
  }
  async close() {
    closed += 1;
  }
}

/** An `AudioBuffer` of these channels at 48 kHz. */
function fakeBuffer(channels: Float32Array[], sampleRate = 48_000) {
  return {
    duration: channels[0].length / sampleRate,
    length: channels[0].length,
    sampleRate,
    numberOfChannels: channels.length,
    getChannelData: (i: number) => channels[i],
  } as unknown as AudioBuffer;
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
/** What WebKitGTK does as a muted video's audio output starts: unmuted, no script involved. */
const webkitUnmutes = async () => {
  video!.muted = false;
  video!.volume = 1;
  await fire("volumechange");
};

beforeEach(() => {
  started = [];
  video = null;
  whens = [];
  gains = [];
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

  it("the_video_unmuting_itself_is_silenced_again", async () => {
    render(<Editor wanted />);
    await settle();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    paused = false;
    await fire("playing");
    // WebKitGTK unmutes the video by itself as its audio output starts.
    await webkitUnmutes();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    // Let go: its own sound again, at full volume.
    const v = video!;
    cleanup();
    expect([v.muted, v.volume]).toEqual([false, 1]);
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

const URLS = { mic: "rec://localhost/rec_abc/mic.m4a", computer: "rec://localhost/rec_abc/computer.m4a" };
let sidecar: ReturnType<typeof useSidecarSound> | null = null;
function Sidecars({ urls, muted, withVideo = true }: { urls: typeof URLS | null; muted: { mic: boolean; computer: boolean }; withVideo?: boolean }) {
  const ref = useRef<HTMLVideoElement>(null);
  sidecar = useSidecarSound(ref, urls, muted);
  return withVideo ? <video ref={(v) => { ref.current = v; video = v; }} /> : null;
}

describe("levels of a decoded sound", () => {
  it("levels_of_a_loud_slot_then_silence", () => {
    // 50 ms at −6 dBFS on the second channel only, then 150 ms of silence: 50 ms slots.
    const loud = new Float32Array(9_600);
    loud.fill(0.5011872, 0, 2_400);
    const b = fakeBuffer([new Float32Array(9_600), loud]);
    expect(levelsOf(b)).toEqual([255, 0, 0, 0]);
    // −30 dBFS: 30 of the 54 dB up.
    const mid = new Float32Array(2_400).fill(10 ** (-30 / 20));
    expect(levelsOf(fakeBuffer([mid]))).toEqual([142]);
  });
});

describe("levels computed in chunks", () => {
  it("levels_of_async_matches_levels_of_and_yields_on_long_sounds", async () => {
    const d = new Float32Array(48_000 * 3);
    for (let i = 0; i < d.length; i += 7) d[i] = ((i % 1000) + 1) / 1000;
    const b = fakeBuffer([d, new Float32Array(d.length).fill(0.01)]);
    expect(await levelsOfAsync(b, 50, 20_000)).toEqual(levelsOf(b));
    // Gone between chunks: stops early.
    let calls = 0;
    const r = await levelsOfAsync(b, 50, 20_000, () => ++calls > 1);
    expect(r).toBeNull();
  });
});

describe("the mic and computer sidecars", () => {
  it("both_start_at_one_context_time", async () => {
    render(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} />);
    await settle();
    paused = false;
    video!.currentTime = 1;
    await fire("playing");
    expect(whens).toHaveLength(2);
    expect(whens[0]).toBe(whens[1]);
  });

  it("the_loading_mute_holds_when_the_video_mounts_after_the_sidecars", async () => {
    let fail = () => {};
    const late = new Promise<never>((_, no) => (fail = () => no(new Error("gone"))));
    vi.stubGlobal("fetch", vi.fn(() => late));
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const { rerender } = render(<Sidecars urls={URLS} muted={{ mic: true, computer: false }} withVideo={false} />);
    await settle();
    expect(video).toBeNull();
    rerender(<Sidecars urls={URLS} muted={{ mic: true, computer: false }} />);
    await settle();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    await webkitUnmutes();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    fail();
    await settle();
    expect([video!.muted, video!.volume]).toEqual([false, 1]);
  });

  it("a_video_mounting_after_they_are_ready_still_follows", async () => {
    const { rerender } = render(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} withVideo={false} />);
    await settle();
    expect(sidecar!.ready).toBe(true);
    rerender(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} />);
    await settle();
    expect(video!.muted).toBe(true);
    paused = false;
    video!.currentTime = 2;
    await fire("playing");
    expect(started).toEqual([2, 2]);
  });

  it("plays_both_from_the_videos_time_and_a_mute_silences_its_own_at_once", async () => {
    const { rerender } = render(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} />);
    await settle();
    expect(fetch).toHaveBeenCalledWith(URLS.mic);
    expect(fetch).toHaveBeenCalledWith(URLS.computer);
    expect(invoke).not.toHaveBeenCalledWith("recording_editor_audio");
    expect(sidecar!.ready).toBe(true);
    expect(sidecar!.levels!.mic).toHaveLength(200);
    expect(sidecar!.levels!.computer).toHaveLength(200);
    expect(video!.muted).toBe(true);
    expect(gains).toHaveLength(2);
    paused = false;
    video!.currentTime = 2.5;
    await fire("playing");
    expect(started).toEqual([2.5, 2.5]);
    expect(gains[0].sources).toHaveLength(1);
    expect(gains[1].sources).toHaveLength(1);
    expect(gains.map((g) => g.gain.value)).toEqual([1, 1]);
    // Muted while playing: its gain is 0 now, the other plays on, nothing restarts.
    rerender(<Sidecars urls={URLS} muted={{ mic: false, computer: true }} />);
    await settle();
    expect(gains.map((g) => g.gain.value)).toEqual([1, 0]);
    expect(started).toHaveLength(2);
    await fire("pause");
    expect(stopped).toBe(2);
    cleanup();
    expect(closed).toBe(1);
  });

  it("a_muted_source_stays_silent_when_the_video_unmutes_itself", async () => {
    render(<Sidecars urls={URLS} muted={{ mic: false, computer: true }} />);
    await settle();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    paused = false;
    await fire("playing");
    // WebKitGTK unmutes the video by itself: the take's mix, the muted computer audio in it,
    // must not be heard beside the sidecars.
    await webkitUnmutes();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    expect(gains.map((g) => g.gain.value)).toEqual([1, 0]);
    const v = video!;
    cleanup();
    expect([v.muted, v.volume]).toEqual([false, 1]);
  });

  it("a_saved_mute_is_silent_from_the_start", async () => {
    render(<Sidecars urls={URLS} muted={{ mic: true, computer: false }} />);
    await settle();
    expect(gains.map((g) => g.gain.value)).toEqual([0, 1]);
  });

  it("without_sidecars_it_does_nothing", async () => {
    render(<Sidecars urls={null} muted={{ mic: false, computer: false }} />);
    await settle();
    expect(fetch).not.toHaveBeenCalled();
    expect(sidecar).toEqual({ ready: false, failed: false, levels: null });
    expect(video!.muted).toBe(false);
  });

  it("a_sidecar_that_cant_be_read_is_not_ready", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.stubGlobal("fetch", vi.fn(async (url: string) => (url === URLS.computer ? { ok: false, status: 404 } : { ok: true, arrayBuffer: async () => new ArrayBuffer(8) })));
    render(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} />);
    await settle();
    expect(sidecar).toEqual({ ready: false, failed: true, levels: null });
    expect(video!.muted).toBe(false);
    cleanup();
    // One that fetches but can't be decoded: the same.
    vi.stubGlobal("fetch", vi.fn(async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) })));
    vi.spyOn(FakeContext.prototype, "decodeAudioData").mockRejectedValue(new Error("bad"));
    render(<Sidecars urls={URLS} muted={{ mic: false, computer: false }} />);
    await settle();
    expect(sidecar).toEqual({ ready: false, failed: true, levels: null });
  });

  it("while_they_load_the_video_stays_muted_then_unmutes_if_they_fail", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    let fail = () => {};
    const late = new Promise<never>((_, no) => (fail = () => no(new Error("gone"))));
    vi.stubGlobal("fetch", vi.fn(() => late));
    render(<Sidecars urls={URLS} muted={{ mic: true, computer: false }} />);
    await settle();
    // Not ready yet: silence, never the take's whole mix.
    expect(sidecar).toEqual({ ready: false, failed: false, levels: null });
    expect(video!.muted).toBe(true);
    await webkitUnmutes();
    expect([video!.muted, video!.volume]).toEqual([true, 0]);
    fail();
    await settle();
    expect(sidecar).toEqual({ ready: false, failed: true, levels: null });
    expect([video!.muted, video!.volume]).toEqual([false, 1]);
  });
});

describe("the take's sound handing over to the sidecars", () => {
  function Both() {
    const ref = useRef<HTMLVideoElement>(null);
    sidecar = useSidecarSound(ref, URLS, { mic: false, computer: false });
    // The take's own sound wanted until the sidecars are ready (the editor wants it only
    // without sidecars or when they fail; this is the handover should both ever be live).
    useSeparateSound(ref, !sidecar.ready, "abc");
    return <video ref={(v) => { ref.current = v; video = v; }} />;
  }

  it("the_takes_sound_ready_first_stops_and_the_video_stays_muted", async () => {
    // The sidecars come late: the take's sound is ready and playing before them.
    let release = () => {};
    const late = new Promise<void>((r) => (release = r));
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => {
        if (url === URLS.mic || url === URLS.computer) await late;
        return { ok: true, arrayBuffer: async () => new ArrayBuffer(8) };
      }),
    );
    render(<Both />);
    await settle();
    expect(sidecar!.ready).toBe(false);
    expect(video!.muted).toBe(true);
    paused = false;
    video!.currentTime = 1;
    await fire("playing");
    expect(started).toEqual([1]);
    release();
    await settle();
    await settle();
    expect(sidecar!.ready).toBe(true);
    // The take's own source stopped; both sidecars play; the video makes no sound of its own.
    expect(stopped).toBe(1);
    expect(started).toEqual([1, 1, 1]);
    expect(video!.muted).toBe(true);
  });
});
