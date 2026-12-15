import { useEffect, useId, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useT } from "../i18n";

/** The smallest area worth recording, on either side (points): a smaller drag in the picker is a
 *  click, and a resize stops there. */
export const MIN_RECORD_PT = 32;

/** A rect in global points. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Externally tagged, snake_case, like Rust's `Source`. */
export type Source =
  | { display: { id: number } }
  | { area: { display: number; rect: Rect } }
  | { window: { id: number; title: string } };

/** When a recording starts once its area is picked: at once, after the countdown, or on a key. */
export type Start = "now" | "countdown" | "key";

/** The toolbar's cycle: now → countdown → key → now. */
export function nextStart(s: Start): Start {
  return s === "now" ? "countdown" : s === "countdown" ? "key" : "now";
}

export type Phase = "idle" | "ready" | "countdown" | "recording" | "paused" | "editing";

/** `recording://state`, also what `recording_state` returns. */
export interface StatePayload {
  phase: Phase;
  elapsed_ms: number;
  disk_warning: boolean;
  /** The mic is (or will be) recorded: on and allowed; while recording, what the take has. */
  mic: boolean;
  /** The Mic setting is on, whatever the permission says. */
  mic_wanted: boolean;
  /** While recording: the take's mic is muted (the pill's Mic button). Absent: no. */
  mic_muted?: boolean;
  mic_permission: "not_asked" | "allowed" | "denied";
  /** Computer audio is (or will be) recorded; while recording, what the take has. */
  computer_audio: boolean;
  /** While recording: the take's computer audio is muted (the pill's Speaker button). Absent: no. */
  computer_audio_muted?: boolean;
  /** Mic and computer audio are on and the output is speakers: the call may echo. */
  speakers?: boolean;
  show_clicks: boolean;
  /** The recorder sees clicks (absent: yes); false hides Show clicks. */
  clicks?: boolean;
  /** `WebM` or `MP4` (absent: MP4). */
  video_label?: string;
  /** When the recording starts after the pick (the picker's toolbar cycles it); `countdown_s`
   * is the countdown's length. */
  start: Start;
  countdown_s: number;
  /** The record shortcut (an accelerator), which also stops a recording. Absent in older builds. */
  shortcut?: string;
  source: Source | null;
  frame: Rect | null;
  /** The full-display window's frame: draw `frame` at `frame - overlay`. */
  overlay: Rect | null;
  /** The display holding `frame` (its id): a window resized on the ready screen becomes an area there. */
  display?: number | null;
  /** The points at that display's bottom the Dock takes (0 when none): stay above them. */
  dock?: number;
  /**
   * Linux, while recording: the pill in its window, which covers `overlay` (the work area); the
   * only part of that window that takes clicks. Absent elsewhere: the pill has its own small window.
   */
  pill?: Rect | null;
  /** While recording (not Linux): the side of the pill's window kept for its tooltip. */
  pill_tip?: "above" | "below" | null;
  /**
   * While recording: why a source the person turned on didn't come on, shown for a few seconds
   * in the pill's tip slot (the session clears it). Absent or null: nothing to say.
   */
  audio_note?: AudioNote | null;
}

export type AudioNote = "mic_failed" | "computer_failed" | "mic_denied";

export type Ask = "none" | "confirm_discard" | "confirm_restart" | "confirm_back" | "esc_again";

/** The recording's keys, as Rust registers them (`recording::keys`): ⌃⌘ on macOS, Ctrl+Alt+Shift elsewhere. */
export type TakeKey = "back" | "pause" | "mic" | "restart" | "discard";
const KEY_CHAR: Record<TakeKey, [string, string]> = {
  back: ["Esc", "Esc"],
  pause: ["P", "P"],
  mic: ["M", "M"],
  restart: ["R", "R"],
  discard: ["⌫", "Backspace"],
};
export function takeKey(k: TakeKey, pc: boolean): string {
  return pc ? `Ctrl+Alt+Shift+${KEY_CHAR[k][1]}` : `⌃⌘${KEY_CHAR[k][0]}`;
}
/** How long Esc alone goes back after a take starts (Rust's `keys::ESC_WINDOW`). */
export const ESC_WINDOW_MS = 3000;
/** How long the pill's start hint (a source is off) shows, once the Esc note's seconds are over. */
export const START_HINT_MS = 4000;

