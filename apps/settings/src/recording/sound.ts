import { useEffect, useRef, useState, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";

/**
 * Keeps the `<video>` silent while Web Audio plays its sound: muted and at volume 0, put back
 * whenever anything changes either. WebKitGTK unmutes a muted `<video>` by itself as its audio
 * output starts (no script sets it; a `volumechange` follows `playing`), which played the take's
 * whole mix, a muted source in it, beside the sidecars. Returns the undo: unmuted, full volume.
 */
function keepSilent(v: HTMLVideoElement): () => void {
  const hush = () => {
    if (!v.muted) v.muted = true;
    if (v.volume !== 0) v.volume = 0;
  };
  hush();
  v.addEventListener("volumechange", hush);
  return () => {
    v.removeEventListener("volumechange", hush);
    v.muted = false;
    v.volume = 1;
  };
}

/**
 * The `<video>` element once it is mounted, as state: the hooks below act on it when it appears
 * (or is replaced), not only when their own inputs change. A ref alone raises no render.
 */
function useVideoElement(video: RefObject<HTMLVideoElement | null>): HTMLVideoElement | null {
  const [el, setEl] = useState<HTMLVideoElement | null>(null);
  useEffect(() => {
    if (video.current !== el) setEl(video.current);
  });
  return el;
}

/**
 * While `active`: keeps the video silent and calls `play` (the sound's start, at the video's
 * time) whenever its picture starts moving, `stop` on pause and seek, and warms the audio
 * output on the first press anywhere so the first play needs no wait. Everything is undone, the
 * video unmuted again, when `active` ends or the video goes.
 */
function useFollowVideo(
  video: RefObject<HTMLVideoElement | null>,
  active: boolean,
  hooks: { play: (v: HTMLVideoElement) => void; stop: () => void; warm: () => void },
) {
  const el = useVideoElement(video);
  const latest = useRef(hooks);
  latest.current = hooks;
  useEffect(() => {
    const v = el;
    if (!active || !v) return;
    const loud = keepSilent(v);
    const stop = () => latest.current.stop();
    const start = () => {
      stop();
      if (!v.paused) latest.current.play(v);
    };
    const warm = () => latest.current.warm();
    v.addEventListener("playing", start);
    v.addEventListener("seeked", start);
    v.addEventListener("pause", stop);
    v.addEventListener("seeking", stop);
    v.addEventListener("ended", stop);
    window.addEventListener("pointerdown", warm, true);
    window.addEventListener("keydown", warm, true);
    if (!v.paused) start();
    return () => {
      v.removeEventListener("playing", start);
      v.removeEventListener("seeked", start);
      v.removeEventListener("pause", stop);
      v.removeEventListener("seeking", stop);
      v.removeEventListener("ended", stop);
      window.removeEventListener("pointerdown", warm, true);
      window.removeEventListener("keydown", warm, true);
      stop();
      loud();
    };
  }, [active, el]);
}

/**
 * The editor's sound, played beside a muted `<video>`.
 *
 * A `<video>` with sound holds its picture while the audio output starts, on every play: about
 * 0.2 s at the start and again near 0.2–0.4 s (WebKit; Safari does the same, and the same take
 * without its sound, or muted, never stops). So when the take has the mic and the app can give
 * its sound alone (`recording_editor_audio`), the video plays muted and the sound comes from
 * Web Audio, started at the video's time whenever its picture starts moving, and stopped on
 * pause and seek. Until then, or when any of that fails, the video plays its own sound.
 */
export function useSeparateSound(video: RefObject<HTMLVideoElement | null>, wanted: boolean, takeId?: string) {
  const [ready, setReady] = useState(false);
  const ctx = useRef<AudioContext | null>(null);
  const buffer = useRef<AudioBuffer | null>(null);
  const node = useRef<AudioBufferSourceNode | null>(null);

  const stop = () => {
    const n = node.current;
    node.current = null;
    if (!n) return;
    try {
      n.stop();
    } catch {
      /* not started */
    }
    n.disconnect();
  };

  // Fetch and decode the take's sound, once per take.
  useEffect(() => {
    setReady(false);
    if (!wanted || typeof AudioContext === "undefined") return;
    let gone = false;
    const c = new AudioContext();
    ctx.current = c;
    (async () => {
      const url = await invoke<string | null>("recording_editor_audio");
      if (!url || gone) return;
      const res = await fetch(url);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const b = await c.decodeAudioData(await res.arrayBuffer());
      if (gone) return;
      buffer.current = b;
      setReady(true);
    })().catch((e) => console.warn("editor sound: playing the video's own", e));
    return () => {
      gone = true;
      stop();
      buffer.current = null;
      ctx.current = null;
      void c.close().catch(() => {});
    };
  }, [wanted, takeId]);

  // Follow the video: muted, and the sound starts where its picture does. Keyed on `wanted`
  // too, so letting go (to the sidecars) unmutes and stops in the same commit, before the
  // sidecars mute the video again, never a commit later.
  const live = ready && wanted;
  useFollowVideo(video, live, {
    play: (v) => {
      const c = ctx.current;
      const b = buffer.current;
      if (!c || !b) return;
      void c.resume();
      const at = v.currentTime;
      if (at >= b.duration) return;
      const n = c.createBufferSource();
      n.buffer = b;
      n.connect(c.destination);
      n.start(0, at);
      node.current = n;
    },
    stop,
    warm: () => void ctx.current?.resume(),
  });

  return { separate: live };
}

/** The level scale of the waveform lanes (Rust's `wave_level_of_db`): −60 dB is 0, −6 dB is 255. */
const WAVE_FLOOR_DB = -60;
const WAVE_FULL_DB = -6;

/**
 * A decoded sound's waveform levels, as the app's `levels.bin` holds the mic's: one per `slotMs`
 * of sound, the loudest sample over all channels in dBFS, −60…−6 dB mapped to 0…255. A peak, not
 * an RMS, on both editor lanes: the mic's `levels.bin` is a peak per slot too (the meter's
 * reading), so the two lanes read on one scale and a quiet source isn't drawn flatter than the
 * other. */
export function levelsOf(buffer: AudioBuffer, slotMs = 50): number[] {
  const per = slotLength(buffer, slotMs);
  const peaks = new Array<number>(Math.ceil(buffer.length / per)).fill(0);
  for (let c = 0; c < buffer.numberOfChannels; c++) peakInto(peaks, buffer.getChannelData(c), per, 0, buffer.length);
  return toLevels(peaks);
}

/**
 * `levelsOf` without holding the main thread on a long take: the samples are scanned `chunk` at a
 * time with a turn handed back between (a short sound is done without waiting). `null` when
 * `abandoned()` says so between chunks.
 */
export async function levelsOfAsync(
  buffer: AudioBuffer,
  slotMs = 50,
  chunk = 1 << 20,
  abandoned: () => boolean = () => false,
): Promise<number[] | null> {
  const per = slotLength(buffer, slotMs);
  const peaks = new Array<number>(Math.ceil(buffer.length / per)).fill(0);
  // A multiple of the slot, so a chunk never splits one.
  const step = Math.max(per, Math.floor(chunk / per) * per);
  for (let c = 0; c < buffer.numberOfChannels; c++) {
    const d = buffer.getChannelData(c);
    for (let from = 0; from < d.length; from += step) {
      if (from > 0) {
        await new Promise<void>((r) => setTimeout(r, 0));
        if (abandoned()) return null;
      }
      peakInto(peaks, d, per, from, Math.min(d.length, from + step));
    }
  }
  return toLevels(peaks);
}

const slotLength = (b: AudioBuffer, slotMs: number) => Math.max(1, Math.round((b.sampleRate * slotMs) / 1000));

function peakInto(peaks: number[], d: Float32Array, per: number, from: number, to: number) {
  for (let i = from; i < to; i++) {
    const a = Math.abs(d[i]);
    const s = (i / per) | 0;
    if (a > peaks[s]) peaks[s] = a;
  }
}

function toLevels(peaks: number[]): number[] {
  return peaks.map((p) => {
    if (!(p > 0)) return 0;
    const db = 20 * Math.log10(p);
    const x = Math.max(0, Math.min(1, (db - WAVE_FLOOR_DB) / (WAVE_FULL_DB - WAVE_FLOOR_DB)));
    return Math.round(x * 255);
  });
}

type Pair<T> = { mic: T; computer: T };

/**
 * The mic and computer audio of a take that has both apart (its sidecars), played beside the
 * muted `<video>` as `useSeparateSound` plays the take's sound: both start together at the
 * video's time, each through its own gain, which a mute sets to 0 at once, playing or not.
 * Their levels draw the editor's two lanes. `failed` when either can't be fetched or decoded
 * (or there is no Web Audio): the editor then plays the take's own sound. While they load the
 * video stays muted: a moment of silence, never the take's whole mix with a muted source in it.
 */
export function useSidecarSound(
  video: RefObject<HTMLVideoElement | null>,
  urls: Pair<string> | null,
  muted: Pair<boolean>,
): { ready: boolean; failed: boolean; levels: Pair<number[]> | null } {
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const [levels, setLevels] = useState<Pair<number[]> | null>(null);
  const ctx = useRef<AudioContext | null>(null);
  const buffers = useRef<Pair<AudioBuffer> | null>(null);
  const gains = useRef<Pair<GainNode> | null>(null);
  const nodes = useRef<AudioBufferSourceNode[]>([]);
  const mutedRef = useRef(muted);
  mutedRef.current = muted;

  const stop = () => {
    const ns = nodes.current;
    nodes.current = [];
    for (const n of ns) {
      try {
        n.stop();
      } catch {
        /* not started */
      }
      n.disconnect();
    }
  };

  const micUrl = urls?.mic;
  const computerUrl = urls?.computer;
  // Fetch and decode both, once per pair.
  useEffect(() => {
    setReady(false);
    setFailed(false);
    setLevels(null);
    if (!micUrl || !computerUrl) return;
    if (typeof AudioContext === "undefined") {
      setFailed(true);
      return;
    }
    let gone = false;
    const c = new AudioContext();
    ctx.current = c;
    const load = async (url: string) => {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return c.decodeAudioData(await res.arrayBuffer());
    };
    (async () => {
      const [mic, computer] = await Promise.all([load(micUrl), load(computerUrl)]);
      if (gone) return;
      const gain = (muted: boolean) => {
        const g = c.createGain();
        g.gain.value = muted ? 0 : 1;
        g.connect(c.destination);
        return g;
      };
      buffers.current = { mic, computer };
      gains.current = { mic: gain(mutedRef.current.mic), computer: gain(mutedRef.current.computer) };
      setReady(true);
      // After the sound is ready: a long take's scan goes in chunks and plays meanwhile.
      const [lm, lc] = await Promise.all([
        levelsOfAsync(mic, 50, undefined, () => gone),
        levelsOfAsync(computer, 50, undefined, () => gone),
      ]);
      if (!gone && lm && lc) setLevels({ mic: lm, computer: lc });
    })().catch((e) => {
      console.warn("editor sound: the sidecars can't be played, playing the take's", e);
      if (!gone) setFailed(true);
    });
    return () => {
      gone = true;
      stop();
      gains.current?.mic.disconnect();
      gains.current?.computer.disconnect();
      gains.current = null;
      buffers.current = null;
      ctx.current = null;
      void c.close().catch(() => {});
    };
  }, [micUrl, computerUrl]);

  // Loading: the video makes no sound of its own meanwhile (a saved mute must not be heard).
  const loading = !!micUrl && !!computerUrl && !ready && !failed;
  const el = useVideoElement(video);
  useEffect(() => {
    if (!loading || !el) return;
    return keepSilent(el);
  }, [loading, el]);

  // A mute is heard at once.
  useEffect(() => {
    const g = gains.current;
    if (!g) return;
    g.mic.gain.value = muted.mic ? 0 : 1;
    g.computer.gain.value = muted.computer ? 0 : 1;
  }, [ready, muted.mic, muted.computer]);

  // Follow the video: muted, and both start where its picture does.
  useFollowVideo(video, ready, {
    play: (v) => {
      const c = ctx.current;
      const b = buffers.current;
      const g = gains.current;
      if (!c || !b || !g) return;
      void c.resume();
      const at = v.currentTime;
      // One context time for both, so they can't start apart.
      const when = c.currentTime;
      for (const which of ["mic", "computer"] as const) {
        if (at >= b[which].duration) continue;
        const n = c.createBufferSource();
        n.buffer = b[which];
        n.connect(g[which]);
        n.start(when, at);
        nodes.current.push(n);
      }
    },
    stop,
    warm: () => void ctx.current?.resume(),
  });

  return { ready, failed, levels };
}
