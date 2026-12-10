import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isPc } from "../screenshot/platform";
import {
  controlTop,
  DARK,
  DARK_BTN,
  I,
  Icon,
  isAreaSource,
  KEYBOARD,
  isWindowSource,
  localFrame,
  useRecordingState,
  type Rect,
} from "./state";

type Corner = "nw" | "ne" | "sw" | "se";
const CORNERS: Corner[] = ["nw", "ne", "sw", "se"];
const ARM = 34;
const MIN_SIZE = 16;
const SHADE = "rgba(8,9,12,0.8)";
/** Keys that, pressed alone, don't start a recording that waits for a key. */
const MODIFIERS = new Set([
  "Shift", "Meta", "Alt", "AltGraph", "Control", "CapsLock", "Fn", "FnLock", "OS", "Hyper", "Super", "Symbol",
]);

interface MicResult {
  mic: boolean;
  device: string | null;
  permission: "not_asked" | "allowed" | "denied";
}

const norm = (a: { x: number; y: number }, b: { x: number; y: number }): Rect => ({
  x: Math.min(a.x, b.x),
  y: Math.min(a.y, b.y),
  w: Math.abs(a.x - b.x),
  h: Math.abs(a.y - b.y),
});

/**
 * The ready state, full display: the source stays clear and the rest is shaded. An area has the
 * viewfinder corners as resize handles; a window or the whole screen gets a plain outline.
 * A pick starts the recording itself, so this mostly shows the countdown, where any key cancels
 * the recording. Below it the small dark control (Mic, Show clicks, Record, Cancel) shows only
 * when the start failed, to try again.
 */
