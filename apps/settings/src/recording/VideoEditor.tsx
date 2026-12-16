import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { useClickKeepsFocus } from "../clickFocus";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { BAR_ROOM_PT, BarDivider, barTip, DARK_PILL, DoneButton, EDITOR_BACKDROP, EditorChrome, FrostedBar, TITLE_PT, TOOL_GROUP, toolButton } from "../screenshot/FrostedBar";
import { modPrefix } from "../screenshot/platform";
import { useSeparateSound, useSidecarSound } from "./sound";
import { HudToggle, I } from "./state";
import { clampTrim, estimateBytes, fmtTenths, formatEstimate, formatRange, MAX_GIF_MS, MIN_KEPT_MS, type Format } from "./trim";
import { rich } from "@snaptocursor/i18n";
import { useT } from "../i18n";

/** `recording_editor_init`: the session's take, and what the page needs beside it. */
export interface EditorView {
  id: string;
  /** take.mov's absolute path. */
  take: string;
  duration_ms: number;
  trim: { start_ms: number; end_ms: number };
  /** Opened again from Edit Last Capture: Esc closes it and deletes nothing. */
  reopened: boolean;
  mic: boolean;
  /** A GIF can be made: false for a video that isn't a screen recording (a phone's). */
  gif: boolean;
  /** `rec://localhost/rec_<id>/take.mov`. */
  video_url: string | null;
  /** The take's pixels (0 when unknown). */
  width: number;
  height: number;
  /** take.mov's size on disk (0 when unknown), for the MP4 estimate. */
  take_bytes: number;
  format: Format;
  folder_name: string;
  /** Reopened after a failed export: its cause, for the red pill. */
  failed: string | null;
  /** What the export container is called: "WebM" when there is no H.264 encoder (absent: MP4). */
  video_label?: string;
  /** The mic's level, 0–255 per `LEVEL_SLOT_MS` of take time; empty without the mic. */
  levels?: number[];
  /** The take's mic and computer audio apart (`rec://` URLs), when it has both; else null. */
  sidecars?: Muted<string> | null;
  /** What is left out of the export (saved with the take). */
  muted?: Muted<boolean>;
}

/** One value for each source of a take with both. */
type Muted<T> = { mic: T; computer: T };
const NONE_MUTED: Muted<boolean> = { mic: false, computer: false };

interface Trim {
  start: number;
  end: number;
}

const ESC_AGAIN_EVENT = "recording://esc-again";
/** How long the "Press Esc again" warning shows: Rust's `ESC_AGAIN_MS`, after which Esc asks again. */
const ESC_AGAIN_MS = 3000;
/** How long the Discard button waits, red, for the click that confirms. */
const DISCARD_ASK_MS = 3000;
const FINISH_REQUEST_EVENT = "recording://finish-request";
/** The app wrote the take's per-source sound files (after Stop, in the background). */
const SIDECARS_EVENT = "recording://sidecars";
/** Room above the video, under it before the filmstrip, and kept clear for the bar, in points. */
const TOP_PT = 22 + TITLE_PT;
/** Room for the play head's time and the kept length's tag above the frames. */
const FILM_GAP_PT = 40;
const SIDE_PT = 24;
/** The filmstrip: its thumbnails' height, the labels' row under it, and its widest. */
const THUMB_H = 52;
const LABELS_H = 32;
const STRIP_MAX_W = 640;
/** The mic's waveform lane under the frames (two lanes with computer audio), and the gap above each. */
const WAVE_H = 28;
const WAVE_GAP = 4;
/** Room left of the lanes for their mute buttons (and as much right, to stay centred). */
const LANE_BTN_PT = 34;
/** One mic level per this much take time (Rust's `LEVEL_SLOT_MS`). */
const LEVEL_SLOT_MS = 50;
/** A trim handle's arrow-key step, and with Shift, in ms. */
const STEP_MS = 100;
const BIG_STEP_MS = 1000;
/** ← and → on the play head: one frame of the take (30 fps), or 1 s with Shift. */
const FRAME_MS = 1000 / 30;
/** The play head's time shows unless it sits this near a handle, whose own time shows. */
const AT_HANDLE_MS = 50;
/** A click's play or pause sign, grown and faded (`--animate-play-flash`). */
const PLAY_FLASH_MS = 500;
/** While playing, the pause sign under a pointer that has rested this long goes. */
const PAUSE_IDLE_MS = 2000;

/** The OS asks for less motion: a click's sign doesn't flash. */
const lessMotion = () => !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/**
 * The editor in video mode, after a recording stops: the take plays on the stage (click it or
 * press Space), the filmstrip below trims it, and the frosted bar picks MP4 | GIF and where it
 * goes. Done hands both to the app, which closes the window and exports in the background;
 * Esc (or the close button) asks the app, which may want a second Esc first.
 */
