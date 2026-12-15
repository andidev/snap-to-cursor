import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { isPc } from "./platform";
import { useT } from "../i18n";

/**
 * The editors' look, light or dark with the system (`--color-backdrop-*` in index.css). On the
 * Mac the window is see-through (`editor_chrome` in Rust), its title bar part of it: the page
 * shades what's behind (no blur), keeps `TITLE_PT` clear for the traffic lights, and drags the
 * window by that strip. Elsewhere it is a solid grey under a usual title bar.
 */
export const SEE_THROUGH = !isPc();
export const EDITOR_BACKDROP = SEE_THROUGH ? "bg-backdrop-clear" : "bg-backdrop-solid";
export const TITLE_PT = SEE_THROUGH ? 28 : 0;

/** Makes the page see-through (Mac), and gives it the strip that drags the window. */
export function EditorChrome() {
  useEffect(() => {
    if (!SEE_THROUGH) return;
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
  }, []);
  if (!SEE_THROUGH) return null;
  return <div data-tauri-drag-region className="fixed inset-x-0 top-0 z-10 cursor-default" style={{ height: TITLE_PT }} />;
}

/**
 * A bar button's label, shown above it at once on hover, like the recording pill's: its name or
 * hint, and its keys when the button doesn't already show them. Spread it on the button.
 */
export function barTip(text: string, keys?: string): { "data-tip": string; "data-keys"?: string } {
  return keys ? { "data-tip": text, "data-keys": keys } : { "data-tip": text };
}

type Tip = { text: string; keys: string | null; el: Element };

/**
 * The bar button under the pointer. A disabled button gets no mouse events in some webviews (it
 * lets them through to the bar), so it is found by where it is.
 */
function tipTarget(bar: HTMLElement, e: { target: EventTarget | null; clientX: number; clientY: number }): Element | null {
  const hit = (e.target as Element | null)?.closest?.("[data-tip]");
  if (hit && bar.contains(hit)) return hit;
  for (const el of bar.querySelectorAll("[data-tip]")) {
    const r = el.getBoundingClientRect();
    if (e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom) return el;
  }
  return null;
}

/** Room the label keeps from the window's sides, in points. */
const TIP_EDGE = 8;

/**
 * The bottom of the editors, from the window's edge up, one gap between each: the bar's hover
 * label, the bar, the pill above it (the start hint, "Press Esc again", an error), then the
 * image. In points; Rust's `EDITOR_BAR_ROOM` is `BAR_ROOM_PT`.
 */
export const BAR_GAP = 12;
const TIP_H = 24;
const BAR_H = 34;
const PILL_H = 28;
/** The bar's bottom edge, above its label. */
export const BAR_BOTTOM = BAR_GAP + TIP_H + BAR_GAP;
/** A pill's bottom edge, above the bar. */
export const PILL_BOTTOM = BAR_BOTTOM + BAR_H + BAR_GAP;
/** The room under the image for all of it. */
export const BAR_ROOM_PT = PILL_BOTTOM + PILL_H + BAR_GAP;

/**
 * The editors' floating bar, at the bottom of the window, like the picker's toolbar and the
 * recording pill (light or dark with the system): drag it by its background.
 * `error` shows as the red pill above it; `above` holds other pills that sit there. A button
 * with `barTip` shows its label under the bar while the pointer is on it (the hints sit above).
 */
