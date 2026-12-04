import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PICKER_STYLES, PickerHighlight, STYLE_NAMES, type PickerStyle } from "./PickerHighlight";

/** A rect in overlay-local points (this display's top-left is 0, 0). */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface PickerShow {
  display: number;
  /** Increases with every ⌘⇧2; events of an older or closed session are ignored. */
  session: number;
  frame: Rect;
  /** `frozen://<display>?s=<session>`, or null while the grab is still running. */
  image: string | null;
}

/** Rust hid the overlays: session `session` is over. */
interface PickerHide {
  display: number;
  session: number;
}

type Gesture =
  | { kind: "click"; x: number; y: number }
  | { kind: "drag"; x: number; y: number; x2: number; y2: number }
  | { kind: "enter"; x: number; y: number };

interface Pt {
  x: number;
  y: number;
}

/** Same as Rust's `DRAG_THRESHOLD_PT`: movement of at least this much on either axis is a drag. */
const DRAG_THRESHOLD_PT = 4;

/**
 * While styles are being compared, Tab switches between them; the choice is shared by every
 * display's overlay. The Settings choice replaces this.
 */
const STYLE_KEY = "snaptocursor.pickerStyle";

function savedStyle(): PickerStyle {
  const v = localStorage.getItem(STYLE_KEY);
  return PICKER_STYLES.includes(v as PickerStyle) ? (v as PickerStyle) : "glow";
}

function isDrag(a: Pt, b: Pt) {
  return Math.abs(b.x - a.x) >= DRAG_THRESHOLD_PT || Math.abs(b.y - a.y) >= DRAG_THRESHOLD_PT;
}

function dragRect(a: Pt, b: Pt): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
}

/**
 * The screenshot picker: one full-screen overlay per display, above everything. Shows the frozen
 * display, keeps the window under the mouse (or the dragged area, with its size) in its own colours
 * and shades the rest.
 * Rust shows and hides the overlay; this page only reports what the owner did.
 */