export default function VideoEditor() {
  const t = useT();
  const [init, setInit] = useState<EditorView | null>(null);
  const [trim, setTrimState] = useState<Trim>({ start: 0, end: 0 });
  const trimRef = useRef(trim);
  trimRef.current = trim;
  const [format, setFormat] = useState<Format>("mp4");
  const [playing, setPlaying] = useState(false);
  /**
   * The sign of what a click or Space just did ("play" or "pause"), flashed over the stage;
   * `n` restarts its animation on a quick second toggle.
   */
  const [flash, setFlash] = useState<{ icon: "play" | "pause"; n: number } | null>(null);
  const flashTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** The pointer moves over the stage while it plays: the pause sign shows until it rests. */
  const [hoverPause, setHoverPause] = useState(false);
  const idleTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** The pointer is over the filmstrip: the play sign keeps off the frame it shows. */
  const [onStrip, setOnStrip] = useState(false);
  /** A handle or the frames are pressed: the play sign stays away until let go, wherever the pointer goes. */
  const [stripHeld, setStripHeld] = useState(false);
  useEffect(
    () => () => {
      clearTimeout(flashTimer.current);
      clearTimeout(idleTimer.current);
    },
    [],
  );
  const [playhead, setPlayhead] = useState(0);
  const playheadRef = useRef(0);
  playheadRef.current = playhead;
  /** Trims to go back to (⌘Z) and forward again (⇧⌘Z). */
  const undoStack = useRef<Trim[]>([]);
  const redoStack = useRef<Trim[]>([]);
  /** The trim a handle drag started from, for its undo. */
  const dragFrom = useRef<Trim | null>(null);

  const [escArmed, setEscArmed] = useState(false);
  const escTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Rust asked for a second Esc: the warning shows for as long as one counts. */
  const armEsc = useCallback(() => {
    setEscArmed(true);
    if (escTimer.current) clearTimeout(escTimer.current);
    escTimer.current = setTimeout(() => setEscArmed(false), ESC_AGAIN_MS);
  }, []);
  useEffect(() => () => {
    if (escTimer.current) clearTimeout(escTimer.current);
  }, []);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Done or Esc closed the recording: the app is closing this window. */
  const [gone, setGone] = useState(false);
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const video = useRef<HTMLVideoElement>(null);
  /** The sources left out of the export: shown at once, then saved (and flipped back if refused). */
  const [muted, setMutedState] = useState<Muted<boolean>>(NONE_MUTED);
  const mutedRef = useRef(muted);
  mutedRef.current = muted;
  /** The mutes the app last confirmed (or opened with): what a refused save goes back to. */
  const confirmedMuted = useRef<Muted<boolean>>(NONE_MUTED);
  const sidecars = init?.video_url ? (init.sidecars ?? null) : null;
  // Both sources apart, each with its mute; else the take's sound as one.
  const side = useSidecarSound(video, sidecars, muted);
  /** The files came after the editor opened: the take's sound plays on until they are decoded. */
  const [late, setLate] = useState(false);
  const holding = late && !!sidecars && !side.ready && !side.failed;
  // The take's sound beside the muted video, so its picture doesn't stop as the sound starts.
  // Only without sidecars, or when they fail: never made (nor its whole mix heard) beside them.
  useSeparateSound(video, !!init?.mic && !!init?.video_url && (!sidecars || side.failed || holding), init?.id);
  /** The trims sent to the app, in order; Done waits for the last. */
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const trimSeq = useRef(0);

  useEffect(() => {
    let live = true;
    const ready = invoke<EditorView | null>("recording_editor_init")
      .then((i) => {
        if (!live || !i) return;
        setInit(i);
        setTrimState({ start: i.trim.start_ms, end: i.trim.end_ms });
        setPlayhead(i.trim.start_ms);
        setFormat(i.format);
        setMutedState(i.muted ?? NONE_MUTED);
        confirmedMuted.current = i.muted ?? NONE_MUTED;
        if (i.failed) setError(t("rec-save-failed", { error: i.failed }));
        return i;
      })
      .catch((e) => {
        setError(String(e));
        return null;
      });
    const un = listen(ESC_AGAIN_EVENT, armEsc);
    const finish = listen(FINISH_REQUEST_EVENT, () => void doneRef.current(true));
    // The files came after the editor opened: pick them up, touching nothing else. Asked only
    // once the init is in, so the answer lands on it (not on a null the init then replaces).
    const pickUpSidecars = () => {
      void ready
        .then(() => invoke<Muted<string> | null>("recording_editor_sidecars"))
        .then((sidecars) => {
          if (!live || !sidecars) return;
          setLate(true);
          setInit((i) => i && { ...i, sidecars });
        })
        .catch(() => {});
    };
    const files = listen(SIDECARS_EVENT, pickUpSidecars);
    // A job that ended after the init read but before the listener was set up sent its event
    // to no one: a take that opened without the files asks once now.
    void Promise.all([ready, files]).then(([i]) => {
      if (live && i?.video_url && !i.sidecars) pickUpSidecars();
    });
    const resize = () => setView({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", resize);
    return () => {
      live = false;
      void un.then((f) => f());
      void finish.then((f) => f());
      void files.then((f) => f());
      window.removeEventListener("resize", resize);
    };
  }, []);

  const total = init?.duration_ms ?? 0;
  const kept = trim.end - trim.start;
  // A phone's video has no frames for a GIF; a screen recording's only past 30 s.
  const gifNone = init?.gif === false;
  const gifOff = gifNone || kept > MAX_GIF_MS;
  const gifWhy = gifNone ? t("rec-gif-unavailable") : t("rec-gif-limit");
  const videoLabel = init?.video_label ?? "MP4";
  // A GIF choice (saved, or made before the range grew) can't stand past 30 s, or at all
  // for a video that isn't a screen recording.
  useEffect(() => {
    if (gifOff && format === "gif") setFormat("mp4");
  }, [gifOff, format]);

  // ---- Playing ------------------------------------------------------------------------------

  /**
   * Where playing stops: the kept range's end, or, started past it, the take's end. Set on
   * every play and every jump while playing.
   */
  const stopAtEnd = useRef(true);
  const playFrom = (ms: number) => {
    stopAtEnd.current = ms < trim.end - 50;
  };

  /** Flashes the sign of what a click or Space just did. */
  const flashSign = (icon: "play" | "pause") => {
    if (lessMotion()) return;
    clearTimeout(flashTimer.current);
    setFlash((f) => ({ icon, n: (f?.n ?? 0) + 1 }));
    flashTimer.current = setTimeout(() => setFlash(null), PLAY_FLASH_MS);
  };

  const togglePlay = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (!v.paused) {
      v.pause();
      flashSign("pause");
      return;
    }
    flashSign("play");
    // Plays from the play head, wherever it is; stopped at the kept range's end (or the
    // take's), it starts over from the kept range's start.
    let at = v.currentTime * 1000;
    const atStop = Math.abs(at - trim.end) < 50 || at >= total - 50;
    if (atStop) {
      at = trim.start;
      v.currentTime = at / 1000;
    }
    playFrom(at);
    setPlayhead(at);
    void v.play()?.catch(() => {});
  }, [trim, total]);

  // While playing: the playhead follows, and the kept range's end stops it (when it started
  // before it).
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    const step = () => {
      const v = video.current;
      if (!v) return;
      const at = v.currentTime * 1000;
      if (stopAtEnd.current && at >= trim.end) {
        v.pause();
        v.currentTime = trim.end / 1000;
        setPlayhead(trim.end);
        return;
      }
      setPlayhead(at);
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [playing, trim.end]);

  const seek = (ms: number) => {
    const v = video.current;
    if (v) {
      if (!v.paused) v.pause();
      v.currentTime = ms / 1000;
    }
    setPlayhead(ms);
  };

  /**
   * Hovering the strip shows that moment in the player (skimming) without moving the play
   * head; `null` (the pointer left) shows the play head's frame again. Not while playing.
   */
  const skim = (ms: number | null) => {
    const v = video.current;
    if (!v || !v.paused) return;
    v.currentTime = (ms ?? playheadRef.current) / 1000;
  };

  // ---- Trim ---------------------------------------------------------------------------------

  /** Shows `next` at once and saves it; the app's clamped answer wins if it is the latest. */
  const saveTrim = useCallback(
    (next: Trim) => {
      const t = clampTrim(Math.round(next.start), Math.round(next.end), total);
      setTrimState(t);
      // The app forgets a pending second Esc when the trim changes.
      setEscArmed(false);
      const seq = ++trimSeq.current;
      saving.current = saving.current
        .catch(() => {})
        .then(() => invoke<{ start_ms: number; end_ms: number }>("recording_set_trim", { startMs: t.start, endMs: t.end }))
        .then((r) => {
          if (r && seq === trimSeq.current) setTrimState({ start: r.start_ms, end: r.end_ms });
        });
      saving.current.catch(() => {});
    },
    [total],
  );

  /** A trim the person made: undoable. */
  const commitTrim = useCallback(
    (from: Trim, next: Trim) => {
      if (from.start === next.start && from.end === next.end) return;
      undoStack.current.push(from);
      redoStack.current = [];
      saveTrim(next);
    },
    [saveTrim],
  );

  /** ⌘Z (`back`) or ⇧⌘Z: the trim before or after, and the play head to its start. */
  const undoRedo = (back: boolean) => {
    const from = back ? undoStack.current : redoStack.current;
    const to = back ? redoStack.current : undoStack.current;
    const t = from.pop();
    if (!t) return;
    to.push(trimRef.current);
    saveTrim(t);
    seek(t.start);
  };

  /** A handle moved to `ms`: it stops 1 s short of the other one. */
  const moved = (which: "start" | "end", ms: number, cur: Trim): Trim =>
    which === "start"
      ? { start: Math.max(0, Math.min(ms, cur.end - MIN_KEPT_MS)), end: cur.end }
      : { start: cur.start, end: Math.min(total, Math.max(ms, cur.start + MIN_KEPT_MS)) };

  /**
   * A range dragged out on the strip, from `a` to `b` in either order. Let go (`final`), it is
   * at least 1 s long; mid-drag it is just what was dragged, so it doesn't jump ahead of the
   * pointer.
   */
  const ranged = (a: number, b: number, final: boolean): Trim => {
    let start = Math.min(a, b);
    let end = Math.max(a, b);
    if (final && end - start < MIN_KEPT_MS) {
      // Grows the way it was dragged, then the other way at the take's ends.
      if (b >= a) end = Math.min(total, start + MIN_KEPT_MS);
      else start = Math.max(0, end - MIN_KEPT_MS);
      if (end - start < MIN_KEPT_MS) {
        if (start === 0) end = Math.min(total, MIN_KEPT_MS);
        else start = Math.max(0, end - MIN_KEPT_MS);
      }
    }
    return { start: Math.round(start), end: Math.round(end) };
  };

  // ---- Mutes ------------------------------------------------------------------------------

  const toggleMute = (which: keyof Muted<boolean>) => {
    // While the take's own sound plays on, a mute would be heard in no source of it.
    if (holding) return;
    const from = mutedRef.current;
    const next = { ...from, [which]: !from[which] };
    mutedRef.current = next;
    setMutedState(next);
    // The app forgets a pending second Esc when the edit changes.
    setEscArmed(false);
    const p = saving.current
      .catch(() => {})
      .then(() => invoke("recording_set_muted", next))
      .then(() => {
        confirmedMuted.current = next;
      })
      .catch((e) => {
        // Refused: back to what the app last confirmed, unless another mute came since.
        if (mutedRef.current === next) {
          mutedRef.current = confirmedMuted.current;
          setMutedState(confirmedMuted.current);
        }
        setError(String(e));
      });
    saving.current = p;
  };

  // ---- Done and Esc -------------------------------------------------------------------------

  // thenPick: the record shortcut asked for Done, and the Video picker opens after.
  const done = useCallback(async (thenPick = false) => {
    if (busy || gone || !init) return;
    setBusy(true);
    setError(null);
    video.current?.pause();
    try {
      await saving.current.catch(() => {});
      await invoke("recording_done", {
        format: gifOff ? "mp4" : format,
        ...(thenPick ? { thenPick: true } : {}),
      });
      // The app closes the window.
      setGone(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, [busy, gone, init, format, gifOff]);
  // The shortcut's listener is set up once; it calls the latest Done.
  const doneRef = useRef(done);
  doneRef.current = done;

  const esc = useCallback(async () => {
    if (busy || gone || !init) return;
    video.current?.pause();
    try {
      // The app decides on the trim it has: the last one sent must be saved first.
      await saving.current.catch(() => {});
      const ask = await invoke<string>("recording_esc");
      if (ask === "esc_again") armEsc();
      // Discarded, or a reopened recording closed: the app closes the window.
      else setGone(true);
    } catch (e) {
      setError(String(e));
    }
  }, [busy, gone, init, armEsc]);

  /** The Discard button was clicked once: it says "Discard?" and the next click discards. */
  const [discardAsked, setDiscardAsked] = useState(false);
  const discardTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => {
    if (discardTimer.current) clearTimeout(discardTimer.current);
  }, []);
  // A click always asks first, whatever the take's length: a take can't always be recorded
  // again. Confirmed, it discards through the same path as Esc (which asks Rust again on a long
  // take, so it is sent until Rust says it is gone).
  const discardClick = useCallback(async () => {
    if (busy || gone || !init) return;
    if (!discardAsked) {
      setDiscardAsked(true);
      if (discardTimer.current) clearTimeout(discardTimer.current);
      discardTimer.current = setTimeout(() => setDiscardAsked(false), DISCARD_ASK_MS);
      return;
    }
    video.current?.pause();
    try {
      await saving.current.catch(() => {});
      for (let i = 0; i < 2; i++) {
        if ((await invoke<string>("recording_esc")) !== "esc_again") break;
      }
      setGone(true);
    } catch (e) {
      setError(String(e));
    }
  }, [busy, gone, init, discardAsked]);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e: KeyboardEvent) => {
    if (gone) return;
    const target = e.target as HTMLElement | null;
    const onButton = target?.closest?.("button");
    const onHandle = target?.closest?.("[role=slider]");
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    if (mod && !e.altKey && (k === "z" || k === "y")) {
      e.preventDefault();
      undoRedo(k === "z" && !e.shiftKey);
      return;
    }
    if (!mod && !e.altKey && !onHandle && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      const step = (e.shiftKey ? 1000 : FRAME_MS) * (e.key === "ArrowLeft" ? -1 : 1);
      seek(Math.round(Math.max(0, Math.min(total, playheadRef.current + step))));
      return;
    }
    // I or S: the kept range starts at the play head; O or E: it ends there.
    if (!mod && !e.altKey && !e.shiftKey && (k === "i" || k === "s" || k === "o" || k === "e")) {
      e.preventDefault();
      const cur = trimRef.current;
      const which = k === "i" || k === "s" ? "start" : "end";
      commitTrim(cur, moved(which, Math.round(playheadRef.current), cur));
      return;
    }
    if (e.key === " " && !onButton) {
      e.preventDefault();
      togglePlay();
    } else if (e.key === "Enter" && !onButton) {
      e.preventDefault();
      void done();
    } else if (e.key === "Escape") {
      e.preventDefault();
      void esc();
    }
  };
  useClickKeepsFocus();
  useEffect(() => {
    const key = (e: KeyboardEvent) => keys.current(e);
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  /** A handle's arrow keys: 0.1 s, or 1 s with Shift. */
  function handleKey(which: "start" | "end", e: ReactKeyboardEvent) {
    const dir = e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : 0;
    if (!dir) return;
    e.preventDefault();
    e.stopPropagation();
    const step = (e.shiftKey ? BIG_STEP_MS : STEP_MS) * dir;
    const cur = trimRef.current;
    const next = moved(which, (which === "start" ? cur.start : cur.end) + step, cur);
    commitTrim(cur, next);
    seek(which === "start" ? next.start : next.end);
  }

  // ---- Render -------------------------------------------------------------------------------

  if (gone || !init) return <div className={`fixed inset-0 ${EDITOR_BACKDROP}`} />;

  // The take fits above the filmstrip and the bar, never larger than its own points.
  const pxW = init.width || video.current?.videoWidth || 16;
  const pxH = init.height || video.current?.videoHeight || 10;
  const availW = Math.max(40, view.w - 2 * SIDE_PT);
  const levels = init.levels ?? [];
  // Both sources apart: two lanes, each with its mute, both drawn from a peak per 50 ms slot (the
  // app's mic levels and the sidecars' `levelsOf` alike), so they read on one scale. Until the sidecars are decoded (or when
  // they can't be), the mic lane draws from the app's levels and computer audio's lies flat.
  const lanes: Lane[] | null = sidecars
    ? [
        { which: "mic", label: t("rec-mic"), levels: side.levels?.mic ?? levels, muted: muted.mic },
        { which: "computer", label: t("picker-computer-audio"), levels: side.levels?.computer ?? [], muted: muted.computer },
      ]
    : null;
  const wave = !lanes && levels.some((l) => l > 0);
  const laneCount = lanes ? lanes.length : wave ? 1 : 0;
  const trackH = THUMB_H + laneCount * (WAVE_GAP + WAVE_H);
  const availH = Math.max(40, view.h - TOP_PT - FILM_GAP_PT - trackH - LABELS_H - BAR_ROOM_PT);
  const k = Math.min(availW / pxW, availH / pxH, 1 / (window.devicePixelRatio || 1));
  const vw = pxW * k;
  const vh = pxH * k;
  // Shown no bigger than its own pixels, the take may leave height over (a maximized window):
  // the video and the strip under it sit in the middle of the room between title and bar.
  const videoTop = TOP_PT + Math.max(0, (availH - vh) / 2);
  const stripW = Math.min(STRIP_MAX_W, view.w - 2 * SIDE_PT - (lanes ? 2 * LANE_BTN_PT : 0));
  const label = formatRange(trim.start, trim.end, total, t);
  const [times, keptText] = label.range.split(" · ");
  void label.of;
  const fmt: Format = gifOff ? "mp4" : format;
  const bytes = estimateBytes(fmt, { keptMs: kept, totalMs: total, takeBytes: init.take_bytes, width: pxW, height: pxH });

  return (
    <div data-testid="video-editor" className={`fixed inset-0 select-none overflow-hidden ${EDITOR_BACKDROP}`}>
      <EditorChrome />
      <div
        data-testid="video-box"
        className="absolute cursor-pointer overflow-hidden bg-black shadow-[0_0_0_.5px_rgba(255,255,255,.12),0_6px_24px_rgba(0,0,0,.35)]"
        style={{ left: (view.w - vw) / 2, top: videoTop, width: vw, height: vh }}
        role="button"
        aria-label={playing ? t("rec-pause") : t("rec-play")}
        onClick={togglePlay}
        onPointerMove={() => {
          if (!playing) return;
          setHoverPause(true);
          clearTimeout(idleTimer.current);
          idleTimer.current = setTimeout(() => setHoverPause(false), PAUSE_IDLE_MS);
        }}
        onPointerLeave={() => {
          clearTimeout(idleTimer.current);
          setHoverPause(false);
        }}
      >
        <video
          ref={video}
          data-testid="video"
          src={init.video_url ?? undefined}
          preload="auto"
          playsInline
          className="block h-full w-full"
          onPlay={() => setPlaying(true)}
          onPause={() => {
            setPlaying(false);
            clearTimeout(idleTimer.current);
            setHoverPause(false);
          }}
          onLoadedMetadata={(e) => {
            e.currentTarget.currentTime = trim.start / 1000;
            setPlayhead(trim.start);
          }}
        />
        {/* Paused: the play sign stays (not over a frame the strip shows). Playing: the pause
            sign under a moving pointer. A click's own sign flashes first, then these. Both
            stay in the page and fade in and out. */}
        <StageSign testId="play-big" icon="play" shown={!playing && !flash && !onStrip && !stripHeld} />
        <StageSign testId="pause-big" icon="pause" shown={playing && hoverPause && !flash} />
        {flash && <StageSign key={flash.n} testId="play-flash" icon={flash.icon} flash />}
      </div>
      <Filmstrip
        url={init.video_url}
        left={(view.w - stripW) / 2}
        top={videoTop + vh + FILM_GAP_PT}
        width={stripW}
        aspect={pxW / pxH}
        total={total}
        trim={trim}
        playhead={playhead}
        levels={wave ? levels : null}
        lanes={lanes}
        onMute={toggleMute}
        muteLocked={holding}
        // How to trim, while the whole take is still kept (any drag or trim changes that).
        hint={trim.start <= 0 && trim.end >= total}
        onScrub={(ms) => {
          // A click while playing goes on playing from there.
          const v = video.current;
          if (v && !v.paused) {
            playFrom(ms);
            v.currentTime = ms / 1000;
            setPlayhead(ms);
          } else seek(ms);
        }}
        onSkim={skim}
        onOver={setOnStrip}
        onHold={setStripHeld}
        onSelect={(a, b, final) => {
          trimSeq.current += 1;
          dragFrom.current ??= trimRef.current;
          const next = ranged(a, b, final);
          // The play head is the end being dragged, as with a handle, and stays there.
          const end = b >= a ? next.end : next.start;
          if (final) {
            const from = dragFrom.current;
            dragFrom.current = null;
            commitTrim(from, next);
          } else {
            setTrimState(next);
            setEscArmed(false);
          }
          seek(end);
        }}
        onWhole={(ms) => {
          // A double-click on a cut-off part keeps the whole take again (one undo).
          const cur = trimRef.current;
          if (ms >= cur.start && ms <= cur.end) return;
          commitTrim(cur, { start: 0, end: total });
        }}
        onDrag={(which, ms) => {
          // An answer to an earlier trim must not move the handle back mid-drag.
          trimSeq.current += 1;
          dragFrom.current ??= trimRef.current;
          const next = moved(which, ms, trimRef.current);
          setTrimState(next);
          setEscArmed(false);
          seek(which === "start" ? next.start : next.end);
        }}
        onDrop={(which, ms) => {
          const next = moved(which, ms, trimRef.current);
          const from = dragFrom.current ?? trimRef.current;
          dragFrom.current = null;
          if (from.start === next.start && from.end === next.end) saveTrim(next);
          else commitTrim(from, next);
          seek(which === "start" ? next.start : next.end);
        }}
        onKey={handleKey}
        times={times}
        kept={keptText}
      />
      <FrostedBar
        error={error}
        above={
          escArmed ? (
            <div role="status" className={`${DARK_PILL} left-1/2 -translate-x-1/2 whitespace-nowrap`}>
              {rich(t("rec-esc-again"), { b: (c) => <b>{c}</b> })}
            </div>
          ) : gifOff ? (
            <div className={`${DARK_PILL} left-2 whitespace-nowrap`}>{gifWhy}</div>
          ) : null
        }
      >
        <button
          type="button"
          aria-label={t("editor-discard")}
          {...barTip(t("editor-discard"), "Esc")}
          onClick={() => void discardClick()}
          className={discardAsked ? `${toolButton(false)} !bg-danger font-semibold !text-white` : toolButton(false)}
        >
          {/* A trash can, as on the recording pill: Discard deletes the take. */}
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13" />
          </svg>
          {discardAsked && <span>{t("editor-discard-ask")}</span>}
        </button>
        <BarDivider />
        {/* Both sources apart: each can be muted here as by its lane's button, in the picker's
            look (lit when it is in the video). */}
        {lanes && (
          <>
            <div role="group" aria-label={t("rec-sound")} className={TOOL_GROUP}>
              <HudToggle
                on={!muted.mic}
                icon={muted.mic ? I.micOff : I.mic}
                label={t("picker-mic")}
                title={t(muted.mic ? "rec-unmute" : "rec-mute")}
                onClick={() => toggleMute("mic")}
              />
              <HudToggle
                on={!muted.computer}
                icon={muted.computer ? I.speakerOff : I.speaker}
                label={t("picker-computer-audio")}
                title={t(muted.computer ? "rec-unmute-computer-audio" : "rec-mute-computer-audio")}
                onClick={() => toggleMute("computer")}
              />
            </div>
            <BarDivider />
          </>
        )}
        <div role="group" aria-label={t("settings-format")} className={TOOL_GROUP}>
          {(["mp4", "gif"] as const).map((f) => (
            <button
              key={f}
              type="button"
              aria-pressed={fmt === f}
              disabled={f === "gif" && gifOff}
              {...barTip(
                f === "gif"
                  ? gifOff
                    ? gifWhy
                    : t("rec-gif-hint")
                  : t("rec-video-hint", { format: videoLabel }),
              )}
              onClick={() => setFormat(f)}
              className={toolButton(fmt === f)}
            >
              {f === "mp4" ? videoLabel : "GIF"}
            </button>
          ))}
        </div>
        <span className="flex items-center gap-1.5 px-1.5 text-[12px] text-hud-dim tabular-nums">
          <span>{formatEstimate(bytes, t)}</span>
        </span>
        <DoneButton busy={busy} onDone={() => void done()} folder={init.folder_name} />
      </FrostedBar>
    </div>
  );
}

/**
 * Under the take: its frames (and the mic's waveform when it has one), the cut-off parts
 * dimmed, two blue handles with their times under them, the kept length on the top edge, and
 * the play head with its time. Hovering shows that moment in the player, a click moves the
 * play head there, press-and-drag picks a new kept range, and a double-click on a cut-off part
 * keeps the whole take again.
 */
/**
 * A round play or pause sign in the middle of the stage; the stage itself takes the click.
 * `shown` fades it in or out (150 ms, none with less motion); `flash` grows and fades it once.
 */
function StageSign(p: { testId: string; icon: "play" | "pause"; shown?: boolean; flash?: boolean }) {
  const look = p.flash
    ? "animate-play-flash"
    : `transition-opacity duration-150 ease-out motion-reduce:transition-none ${p.shown ? "opacity-100" : "opacity-0"}`;
  return (
    <div
      data-testid={p.testId}
      data-icon={p.icon}
      data-shown={p.flash || p.shown ? "true" : "false"}
      aria-hidden="true"
      className={`pointer-events-none absolute left-1/2 top-1/2 -ml-[29px] -mt-[29px] flex h-[58px] w-[58px] items-center justify-center rounded-full bg-[rgba(21,23,28,.62)] text-white backdrop-blur-[6px] ${look}`}
    >
      <svg width={26} height={26} viewBox="0 0 24 24" aria-hidden="true">
        {p.icon === "play" ? (
          <path d="M8.5 5.5v13l10.5-6.5z" fill="currentColor" />
        ) : (
          <path d="M7 5.5h3.5v13H7zM13.5 5.5H17v13h-3.5z" fill="currentColor" />
        )}
      </svg>
    </div>
  );
}

function Filmstrip(p: {
  url: string | null;
  left: number;
  top: number;
  width: number;
  aspect: number;
  total: number;
  trim: Trim;
  playhead: number;
  levels: number[] | null;
  /** Mic and computer audio apart, each with its mute (instead of `levels`). */
  lanes: Lane[] | null;
  onMute: (which: Lane["which"]) => void;
  /** The sources aren't decoded yet: their mutes wait. */
  muteLocked?: boolean;
  hint: boolean;
  onScrub: (ms: number) => void;
  onSkim: (ms: number | null) => void;
  /** The pointer came over the frames (true) or left them. */
  onOver: (over: boolean) => void;
  /** A press on a handle or the frames is held (true) or let go: a drag may leave the strip. */
  onHold: (held: boolean) => void;
  /** Press and drag on the strip: the range from `a` to `b` is the kept range (`final` on release). */
  onSelect: (a: number, b: number, final: boolean) => void;
  /** A double-click at `ms`: outside the kept range, the whole take is kept again. */
  onWhole: (ms: number) => void;
  onDrag: (which: "start" | "end", ms: number) => void;
  onDrop: (which: "start" | "end", ms: number) => void;
  onKey: (which: "start" | "end", e: ReactKeyboardEvent) => void;
  times: string;
  kept: string;
}) {
  const t = useT();
  const [hover, setHover] = useState<number | null>(null);
  const [scrubbing, setScrubbing] = useState(false);
  const laneCount = p.lanes ? p.lanes.length : p.levels ? 1 : 0;
  const trackH = THUMB_H + laneCount * (WAVE_GAP + WAVE_H);
  const px = (ms: number) => (p.total > 0 ? (ms / p.total) * p.width : 0);
  const msAt = (e: { clientX: number }, strip: HTMLElement) => {
    const r = strip.getBoundingClientRect();
    // Whole ms: the app takes integers.
    return Math.round(Math.max(0, Math.min(1, (e.clientX - r.left) / (r.width || 1))) * p.total);
  };
  /** Followed on the window: the pointer soon leaves what it pressed. */
  const follow = (onMove: (ev: PointerEvent) => void, onUp: (ev: PointerEvent) => void) => {
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      p.onHold(false);
      onUp(ev);
    };
    p.onHold(true);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  };
  const [startText, endText] = p.times.split(" – ");
  const handle = (which: "start" | "end") => (
    <div
      role="slider"
      tabIndex={0}
      aria-label={which === "start" ? t("rec-trim-start") : t("rec-trim-end")}
      aria-valuemin={0}
      aria-valuemax={p.total}
      aria-valuenow={which === "start" ? p.trim.start : p.trim.end}
      aria-valuetext={which === "start" ? startText : endText}
      title={which === "start" ? t("rec-trim-start-hint") : t("rec-trim-end-hint")}
      className={`group absolute flex w-3 cursor-ew-resize touch-none items-center justify-center bg-cursor outline-none hover:brightness-110 focus-visible:ring-2 focus-visible:ring-cursor/40 ${
        which === "start" ? "rounded-l-[6px]" : "rounded-r-[6px]"
      }`}
      style={{ left: which === "start" ? px(p.trim.start) - 12 : px(p.trim.end), top: -2, height: trackH + 4 }}
      onKeyDown={(e) => p.onKey(which, e)}
      onPointerDown={(e) => {
        e.preventDefault();
        e.stopPropagation();
        setHover(null);
        const strip = e.currentTarget.parentElement!;
        follow(
          (ev) => p.onDrag(which, msAt(ev, strip)),
          (ev) => p.onDrop(which, msAt(ev, strip)),
        );
      }}
    >
      <span aria-hidden="true" className="h-[18px] w-0.5 rounded-[1px] bg-white/90 group-hover:bg-white" />
    </div>
  );
  const a = px(p.trim.start);
  const b = px(p.trim.end);
  // The two times part when there's room for both, else one label between the handles.
  const apart = b - a >= 2 * 52 + 8;
  const clampX = (x: number, half: number) => Math.max(half, Math.min(p.width - half, x));
  const atHandle = Math.abs(p.playhead - p.trim.start) < AT_HANDLE_MS || Math.abs(p.playhead - p.trim.end) < AT_HANDLE_MS;
  const bubble = "pointer-events-none absolute -translate-x-1/2 whitespace-nowrap rounded-[5px] px-1.5 py-0.5 text-[11px] text-page-fg tabular-nums";
  return (
    <div
      className="absolute"
      style={{ left: p.left, top: p.top, width: p.width, height: trackH + LABELS_H }}
      // Over any of it, handles included (they stick out past the frames).
      onPointerMove={() => p.onOver(true)}
      onPointerLeave={() => p.onOver(false)}
    >
      <div
        data-testid="track"
        className="absolute inset-x-0 top-0 cursor-pointer touch-none"
        style={{ height: trackH }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          const strip = e.currentTarget.parentElement!;
          const from = msAt(e, strip);
          const x0 = e.clientX;
          let selecting = false;
          setScrubbing(true);
          follow(
            (ev) => {
              // A click moves the play head; past a few points it's a drag that picks a range.
              if (!selecting && Math.abs(ev.clientX - x0) < 4) return;
              if (!selecting) {
                selecting = true;
                setHover(null);
              }
              p.onSelect(from, msAt(ev, strip), false);
            },
            (ev) => {
              setScrubbing(false);
              if (selecting) p.onSelect(from, msAt(ev, strip), true);
              else {
                setHover(null);
                p.onScrub(from);
              }
            },
          );
        }}
        onDoubleClick={(e) => p.onWhole(msAt(e, e.currentTarget.parentElement!))}
        onPointerMove={(e) => {
          if (scrubbing) return;
          const ms = msAt(e, e.currentTarget.parentElement!);
          setHover(ms);
          p.onSkim(ms);
        }}
        onPointerLeave={() => {
          if (scrubbing || hover === null) return;
          setHover(null);
          p.onSkim(null);
        }}
      >
        <Thumbs url={p.url} width={p.width} aspect={p.aspect} total={p.total} />
        {p.levels && <Wave levels={p.levels} width={p.width} total={p.total} trim={p.trim} />}
        {p.lanes?.map((l, i) => (
          <Wave key={l.which} levels={l.levels} width={p.width} total={p.total} trim={p.trim} lane={i} label={l.label} muted={l.muted} />
        ))}
      </div>
      {p.lanes?.map((l, i) => {
        const name =
          l.which === "mic"
            ? t(l.muted ? "rec-unmute" : "rec-mute")
            : t(l.muted ? "rec-unmute-computer-audio" : "rec-mute-computer-audio");
        return (
          <button
            key={l.which}
            type="button"
            aria-label={name}
            title={name}
            className={`absolute flex h-[26px] w-[26px] cursor-default items-center justify-center rounded-md hover:bg-page-fg/10 ${
              l.muted ? "text-page-dim" : "text-page-fg"
            }`}
            style={{ left: -LANE_BTN_PT, top: laneTop(i) + (WAVE_H - 26) / 2 }}
            disabled={p.muteLocked}
            onClick={() => p.onMute(l.which)}
          >
            {l.which === "mic" ? (l.muted ? I.micOff : I.mic) : l.muted ? I.speakerOff : I.speaker}
          </button>
        );
      })}
      <div
        className="pointer-events-none absolute top-0 rounded-l-[6px] bg-[rgba(21,23,28,.55)]"
        style={{ left: 0, width: a, height: THUMB_H }}
      />
      <div
        className="pointer-events-none absolute top-0 rounded-r-[6px] bg-[rgba(21,23,28,.55)]"
        style={{ left: b, width: p.width - b, height: THUMB_H }}
      />
      <div
        className="pointer-events-none absolute border-y-2 border-cursor"
        style={{ left: a, width: b - a, top: -2, height: trackH + 4 }}
      />
      <span
        data-testid="kept"
        className="pointer-events-none absolute -translate-x-1/2 rounded-[9px] bg-cursor px-[7px] text-[11px] leading-[16px] text-white tabular-nums"
        style={{ left: (a + b) / 2, top: -11 }}
      >
        {p.kept}
      </span>
      {handle("start")}
      {handle("end")}
      {hover !== null && (
        <>
          <div
            aria-hidden="true"
            className="pointer-events-none absolute -ml-px w-0.5 rounded-[1px] bg-page-fg/60"
            style={{ left: px(hover), top: -2, height: trackH + 4 }}
          />
          <span data-testid="hover-time" className={`${bubble} bg-page-fg/15`} style={{ left: clampX(px(hover), 22), top: -36 }}>
            {fmtTenths(hover)}
          </span>
        </>
      )}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -ml-px w-0.5 rounded-[1px] bg-white shadow-[0_0_0_.5px_rgba(0,0,0,.35),0_1px_3px_rgba(0,0,0,.3)]"
        style={{ left: px(p.playhead), top: -6, height: trackH + 12 }}
      />
      {!atHandle && (
        <span data-testid="playhead-time" className={`${bubble} !text-page-inv bg-page-fg`} style={{ left: clampX(px(p.playhead), 22), top: -36 }}>
          {fmtTenths(p.playhead)}
        </span>
      )}
      <div className="pointer-events-none absolute inset-x-0 text-[12px] font-semibold text-page-fg tabular-nums" style={{ top: trackH + 10 }}>
        {apart ? (
          <>
            <span data-testid="start-time" className="absolute -translate-x-1/2" style={{ left: clampX(a - 6, 24) }}>
              {startText}
            </span>
            <span data-testid="end-time" className="absolute -translate-x-1/2" style={{ left: clampX(b + 6, 24) }}>
              {endText}
            </span>
          </>
        ) : (
          <span data-testid="range-time" className="absolute -translate-x-1/2 whitespace-nowrap" style={{ left: clampX((a + b) / 2, 56) }}>
            {p.times}
          </span>
        )}
        {p.hint && (
          <span className="absolute left-1/2 -translate-x-1/2 whitespace-nowrap font-normal text-page-dim">{t("rec-trim-hint")}</span>
        )}
      </div>
    </div>
  );
}

/** A waveform lane under the frames: its source, levels and mute. */
interface Lane {
  which: "mic" | "computer";
  label: string;
  levels: number[];
  muted: boolean;
}

/** Where lane `i` (0 the first) starts under the frames. */
const laneTop = (i: number) => THUMB_H + WAVE_GAP + i * (WAVE_H + WAVE_GAP);

/**
 * A waveform: one bar per few points, the loudest level the take had in its time, white inside
 * the kept range and grey outside. The mic's alone, or one of two named lanes, greyed when muted.
 */
function Wave({
  levels,
  width,
  total,
  trim,
  lane = 0,
  label,
  muted = false,
}: {
  levels: number[];
  width: number;
  total: number;
  trim: Trim;
  lane?: number;
  label?: string;
  muted?: boolean;
}) {
  const n = Math.max(1, Math.floor(width / 3));
  const bw = width / n;
  const bars: { x: number; h: number; inside: boolean }[] = [];
  for (let i = 0; i < n; i++) {
    const from = Math.floor(((i / n) * total) / LEVEL_SLOT_MS);
    const to = Math.max(from + 1, Math.ceil((((i + 1) / n) * total) / LEVEL_SLOT_MS));
    let peak = 0;
    for (let j = from; j < to && j < levels.length; j++) peak = Math.max(peak, levels[j]);
    const mid = ((i + 0.5) / n) * total;
    bars.push({ x: i * bw, h: Math.max(1.5, (peak / 255) * (WAVE_H - 4)), inside: mid >= trim.start && mid <= trim.end });
  }
  return (
    <svg
      {...(label ? { role: "img", "aria-label": label, "data-muted": String(muted) } : { "data-testid": "wave", "aria-hidden": true })}
      className="absolute left-0 rounded-[5px] bg-hud/85"
      width={width}
      height={WAVE_H}
      style={{ top: laneTop(lane) }}
    >
      {bars.map((r, i) => (
        <rect
          key={i}
          x={r.x + bw * 0.18}
          y={(WAVE_H - r.h) / 2}
          width={bw * 0.64}
          height={r.h}
          rx={Math.min(1, bw * 0.3)}
          className={muted ? "fill-hud-off" : r.inside ? "fill-[#eef1f5]" : "fill-white/25"}
        />
      ))}
    </svg>
  );
}

/**
 * The filmstrip's frames, drawn from a second, hidden player that seeks to each in turn. The
 * canvases only show them (a `rec://` frame can't be read back, and needn't be).
 */
function Thumbs({ url, width, aspect, total }: { url: string | null; width: number; aspect: number; total: number }) {
  const tw = THUMB_H * (aspect || 16 / 10);
  const n = Math.max(1, Math.ceil(width / tw));
  const canvases = useRef<(HTMLCanvasElement | null)[]>([]);

  useEffect(() => {
    if (!url || total <= 0) return;
    const v = document.createElement("video");
    v.muted = true;
    v.preload = "auto";
    v.src = url;
    let i = 0;
    let stopped = false;
    const next = () => {
      if (stopped || i >= n) return;
      v.currentTime = (((i + 0.5) / n) * total) / 1000;
    };
    const seeked = () => {
      const c = canvases.current[i];
      const ctx = c?.getContext("2d");
      if (c && ctx) ctx.drawImage(v, 0, 0, c.width, c.height);
      i += 1;
      next();
    };
    v.addEventListener("loadeddata", next);
    v.addEventListener("seeked", seeked);
    return () => {
      stopped = true;
      v.removeEventListener("loadeddata", next);
      v.removeEventListener("seeked", seeked);
      v.removeAttribute("src");
      v.load?.();
    };
  }, [url, n, total]);

  const dpr = window.devicePixelRatio || 1;
  return (
    <div className="absolute left-0 top-0 flex overflow-hidden rounded-[6px] bg-page-fg/10" style={{ width, height: THUMB_H }}>
      {Array.from({ length: n }, (_, i) => (
        <canvas
          key={i}
          ref={(c) => {
            canvases.current[i] = c;
          }}
          width={Math.round(tw * dpr)}
          height={Math.round(THUMB_H * dpr)}
          className="block shrink-0 border-r border-black/[.12]"
          style={{ width: tw, height: THUMB_H }}
        />
      ))}
    </div>
  );
}
