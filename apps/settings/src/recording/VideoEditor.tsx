import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { GoesToToggle, type GoesTo } from "../screenshot/GoesToToggle";
import { DARK_PILL, DoneButton, FrostedBar, TOOL_GROUP, toolButton } from "../screenshot/FrostedBar";
import { modPrefix } from "../screenshot/platform";
import { clampTrim, estimateBytes, formatEstimate, formatRange, MAX_GIF_MS, MIN_KEPT_MS, type Format } from "./trim";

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
  /** `rec://localhost/rec_<id>/take.mov`. */
  video_url: string | null;
  /** The take's pixels (0 when unknown). */
  width: number;
  height: number;
  /** take.mov's size on disk (0 when unknown), for the MP4 estimate. */
  take_bytes: number;
  format: Format;
  goes_to: GoesTo;
  folder_name: string;
  /** Reopened after a failed export: its cause, for the red pill. */
  failed: string | null;
  /** What the export container is called: "WebM" when there is no H.264 encoder (absent: MP4). */
  video_label?: string;
}

interface Trim {
  start: number;
  end: number;
}

const GIF_HINT = "GIFs are kept under 30 s; trim to enable";
const ESC_AGAIN_EVENT = "recording://esc-again";
/** Room above the video, under it before the filmstrip, and kept clear for the bar, in points. */
const TOP_PT = 22;
const FILM_GAP_PT = 18;
const BAR_ROOM_PT = 64;
const SIDE_PT = 24;
/** The filmstrip: its thumbnails' height, its whole height with the labels, and its widest. */
const THUMB_H = 52;
const STRIP_H = 84;
const STRIP_MAX_W = 640;
/** A trim handle's arrow-key step, and with Shift, in ms. */
const STEP_MS = 100;
const BIG_STEP_MS = 1000;

/**
 * The editor in video mode, after a recording stops: the take plays on the stage (click it or
 * press Space), the filmstrip below trims it, and the frosted bar picks MP4 | GIF and where it
 * goes. Done hands both to the app, which closes the window and exports in the background;
 * Esc (or the close button) asks the app, which may want a second Esc first.
 */
