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
  useEffect(() => {
    const v = video.current;
    if (!live || !v) return;
    const loud = keepSilent(v);
    const start = () => {
      stop();
      const c = ctx.current;
      const b = buffer.current;
      if (!c || !b || v.paused) return;
      void c.resume();
      const at = v.currentTime;
      if (at >= b.duration) return;
      const n = c.createBufferSource();
      n.buffer = b;
      n.connect(c.destination);
      n.start(0, at);
      node.current = n;
    };
    // The output starts on the first press anywhere, before the first play needs it.
    const warm = () => void ctx.current?.resume();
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
  }, [live, video]);

  return { separate: live };
}

/** The level scale of the waveform lanes (Rust's `wave_level_of_db`): −60 dB is 0, −6 dB is 255. */
const WAVE_FLOOR_DB = -60;
const WAVE_FULL_DB = -6;

/**
 * A decoded sound's waveform levels, as the app's `levels.bin` holds the mic's: one per `slotMs`
 * of sound, the loudest sample over all channels in dBFS, −60…−6 dB mapped to 0…255.
 */
export function levelsOf(buffer: AudioBuffer, slotMs = 50): number[] {
  const per = Math.max(1, Math.round((buffer.sampleRate * slotMs) / 1000));
  const n = Math.ceil(buffer.length / per);
  const peaks = new Array<number>(n).fill(0);
  for (let c = 0; c < buffer.numberOfChannels; c++) {
    const d = buffer.getChannelData(c);
    for (let i = 0; i < d.length; i++) {
      const a = Math.abs(d[i]);
      const s = (i / per) | 0;
      if (a > peaks[s]) peaks[s] = a;
    }
  }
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
      setLevels({ mic: levelsOf(mic), computer: levelsOf(computer) });
      setReady(true);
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
  useEffect(() => {
    const v = video.current;
    if (!loading || !v) return;
    return keepSilent(v);
  }, [loading, video]);

  // A mute is heard at once.
  useEffect(() => {
    const g = gains.current;
    if (!g) return;
    g.mic.gain.value = muted.mic ? 0 : 1;
    g.computer.gain.value = muted.computer ? 0 : 1;
  }, [ready, muted.mic, muted.computer]);

  // Follow the video: muted, and both start where its picture does.
  useEffect(() => {
    const v = video.current;
    if (!ready || !v) return;
    const loud = keepSilent(v);
    const start = () => {
      stop();
      const c = ctx.current;
      const b = buffers.current;
      const g = gains.current;
      if (!c || !b || !g || v.paused) return;
      void c.resume();
      const at = v.currentTime;
      for (const which of ["mic", "computer"] as const) {
        if (at >= b[which].duration) continue;
        const n = c.createBufferSource();
        n.buffer = b[which];
        n.connect(g[which]);
        n.start(0, at);
        nodes.current.push(n);
      }
    };
    const warm = () => void ctx.current?.resume();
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
  }, [ready, video]);

  return { ready, failed, levels };
}