export function FrostedBar({ error, above, children }: { error: string | null; above?: ReactNode; children: ReactNode }) {
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const grab = useRef<{ x: number; y: number } | null>(null);
  const barRef = useRef<HTMLDivElement>(null);
  const tipRef = useRef<HTMLSpanElement>(null);
  const [tip, setTip] = useState<Tip | null>(null);

  /** Over a button, its label; over the bar between buttons, the label already up (no flicker
   *  moving across); off the bar, or dragging it, none. */
  const hover = (e: { target: EventTarget | null; clientX: number; clientY: number } | null) => {
    const bar = barRef.current;
    const el = e && bar && !grab.current ? tipTarget(bar, e) : null;
    const onBar = !!e && !!bar && !grab.current && bar.contains(e.target as Node);
    setTip((was) => {
      if (!el) return onBar ? was : null;
      const text = el.getAttribute("data-tip") ?? "";
      const keys = el.getAttribute("data-keys");
      return was && was.el === el && was.text === text && was.keys === keys ? was : { text, keys, el };
    });
  };

  // The label sits centred under its button, inside the window.
  useLayoutEffect(() => {
    const bar = barRef.current;
    const label = tipRef.current;
    if (!tip || !bar || !label) return;
    const b = bar.getBoundingClientRect();
    const r = tip.el.getBoundingClientRect();
    const w = label.offsetWidth;
    const left = Math.max(TIP_EDGE, Math.min(window.innerWidth - TIP_EDGE - w, r.left + r.width / 2 - w / 2));
    label.style.left = `${left - b.left}px`;
  });

  // A button's label follows it as the bar changes (Discard asking, Done busy).
  useEffect(() => {
    if (tip && !tip.el.isConnected) setTip(null);
  });

  useEffect(() => {
    const leave = () => setTip(null);
    document.addEventListener("mouseleave", leave);
    window.addEventListener("blur", leave);
    return () => {
      document.removeEventListener("mouseleave", leave);
      window.removeEventListener("blur", leave);
    };
  }, []);

  useEffect(() => {
    const move = (e: MouseEvent) => {
      if (!grab.current) return;
      const x = e.clientX - grab.current.x;
      const y = e.clientY - grab.current.y;
      // Never dragged out of the window.
      const maxX = window.innerWidth / 2 - 40;
      setOffset({ x: Math.max(-maxX, Math.min(maxX, x)), y: Math.max(-(window.innerHeight - 90), Math.min(0, y)) });
    };
    const up = () => {
      grab.current = null;
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, []);

  return (
    <div
      ref={barRef}
      data-editor-ui
      className="fixed inset-x-0 mx-auto flex w-fit max-w-[calc(100vw-16px)] cursor-grab flex-wrap items-center justify-center gap-0.5 whitespace-nowrap rounded-[10px] bg-hud p-1 text-[12px] text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]"
      style={{ bottom: BAR_BOTTOM, transform: `translate(${offset.x}px, ${offset.y}px)` }}
      onMouseDown={(e) => {
        // The bar is never drawn on.
        e.stopPropagation();
        if ((e.target as HTMLElement).closest("button,label,input")) return;
        e.preventDefault();
        grab.current = { x: e.clientX - offset.x, y: e.clientY - offset.y };
        setTip(null);
      }}
      onMouseOver={hover}
      onMouseMove={hover}
      onMouseLeave={() => setTip(null)}
    >
      {children}
      {tip && (
        <span
          ref={tipRef}
          role="tooltip"
          className="pointer-events-none absolute flex items-center whitespace-nowrap rounded-md bg-hud px-2 text-[11.5px] font-normal text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_4px_12px_rgba(0,0,0,0.25)]"
          style={{ top: `calc(100% + ${BAR_GAP}px)`, height: TIP_H }}
        >
          {tip.text}
          {tip.keys && (
            <kbd className="ml-1.5 inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-[4px] bg-hud-key px-1 font-sans text-[10px] font-semibold leading-none text-hud-key-fg">
              {tip.keys}
            </kbd>
          )}
        </span>
      )}
      {error && (
        // Above the bar, where it can't be missed (the bar's own captions are tooltips).
        <p
          role="alert"
          title={error}
          className="pointer-events-none absolute bottom-full left-1/2 mb-3 max-w-[min(420px,calc(100vw-32px))] -translate-x-1/2 truncate rounded-full bg-danger px-3 py-1.5 text-[12px] leading-4 text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]"
        >
          {error}
        </p>
      )}
      {above}
    </div>
  );
}

/**
 * The bar's blue Done ↵: copies it, ready to paste, and saves it to `folder`. Its label says
 * where; it already shows its name and key.
 */
export function DoneButton({ busy, onDone, folder }: { busy: boolean; onDone: () => void; folder?: string }) {
  const t = useT();
  return (
    <button
      type="button"
      disabled={busy}
      onClick={onDone}
      {...(folder ? barTip(t("editor-done-saves-to", { folder })) : {})}
      className="ml-1 flex h-[26px] cursor-default items-center gap-1 rounded-md bg-cursor px-3 text-[12px] font-semibold text-white hover:brightness-110 disabled:opacity-60"
    >
      {t("editor-done")}
      <span aria-hidden="true">↵</span>
    </button>
  );
}

/** A pill above the bar, like the editors' "Press Esc again" (dark) or the error (red). */
export const DARK_PILL =
  "pointer-events-none absolute bottom-full mb-3 rounded-full bg-hud/90 px-3 py-1.5 text-[12px] leading-4 text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]";

/** A group of the bar's buttons (tools, MP4 | GIF), and one button in it: the chosen one white,
 *  like the picker's Photo | Video. */
export const TOOL_GROUP = "flex items-center gap-0.5";
export function toolButton(on: boolean): string {
  return `flex h-[26px] cursor-default items-center gap-1 rounded-md px-[7px] text-[12px] disabled:text-hud-off ${
    on ? "bg-hud-on font-semibold text-hud-on-fg" : "text-hud-fg enabled:hover:bg-hud-hover"
  }`;
}

/** The thin line between the bar's groups, as in the picker's toolbar. */
export function BarDivider() {
  return <span aria-hidden="true" className="mx-1 h-4 w-px bg-hud-sep" />;
}

/** A key cap in a bar button: dark on the chosen (white) one, light on the others. */
export function keyCap(on: boolean): string {
  return `ml-0.5 rounded-[4px] px-1 font-sans text-[10px] font-medium leading-[15px] ${on ? "bg-hud-on-key text-hud-on-key-fg" : "bg-hud-key text-hud-key-fg"}`;
}