/** The latest recording state: fetched once, then followed from the event. */
export function useRecordingState(): StatePayload | null {
  const [state, setState] = useState<StatePayload | null>(null);
  useEffect(() => {
    let live = true;
    const un = listen<StatePayload>("recording://state", (e) => {
      if (live) setState(e.payload);
    });
    invoke<StatePayload>("recording_state")
      .then((s) => {
        // An event that arrived first is newer than this answer.
        if (live) setState((cur) => cur ?? s);
      })
      .catch(() => {});
    return () => {
      live = false;
      void un.then((f) => f());
    };
  }, []);
  return state;
}

/** The frame in this window's own points, or null when either is unknown. */
export function localFrame(s: StatePayload | null): Rect | null {
  if (!s?.frame || !s.overlay) return null;
  return { x: s.frame.x - s.overlay.x, y: s.frame.y - s.overlay.y, w: s.frame.w, h: s.frame.h };
}

/** `m:ss`. */
export function fmtTime(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function isWindowSource(s: Source | null): s is { window: { id: number; title: string } } {
  return !!s && "window" in s;
}
export function isAreaSource(s: Source | null): s is { area: { display: number; rect: Rect } } {
  return !!s && "area" in s;
}

/** Icons from the mock (24-grid, stroked in the current colour). */
/** A keyboard (the wait for a key on the countdown screen). */
export const KEYBOARD = (
  <>
    <rect x="2.5" y="6" width="19" height="12" rx="2" />
    <path d="M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M8 14h8" />
  </>
);

export function Icon({ d, size = 14, fill = false }: { d: React.ReactNode; size?: number; fill?: boolean }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={fill ? "currentColor" : "none"}
      stroke={fill ? "none" : "currentColor"}
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className="block"
    >
      {d}
    </svg>
  );
}

const MIC = (
  <>
    <path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z" />
    <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21" />
  </>
);
/** The capsule inside the mic outline, which the level fills: y 3–15. */
const CAPSULE = "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z";
const CAPSULE_TOP = 3;
const CAPSULE_H = 12;

/** `recording://mic-level`: 0–1 while the picker's mic meter runs, null once it stops. */
export const MIC_LEVEL_EVENT = "recording://mic-level";

/**
 * The mic icon filled from the bottom by the live input level, like a bar. It follows the
 * level event itself, so only this icon redraws ~20 times a second. Nothing fills until Rust
 * sends a level (it meters only in Video mode with Mic on and allowed).
 */
export function MicLevel() {
  const [level, setLevel] = useState<number | null>(null);
  const clip = useId();
  useEffect(() => {
    let live = true;
    const un = listen<number | null>(MIC_LEVEL_EVENT, (e) => {
      if (live) setLevel(e.payload);
    });
    return () => {
      live = false;
      void un.then((f) => f());
    };
  }, []);
  const h = Math.min(1, Math.max(0, level ?? 0)) * CAPSULE_H;
  return (
    <span className="relative block" data-testid="mic-level" data-level={level ?? ""}>
      <Icon
        d={
          <>
            {MIC}
            <clipPath id={clip}>
              <path d={CAPSULE} />
            </clipPath>
            <rect
              x={9}
              y={CAPSULE_TOP + CAPSULE_H - h}
              width={6}
              height={h}
              clipPath={`url(#${clip})`}
              fill="currentColor"
              stroke="none"
            />
          </>
        }
      />
    </span>
  );
}

