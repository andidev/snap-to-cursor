import { useEffect, useRef, useState, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";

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

  // Follow the video: muted, and the sound starts where its picture does.
  useEffect(() => {
    const v = video.current;
    if (!ready || !v) return;
    v.muted = true;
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
      v.muted = false;
    };
  }, [ready, video]);

  return { separate: ready };
}
