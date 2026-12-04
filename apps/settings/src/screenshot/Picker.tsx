import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from "react";
import { pickerMargin, pickerSize, setPickerMargin, toDisplay, type Margin } from "./edge";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PICKER_STYLES, PickerHighlight, type PickerStyle } from "./PickerHighlight";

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
  /** The highlight style chosen in Settings. */
  style: PickerStyle;
  /** How far the overlay reaches past the display; sent when it shows, not with the image. */
  margin?: Margin;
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

/** The style Settings chose; Glow for anything else. */
function styleOf(p: PickerShow): PickerStyle {
  return PICKER_STYLES.includes(p.style) ? p.style : "glow";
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
  const [style, setStyle] = useState<PickerStyle>("glow");
  /** Where the hint goes: the mouse, once it has moved over this overlay. */
  const [at, setAt] = useState<Pt | null>(null);
  /** Space held while dragging: the whole area follows the mouse. */
  const [moving, setMoving] = useState(false);
  /** The overlay's reach past the display (see edge.ts), kept here to redraw when it changes. */
  const [margin, setMargin] = useState<Margin>(pickerMargin);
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
    setMoving(false);
    setImage(null);
    setDrag(null);
    setHover(null);
  }, []);

  useEffect(() => {
    const unlisteners: Promise<() => void>[] = [
      listen<PickerShow>("picker:show", (e) => {
        const p = e.payload;
        if (p.display !== display || p.session <= closed.current || p.session < session.current) return;
        if (p.margin) {
          setPickerMargin(p.margin);
          setMargin(pickerMargin());
        }
        if (p.session > session.current) {
          // A new session: start clean, with or without its image yet.
          session.current = p.session;
          done.current = false;
          setStyle(styleOf(p));
          down.current = null;
          setMoving(false);
          setDrag(null);
          setHover(null);
          setAt(null);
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
    /** Enter or F: the whole display. Without a mouse move yet, the overlay holding the
     *  keyboard is the one under the mouse. */
    const wholeDisplay = () => {
      const p = mouse.current ?? { x: pickerSize().w / 2, y: pickerSize().h / 2 };
      finish({ kind: "enter", x: p.x, y: p.y });
    };
    const onKey = (e: KeyboardEvent) => {
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
      if (e.key === "Escape") {
        if (done.current) return;
        close();
        invoke("picker_cancel").catch(() => {});
      } else if (e.key === "Enter" || (plain && e.key.toLowerCase() === "f" && !down.current)) {
        wholeDisplay();
      } else if (e.code === "Space" || e.key === " ") {
        e.preventDefault();
        if (down.current) setMoving(true);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space" || e.key === " ") setMoving(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKeyUp);
    // Linux: the window takes Enter and F from the page (WebKitGTK may drop them) and sends them.
    const unlisten = listen<string>("picker:key", (e) => {
      if (e.payload === "Enter" || (e.payload === "f" && !down.current)) wholeDisplay();
    });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKeyUp);
      void unlisten.then((f) => f());
    };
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

  // Points on the display: the overlay's margin past it counts as its edge.
  const point = (e: { clientX: number; clientY: number }): Pt => toDisplay(e.clientX, e.clientY);

  const onMouseMove = (e: MouseEvent) => {
    const p = point(e);
    const before = mouse.current;
    mouse.current = p;
    setAt(p);
    if (down.current && moving && before) {
      // Space held: the start moves with the mouse, so the whole area slides.
      down.current = { x: down.current.x + p.x - before.x, y: down.current.y + p.y - before.y };
    }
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

  const onMouseUp = (e: MouseEvent) => {
    if (e.button !== 0 || !down.current) return;
    const start = down.current;
    const end = point(e);
    down.current = null;
    setMoving(false);
    if (isDrag(start, end)) finish({ kind: "drag", x: start.x, y: start.y, x2: end.x, y2: end.y });
    else finish({ kind: "click", x: end.x, y: end.y });
  };

  // Moves and the release are followed on the whole window, not just the picker: once a drag
  // goes past the web view's edge (onto the next display) they reach the page, not the picker,
  // and a release out there would leave the drag stuck.
  const follow = useRef({ onMouseMove, onMouseUp });
  follow.current = { onMouseMove, onMouseUp };
  useEffect(() => {
    const move = (e: MouseEvent) => follow.current.onMouseMove(e);
    const up = (e: MouseEvent) => follow.current.onMouseUp(e);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, []);

  const area = drag ? dragRect(drag.start, drag.end) : null;
  const spot = area ?? hover;
  useFrameLog(image !== null, style);

  return (
    <div
      data-testid="picker"
      className="fixed inset-0 select-none overflow-hidden"
      style={{ cursor: "crosshair" }}
      onMouseDown={onMouseDown}
      onMouseLeave={() => {
        setHover(null);
        setAt(null);
      }}
    >
      {/* The display, inside the overlay's margin past it. */}
      <div className="absolute overflow-hidden" style={{ left: margin.left, top: margin.top, ...sizeStyle(pickerSize()) }}>
      {image && (
        <img
          data-testid="frozen"
          src={image}
          alt=""
          draggable={false}
          className="pointer-events-none absolute inset-0 h-full w-full"
          onLoad={(e) => {
            // The frozen image only looks sharp drawn 1:1: its pixels must equal the shown size
            // times the overlay's pixel density. Dev builds only.
            if (!import.meta.env.DEV) return;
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
            // Kept on screen: near the right or bottom edge it moves in.
            style={{
              left: Math.min(area.x + area.w + 6, pickerSize().w - LABEL_ROOM.w),
              top: Math.min(area.y + area.h + 6, pickerSize().h - LABEL_ROOM.h),
            }}
          >
            <span>{`${Math.round(area.w)} × ${Math.round(area.h)}`}</span>
            <span className="font-sans text-white/70">
              {moving ? " · Let go of Space to resize" : " · Hold Space to move"}
            </span>
          </div>
        </>
      )}
      {!area && at && !done.current && <Hint at={at} window={hover !== null} />}
      </div>
    </div>
  );
}

const sizeStyle = (z: { w: number; h: number }) => ({ width: z.w, height: z.h });

/** Room the size label needs at the screen's edge. */
const LABEL_ROOM = { w: 250, h: 24 };

/** Room the hint needs beside the mouse before it flips to the other side. */
const HINT_ROOM = { w: 340, h: 40 };

/** What a click, a drag and the keys do, next to the mouse. */
function Hint({ at, window: overWindow }: { at: Pt; window: boolean }) {
  const flipX = at.x + 16 + HINT_ROOM.w > pickerSize().w;
  const flipY = at.y + 20 + HINT_ROOM.h > pickerSize().h;
  const k = (key: string) => <b className="font-semibold text-white">{key}</b>;
  return (
    <div
      data-testid="hint"
      className="pointer-events-none absolute whitespace-nowrap rounded-md bg-black/75 px-2 py-1 text-[11px] text-white/80"
      style={{
        left: flipX ? at.x - 16 : at.x + 16,
        top: flipY ? at.y - 20 : at.y + 20,
        transform: `translate(${flipX ? "-100%" : "0"}, ${flipY ? "-100%" : "0"})`,
      }}
    >
      {overWindow ? (
        <>
          {k("Click")} this window · {k("Drag")} an area · {k("F")} whole screen · {k("Esc")} cancel
        </>
      ) : (
        <>
          {k("Click")} or {k("F")} whole screen · {k("Drag")} an area · {k("Esc")} cancel
        </>
      )}
    </div>
  );
}

/**
 * While the picker shows a frozen image, measures how long each frame takes and, when it closes,
 * prints the result in the terminal (`screenshot: overlay …`), to compare the styles' cost. Dev
 * builds only.
 */
function useFrameLog(open: boolean, style: PickerStyle) {
  useEffect(() => {
    if (!open || !import.meta.env.DEV) return;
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