export default function VideoEditor() {
  const [init, setInit] = useState<EditorView | null>(null);
  const [trim, setTrimState] = useState<Trim>({ start: 0, end: 0 });
  const trimRef = useRef(trim);
  trimRef.current = trim;
  const [format, setFormat] = useState<Format>("mp4");
  const [goesTo, setGoesTo] = useState<GoesTo>("clipboard");
  const [playing, setPlaying] = useState(false);
  const [playhead, setPlayhead] = useState(0);
  const [escArmed, setEscArmed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Done or Esc closed the recording: the app is closing this window. */
  const [gone, setGone] = useState(false);
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const video = useRef<HTMLVideoElement>(null);
  /** The trims sent to the app, in order; Done waits for the last. */
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const trimSeq = useRef(0);

  useEffect(() => {
    let live = true;
    invoke<EditorView | null>("recording_editor_init")
      .then((i) => {
        if (!live || !i) return;
        setInit(i);
        setTrimState({ start: i.trim.start_ms, end: i.trim.end_ms });
        setPlayhead(i.trim.start_ms);
        setFormat(i.format);
        setGoesTo(i.goes_to);
        if (i.failed) setError(`Couldn't save the recording: ${i.failed}.`);
      })
      .catch((e) => setError(String(e)));
    const un = listen(ESC_AGAIN_EVENT, () => setEscArmed(true));
    const resize = () => setView({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", resize);
    return () => {
      live = false;
      void un.then((f) => f());
      window.removeEventListener("resize", resize);
    };
  }, []);

  const total = init?.duration_ms ?? 0;
  const kept = trim.end - trim.start;
  const gifOff = kept > MAX_GIF_MS;
  const videoLabel = init?.video_label ?? "MP4";
  // A GIF choice (saved, or made before the range grew) can't stand past 30 s.
  useEffect(() => {
    if (gifOff && format === "gif") setFormat("mp4");
  }, [gifOff, format]);

  // ---- Playing ------------------------------------------------------------------------------

  const togglePlay = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (!v.paused) {
      v.pause();
      return;
    }
    // Plays the kept range: from its start when outside it or at its end.
    const at = v.currentTime * 1000;
    if (at < trim.start || at >= trim.end - 50) v.currentTime = trim.start / 1000;
    setPlayhead(v.currentTime * 1000);
    void v.play()?.catch(() => {});
  }, [trim]);

  // While playing: the playhead follows, and the kept range's end stops it.
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    const step = () => {
      const v = video.current;
      if (!v) return;
      const at = v.currentTime * 1000;
      if (at >= trim.end) {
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

  /** A handle moved to `ms`: it stops 1 s short of the other one. */
  const moved = (which: "start" | "end", ms: number, cur: Trim): Trim =>
    which === "start"
      ? { start: Math.max(0, Math.min(ms, cur.end - MIN_KEPT_MS)), end: cur.end }
      : { start: cur.start, end: Math.min(total, Math.max(ms, cur.start + MIN_KEPT_MS)) };

  // ---- Done and Esc -------------------------------------------------------------------------

  const done = useCallback(async () => {
    if (busy || gone || !init) return;
    setBusy(true);
    setError(null);
    video.current?.pause();
    try {
      await saving.current.catch(() => {});
      await invoke("recording_done", { format: gifOff ? "mp4" : format, goesTo });
      // The app closes the window.
      setGone(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, [busy, gone, init, format, gifOff, goesTo]);

  const esc = useCallback(async () => {
    if (busy || gone || !init) return;
    video.current?.pause();
    try {
      // The app decides on the trim it has: the last one sent must be saved first.
      await saving.current.catch(() => {});
      const ask = await invoke<string>("recording_esc");
      if (ask === "esc_again") setEscArmed(true);
      // Discarded, or a reopened recording closed: the app closes the window.
      else setGone(true);
    } catch (e) {
      setError(String(e));
    }
  }, [busy, gone, init]);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e: KeyboardEvent) => {
    if (gone) return;
    const onButton = (e.target as HTMLElement | null)?.closest?.("button");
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
    saveTrim(next);
    seek(which === "start" ? next.start : next.end);
  }

  // ---- Render -------------------------------------------------------------------------------

  if (gone || !init) return <div className="fixed inset-0 bg-[#dfe3ea]" />;

  // The take fits above the filmstrip and the bar, never larger than its own points.
  const pxW = init.width || video.current?.videoWidth || 16;
  const pxH = init.height || video.current?.videoHeight || 10;
  const availW = Math.max(40, view.w - 2 * SIDE_PT);
  const availH = Math.max(40, view.h - TOP_PT - FILM_GAP_PT - STRIP_H - BAR_ROOM_PT);
  const k = Math.min(availW / pxW, availH / pxH, 1 / (window.devicePixelRatio || 1));
  const vw = pxW * k;
  const vh = pxH * k;
  const stripW = Math.min(STRIP_MAX_W, view.w - 2 * SIDE_PT);
  const label = formatRange(trim.start, trim.end, total);
  const [times, keptText] = label.range.split(" · ");
  const fmt: Format = gifOff ? "mp4" : format;
  const bytes = estimateBytes(fmt, { keptMs: kept, totalMs: total, takeBytes: init.take_bytes, width: pxW, height: pxH });

  return (
    <div data-testid="video-editor" className="fixed inset-0 select-none overflow-hidden bg-[#dfe3ea]">
      <div
        data-testid="video-box"
        className="absolute cursor-pointer overflow-hidden bg-white shadow-[0_0_0_.5px_rgba(0,0,0,.12),0_2px_10px_rgba(0,0,0,.08)]"
        style={{ left: (view.w - vw) / 2, top: TOP_PT, width: vw, height: vh }}
        onClick={togglePlay}
      >
        <video
          ref={video}
          data-testid="video"
          src={init.video_url ?? undefined}
          preload="auto"
          playsInline
          className="block h-full w-full"
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onLoadedMetadata={(e) => {
            e.currentTarget.currentTime = trim.start / 1000;
            setPlayhead(trim.start);
          }}
        />
        {!playing && (
          <div
            data-testid="play-big"
            aria-hidden="true"
            className="pointer-events-none absolute left-1/2 top-1/2 -ml-[29px] -mt-[29px] flex h-[58px] w-[58px] items-center justify-center rounded-full bg-[rgba(21,23,28,.62)] text-white backdrop-blur-[6px]"
          >
            <svg width={26} height={26} viewBox="0 0 24 24" aria-hidden="true">
              <path d="M8.5 5.5v13l10.5-6.5z" fill="currentColor" />
            </svg>
          </div>
        )}
      </div>
      <Filmstrip
        url={init.video_url}
        left={(view.w - stripW) / 2}
        top={TOP_PT + vh + FILM_GAP_PT}
        width={stripW}
        aspect={pxW / pxH}
        total={total}
        trim={trim}
        playhead={playhead}
        onDrag={(which, ms) => {
          // An answer to an earlier trim must not move the handle back mid-drag.
          trimSeq.current += 1;
          const next = moved(which, ms, trimRef.current);
          setTrimState(next);
          setEscArmed(false);
          seek(which === "start" ? next.start : next.end);
        }}
        onDrop={(which, ms) => {
          const next = moved(which, ms, trimRef.current);
          saveTrim(next);
          seek(which === "start" ? next.start : next.end);
        }}
        onKey={handleKey}
        times={times}
        kept={keptText}
        of={label.of}
      />
      <FrostedBar
        error={error}
        above={
          escArmed ? (
            <div role="status" className={`${DARK_PILL} left-1/2 -translate-x-1/2 whitespace-nowrap`}>
              Press <b>Esc</b> again to discard this recording
            </div>
          ) : gifOff ? (
            <div className={`${DARK_PILL} left-2 whitespace-nowrap`}>{GIF_HINT}</div>
          ) : null
        }
      >
        <div role="group" aria-label="Format" className={TOOL_GROUP}>
          {(["mp4", "gif"] as const).map((f) => (
            <button
              key={f}
              type="button"
              aria-pressed={fmt === f}
              disabled={f === "gif" && gifOff}
              title={f === "gif" ? (gifOff ? GIF_HINT : "GIF: plays everywhere, no sound") : `${videoLabel}: small, with sound`}
              onClick={() => setFormat(f)}
              className={toolButton(fmt === f)}
            >
              {f === "mp4" ? videoLabel : "GIF"}
            </button>
          ))}
        </div>
        <span className="flex items-center gap-1.5 px-0.5 text-[12px] text-muted tabular-nums">
          <span>{formatEstimate(bytes)}</span>
          {fmt === "gif" && init.mic && <span>GIF has no sound</span>}
        </span>
        <GoesToToggle
          variant="bar"
          goesTo={goesTo}
          folderName={init.folder_name}
          onChange={setGoesTo}
          hints={{
            clipboard: `Copies it to the clipboard: press ${modPrefix()}V where you want it`,
            folder: `Saves it to ${init.folder_name}`,
          }}
        />
        <DoneButton busy={busy} onDone={() => void done()} />
      </FrostedBar>
    </div>
  );
}

/**
 * Under the take: its frames, the cut-off parts dimmed, two blue handles and the playhead,
 * then "0:03.1 – 0:18.6 · 15.5 s" and "of 0:21.4".
 */
function Filmstrip(p: {
  url: string | null;
  left: number;
  top: number;
  width: number;
  aspect: number;
  total: number;
  trim: Trim;
  playhead: number;
  onDrag: (which: "start" | "end", ms: number) => void;
  onDrop: (which: "start" | "end", ms: number) => void;
  onKey: (which: "start" | "end", e: ReactKeyboardEvent) => void;
  times: string;
  kept: string;
  of: string;
}) {
  const px = (ms: number) => (p.total > 0 ? (ms / p.total) * p.width : 0);
  const msAt = (e: { clientX: number }, strip: HTMLElement) => {
    const r = strip.getBoundingClientRect();
    // Whole ms: the app takes integers.
    return Math.round(Math.max(0, Math.min(1, (e.clientX - r.left) / (r.width || 1))) * p.total);
  };
  const handle = (which: "start" | "end") => (
    <div
      role="slider"
      tabIndex={0}
      aria-label={which === "start" ? "Trim start" : "Trim end"}
      aria-valuemin={0}
      aria-valuemax={p.total}
      aria-valuenow={which === "start" ? p.trim.start : p.trim.end}
      aria-valuetext={which === "start" ? p.times.split(" – ")[0] : p.times.split(" – ")[1]}
      title={which === "start" ? "Drag to trim the start" : "Drag to trim the end"}
      className={`absolute -top-0.5 flex h-14 w-3 cursor-ew-resize touch-none items-center justify-center bg-cursor outline-none focus-visible:ring-2 focus-visible:ring-cursor/40 ${
        which === "start" ? "rounded-l-[6px]" : "rounded-r-[6px]"
      }`}
      style={{ left: which === "start" ? px(p.trim.start) - 12 : px(p.trim.end) }}
      onKeyDown={(e) => p.onKey(which, e)}
      onPointerDown={(e) => {
        e.preventDefault();
        e.stopPropagation();
        const strip = e.currentTarget.parentElement!;
        // Followed on the window: the pointer soon leaves the 12 pt handle.
        const move = (ev: PointerEvent) => p.onDrag(which, msAt(ev, strip));
        const up = (ev: PointerEvent) => {
          window.removeEventListener("pointermove", move);
          window.removeEventListener("pointerup", up);
          window.removeEventListener("pointercancel", up);
          p.onDrop(which, msAt(ev, strip));
        };
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", up);
        window.addEventListener("pointercancel", up);
      }}
    >
      <span aria-hidden="true" className="h-[18px] w-0.5 rounded-[1px] bg-white/90" />
    </div>
  );
  return (
    <div className="absolute" style={{ left: p.left, top: p.top, width: p.width, height: STRIP_H }}>
      <Thumbs url={p.url} width={p.width} aspect={p.aspect} total={p.total} />
      <div
        className="pointer-events-none absolute top-0 rounded-l-[6px] bg-[rgba(21,23,28,.55)]"
        style={{ left: 0, width: px(p.trim.start), height: THUMB_H }}
      />
      <div
        className="pointer-events-none absolute top-0 rounded-r-[6px] bg-[rgba(21,23,28,.55)]"
        style={{ left: px(p.trim.end), width: p.width - px(p.trim.end), height: THUMB_H }}
      />
      <div
        className="pointer-events-none absolute -top-0.5 h-14 border-y-2 border-cursor"
        style={{ left: px(p.trim.start), width: px(p.trim.end) - px(p.trim.start) }}
      />
      {handle("start")}
      {handle("end")}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -top-1.5 -ml-px h-16 w-0.5 rounded-[1px] bg-white shadow-[0_0_0_.5px_rgba(0,0,0,.35),0_1px_3px_rgba(0,0,0,.3)]"
        style={{ left: px(p.playhead) }}
      />
      <div className="absolute inset-x-0 top-[62px] flex items-center gap-2 text-[12px] text-muted tabular-nums">
        <span>
          <b className="font-semibold text-ink">{p.times}</b> · {p.kept}
        </span>
        <span className="ml-auto">{p.of}</span>
      </div>
    </div>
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
    <div className="absolute left-0 top-0 flex overflow-hidden rounded-[6px] bg-[#c9ced8]" style={{ width, height: THUMB_H }}>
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