export const I = {
  mic: <Icon d={MIC} />,
  micOff: (
    <Icon
      d={
        <>
          {MIC}
          <path d="M4 4l16 16" />
        </>
      }
    />
  ),
  clicks: (
    <Icon
      d={
        <>
          <path d="M10 10l9.5 3.8-4 1.6-1.6 4z" />
          <path d="M5.5 3.5l1.2 2M3 8l2.3.5M10 2.5l-.4 2.4" />
        </>
      }
    />
  ),
  timer: (
    <Icon
      d={
        <>
          <circle cx="12" cy="13.5" r="7.5" />
          <path d="M12 13.5V9.5M10 2.5h4" />
        </>
      }
    />
  ),
  speaker: (
    <Icon
      d={
        <>
          <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
          <path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11" />
        </>
      }
    />
  ),
  speakerOff: (
    <Icon
      d={
        <>
          <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
          <path d="M15.5 9.5l5 5M20.5 9.5l-5 5" />
        </>
      }
    />
  ),
  pause: (
    <Icon
      size={13}
      fill
      d={
        <>
          <rect x="6.5" y="5" width="3.5" height="14" rx="1" />
          <rect x="14" y="5" width="3.5" height="14" rx="1" />
        </>
      }
    />
  ),
  play: <Icon size={13} fill d={<path d="M8 5.5v13l10.5-6.5z" />} />,
  restart: (
    <Icon
      size={13}
      d={
        <>
          <path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3" />
          <path d="M4.5 4v4h4" />
        </>
      }
    />
  ),
  trash: <Icon size={13} d={<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13" />} />,
  x: <Icon size={13} d={<path d="M6 6l12 12M18 6L6 18" />} />,
  check: <Icon size={13} d={<path d="M5.5 12.5l4.5 4.5L19 7.5" />} />,
  camera: <Icon size={12} d={<><path d="M4 8h3l1.5-2h7L17 8h3v11H4z" /><circle cx="12" cy="13" r="3.5" /></>} />,
  video: <Icon size={12} d={<><rect x="3" y="6.5" width="12.5" height="11" rx="2" /><path d="M15.5 10.5l5-3v9l-5-3z" /></>} />,
};

/** Shared class names of the dark controls (the mark menu's look). */
export const DARK = "flex items-center gap-0.5 whitespace-nowrap rounded-[10px] bg-hud p-1 text-[12.5px] text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,0.25)]";
/** No background of its own (buttons are transparent by default): a second `bg-*` on the same
 *  button would lose or win by its place in the built CSS, not by the order of the classes. */
// The ring only for the keyboard: the pill window takes focus when it opens, and a ring on Stop
// from the first second looked like a selected button.
export const DARK_BTN = "flex h-[26px] min-w-[26px] cursor-pointer items-center justify-center gap-[5px] rounded-md border-0 px-[7px] text-inherit outline-none hover:bg-hud-hover focus-visible:outline-2 focus-visible:outline-cursor";

/** The mic's icon on its toggle: struck through when off or not allowed, else the live level
 *  when the meter runs for it (`live`), else the plain mic. */
export function micIcon(on: boolean, denied: boolean, live: boolean): React.ReactNode {
  if (!on || denied) return I.micOff;
  return live ? <MicLevel /> : I.mic;
}

/**
 * Mic, Computer audio and Show clicks look the same on every screen that has them (the picker's
 * Video bar, the ready screen before a take): lit when on, dimmed when off, in the warning colour
 * when the mic isn't allowed, in amber when the speakers may echo. `after` is the picker's key.
 */
export function HudToggle({
  on,
  tone,
  icon,
  label,
  title,
  onClick,
  name,
  after,
}: {
  on: boolean;
  tone?: "warn" | "caution";
  icon: React.ReactNode;
  label: string;
  title: string;
  onClick: () => void;
  name?: string;
  after?: React.ReactNode;
}) {
  const text = tone === "warn" ? "!text-hud-warn" : tone === "caution" ? "!text-hud-caution" : on ? "" : "!text-hud-dim";
  return (
    <button
      type="button"
      // Never in the Tab order: keys pick and start here, the mouse changes these.
      tabIndex={-1}
      aria-pressed={on}
      aria-label={name}
      title={title}
      onClick={onClick}
      className={`${DARK_BTN} ${on ? "bg-hud-lit hover:!bg-hud-lit-hover" : ""} ${text}`}
    >
      {icon}
      {label}
      {after}
    </button>
  );
}

/** Mic and computer audio on, through speakers: said in words, not only by the amber button. */
/** The echo note's height, and the gap between it and the sound toggles. */
const NOTE_H = 26;
const NOTE_GAP = 12;

/**
 * Where the sound toggles and the echo note under them sit, as `bottom` in points, above a Dock
 * `dock` points tall (0 without one). A window as tall as the screen allows ends where the Dock
 * starts: the toggles sit just above that edge and the note just below it, over the Dock, each
 * half the gap away. Without room for that (no Dock, or a small one) the note sits 6 pt above
 * the screen's edge with the toggles over it. The same whether the note shows or not, so nothing
 * moves when it does.
 */
export function soundRows(dock: number): { toggles: number; note: number } {
  const note = dock - NOTE_GAP / 2 - NOTE_H;
  if (note >= 6) return { toggles: dock + NOTE_GAP / 2, note };
  return { toggles: 6 + NOTE_H + NOTE_GAP, note: 6 };
}

export function EchoNote({ className = "", style }: { className?: string; style?: React.CSSProperties }) {
  const t = useT();
  return (
    <div
      data-testid="echo-note"
      className={`flex items-center gap-1.5 whitespace-nowrap rounded-md bg-hud px-2 py-1 text-[12px] text-hud-caution shadow-[0_0_0_0.5px_var(--color-hud-edge)] ${className}`}
      style={style}
    >
      <Icon d={HEADPHONES} />
      {t("rec-echo-note")}
    </div>
  );
}
const HEADPHONES = <path d="M4 15v-3a8 8 0 0 1 16 0v3M4 15h3v5H5a1 1 0 0 1-1-1zM20 15h-3v5h2a1 1 0 0 0 1-1z" />;

/**
 * The ready control's top: under the source, or inside its bottom when there's no room below
 * it (a whole screen, or a source down to the Dock), never below `bottom` (the display's
 * height less the Dock's inset).
 */
export function controlTop(r: { y: number; h: number }, bottom: number): number {
  const below = r.y + r.h + 14;
  if (below + 40 <= bottom) return below;
  return Math.max(8, Math.min(r.y + r.h, bottom) - 50);
}

/** The countdown's circle and the hint under it, with a margin: an area at least this big holds it. */
/** The countdown or key button, its hint and the sound line under it. */
export const COUNTDOWN_SIZE = { w: 260, h: 200 };
const COUNTDOWN_GAP = 14;

/**
 * Where the countdown goes, in the window's points: in the middle of the source when it fits
 * there; otherwise just outside it, above, then below, then beside it (right, then left), kept
 * on the display (`W` wide, `bottom` less the Dock). A source with room nowhere around it is
 * nearly the display's size, so the countdown fits inside after all.
 */
export function countdownBox(r: Rect, W: number, bottom: number): Rect & { inside: boolean } {
  const { w, h } = COUNTDOWN_SIZE;
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, hi));
  const cx = clamp(r.x + r.w / 2 - w / 2, 8, W - w - 8);
  const cy = clamp(r.y + r.h / 2 - h / 2, 8, bottom - h - 8);
  if (r.w >= w && r.h >= h) return { x: r.x + r.w / 2 - w / 2, y: r.y + r.h / 2 - h / 2, w, h, inside: true };
  const above = r.y - COUNTDOWN_GAP - h;
  if (above >= 8) return { x: cx, y: above, w, h, inside: false };
  const below = r.y + r.h + COUNTDOWN_GAP;
  if (below + h <= bottom - 8) return { x: cx, y: below, w, h, inside: false };
  const right = r.x + r.w + COUNTDOWN_GAP;
  if (right + w <= W - 8) return { x: right, y: cy, w, h, inside: false };
  const left = r.x - COUNTDOWN_GAP - w;
  if (left >= 8) return { x: left, y: cy, w, h, inside: false };
  return { x: cx, y: cy, w, h, inside: true };
}