export default function Ready() {
  const s = useRecordingState();
  const phase = s?.phase;
  const [draft, setDraft] = useState<Rect | null>(null);
  const [mic, setMic] = useState<MicResult | null>(null);
  const [clicks, setClicks] = useState<boolean | null>(null);
  const [popDismissed, setPopDismissed] = useState(false);
  const [count, setCount] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const drag = useRef<{ anchor: { x: number; y: number }; box: Rect } | null>(null);
  const live = useRef({ s, draft });
  live.current = { s, draft };

  // Rust's answers win once they arrive.
  useEffect(() => setMic(null), [s?.mic_wanted, s?.mic_permission]);
  // Every new state from Rust wins over the toggle's answer, even with the same value as before
  // (Settings may have changed it meanwhile).
  useEffect(() => setClicks(null), [s]);
  useEffect(() => {
    if (phase === "ready") setDraft(null);
    else if (phase !== "countdown") setError(null);
  }, [phase]);

  // Record (the button, Enter, or the countdown's end); a refusal shows under the control.
  // One start at a time: a second key or click while it is under way asks nothing more. A failed
  // start can be tried again; a new phase ends it.
  const starting = useRef(false);
  useEffect(() => {
    starting.current = false;
  }, [phase]);
  const record = useCallback(() => {
    if (starting.current) return;
    starting.current = true;
    setError(null);
    invoke("recording_record").catch((e: unknown) => {
      starting.current = false;
      setError(String(e));
    });
  }, []);

  // The countdown runs here; at its end the page asks Rust to record. Started on a key, the same
  // phase waits for the key instead: no timer.
  // A wait keeps how it began: Settings changed meanwhile applies to the next one.
  const countdown = phase === "countdown";
  const began = useRef<"timed" | "key" | null>(null);
  if (!countdown) began.current = null;
  else if (began.current === null) began.current = s?.start === "countdown" ? "timed" : "key";
  const onKey = countdown && began.current === "key";
  const timed = countdown && !onKey;
  const onKeyRef = useRef(onKey);
  onKeyRef.current = onKey;
  // Keys go elsewhere once the window loses the keyboard (a click on another display): the hint
  // says so, and a click here brings them back.
  const [focused, setFocused] = useState(() => document.hasFocus());
  useEffect(() => {
    const on = () => setFocused(true);
    const off = () => setFocused(false);
    window.addEventListener("focus", on);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("focus", on);
      window.removeEventListener("blur", off);
    };
  }, []);
  const countdownS = s?.countdown_s ?? 0;
  useEffect(() => {
    if (!timed) {
      setCount(null);
      return;
    }
    let n = countdownS;
    setCount(n);
    const t = setInterval(() => {
      n -= 1;
      if (n <= 0) {
        clearInterval(t);
        record();
      } else setCount(n);
    }, 1000);
    return () => clearInterval(t);
  }, [timed, countdownS, record]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A held key repeats: it neither records twice nor cancels the countdown it started.
      if (e.repeat) return;
      // A focused button takes Enter and Space itself (its click).
      const onButton = e.target instanceof HTMLElement && e.target.closest("button") !== null;
      if (onButton && (e.key === "Enter" || e.key === " ")) return;
      const p = live.current.s?.phase;
      if (p === "countdown" && onKeyRef.current) {
        // Waiting for the key: Esc cancels, a modifier alone waits on (it may start a shortcut),
        // any other key starts. The page takes the key, so it isn't in the recording.
        if (e.key === "Escape") void invoke("recording_cancel_countdown").catch(() => {});
        else if (!MODIFIERS.has(e.key)) {
          e.preventDefault();
          record();
        }
      } else if (p === "countdown") {
        // Nothing is recorded: the countdown is all that shows of the ready step.
        void invoke("recording_cancel_countdown").catch(() => {});
      } else if (p === "ready") {
        if (e.key === "Enter") record();
        else if (e.key === "Escape") void invoke("recording_discard").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [record]);

  // Resizing an area: the opposite corner stays, and the new area goes to Rust on release.
  const move = useCallback((e: MouseEvent) => {
    const d = drag.current;
    if (!d) return;
    const o = live.current.s?.overlay;
    const clamp = (v: number, max: number) => Math.min(Math.max(v, 0), max);
    const p = { x: clamp(e.clientX, o?.w ?? Infinity), y: clamp(e.clientY, o?.h ?? Infinity) };
    const r = norm(d.anchor, p);
    // Never smaller than the minimum: the dragged corner stops there.
    if (r.w < MIN_SIZE) p.x = d.anchor.x + (p.x < d.anchor.x ? -MIN_SIZE : MIN_SIZE);
    if (r.h < MIN_SIZE) p.y = d.anchor.y + (p.y < d.anchor.y ? -MIN_SIZE : MIN_SIZE);
    setDraft(norm(d.anchor, p));
  }, []);
  const up = useCallback(() => {
    const d = drag.current;
    drag.current = null;
    const { s: cur, draft: r } = live.current;
    if (!d || !r || !cur?.overlay || !isAreaSource(cur.source)) return;
    const rect = { x: r.x + cur.overlay.x, y: r.y + cur.overlay.y, w: r.w, h: r.h };
    void invoke("recording_ready", { source: { area: { display: cur.source.area.display, rect } } }).catch(() => {});
  }, []);
  useEffect(() => {
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, [move, up]);

  const base = localFrame(s);
  if (!s || !base || !s.overlay || (phase !== "ready" && phase !== "countdown")) return null;
  const r = draft ?? base;
  const area = isAreaSource(s.source);
  const win = isWindowSource(s.source);
  const radius = win ? 12 : 0;
  const W = s.overlay.w;
  const H = s.overlay.h;

  const startResize = (c: Corner) => (e: React.MouseEvent) => {
    e.preventDefault();
    const anchor = {
      x: c === "nw" || c === "sw" ? r.x + r.w : r.x,
      y: c === "nw" || c === "ne" ? r.y + r.h : r.y,
    };
    drag.current = { anchor, box: r };
    setDraft(r);
  };

  const micOn = mic?.mic ?? s.mic_wanted;
  const showClicks = clicks ?? s.show_clicks;
  // Mic on but not allowed: known up front, so the popover shows before any toggle.
  const denied = micOn && (mic?.permission ?? s.mic_permission) === "denied" && !popDismissed;
  const toggleMic = async () => {
    try {
      const m = await invoke<MicResult>("recording_toggle_mic");
      setMic(m);
      setPopDismissed(false);
    } catch {
      /* Rust keeps the setting as it was */
    }
  };
  const toggleClicks = async () => {
    try {
      setClicks(await invoke<boolean>("recording_toggle_clicks"));
    } catch {
      /* unchanged */
    }
  };

  const cx = r.x + r.w / 2;
  // What the Dock leaves of this display: the control and its notes stay above it.
  const bottom = H - Math.max(0, s.dock ?? 0);
  const barTop = controlTop(r, bottom);

  // The corners' box: a little outside the area, kept inside this window.
  const gap = 8;
  const bx = Math.max(6, r.x - gap);
  const by = Math.max(6, r.y - gap);
  const box = { x: bx, y: by, w: Math.min(W - 6, r.x + r.w + gap) - bx, h: Math.min(H - 6, r.y + r.h + gap) - by };
  const cornerR = r.w >= W ? 0 : 20;
  const arm = (c: Corner): React.CSSProperties => {
    const left = c === "nw" || c === "sw";
    const top = c === "nw" || c === "ne";
    return {
      position: "absolute",
      width: ARM,
      height: ARM,
      [left ? "left" : "right"]: 0,
      [top ? "top" : "bottom"]: 0,
      border: "0 solid #fff",
      [`border${top ? "Top" : "Bottom"}Width`]: 4,
      [`border${left ? "Left" : "Right"}Width`]: 4,
      [`border${top ? "Top" : "Bottom"}${left ? "Left" : "Right"}Radius`]: cornerR,
      pointerEvents: "auto",
      cursor: c === "nw" || c === "se" ? "nwse-resize" : "nesw-resize",
    };
  };

  const label = area ? (
    <>
      {`${Math.round(r.w)} × ${Math.round(r.h)}`} <span className="font-sans text-white/70">· drag a corner to resize</span>
    </>
  ) : (
    <span className="font-sans">
      {isWindowSource(s.source) ? s.source.window.title || "Window" : "Whole screen"}
      {win && <span className="text-white/70"> · follows the window</span>}
    </span>
  );
  const labelTop = area ? Math.max(30, r.y - 38) : r.y - 30 >= 30 ? r.y - 30 : r.y + 6;

  return (
    <div data-testid="ready" className="fixed inset-0 select-none overflow-hidden">
      <div
        data-testid="ready-frame"
        className="pointer-events-none absolute"
        style={{
          left: r.x,
          top: r.y,
          width: r.w,
          height: r.h,
          borderRadius: radius,
          boxShadow: `0 0 0 100000px ${SHADE}`,
          background: countdown ? "rgba(8,9,12,0.18)" : undefined,
        }}
      />
      {area ? (
        <div className="pointer-events-none absolute" style={{ left: box.x, top: box.y, width: box.w, height: box.h }}>
          {CORNERS.map((c) => (
            <i key={c} data-testid="handle" style={arm(c)} onMouseDown={startResize(c)} />
          ))}
        </div>
      ) : (
        <div
          className="pointer-events-none absolute"
          style={{
            left: r.x,
            top: r.y,
            width: r.w,
            height: r.h,
            borderRadius: radius,
            boxShadow: "0 0 0 2px rgba(255,255,255,0.92)",
          }}
        />
      )}
      {!countdown && (
        <div
          className="pointer-events-none absolute whitespace-nowrap rounded bg-black/75 px-1.5 py-0.5 font-mono text-[11px] text-white"
          style={{ left: area || r.y - 30 >= 30 ? r.x : r.x + r.w / 2, top: labelTop, transform: !area && r.y - 30 < 30 ? "translateX(-50%)" : undefined }}
        >
          {label}
        </div>
      )}

      {countdown && (
        <div
          className="pointer-events-none absolute flex flex-col items-center justify-center gap-2.5"
          style={{ left: r.x, top: r.y, width: r.w, height: r.h }}
        >
          {onKey ? (
            <button
              type="button"
              tabIndex={-1}
              data-testid="count"
              aria-label="Start recording"
              onClick={record}
              className="pointer-events-auto flex h-[120px] w-[120px] cursor-pointer items-center justify-center rounded-full bg-ink/70 text-white shadow-[0_6px_18px_rgba(0,0,0,0.25)] hover:bg-ink/80"
            >
              <Icon d={KEYBOARD} size={56} />
            </button>
          ) : (
            <div
              data-testid="count"
              className="flex h-[120px] w-[120px] items-center justify-center rounded-full bg-ink/70 text-[64px] font-semibold tabular-nums text-white shadow-[0_6px_18px_rgba(0,0,0,0.25)]"
            >
              {count ?? countdownS}
            </div>
          )}
          <div className="rounded-md bg-black/75 px-2 py-1 text-[11px] text-white/85">
            {!onKey ? "Any key cancels" : focused ? "Any key starts · Esc cancels" : "Keys go to another app · click here"}
          </div>
        </div>
      )}

      {!countdown && (
        <div className={`${DARK} absolute -translate-x-1/2`} style={{ left: cx, top: barTop }}>
          {denied ? (
            <button type="button" className={`${DARK_BTN} bg-[#3b3f48] text-[#ffb4ab]`} title="Microphone" onClick={toggleMic}>
              {I.micOff}Mic
            </button>
          ) : (
            <button
              type="button"
              aria-pressed={micOn}
              title={micOn ? "Microphone on (click for Off)" : "Microphone off (click to turn on)"}
              className={`${DARK_BTN} ${micOn ? "bg-[#3b3f48]" : ""}`}
              onClick={toggleMic}
            >
              {micOn ? I.mic : I.micOff}Mic
              <OffTag off={!micOn} />
            </button>
          )}
          {s.computer_audio && (
            <span
              role="img"
              aria-label="Records computer audio"
              title="Records computer audio (change in Settings)"
              className="flex h-[26px] min-w-[26px] items-center justify-center text-white/60"
            >
              {I.speaker}
            </span>
          )}
          {s.clicks !== false && (
            <button
              type="button"
              aria-pressed={showClicks}
              title="Show clicks: draws a ring where you click into the video. Agents always get the clicks as text."
              className={`${DARK_BTN} ${showClicks ? "bg-[#3b3f48]" : ""}`}
              onClick={toggleClicks}
            >
              {/* On has the hover's colour: under the mouse, only "off" shows that it changed. */}
              {I.clicks}Show clicks
              <OffTag off={!showClicks} />
            </button>
          )}
          <span className="mx-0.5 h-4 w-px bg-white/20" />
          <button
            type="button"
            title="Record (Enter)"
            className={`${DARK_BTN} bg-danger px-2.5 font-semibold hover:!bg-[#c02418]`}
            onClick={record}
          >
            <span className="h-[9px] w-[9px] rounded-full bg-white" />
            Record <span className="text-[10px] font-medium text-white/65">↵</span>
          </button>
          <button
            type="button"
            aria-label="Cancel"
            title="Cancel (Esc)"
            className={DARK_BTN}
            onClick={() => void invoke("recording_discard").catch(() => {})}
          >
            {I.x}
          </button>
        </div>
      )}
      {!countdown && error && (
        <div
          role="alert"
          className="absolute max-w-[420px] -translate-x-1/2 rounded-[10px] bg-ink px-3 py-2 text-[12px] leading-[1.45] text-[#ffb4ab] shadow-[0_6px_18px_rgba(0,0,0,0.25)]"
          style={{ left: cx, top: barTop + 44 > bottom - 40 ? Math.max(8, barTop - 44) : barTop + 44 }}
        >
          Couldn't start the recording: {error}
        </div>
      )}
      {!countdown && denied && (
        <div
          className="absolute w-[270px] rounded-[10px] bg-ink px-3 py-2.5 text-[12px] leading-[1.45] text-white shadow-[0_6px_18px_rgba(0,0,0,0.25)]"
          style={{ left: Math.min(cx + 200, W - 280), top: Math.max(8, barTop - 30) }}
        >
          <b className="font-semibold">Microphone is off for SnapToCursor.</b> Turn it on in {isPc() ? "Settings" : "System Settings"} to
          record your voice. The recording still works without it.
          <div className="mt-2 flex gap-1.5">
            <button
              type="button"
              className="h-6 cursor-pointer rounded-md bg-white px-2.5 text-[12px] font-semibold text-ink"
              onClick={() => void invoke("recording_open_mic_settings").catch(() => {})}
            >
              {isPc() ? "Open Settings" : "Open System Settings"}
            </button>
            <button
              type="button"
              className="h-6 cursor-pointer rounded-md bg-transparent px-2.5 text-[12px] text-white shadow-[inset_0_0_0_0.5px_rgba(255,255,255,0.35)]"
              onClick={() => setPopDismissed(true)}
            >
              Not now
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * A toggle's grey "off". When on, it keeps its room with an invisible "off" drawn by CSS (not
 * text, so the button's name and text don't say off), so the control's width never changes
 * and its buttons don't move under the mouse.
 */
function OffTag({ off }: { off: boolean }) {
  return off ? (
    <span data-testid="off-tag" className="text-white/60">
      {" off"}
    </span>
  ) : (
    <span data-testid="off-tag" aria-hidden="true" className="invisible after:content-['off']" />
  );
}
