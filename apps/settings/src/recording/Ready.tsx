import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isPc } from "../screenshot/platform";
import {
  controlTop,
  countdownBox,
  DARK,
  DARK_BTN,
  I,
  Icon,
  isAreaSource,
  KEYBOARD,
  isWindowSource,
  localFrame,
  MIN_RECORD_PT,
  useRecordingState,
  type Rect,
} from "./state";
import { rich } from "@snaptocursor/i18n";
import { useT } from "../i18n";

type Corner = "nw" | "ne" | "sw" | "se";
const CORNERS: Corner[] = ["nw", "ne", "sw", "se"];
const ARM = 34;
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
 * The ready state, full display: the source stays clear and the rest is shaded. An area or a
 * window has the viewfinder corners as resize handles (a window resized becomes that area); the
 * whole screen gets a plain outline.
 * A pick starts the recording itself, so this mostly shows the countdown, where any key cancels
 * the recording. Below it the small dark control (Mic, Show clicks, Record, Cancel) shows only
 * when the start failed, to try again.
 */
export default function Ready() {
  const t = useT();
  const s = useRecordingState();
  const phase = s?.phase;
  const [draft, setDraft] = useState<Rect | null>(null);
  const [mic, setMic] = useState<MicResult | null>(null);
  const [clicks, setClicks] = useState<boolean | null>(null);
  const [audio, setAudio] = useState<boolean | null>(null);
  const [popDismissed, setPopDismissed] = useState(false);
  const [count, setCount] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  // A corner held (the opposite corner stays at `anchor`), or the area held to move it (`from`,
  // where the mouse went down). `box` is the area then, `prev` the resize shown before.
  const drag = useRef<
    | { kind: "resize"; anchor: { x: number; y: number }; box: Rect; prev: Rect | null }
    | { kind: "move"; from: { x: number; y: number }; box: Rect; prev: Rect | null }
    | null
  >(null);
  // A corner is held: a timed countdown waits, and starts again from the top on release.
  const [dragging, setDragging] = useState(false);
  // The last hold moved the area: the click that ends it on the countdown's button isn't a start.
  const moved = useRef(false);
  // The last resize on its way to Rust: Record waits for it, so a key pressed right after the
  // release records the new area, not the old one.
  const resized = useRef<Promise<unknown> | null>(null);
  const live = useRef({ s, draft });
  live.current = { s, draft };

  // Rust's answers win once they arrive.
  useEffect(() => setMic(null), [s?.mic_wanted, s?.mic_permission]);
  // Every new state from Rust wins over the toggle's answer, even with the same value as before
  // (Settings may have changed it meanwhile).
  useEffect(() => setClicks(null), [s]);
  // A resize lasts as long as its countdown. Every other phase drops it: a take started on a key
  // passes through Ready too fast for this page to see, and the next pick showed the old resize.
  useEffect(() => {
    if (phase !== "countdown") {
      drag.current = null;
      setDragging(false);
      setDraft(null);
    }
    if (phase !== "ready" && phase !== "countdown") setError(null);
  }, [phase]);

  // Record (the button, Enter, or the countdown's end); a refusal shows under the control.
  // One start at a time: a second key or click while it is under way asks nothing more. A failed
  // start can be tried again; a new phase ends it.
  const starting = useRef(false);
  useEffect(() => {
    starting.current = false;
  }, [phase]);
  const record = useCallback(() => {
    // Mid-resize, the area isn't settled yet: the release decides it first.
    if (starting.current || drag.current) return;
    starting.current = true;
    setError(null);
    const pending = resized.current;
    (pending ? pending.then(() => invoke("recording_record")) : invoke("recording_record")).catch((e: unknown) => {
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
    if (dragging) return;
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
  }, [timed, countdownS, record, dragging]);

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
    if (d.kind === "move") {
      // The whole area follows the mouse, kept on this display.
      const b = d.box;
      const x = clamp(b.x + e.clientX - d.from.x, (o?.w ?? Infinity) - b.w);
      const y = clamp(b.y + e.clientY - d.from.y, (o?.h ?? Infinity) - b.h);
      setDraft({ x, y, w: b.w, h: b.h });
      moved.current = true;
      return;
    }
    const p = { x: clamp(e.clientX, o?.w ?? Infinity), y: clamp(e.clientY, o?.h ?? Infinity) };
    const r = norm(d.anchor, p);
    // Never smaller than the minimum: the dragged corner stops there.
    if (r.w < MIN_RECORD_PT) p.x = d.anchor.x + (p.x < d.anchor.x ? -MIN_RECORD_PT : MIN_RECORD_PT);
    if (r.h < MIN_RECORD_PT) p.y = d.anchor.y + (p.y < d.anchor.y ? -MIN_RECORD_PT : MIN_RECORD_PT);
    setDraft(norm(d.anchor, p));
  }, []);
  const up = useCallback(() => {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    setDragging(false);
    const { s: cur, draft: r } = live.current;
    // Pressed and let go without a move: nothing changed, and a window stays a window.
    if (!r || (r.x === d.box.x && r.y === d.box.y && r.w === d.box.w && r.h === d.box.h)) {
      setDraft(d.prev);
      return;
    }
    if (!cur?.overlay) return;
    // A window resized or moved is recorded as the area it now shows, on the window's display.
    const display = isAreaSource(cur.source) ? cur.source.area.display : isWindowSource(cur.source) ? cur.display : null;
    if (display == null) return;
    const rect = { x: r.x + cur.overlay.x, y: r.y + cur.overlay.y, w: r.w, h: r.h };
    const sent: Promise<unknown> = invoke("recording_ready", { source: { area: { display, rect } } })
      .catch(() => {})
      .finally(() => {
        if (resized.current === sent) resized.current = null;
      });
    resized.current = sent;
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
  // Resized, a window is the area being dragged: square, and sized like one.
  const resizing = draft !== null;
  const radius = win && !resizing ? 12 : 0;
  const handles = area || (win && s.display != null);
  const W = s.overlay.w;
  const H = s.overlay.h;

  const startResize = (c: Corner) => (e: React.MouseEvent) => {
    e.preventDefault();
    const anchor = {
      x: c === "nw" || c === "sw" ? r.x + r.w : r.x,
      y: c === "nw" || c === "ne" ? r.y + r.h : r.y,
    };
    drag.current = { kind: "resize", anchor, box: r, prev: draft };
    setDragging(true);
    setDraft(r);
  };
  const startMove = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    moved.current = false;
    drag.current = { kind: "move", from: { x: e.clientX, y: e.clientY }, box: r, prev: draft };
    setDragging(true);
  };

  const micOn = mic?.mic ?? s.mic_wanted;
  const showClicks = clicks ?? s.show_clicks;
  const audioOn = audio ?? s.computer_audio;
  // Speakers with the mic on: the mic hears the call too. Only while this screen's own toggle
  // agrees, so turning it off clears the warning at once.
  const echo = audioOn && !!s.speakers;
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
  const toggleAudio = async () => {
    try {
      setAudio(await invoke<boolean>("recording_toggle_computer_audio"));
    } catch {
      /* unchanged */
    }
  };

  const cx = r.x + r.w / 2;
  // What the Dock leaves of this display: the control and its notes stay above it.
  const bottom = H - Math.max(0, s.dock ?? 0);
  const barTop = controlTop(r, bottom);
  // In the middle of the area, or next to it when the area is too small to hold it.
  const cd = countdownBox(r, W, bottom);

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

  const label = area || resizing ? (
    <>
      {`${Math.round(r.w)} × ${Math.round(r.h)}`} <span className="font-sans text-white/70">{t("rec-area-hint")}</span>
    </>
  ) : (
    <span className="font-sans">
      {isWindowSource(s.source) ? s.source.window.title || t("rec-window") : t("rec-whole-screen")}
      {win && <span className="text-white/70"> {handles ? t("rec-follows-window-area") : t("rec-follows-window")}</span>}
    </span>
  );
  // The countdown just above a small area takes the label's place: the label goes under it.
  const under = countdown && !cd.inside && cd.y < r.y;
  const above = under || handles || r.y - 30 >= 30;
  const labelTop = under ? r.y + r.h + 14 : handles ? Math.max(30, r.y - 38) : above ? r.y - 30 : r.y + 6;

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
      {handles && (
        // Held anywhere inside, the area moves. The corners and the countdown's button sit above.
        <div
          data-testid="move"
          className="absolute"
          style={{ left: r.x, top: r.y, width: r.w, height: r.h, cursor: "move" }}
          onMouseDown={startMove}
        />
      )}
      {handles ? (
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
      {(!countdown || handles) && (
        <div
          data-testid="ready-label"
          className="pointer-events-none absolute whitespace-nowrap rounded bg-black/75 px-1.5 py-0.5 font-mono text-[12px] text-white"
          style={{ left: above ? r.x : r.x + r.w / 2, top: labelTop, transform: above ? undefined : "translateX(-50%)" }}
        >
          {label}
        </div>
      )}

      {countdown && (
        <div
          data-testid="countdown"
          data-inside={cd.inside}
          className="pointer-events-none absolute flex flex-col items-center justify-center gap-2.5"
          style={{ left: cd.x, top: cd.y, width: cd.w, height: cd.h }}
        >
          {onKey ? (
            <button
              type="button"
              tabIndex={-1}
              data-testid="count"
              aria-label={t("rec-start-recording")}
              // Held and dragged, it moves the area like the rest of it; clicked, it starts.
              onMouseDown={handles ? startMove : undefined}
              onClick={() => {
                if (moved.current) moved.current = false;
                else record();
              }}
              className="pointer-events-auto flex h-[120px] w-[120px] cursor-pointer items-center justify-center rounded-full bg-hud/70 text-white shadow-[0_6px_18px_rgba(0,0,0,0.25)] hover:bg-hud/80"
            >
              <Icon d={KEYBOARD} size={56} />
            </button>
          ) : (
            <div
              data-testid="count"
              className="flex h-[120px] w-[120px] items-center justify-center rounded-full bg-hud/70 text-[64px] font-semibold tabular-nums text-white shadow-[0_6px_18px_rgba(0,0,0,0.25)]"
            >
              {count ?? countdownS}
            </div>
          )}
          <div className="whitespace-nowrap rounded-md bg-black/75 px-2 py-1 text-[12px] text-white/90">
            {!onKey ? t("rec-any-key-cancels") : focused ? t("rec-any-key-starts") : t("rec-keys-elsewhere")}
          </div>
          {/* What the take will hear, chosen in the picker: seen before it starts, not after. */}
          {/* What the take will hear, chosen in the picker; changed here with a click (keys
              can't: any key starts the take). */}
          <div
            data-testid="ready-sound"
            className="pointer-events-auto flex items-center gap-0.5 whitespace-nowrap rounded-md bg-black/75 p-0.5 text-[12px]"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              tabIndex={-1}
              aria-pressed={micOn}
              title={micOn && (mic?.permission ?? s.mic_permission) === "denied" ? t("picker-mic-denied") : micOn ? t("picker-mic-on") : t("picker-mic-off")}
              onClick={() => void toggleMic()}
              className={`flex h-[22px] cursor-pointer items-center gap-1 rounded px-1.5 hover:bg-white/15 ${
                micOn && (mic?.permission ?? s.mic_permission) === "denied" ? "text-hud-warn" : micOn ? "text-white/90" : "text-white/50"
              }`}
            >
              {micOn && !(micOn && (mic?.permission ?? s.mic_permission) === "denied") ? I.mic : I.micOff}
              {micOn ? t("rec-mic") : t("rec-mic-off-short")}
            </button>
            <span className="h-3 w-px bg-white/25" />
            <button
              type="button"
              tabIndex={-1}
              aria-pressed={audioOn}
              title={echo ? t("picker-computer-audio-echo") : audioOn ? t("picker-computer-audio-on") : t("picker-computer-audio-off")}
              onClick={() => void toggleAudio()}
              className={`flex h-[22px] cursor-pointer items-center gap-1 rounded px-1.5 hover:bg-white/15 ${
                echo ? "text-hud-warn" : audioOn ? "text-white/90" : "text-white/50"
              }`}
            >
              {audioOn ? I.speaker : I.speakerOff}
              {audioOn ? t("picker-computer-audio") : t("rec-computer-audio-off-short")}
            </button>
          </div>
        </div>
      )}

      {!countdown && (
        <div className={`${DARK} absolute -translate-x-1/2`} style={{ left: cx, top: barTop }}>
          {denied ? (
            <button type="button" className={`${DARK_BTN} bg-hud-lit text-hud-warn`} title={t("rec-microphone")} onClick={toggleMic}>
              {I.micOff}
              {t("rec-mic")}
            </button>
          ) : (
            <button
              type="button"
              aria-pressed={micOn}
              title={micOn ? t("rec-mic-on") : t("rec-mic-off")}
              className={`${DARK_BTN} ${micOn ? "bg-hud-lit" : ""}`}
              onClick={toggleMic}
            >
              {micOn ? I.mic : I.micOff}
              {t("rec-mic")}
              <OffTag off={!micOn} />
            </button>
          )}
          <button
            type="button"
            aria-pressed={audioOn}
            title={
              echo ? t("picker-computer-audio-echo") : audioOn ? t("picker-computer-audio-on") : t("picker-computer-audio-off")
            }
            className={`${DARK_BTN} ${audioOn ? "bg-hud-lit" : ""} ${echo ? "!text-hud-warn" : ""}`}
            onClick={toggleAudio}
          >
            {audioOn ? I.speaker : I.speakerOff}
            {t("picker-computer-audio")}
            <OffTag off={!audioOn} />
          </button>
          {s.clicks !== false && (
            <button
              type="button"
              aria-pressed={showClicks}
              title={t("picker-show-clicks-hint")}
              className={`${DARK_BTN} ${showClicks ? "bg-hud-lit" : ""}`}
              onClick={toggleClicks}
            >
              {/* On has the hover's colour: under the mouse, only "off" shows that it changed. */}
              {I.clicks}
              {t("picker-show-clicks")}
              <OffTag off={!showClicks} />
            </button>
          )}
          <span className="mx-0.5 h-4 w-px bg-hud-sep" />
          <button
            type="button"
            title={t("rec-record-hint")}
            className={`${DARK_BTN} bg-danger px-2.5 font-semibold hover:!bg-[#c02418]`}
            onClick={record}
          >
            <span className="h-[9px] w-[9px] rounded-full bg-white" />
            {t("rec-record")} <span className="text-[10px] font-medium text-white/65">↵</span>
          </button>
          <button
            type="button"
            aria-label={t("settings-cancel")}
            title={t("picker-cancel-hint")}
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
          className="absolute max-w-[420px] -translate-x-1/2 rounded-[10px] bg-hud px-3 py-2 text-[12px] leading-[1.45] text-hud-warn shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,0.25)]"
          style={{ left: cx, top: barTop + 44 > bottom - 40 ? Math.max(8, barTop - 44) : barTop + 44 }}
        >
          {t("rec-start-failed", { error })}
        </div>
      )}
      {!countdown && denied && (
        <div
          className="absolute w-[270px] rounded-[10px] bg-hud px-3 py-2.5 text-[12px] leading-[1.45] text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,0.25)]"
          style={{ left: Math.min(cx + 200, W - 280), top: Math.max(8, barTop - 30) }}
        >
          {rich(t("rec-mic-denied", { platform: isPc() ? "pc" : "mac" }), {
            b: (c) => <b className="font-semibold">{c}</b>,
          })}
          <div className="mt-2 flex gap-1.5">
            <button
              type="button"
              className="h-6 cursor-pointer rounded-md bg-hud-on px-2.5 text-[12px] font-semibold text-hud-on-fg"
              onClick={() => void invoke("recording_open_mic_settings").catch(() => {})}
            >
              {isPc() ? t("settings-open-settings") : t("rec-open-system-settings")}
            </button>
            <button
              type="button"
              className="h-6 cursor-pointer rounded-md bg-transparent px-2.5 text-[12px] text-hud-fg shadow-[inset_0_0_0_0.5px_var(--color-hud-sep)]"
              onClick={() => setPopDismissed(true)}
            >
              {t("rec-not-now")}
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
  const t = useT();
  return off ? (
    <span data-testid="off-tag" className="text-hud-dim">
      {" "}
      {t("rec-off")}
    </span>
  ) : (
    // The word is drawn by CSS, so it holds its width without joining the button's name.
    <span data-testid="off-tag" data-off={` ${t("rec-off")}`} aria-hidden="true" className="invisible after:content-[attr(data-off)]" />
  );
}
