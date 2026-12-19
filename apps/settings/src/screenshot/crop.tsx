// The Crop tool: a frame over the image with handles, a menu, and snapping to the borders in the
// screenshot (see cropSnap.ts). It only picks the box; the editor keeps it on its doc.
import { useEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import type { Box, Pt } from "./marks";
import { findEdges, snapBox, snapPoint, type Guide } from "./cropSnap";
import { isPc, modPrefix } from "./platform";
import { useT } from "../i18n";

/** Key names are the same in every language. */
const ESC_KEY = "Esc";
const RESET_KEY = "⌫";

/** What the editor's keys and Done call on the open frame. */
export type CropControl = { apply: () => void; cancel: () => void; reset: () => void };

/** How near, in points, a side must come to a border to snap to it. */
const SNAP_PT = 6;
/** A dragged corner snaps only to borders that pass this near the pointer, in points. */
const REACH_PT = 40;
/** Whether ⌘ (Ctrl) has been used to drag freely: then the size label stops saying so. */
const FREE_KEY = "snaptocursor.editor.crop-free-known";
const freeKnown = () => {
  try {
    return localStorage.getItem(FREE_KEY) === "1";
  } catch {
    return false;
  }
};
/** Snapping on or off, for the next screenshot too. */
const SNAP_KEY = "snaptocursor.editor.crop-snap";
const snapRemembered = () => {
  try {
    return localStorage.getItem(SNAP_KEY) !== "off";
  } catch {
    return true;
  }
};

/** How thick, in points, the strip along each side that a drag can take hold of. */
const SIDE_PX = 10;

/** Which part of the frame a drag holds: a corner or side (x/y: -1 left/top, 1 right/bottom, 0 neither), the inside, or a new rectangle. */
type Grip = { kind: "edge"; x: -1 | 0 | 1; y: -1 | 0 | 1 } | { kind: "move" } | { kind: "new"; from: Pt };

const GRIPS: { x: -1 | 0 | 1; y: -1 | 0 | 1; cursor: string }[] = [
  { x: -1, y: -1, cursor: "nwse-resize" },
  { x: 0, y: -1, cursor: "ns-resize" },
  { x: 1, y: -1, cursor: "nesw-resize" },
  { x: 1, y: 0, cursor: "ew-resize" },
  { x: 1, y: 1, cursor: "nwse-resize" },
  { x: 0, y: 1, cursor: "ns-resize" },
  { x: -1, y: 1, cursor: "nesw-resize" },
  { x: -1, y: 0, cursor: "ew-resize" },
];
/** The sides, in order: top, right, bottom, left. */
const SIDES = GRIPS.filter((g) => g.x === 0 || g.y === 0);

/** The smallest crop, in image pixels. */
const MIN_PX = 16;

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

/** `b` dragged by its grip to `p`, kept inside the image and at least MIN_PX on each side. */
function dragged(start: Box, grip: Grip, down: Pt, p: Pt, img: { w: number; h: number }, shift: boolean): Box {
  if (grip.kind === "move") {
    const x = clamp(start.x + p.x - down.x, 0, img.w - start.w);
    const y = clamp(start.y + p.y - down.y, 0, img.h - start.h);
    return { ...start, x, y };
  }
  if (grip.kind === "new") {
    const q = { x: clamp(p.x, 0, img.w), y: clamp(p.y, 0, img.h) };
    const a = { x: clamp(grip.from.x, 0, img.w), y: clamp(grip.from.y, 0, img.h) };
    let w = Math.abs(q.x - a.x);
    let h = Math.abs(q.y - a.y);
    if (shift) w = h = Math.min(w, h);
    return { x: q.x < a.x ? a.x - w : a.x, y: q.y < a.y ? a.y - h : a.y, w, h };
  }
  let l = start.x;
  let t = start.y;
  let r = start.x + start.w;
  let b = start.y + start.h;
  if (grip.x < 0) l = clamp(p.x, 0, r - MIN_PX);
  if (grip.x > 0) r = clamp(p.x, l + MIN_PX, img.w);
  if (grip.y < 0) t = clamp(p.y, 0, b - MIN_PX);
  if (grip.y > 0) b = clamp(p.y, t + MIN_PX, img.h);
  return { x: l, y: t, w: r - l, h: b - t };
}

/**
 * The crop frame over the image while Crop is the tool. Placed inside the editor's image box, in
 * its coordinates; `scale` turns image pixels into points.
 */
export function CropOverlay({
  img,
  bitmap,
  scale,
  initial,
  onApply,
  onCancel,
  control,
}: {
  img: { w: number; h: number };
  /** The capture, to find its borders in; null while it loads. */
  bitmap: ImageBitmap | null;
  scale: number;
  /** The crop already applied, or null for the whole image. */
  initial: Box | null;
  onApply: (b: Box | null) => void;
  onCancel: () => void;
  /** Filled with this frame's Apply and Cancel while it is open. */
  control: MutableRefObject<CropControl | null>;
}) {
  const t = useT();
  const whole = { x: 0, y: 0, w: img.w, h: img.h };
  const [box, setBox] = useState<Box>(initial ?? whole);
  const [dragging, setDragging] = useState(false);
  /** `anchor`: the borders a new frame's first corner snapped to, shown for the whole drag. */
  const drag = useRef<{ grip: Grip; down: Pt; start: Box; anchor?: Guide[] } | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const edges = useMemo(() => (bitmap ? findEdges(bitmap) : null), [bitmap]);
  const [snapOn, setSnapOn] = useState(snapRemembered);
  const [knowsFree, setKnowsFree] = useState(freeKnown);
  const learnFree = () => {
    if (knowsFree) return;
    setKnowsFree(true);
    try {
      localStorage.setItem(FREE_KEY, "1");
    } catch {
      // Shown again next time; harmless.
    }
  };
  const [guides, setGuides] = useState<Guide[]>([]);
  /** Before a press on the dimmed area: where a new frame would start, and the borders it would start on. */
  const [hover, setHover] = useState<{ p: Pt; guides: Guide[] } | null>(null);
  const toggleSnap = () =>
    setSnapOn((on) => {
      try {
        localStorage.setItem(SNAP_KEY, on ? "off" : "on");
      } catch {
        // Only the next screenshot's default.
      }
      return !on;
    });

  const toImage = (e: { clientX: number; clientY: number }): Pt => {
    const r = root.current?.getBoundingClientRect();
    return { x: (e.clientX - (r?.left ?? 0)) / scale, y: (e.clientY - (r?.top ?? 0)) / scale };
  };
  /** Where a new frame starts for this pointer: on the borders near it, unless snapping is off or ⌘ is held. */
  const startPoint = (e: { clientX: number; clientY: number; metaKey: boolean; ctrlKey: boolean }) => {
    const p = toImage(e);
    if (!snapOn || !edges || e.metaKey || e.ctrlKey) return { p, guides: [] as Guide[] };
    return snapPoint({ x: clamp(p.x, 0, img.w), y: clamp(p.y, 0, img.h) }, edges, SNAP_PT / scale);
  };

  useEffect(() => {
    const move = (e: MouseEvent) => {
      const d = drag.current;
      if (!d) return;
      const p = toImage(e);
      const raw = dragged(d.start, d.grip, d.down, p, img, e.shiftKey);
      if (snapOn && (e.metaKey || e.ctrlKey)) learnFree();
      // ⌘ (Ctrl on Windows) held: no snapping for this move. ⇧ keeps a new frame square instead.
      const skip = !snapOn || !edges || e.metaKey || e.ctrlKey || (d.grip.kind === "new" && e.shiftKey);
      if (skip) {
        setBox(raw);
        setGuides(e.metaKey || e.ctrlKey || !snapOn ? [] : (d.anchor ?? []));
        return;
      }
      const g = d.grip;
      const moving =
        g.kind === "edge"
          ? { l: g.x < 0, r: g.x > 0, t: g.y < 0, b: g.y > 0 }
          : g.kind === "new"
            ? { l: p.x < g.from.x, r: p.x >= g.from.x, t: p.y < g.from.y, b: p.y >= g.from.y }
            : { l: false, r: false, t: false, b: false };
      // A corner (or a new frame's far corner) follows the pointer: only borders near it count.
      const corner = g.kind === "new" || (g.kind === "edge" && g.x !== 0 && g.y !== 0);
      const pointer = corner ? { ...p, reach: REACH_PT / scale } : undefined;
      const snapped = snapBox(raw, moving, edges, SNAP_PT / scale, g.kind === "move", img, pointer);
      setBox(snapped.box);
      setGuides([...(d.anchor ?? []), ...snapped.guides]);
    };
    const up = () => {
      const d = drag.current;
      if (!d) return;
      drag.current = null;
      setDragging(false);
      setGuides([]);
      // A click on the dimmed area, not a drag, leaves the frame as it was.
      setBox((b) => (b.w < MIN_PX || b.h < MIN_PX ? d.start : b));
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  });

  const start = (grip: Grip) => (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    drag.current = { grip, down: toImage(e), start: box };
    setDragging(true);
  };

  /** A press that draws a new frame, from the borders near it. */
  const startNew = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const s0 = startPoint(e);
    start({ kind: "new", from: s0.p })(e);
    if (drag.current) drag.current.anchor = s0.guides;
    setGuides(s0.guides);
    setHover(null);
  };
  /** Before a press that would draw: where the new frame would start. */
  const hoverNew = (e: React.MouseEvent) => {
    if (drag.current) return;
    const s0 = startPoint(e);
    setHover(s0.guides.length ? s0 : null);
  };
  // A frame that fills the image can't move: a drag inside it draws a new one instead.
  const full = box.w >= img.w && box.h >= img.h;

  // The whole image is no crop.
  const apply = () => onApply(box.w >= img.w && box.h >= img.h ? null : box);
  control.current = { apply, cancel: onCancel, reset: () => setBox(whole) };
  useEffect(
    () => () => {
      control.current = null;
    },
    [control],
  );

  const px = { left: box.x * scale, top: box.y * scale, width: box.w * scale, height: box.h * scale };
  const below = (box.y + box.h) * scale + 12;
  return (
    <div ref={root} className="absolute inset-0" data-editor-ui>
      {/* The whole window: a drag on it draws a new frame. Under the bar, which comes later. */}
      <div
        className="fixed inset-0"
        style={{ cursor: "crosshair" }}
        onMouseDown={startNew}
        onMouseMove={hoverNew}
        onMouseLeave={() => setHover(null)}
        onDoubleClick={(e) => e.stopPropagation()}
      />
      {/* The frame: everything outside it dimmed by its shadow. */}
      <div
        data-testid="crop-frame"
        className="absolute border border-white/90"
        style={{ ...px, boxShadow: "0 0 0 100vmax rgba(0,0,0,.55)", cursor: full ? "crosshair" : "move" }}
        onMouseEnter={() => setHover(null)}
        onMouseMove={full ? hoverNew : undefined}
        onMouseLeave={() => setHover(null)}
        onMouseDown={full ? startNew : start({ kind: "move" })}
        onDoubleClick={(e) => {
          e.stopPropagation();
          apply();
        }}
      >
        {dragging && (
          // Thirds, while dragging.
          <div className="pointer-events-none absolute inset-0">
            {[1, 2].map((i) => (
              <div key={`v${i}`} className="absolute inset-y-0 w-px bg-white/45" style={{ left: `${(i * 100) / 3}%` }} />
            ))}
            {[1, 2].map((i) => (
              <div key={`h${i}`} className="absolute inset-x-0 h-px bg-white/45" style={{ top: `${(i * 100) / 3}%` }} />
            ))}
          </div>
        )}
      </div>
      {guides.map((g, i) => (
        // The border a side snapped to, as far as it runs.
        <div
          key={i}
          data-testid="crop-guide"
          className="pointer-events-none absolute bg-cursor shadow-[0_0_0_0.5px_rgba(255,255,255,.6)]"
          style={
            g.axis === "v"
              ? { left: g.edge.at * scale - 0.5, top: g.edge.from * scale, width: 1.5, height: (g.edge.to - g.edge.from) * scale }
              : { top: g.edge.at * scale - 0.5, left: g.edge.from * scale, height: 1.5, width: (g.edge.to - g.edge.from) * scale }
          }
        />
      ))}
      {hover && !dragging && (
        // Before pressing: the borders a new frame would start on, fainter, and the point itself.
        <>
          {hover.guides.map((g, i) => (
            <div
              key={`hover${i}`}
              data-testid="crop-hover-guide"
              className="pointer-events-none absolute bg-cursor/70"
              style={
                g.axis === "v"
                  ? { left: g.edge.at * scale - 0.5, top: g.edge.from * scale, width: 1, height: (g.edge.to - g.edge.from) * scale }
                  : { top: g.edge.at * scale - 0.5, left: g.edge.from * scale, height: 1, width: (g.edge.to - g.edge.from) * scale }
              }
            />
          ))}
          <div
            data-testid="crop-snap-point"
            className="pointer-events-none absolute h-2 w-2 -translate-x-1/2 -translate-y-1/2 rounded-full border-[1.5px] border-white bg-cursor shadow-[0_1px_2px_rgba(0,0,0,.4)]"
            style={{ left: hover.p.x * scale, top: hover.p.y * scale }}
          />
        </>
      )}
      {/* Each side, its whole length: a drag anywhere on it moves that side. Under the handles. */}
      {SIDES.map((g) => {
        const across = g.x === 0;
        return (
          <div
            key={`side ${g.x},${g.y}`}
            data-testid="crop-side"
            onMouseDown={start({ kind: "edge", x: g.x, y: g.y })}
            className="absolute"
            style={{
              cursor: g.cursor,
              left: across ? px.left : px.left + ((g.x + 1) / 2) * px.width - SIDE_PX / 2,
              top: across ? px.top + ((g.y + 1) / 2) * px.height - SIDE_PX / 2 : px.top,
              width: across ? px.width : SIDE_PX,
              height: across ? SIDE_PX : px.height,
            }}
          />
        );
      })}
      {GRIPS.map((g) => {
        const corner = g.x !== 0 && g.y !== 0;
        const cx = px.left + ((g.x + 1) / 2) * px.width;
        const cy = px.top + ((g.y + 1) / 2) * px.height;
        return (
          <div
            key={`${g.x},${g.y}`}
            data-testid="crop-handle"
            onMouseDown={start({ kind: "edge", x: g.x, y: g.y })}
            className="absolute -translate-x-1/2 -translate-y-1/2 p-1.5"
            style={{ left: cx, top: cy, cursor: g.cursor }}
          >
            <div
              className="rounded-[2px] bg-white shadow-[0_0_0_0.5px_rgba(0,0,0,.4),0_1px_3px_rgba(0,0,0,.35)]"
              style={corner ? { width: 10, height: 10 } : g.x === 0 ? { width: 18, height: 5 } : { width: 5, height: 18 }}
            />
          </div>
        );
      })}
      <div
        className="pointer-events-none absolute -translate-x-1/2 whitespace-nowrap rounded-full bg-hud/90 px-2 py-0.5 text-[11px] tabular-nums text-hud-fg"
        style={{ left: px.left + px.width / 2, top: px.top + 8 }}
      >
        {t("editor-crop-size", { w: String(Math.round(box.w)), h: String(Math.round(box.h)) })}
        {/* Steady for the whole drag, not only while snapped, so it never blinks. */}
        {dragging && snapOn && !knowsFree && (
          <>
            <span className="opacity-60"> · </span>
            <span className="opacity-80">{t("editor-crop-snap-free", { key: isPc() ? "Ctrl" : "⌘" })}</span>
          </>
        )}
      </div>
      {!dragging && (
        <div
          role="toolbar"
          aria-label={t("editor-tool-crop")}
          className="absolute flex -translate-x-1/2 items-center gap-0.5 whitespace-nowrap rounded-[10px] bg-hud p-1 text-[12px] text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]"
          style={{ left: px.left + px.width / 2, top: Math.min(below, img.h * scale + 12), cursor: "default" }}
          onMouseDown={(e) => {
            e.stopPropagation();
            e.preventDefault();
          }}
        >
          <button
            type="button"
            aria-pressed={snapOn}
            aria-label={t("editor-crop-snap")}
            title={snapOn ? t("editor-crop-snap-on-hint", { keys: modPrefix() }) : t("editor-crop-snap-off-hint")}
            onClick={toggleSnap}
            className={`flex h-[26px] w-[28px] items-center justify-center rounded-md ${snapOn ? "bg-hud-lit text-hud-fg" : "text-hud-dim hover:bg-hud-hover"}`}
          >
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              {/* Lucide's "magnet" (ISC licence). */}
              <path d="m6 15-4-4 6.75-6.77a7.79 7.79 0 0 1 11 11L13 22l-4-4 6.39-6.36a2.14 2.14 0 0 0-3-3L6 15" />
              <path d="m5 8 4 4" />
              <path d="m12 15 4 4" />
            </svg>
          </button>
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
          <button type="button" onClick={() => setBox(whole)} className="h-[26px] rounded-md px-2 hover:bg-hud-hover">
            {t("editor-crop-reset")} <kbd className="ml-1 text-hud-dim">{RESET_KEY}</kbd>
          </button>
          <button type="button" onClick={onCancel} className="h-[26px] rounded-md px-2 hover:bg-hud-hover">
            {t("editor-crop-cancel")} <kbd className="ml-1 text-hud-dim">{ESC_KEY}</kbd>
          </button>
          <button type="button" onClick={apply} className="h-[26px] rounded-md bg-hud-on px-2 font-semibold text-hud-on-fg">
            ✓ {t("editor-crop-apply")} <kbd className="ml-1 font-normal opacity-60">↵</kbd>
          </button>
        </div>
      )}
    </div>
  );
}

/** The applied crop: outside it a near-opaque cover hides the image and the marks, which the
 *  finished image cuts off. */
export function CroppedMask({ box, scale }: { box: Box; scale: number }) {
  return (
    <div
      data-testid="crop-mask"
      className="pointer-events-none absolute outline outline-1 outline-white/25"
      style={{
        left: box.x * scale,
        top: box.y * scale,
        width: box.w * scale,
        height: box.h * scale,
        boxShadow: "0 0 0 100vmax rgba(20,22,27,.92)",
      }}
    />
  );
}

export const CROP_ICON = <path d="M6 2.5V18h15.5M2.5 6H18v15.5" />;