export default function Picker({ display }: { display: number }) {
  const [image, setImage] = useState<string | null>(null);
  const [hover, setHover] = useState<Rect | null>(null);
  const [drag, setDrag] = useState<{ start: Pt; end: Pt } | null>(null);
  const [style, setStyle] = useState<PickerStyle>(savedStyle);
  const mouse = useRef<Pt | null>(null);
  const down = useRef<Pt | null>(null);
  const done = useRef(false);
  const frame = useRef(0);
  const hoverBusy = useRef(false);
  /** The newest session seen, and the newest one that is over (finished, cancelled, hidden). */
  const session = useRef(0);
  const closed = useRef(0);

  /** Ends the current session here at once: the image goes, and late events for it are ignored. */
  const close = useCallback(() => {
    done.current = true;
    closed.current = Math.max(closed.current, session.current);
    down.current = null;
    setImage(null);
    setDrag(null);
    setHover(null);
  }, []);

  useEffect(() => {
    const unlisteners: Promise<() => void>[] = [
      listen<PickerShow>("picker:show", (e) => {
        const p = e.payload;
        if (p.display !== display || p.session <= closed.current || p.session < session.current) return;
        if (p.session > session.current) {
          // A new session: start clean, with or without its image yet.
          session.current = p.session;
          done.current = false;
          setStyle(savedStyle());
          down.current = null;
          setDrag(null);
          setHover(null);
          setImage(p.image);
        } else if (p.image !== null) {
          // The same session's null (from showing the overlay) can arrive after its image: keep it.
          setImage(p.image);
        }
      }),
      listen<PickerHide>("picker:hide", (e) => {
        if (e.payload.display !== display) return;
        closed.current = Math.max(closed.current, e.payload.session);
        if (e.payload.session >= session.current) close();
      }),
    ];
    return () => {
      for (const u of unlisteners) void u.then((f) => f());
    };
  }, [display, close]);

  const finish = useCallback(
    (gesture: Gesture) => {
      if (done.current) return;
      close();
      // A failure is already logged by the app, and the overlay is closed either way.
      invoke("picker_finish", { display, gesture }).catch(() => {});
    },
    [display, close],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (done.current) return;
        close();
        invoke("picker_cancel").catch(() => {});
      } else if (e.key === "Tab") {
        e.preventDefault();
        setStyle((cur) => {
          const next = PICKER_STYLES[(PICKER_STYLES.indexOf(cur) + 1) % PICKER_STYLES.length];
          localStorage.setItem(STYLE_KEY, next);
          return next;
        });
      } else if (e.key === "Enter") {
        // Without a mouse move yet, the overlay holding the keyboard is the one under the mouse.
        const p = mouse.current ?? { x: window.innerWidth / 2, y: window.innerHeight / 2 };
        finish({ kind: "enter", x: p.x, y: p.y });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [finish, close]);

  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  /** At most one hover query per animation frame, and one in flight. */
  const queueHover = () => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const p = mouse.current;
      if (!p || down.current || done.current || hoverBusy.current) return;
      hoverBusy.current = true;
      invoke<Rect | null>("picker_hover", { display, x: p.x, y: p.y })
        .then((r) => {
          if (!down.current) setHover(r ?? null);
        })
        .catch(() => setHover(null))
        .finally(() => {
          hoverBusy.current = false;
        });
    });
  };

  const point = (e: ReactMouseEvent): Pt => ({ x: e.clientX, y: e.clientY });

  const onMouseMove = (e: ReactMouseEvent) => {
    const p = point(e);
    mouse.current = p;
    if (down.current) {
      if (isDrag(down.current, p)) setDrag({ start: down.current, end: p });
      else setDrag(null);
    } else {
      queueHover();
    }
  };

  const onMouseDown = (e: ReactMouseEvent) => {
    if (e.button !== 0 || done.current) return;
    const p = point(e);
    mouse.current = p;
    down.current = p;
  };

  const onMouseUp = (e: ReactMouseEvent) => {
    if (e.button !== 0 || !down.current) return;
    const start = down.current;
    const end = point(e);
    down.current = null;
    if (isDrag(start, end)) finish({ kind: "drag", x: start.x, y: start.y, x2: end.x, y2: end.y });
    else finish({ kind: "click", x: end.x, y: end.y });
  };

  const area = drag ? dragRect(drag.start, drag.end) : null;
  const spot = area ?? hover;
  useFrameLog(image !== null, style);

  return (
    <div
      data-testid="picker"
      className="fixed inset-0 select-none overflow-hidden"
      style={{ cursor: "crosshair" }}
      onMouseMove={onMouseMove}
      onMouseDown={onMouseDown}
      onMouseUp={onMouseUp}
      onMouseLeave={() => setHover(null)}
    >
      {image && (
        <img
          data-testid="frozen"
          src={image}
          alt=""
          draggable={false}
          className="pointer-events-none absolute inset-0 h-full w-full"
          onLoad={(e) => {
            // The frozen image only looks sharp drawn 1:1: its pixels must equal the shown size
            // times the overlay's pixel density.
            const img = e.currentTarget;
            void invoke("picker_log", {
              line: `image ${img.naturalWidth}x${img.naturalHeight} px, shown ${img.clientWidth}x${img.clientHeight} pt, density ${window.devicePixelRatio}`,
            }).catch(() => {});
          }}
        />
      )}
      {/* What would be taken stays in its own colours; the rest is shaded or blurred. With nothing
          under the mouse the whole display would be taken, so nothing is. */}
      <PickerHighlight style={style} image={image} spot={spot} dragging={area !== null} />
      {area && (
        <>
          <div
            className="pointer-events-none absolute rounded bg-black/75 px-1.5 py-0.5 font-mono text-[11px] text-white"
            style={{ left: area.x + area.w + 6, top: area.y + area.h + 6 }}
          >
            {`${Math.round(area.w)} × ${Math.round(area.h)}`}
          </div>
        </>
      )}
      {image && (
        <div className="pointer-events-none absolute bottom-6 left-1/2 -translate-x-1/2 rounded-full bg-black/70 px-3 py-1 text-[12px] font-medium text-white">
          {`${STYLE_NAMES[style]} · Tab to switch`}
        </div>
      )}
    </div>
  );
}

/**
 * While the picker shows a frozen image, measures how long each frame takes and, when it closes,
 * prints the result in the terminal (`screenshot: overlay …`), to compare the styles' cost.
 */
function useFrameLog(open: boolean, style: PickerStyle) {
  useEffect(() => {
    if (!open) return;
    const times: number[] = [];
    let last = performance.now();
    const opened = last;
    let first = 0;
    let raf = requestAnimationFrame(function tick(now) {
      if (!first) first = now - opened;
      times.push(now - last);
      last = now;
      raf = requestAnimationFrame(tick);
    });
    return () => {
      cancelAnimationFrame(raf);
      if (times.length < 2) return;
      const frames = times.slice(1);
      const avg = frames.reduce((a, b) => a + b, 0) / frames.length;
      const worst = Math.max(...frames);
      const slow = frames.filter((t) => t > 25).length;
      void invoke("picker_log", {
        line: `${style}: first frame ${first.toFixed(0)} ms, ${frames.length} frames, avg ${avg.toFixed(1)} ms, worst ${worst.toFixed(0)} ms, ${slow} over 25 ms`,
      }).catch(() => {});
    };
  }, [open, style]);
}
