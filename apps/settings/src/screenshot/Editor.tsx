import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { drawDoc, flatten, fontSize, strokeWidth, textFont } from "./draw";
import { layoutText, LINE_HEIGHT } from "./text";
import { gestureMark, handleAt, handleCursor, handles, markBounds, moveBy, withoutBend, type Gesture, type Mods, type Tool } from "./gesture";
import { bendSpots } from "./curve";
import {
  arrowPoints,
  COLORS,
  History,
  hitTest,
  SIZES,
  sizeOf,
  stepSize,
  withSize,
  type Action,
  type Box,
  type Color,
  type Doc,
  type Heads,
  type Mark,
  type Pt,
  type Size,
} from "./marks";

import { GoesToToggle, type GoesTo } from "./GoesToToggle";

/** `screenshot_current`: what the editor starts from. */
interface EditorInit {
  /** `frozen://capture`. */
  image: string;
  width: number;
  height: number;
  /** The display's pixels per point (2 on Retina). */
  scale: number;
  goes_to: GoesTo;
  /** The colour and size the last screenshot's marks had; null the first time. */
  mark_color?: string | null;
  mark_size?: string | null;
  folder_name: string;
  /** ⌘⇧2 already asked to finish before this window could hear it: run Done at once. */
  finish_requested: boolean;
}

/** `screenshot_done`'s answer. Copied or saved, the app closes this window. */
type FinishOutcome = "copied" | { saved: { folder: string; message: string | null } } | { failed: string };

type TextMark = Extract<Mark, { kind: "text" }>;

/** The text being typed: not in the document (or its undo history) until the edit ends. */
interface TextEdit {
  mark: TextMark;
  isNew: boolean;
}

/** A drag shorter than this, in points, on both axes is a click. */
const DRAG_MIN_PT = 4;
/** How near, in points, the pointer must be to a mark or a handle to grab it. */
const HIT_PT = 6;
const HANDLE_PT = 9;
/** Pencil records a point each time the pointer has travelled this far, in points. */
const PENCIL_STEP_PT = 2;
/** How far down and right ⌘D puts the copy, in points. */
const DUPLICATE_PT = 16;
/** The arrow keys' directions, for nudging the selected mark. */
const NUDGE: Record<string, Pt> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
};
/** The modifiers of a mouse or key event that shape a gesture. */
const modsOf = (e: { shiftKey: boolean; altKey: boolean }): Mods => ({ shift: e.shiftKey, alt: e.altKey });
/** Room around the image to draw in, in points per side (the app sizes the window with it). */
const MARGIN_PT = 64;
/** How long the "Press Esc again" warning waits for the second Esc. */
const ESC_AGAIN_MS = 3000;

const FINISH_REQUEST_EVENT = "screenshot:finish-request";
const SWATCHES: Color[] = ["red", "yellow", "blue", "green", "black", "white"];
const COLOR_NAMES: Record<Color, string> = { red: "Red", yellow: "Yellow", blue: "Blue", green: "Green", black: "Black", white: "White" };
const SIZE_NAMES: Record<Size, string> = { s: "Small", m: "Medium", l: "Large" };
/**
 * How the menu shows each size, in points: a line that thick for arrows, rectangles and pencil
 * lines, a letter that big for text (not dots, which read as more colour swatches).
 */
const SIZE_LINE: Record<Size, number> = { s: 1.5, m: 2.5, l: 4 };
const SIZE_LETTER: Record<Size, number> = { s: 10, m: 13, l: 17 };

/** A size button's picture: a line of that thickness, or for text a letter of that size. */
function SizeIcon({ size, text }: { size: Size; text: boolean }) {
  if (text)
    return (
      <span aria-hidden="true" className="font-bold leading-none" style={{ fontSize: SIZE_LETTER[size] }}>
        A
      </span>
    );
  return <span aria-hidden="true" className="block w-3.5 rounded-full bg-white" style={{ height: SIZE_LINE[size] }} />;
}

/** ⌘⇧> (bigger) or ⌘⇧< (smaller), as in Figma: 1, -1, or 0 for any other key. */
function sizeStepOf(e: { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean; key: string; code: string }): 1 | -1 | 0 {
  if (!(e.metaKey || e.ctrlKey) || !e.shiftKey) return 0;
  if (e.key === ">" || e.code === "Period") return 1;
  if (e.key === "<" || e.code === "Comma") return -1;
  return 0;
}

/** The remembered colour and size, if they are ones this editor knows; red and medium if not. */
function rememberedStyle(i: EditorInit): { lastColor: Color; lastSize: Size } {
  const color = i.mark_color && Object.hasOwn(COLORS, i.mark_color) ? (i.mark_color as Color) : "red";
  const size = SIZES.find((s) => s === i.mark_size) ?? "m";
  return { lastColor: color, lastSize: size };
}

let lastId = 0;
const newId = () => `mark-${++lastId}`;

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((a, b) => {
    resolve = a;
    reject = b;
  });
  promise.catch(() => {}); // a failed load is reported where it happens
  return { promise, resolve, reject };
}

async function loadBitmap(url: string): Promise<ImageBitmap> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`The screenshot didn't load (${res.status}).`);
  return createImageBitmap(await res.blob());
}

/**
 * The screenshot editor (layout A): the capture fit to the window, marks drawn on it, and a
 * floating bar with the tools, Clipboard | folder and Done. Done flattens the marks into a PNG
 * for the app; Esc (or closing the window) discards everything.
 */
export default function Editor() {
  const [init, setInit] = useState<EditorInit | null>(null);
  const [bitmap, setBitmap] = useState<ImageBitmap | null>(null);
  const [ready] = useState(() => deferred<ImageBitmap>());
  const history = useRef(new History({ marks: [], selected: null, lastColor: "red", lastSize: "m" }));
  const [doc, setDoc] = useState<Doc>(history.current.doc);
  const [tool, setTool] = useState<Tool>("arrow");
  /** `select`: the unselected mark a draw started on, selected instead if the press stays a click. */
  /** The gesture in progress; `last` is where the pointer last was, to redraw when ⇧ or ⌥ change. */
  const gesture = useRef<(Gesture & { moved?: boolean; select?: string; last?: Pt }) | null>(null);
  /** The in-progress geometry of a drag; committed as one action on mouse-up. */
  const [live, setLive] = useState<Mark | null>(null);
  const [edit, setEditState] = useState<TextEdit | null>(null);
  const editRef = useRef<TextEdit | null>(null);
  const [goesTo, setGoesTo] = useState<GoesTo>("clipboard");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Done is running, or the editor is going away: input is ignored. */
  const finishing = useRef(false);
  const [cursor, setCursor] = useState("crosshair");
  /** Esc was pressed once with marks drawn: a second Esc, while this shows, discards. */
  const [escArmed, setEscArmed] = useState(false);
  const escTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (escTimer.current) clearTimeout(escTimer.current);
    },
    [],
  );
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const canvas = useRef<HTMLCanvasElement>(null);
  /** The box exactly over the image: marks' overlays are placed relative to it. */
  const stage = useRef<HTMLDivElement>(null);

  const width = init?.width ?? 1;
  /** The capture's pixels per point, which sizes the marks. Done reads the ref: it can run as
   *  soon as the init arrives, before a render has it. */
  const density = init?.scale ?? 1;
  const densityRef = useRef(1);
  const height = init?.height ?? 1;
  // Fit to the window, but never larger than the capture's own pixels.
  // Fit to the window with room around it to draw in, but never larger than the capture's own
  // pixels.
  const scale = Math.max(
    0.01,
    Math.min(
      (view.w - 2 * MARGIN_PT) / width,
      (view.h - 2 * MARGIN_PT) / height,
      1 / (window.devicePixelRatio || 1),
    ),
  );
  // The image sits centred in the window; the canvas fills the window, in image pixels.
  const stageW = width * scale;
  const stageH = height * scale;
  const frame = {
    x: (view.w - stageW) / 2 / scale,
    y: (view.h - stageH) / 2 / scale,
    w: width,
    h: height,
  };
  const canvasW = Math.max(1, Math.round(view.w / scale));
  const canvasH = Math.max(1, Math.round(view.h / scale));
  /** A text's letter size in image pixels. */
  const fontOf = (m: { size?: Size }) => fontSize(density, m.size);

  const apply = useCallback((a: Action) => setDoc(history.current.apply(a)), []);

  /** The colour and size the app has on file; a change is saved for the next screenshot. */
  const savedStyle = useRef<{ lastColor: Color; lastSize: Size } | null>(null);
  useEffect(() => {
    const saved = savedStyle.current;
    const size = doc.lastSize ?? "m";
    if (!saved || (saved.lastColor === doc.lastColor && saved.lastSize === size)) return;
    savedStyle.current = { lastColor: doc.lastColor, lastSize: size };
    // Not worth an error: the next screenshot would just start in the older colour.
    invoke("set_screenshot_mark_style", { color: doc.lastColor, size }).catch(() => {});
  }, [doc.lastColor, doc.lastSize]);
  const setEdit = (e: TextEdit | null) => {
    editRef.current = e;
    setEditState(e);
  };

  /** The box a text mark fills, laid out with the font it is drawn in. */
  const measure = useCallback(
    (m: TextMark): Box => {
      const ctx = canvas.current?.getContext("2d");
      const px = fontSize(density, m.size);
      if (ctx) ctx.font = textFont(density, m.size);
      return layoutText(m, px, (s) => (ctx ? ctx.measureText(s).width : s.length * px * 0.6)).box;
    },
    [density],
  );

  // What is painted: the document, with the drag or the text being typed in place.
  const shown = useMemo(() => {
    const extra = live ?? edit?.mark ?? null;
    if (!extra) return doc.marks;
    return doc.marks.some((m) => m.id === extra.id)
      ? doc.marks.map((m) => (m.id === extra.id ? extra : m))
      : [...doc.marks, extra];
  }, [doc.marks, live, edit]);

  useLayoutEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (ctx && bitmap) drawDoc(ctx, bitmap, shown, frame, density);
    // The frame follows the window's size, which `canvasW`/`canvasH` carry.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bitmap, shown, canvasW, canvasH, frame.x, frame.y, density]);

  // ---- Text ---------------------------------------------------------------------------------

  /** Ends the text edit: the typed text becomes one undo step (or none, if nothing changed). */
  const endEdit = useCallback(() => {
    const e = editRef.current;
    if (!e) return;
    setEdit(null);
    const m = e.mark;
    if (!m.text.trim()) {
      if (!e.isNew) apply({ type: "delete", id: m.id });
      return;
    }
    if (e.isNew) {
      apply({ type: "add", mark: m });
      return;
    }
    const before = history.current.doc.marks.find((x) => x.id === m.id);
    if (before && before.kind === "text" && (before.text !== m.text || before.width !== m.width || before.color !== m.color))
      apply({ type: "update", mark: m });
    apply({ type: "select", id: m.id });
  }, [apply]);

  const startText = (p: Pt) => {
    const d = history.current.doc;
    if (d.selected) apply({ type: "select", id: null });
    const size = d.lastSize ?? "m";
    const at = { x: p.x, y: p.y - (fontSize(density, size) * LINE_HEIGHT) / 2 };
    setEdit({ mark: withSize({ id: newId(), kind: "text", at, text: "", color: d.lastColor }, size), isNew: true });
  };

  // ---- Done and discard ---------------------------------------------------------------------

  const done = useCallback(async () => {
    if (finishing.current) return;
    finishing.current = true;
    setBusy(true);
    setError(null);
    endEdit();
    gesture.current = null;
    setLive(null);
    const marks = history.current.doc.marks;
    try {
      const png = await flatten(await ready.promise, marks, densityRef.current);
      const out = await invoke<FinishOutcome>("screenshot_done", png);
      if (typeof out === "object" && "failed" in out) throw new Error(out.failed);
      // Copied or saved: the app closes this window.
    } catch (err) {
      finishing.current = false;
      setBusy(false);
      setError(messageOf(err));
    }
  }, [endEdit, ready]);
  const doneRef = useRef(done);
  doneRef.current = done;

  const discard = () => {
    finishing.current = true;
    invoke("screenshot_discard").catch((err: unknown) => {
      finishing.current = false;
      setError(messageOf(err));
    });
  };

  useEffect(() => {
    let live = true;
    const unlisten = listen(FINISH_REQUEST_EVENT, () => void doneRef.current());
    invoke<EditorInit | null>("screenshot_current")
      .then((i) => {
        if (!live || !i) return;
        // Marks start in the colour and size the last screenshot's had.
        const remembered = rememberedStyle(i);
        history.current = new History({ marks: [], selected: null, ...remembered });
        setDoc(history.current.doc);
        savedStyle.current = remembered;
        setInit(i);
        setGoesTo(i.goes_to);
        densityRef.current = i.scale;
        loadBitmap(i.image).then(
          (b) => {
            ready.resolve(b);
            if (live) setBitmap(b);
          },
          (err: unknown) => {
            ready.reject(err);
            if (live) setError(messageOf(err));
          },
        );
        if (i.finish_requested) void doneRef.current();
      })
      .catch((err: unknown) => live && setError(messageOf(err)));
    const onResize = () => setView({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => {
      live = false;
      void unlisten.then((f) => f());
      window.removeEventListener("resize", onResize);
    };
  }, [ready]);

  const changeGoesTo = (next: GoesTo) => {
    if (next === goesTo) return;
    const prev = goesTo;
    setGoesTo(next);
    setError(null);
    invoke<{ goes_to: GoesTo }>("set_screenshot_goes_to", { goesTo: next }).then(
      (cfg) => setGoesTo(cfg.goes_to),
      (err: unknown) => {
        setGoesTo(prev);
        setError(messageOf(err));
      },
    );
  };

  // ---- Pointer ------------------------------------------------------------------------------

  /** A window point in image pixels. Marks may go past the image, up to the window's edges. */
  const toImage = (e: { clientX: number; clientY: number }): Pt => {
    const r = stage.current?.getBoundingClientRect();
    const left = r?.left ?? 0;
    const top = r?.top ?? 0;
    const x = (Math.max(0, Math.min(view.w, e.clientX)) - left) / scale;
    const y = (Math.max(0, Math.min(view.h, e.clientY)) - top) / scale;
    return { x, y };
  };
  const tolerance = HIT_PT / scale + strokeWidth(density) / 2;
  const hitAt = (p: Pt) => hitTest(history.current.doc.marks, p, tolerance, measure);

  /** The selected arrow's bend spot (middle of a stretch) under `p`, as the index a new bend
   *  takes in its `via`; -1 if none. */
  const bendAt = (m: Mark | undefined, p: Pt): number => {
    if (m?.kind !== "arrow") return -1;
    const r = HANDLE_PT / scale;
    return bendSpots(arrowPoints(m)).findIndex((q) => Math.hypot(q.x - p.x, q.y - p.y) <= r);
  };

  const onMouseDown = (e: ReactMouseEvent) => {
    if (e.button !== 0 || !init || finishing.current) return;
    // Keeps the focus (and the text field's) where it is, and stops text selection.
    e.preventDefault();
    if (editRef.current) {
      // The press ends the typing and, with Arrow, Rectangle or Blur, goes on as any press:
      // a drag from empty space draws without a click elsewhere first.
      endEdit();
      if (tool === "text") return;
    }
    const p = toImage(e);
    const d = history.current.doc;
    const selected = d.marks.find((m) => m.id === d.selected);
    if (selected) {
      const h = handleAt(selected, p, HANDLE_PT / scale, measure);
      if (h >= 0) {
        // A text box's side fixes its width from here on: it starts at the width it shows, and
        // stays at least about a letter wide.
        const mark = selected.kind === "text" ? { ...selected, width: measure(selected).w } : selected;
        gesture.current = { kind: "handle", mark, handle: h, down: p, min: selected.kind === "text" ? fontOf(selected) : undefined };
        setCursor(handleCursor(selected, h));
        return;
      }
      const b = bendAt(selected, p);
      if (b >= 0 && selected.kind === "arrow") {
        gesture.current = { kind: "bend", mark: selected, index: b, down: p };
        setCursor("crosshair");
        return;
      }
    }
    const hit = hitAt(p);
    // Only the selected mark moves; a press on any other mark selects it if it stays a click.
    if (hit && hit === d.selected) {
      // With ⌥, the drag leaves the mark where it is and moves a copy of it.
      gesture.current = { kind: "move", mark: selected!, down: p, copy: e.altKey ? newId() : undefined };
      return;
    }
    if (tool === "text") {
      if (hit) {
        apply({ type: "select", id: hit });
        return;
      }
      if (d.selected) apply({ type: "select", id: null });
      // A click starts text as wide as its lines; a drag sets the box's width (it wraps).
      const size = d.lastSize ?? "m";
      gesture.current = { kind: "draw", tool, down: p, id: newId(), color: d.lastColor, size, min: fontSize(density, size) };
      return;
    }
    gesture.current = {
      kind: "draw",
      tool,
      down: p,
      id: newId(),
      color: d.lastColor,
      size: d.lastSize,
      select: hit ?? undefined,
    };
  };

  const onDoubleClick = (e: ReactMouseEvent) => {
    if (!init || finishing.current) return;
    const p = toImage(e);
    // Double-clicking a bend point of the selected arrow removes that bend.
    const d = history.current.doc;
    const sel = d.marks.find((m) => m.id === d.selected);
    // Double-clicking a text box's side lets it go back to the width of its longest line.
    if (sel?.kind === "text" && sel.width !== undefined && handleAt(sel, p, HANDLE_PT / scale, measure) >= 0) {
      apply({ type: "update", mark: { ...sel, width: undefined } });
      return;
    }
    if (sel?.kind === "arrow" && sel.via?.length) {
      const h = handleAt(sel, p, HANDLE_PT / scale, measure);
      if (h >= 1 && h <= sel.via.length) {
        apply({ type: "update", mark: withoutBend(sel, h - 1) });
        return;
      }
    }
    const id = hitAt(p);
    const m = id ? history.current.doc.marks.find((x) => x.id === id) : undefined;
    if (m?.kind === "text") setEdit({ mark: m, isNew: false });
    else startText(p);
  };

  const pointer = useRef({ move: (_e: MouseEvent) => {}, up: (_e: MouseEvent) => {} });
  pointer.current.move = (e) => {
    const g = gesture.current;
    const p = toImage(e);
    if (!g) {
      const d = history.current.doc;
      const sel = d.marks.find((m) => m.id === d.selected);
      const h = sel ? handleAt(sel, p, HANDLE_PT / scale, measure) : -1;
      if (sel && h >= 0) setCursor(handleCursor(sel, h));
      else if (bendAt(sel, p) >= 0) setCursor("crosshair");
      else setCursor(sel && hitAt(p) === sel.id ? "move" : tool === "text" ? "text" : "crosshair");
      return;
    }
    // Resizing keeps its pointer, even once the mouse is off the handle.
    if (g.kind === "handle") setCursor(handleCursor(g.mark, g.handle, p));
    if (!g.moved) {
      g.moved = Math.max(Math.abs(p.x - g.down.x), Math.abs(p.y - g.down.y)) * scale >= DRAG_MIN_PT;
      if (!g.moved) return;
    }
    g.last = p;
    // Pencil keeps the path, a point every couple of points' travel.
    if (g.kind === "draw" && g.tool === "pencil") {
      const pts = (g.points ??= []);
      const prev = pts[pts.length - 1] ?? g.down;
      if (Math.hypot(p.x - prev.x, p.y - prev.y) * scale >= PENCIL_STEP_PT) pts.push(p);
    }
    setLive(gestureMark(g, p, modsOf(e)));
  };
  pointer.current.up = (e) => {
    const g = gesture.current;
    if (!g || e.button !== 0) return;
    gesture.current = null;
    setLive(null);
    const p = toImage(e);
    const moved = g.moved || Math.max(Math.abs(p.x - g.down.x), Math.abs(p.y - g.down.y)) * scale >= DRAG_MIN_PT;
    if (g.kind === "draw" && g.tool === "text") {
      if (!moved) startText(g.down);
      else {
        const m = gestureMark(g, p, modsOf(e));
        if (m.kind === "text") setEdit({ mark: m, isNew: true });
      }
      return;
    }
    if (!moved) {
      // A click: select the mark it was on, or nothing.
      const id = g.kind === "draw" ? (g.select ?? null) : history.current.doc.selected;
      if (id !== history.current.doc.selected) apply({ type: "select", id });
      return;
    }
    const m = gestureMark(g, p, modsOf(e));
    const adds = g.kind === "draw" || (g.kind === "move" && g.copy);
    apply(adds ? { type: "add", mark: m } : { type: "update", mark: m });
  };

  /** ⇧ or ⌥ pressed or let go mid-drag: the shape follows at once, as in Figma. */
  const modsChanged = (e: KeyboardEvent): boolean => {
    const g = gesture.current;
    if (e.key !== "Shift" && e.key !== "Alt") return false;
    if (g?.moved && g.last) setLive(gestureMark(g, g.last, modsOf(e)));
    return true;
  };

  // ---- Keys ---------------------------------------------------------------------------------

  const keys = useRef((_e: KeyboardEvent) => {});
  const modsUp = useRef((_e: KeyboardEvent) => {});
  modsUp.current = (e) => void modsChanged(e);
  keys.current = (e) => {
    if (modsChanged(e)) return;
    // While typing, the text field has the keys (it ends the edit on Esc itself).
    if (editRef.current || finishing.current) return;
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    const sel = history.current.doc.marks.find((m) => m.id === history.current.doc.selected);
    const nudge = NUDGE[e.key];
    if (nudge && sel && !mod && !gesture.current) {
      // Arrow keys move the selected mark 1 pixel, or 10 with ⇧.
      e.preventDefault();
      const by = e.shiftKey ? 10 : 1;
      apply({ type: "update", mark: moveBy(sel, nudge.x * by, nudge.y * by) });
      return;
    }
    const step = sizeStepOf(e);
    if (step) {
      e.preventDefault();
      // Past small or large it stays put, without an undo step.
      const next = sel && sel.kind !== "blur" && !gesture.current ? stepSize(sizeOf(sel)!, step) : undefined;
      if (sel && next && next !== sizeOf(sel)) apply({ type: "size", id: sel.id, size: next });
      return;
    }
    if (mod && k === "d") {
      // ⌘D: a copy of the selected mark, a little down and to the right, selected.
      e.preventDefault();
      if (sel && !gesture.current) {
        const off = DUPLICATE_PT / scale;
        apply({ type: "add", mark: { ...moveBy(sel, off, off), id: newId() } });
      }
      return;
    }
    if (mod && k === "w") {
      e.preventDefault();
      discard();
    } else if (mod && k === "z") {
      e.preventDefault();
      if (gesture.current) return;
      setDoc(e.shiftKey ? history.current.redo() : history.current.undo());
    } else if (e.key === "Enter") {
      e.preventDefault();
      void done();
    } else if (e.key === "Escape") {
      e.preventDefault();
      const d = history.current.doc;
      if (d.selected) {
        // First, Esc only lets go of the selected mark.
        apply({ type: "select", id: null });
      } else if (d.marks.length && !escArmed) {
        // Marks would be lost: ask for a second Esc.
        setEscArmed(true);
        if (escTimer.current) clearTimeout(escTimer.current);
        escTimer.current = setTimeout(() => setEscArmed(false), ESC_AGAIN_MS);
      } else {
        discard();
      }
    } else if ((e.key === "Backspace" || e.key === "Delete") && history.current.doc.selected) {
      e.preventDefault();
      apply({ type: "delete", id: history.current.doc.selected });
    } else if (!mod && !e.altKey) {
      const t = TOOLS.find((t) => t.key === e.key.toUpperCase() || t.alias === e.key.toUpperCase());
      if (t) {
        e.preventDefault();
        setTool(t.tool);
      }
    }
  };

  useEffect(() => {
    const move = (e: MouseEvent) => pointer.current.move(e);
    const up = (e: MouseEvent) => pointer.current.up(e);
    const key = (e: KeyboardEvent) => keys.current(e);
    const keyUp = (e: KeyboardEvent) => modsUp.current(e);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    window.addEventListener("keydown", key);
    window.addEventListener("keyup", keyUp);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      window.removeEventListener("keydown", key);
      window.removeEventListener("keyup", keyUp);
    };
  }, []);

  // ---- Render -------------------------------------------------------------------------------

  const selected = !live && !edit ? doc.marks.find((m) => m.id === doc.selected) : undefined;

  return (
    // The whole window is for drawing: marks may go past the image's edges, and the finished
    // image grows to fit them (transparent outside the capture).
    <div
      data-testid="editor-stage"
      className="fixed inset-0 flex select-none items-center justify-center overflow-hidden bg-[#dfe3ea]"
      style={{ cursor }}
      onMouseDown={onMouseDown}
      onDoubleClick={onDoubleClick}
    >
      {init && (
        <canvas
          ref={canvas}
          width={canvasW}
          height={canvasH}
          className="pointer-events-none fixed inset-0 block"
          style={{ width: view.w, height: view.h }}
        />
      )}
      {init && (
        <div ref={stage} data-testid="editor-image" className="relative shrink-0" style={{ width: stageW, height: stageH }}>
          {live?.kind === "text" && (
            // The text box being dragged out: its width, one line tall.
            <DashedOutline box={measure(live)} scale={scale} />
          )}
          {selected && <Selection mark={selected} scale={scale} bounds={markBounds(selected, measure)} measure={measure} />}
          {edit && (
            <TextField
              edit={edit}
              scale={scale}
              fontPx={fontOf(edit.mark)}
              font={textFont(density, edit.mark.size)}
              box={measure(edit.mark)}
              onText={(text) => setEdit({ ...edit, mark: { ...edit.mark, text } })}
              onEnd={endEdit}
              onDone={() => void doneRef.current()}
              onSize={(by) => setEdit({ ...edit, mark: withSize(edit.mark, stepSize(sizeOf(edit.mark)!, by)) })}
              onDiscard={discard}
            />
          )}
          {selected && (
            <MarkMenu
              mark={selected}
              place={menuPlace(markBounds(selected, measure), scale, stageW)}
              onAction={apply}
            />
          )}
          {edit && (
            // While typing, the text's own menu: a colour applies at once, Delete drops the text.
            // The typing (and its one undo step) goes on until the edit ends.
            <MarkMenu
              mark={edit.mark}
              place={menuPlace(measure(edit.mark), scale, stageW)}
              onAction={(a) => {
                if (a.type === "color") setEdit({ ...edit, mark: { ...edit.mark, color: a.color } });
                else if (a.type === "size") setEdit({ ...edit, mark: withSize(edit.mark, a.size) });
                else if (a.type === "delete") {
                  setEdit(null);
                  if (!edit.isNew) apply(a);
                }
              }}
            />
          )}
        </div>
      )}
      {escArmed && (
        <div
          role="status"
          className="pointer-events-none fixed inset-x-0 bottom-[72px] mx-auto w-fit rounded-full bg-[#15171c]/90 px-3 py-1.5 text-[12px] text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]"
        >
          Press <b>Esc</b> again to discard this screenshot and your marks
        </div>
      )}
      <EditorBar
        tool={tool}
        onTool={setTool}
        goesTo={goesTo}
        folderName={init?.folder_name ?? "Downloads"}
        onGoesTo={changeGoesTo}
        error={error}
        busy={busy}
        onDone={() => void done()}
      />
    </div>
  );
}

/** Above the mark, or below it when there is no room; kept inside the image sideways. */
function menuPlace(b: Box, scale: number, stageW: number): { left: number; top: number } {
  const half = Math.min(120, stageW / 2);
  const left = Math.max(half, Math.min(stageW - half, (b.x + b.w / 2) * scale));
  const above = b.y * scale - 44;
  return { left, top: above >= 8 ? above : (b.y + b.h) * scale + 12 };
}

/** A dashed outline a little outside a text box's letters or a pencil line. */
function DashedOutline({ box, scale }: { box: Box; scale: number }) {
  return (
    <div
      className="pointer-events-none absolute rounded-[3px] border border-dashed border-cursor"
      style={{ left: box.x * scale - 4, top: box.y * scale - 4, width: box.w * scale + 8, height: box.h * scale + 8 }}
    />
  );
}

/** The selected mark's handles (or, for text, a dashed outline). Drawn over, never in, the image. */
function Selection({ mark, scale, bounds, measure }: { mark: Mark; scale: number; bounds: Box; measure: (m: TextMark) => Box }) {
  if (mark.kind === "pencil") return <DashedOutline box={bounds} scale={scale} />;
  if (mark.kind === "text") {
    // A dashed outline, with a handle on each side for its width.
    return (
      <>
        <DashedOutline box={bounds} scale={scale} />
        {handles(mark, measure).map((h, i) => (
          <div
            key={i}
            data-testid="text-side"
            className="pointer-events-none absolute h-3 w-1.5 -translate-y-1/2 rounded-full border border-cursor bg-white shadow-[0_1px_2px_rgba(0,0,0,.3)]"
            style={{ left: h.x * scale + (i === 0 ? -4 - 3 : 4 - 3), top: h.y * scale }}
          />
        ))}
      </>
    );
  }
  return (
    <>
      {mark.kind === "arrow" &&
        bendSpots(arrowPoints(mark)).map((q, i) => (
          <div
            key={`bend${i}`}
            data-testid="bend-spot"
            title="Drag to bend"
            className="pointer-events-none absolute h-2 w-2 -translate-x-1/2 -translate-y-1/2 rounded-full border border-white bg-cursor shadow-[0_1px_2px_rgba(0,0,0,.3)]"
            style={{ left: q.x * scale, top: q.y * scale }}
          />
        ))}
      {handles(mark, measure).map((h, i) => (
        <div
          key={i}
          className="pointer-events-none absolute h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-[1.5px] border-cursor bg-white shadow-[0_1px_2px_rgba(0,0,0,.3)]"
          style={{ left: h.x * scale, top: h.y * scale }}
        />
      ))}
    </>
  );
}

/** The text being typed: a native field (so dead keys, input methods and paste work) whose own
 *  letters are invisible; the canvas paints them in the mark's style under its caret. It is laid
 *  out like the mark (same font, line height and width; `pre-wrap` when the width is fixed) so
 *  its lines break where the canvas breaks them. Enter is a new line; Esc ends the text and
 *  ⌘Enter finishes the screenshot. */
function TextField({
  edit,
  scale,
  fontPx,
  font,
  box,
  onText,
  onEnd,
  onDone,
  onSize,
  onDiscard,
}: {
  edit: TextEdit;
  scale: number;
  fontPx: number;
  font: string;
  /** The mark's box (image pixels), from the same layout the canvas uses. */
  box: Box;
  onText: (text: string) => void;
  onEnd: () => void;
  onDone: () => void;
  /** ⌘⇧> or ⌘⇧<: the text one size bigger (1) or smaller (-1). */
  onSize: (by: 1 | -1) => void;
  /** ⌘W: closing the window counts as Esc for the whole editor, even mid-typing. */
  onDiscard: () => void;
}) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    // Editing a text that is already there starts at its end.
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const size = fontPx * scale;
  const fixed = edit.mark.width !== undefined;
  return (
    <textarea
      ref={ref}
      aria-label="Text"
      value={edit.mark.text}
      rows={1}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => onText(e.target.value)}
      onMouseDown={(e) => e.stopPropagation()}
      onBlur={onEnd}
      onKeyDown={(e) => {
        e.stopPropagation();
        // Enter or Esc that confirms or cancels an input method's conversion belongs to it.
        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
        const mod = e.metaKey || e.ctrlKey;
        const step = sizeStepOf(e);
        if (step) {
          e.preventDefault();
          onSize(step);
        } else if (mod && e.key.toLowerCase() === "w") {
          e.preventDefault();
          onDiscard();
        } else if (mod && e.key === "Enter") {
          e.preventDefault();
          onDone();
        } else if (e.key === "Escape") {
          e.preventDefault();
          onEnd();
        }
      }}
      className="absolute m-0 resize-none overflow-hidden border-0 bg-transparent p-0 text-transparent outline-none"
      style={{
        left: box.x * scale,
        top: box.y * scale,
        // Auto width: room for the next letter, so the field never wraps on its own.
        width: fixed ? box.w * scale : box.w * scale + size,
        height: Math.max(box.h * scale, size * LINE_HEIGHT),
        // After `font`, which as a shorthand would reset the line height.
        font: font.replace(/[\d.]+px/, `${size}px`),
        lineHeight: `${size * LINE_HEIGHT}px`,
        whiteSpace: fixed ? "pre-wrap" : "pre",
        overflowWrap: fixed ? "anywhere" : "normal",
        caretColor: COLORS[edit.mark.color],
      }}
    />
  );
}

/** An arrow's head choices in its menu: the last one makes it a plain line. */
const HEADS: { heads: Heads; glyph: string; label: string }[] = [
  { heads: "end", glyph: "→", label: "Arrowhead at the end" },
  { heads: "both", glyph: "↔", label: "Arrowheads on both ends" },
  { heads: "none", glyph: "—", label: "No arrowheads (a line)" },
];

/** The small dark menu of the selected mark: colours, ⇄ and ↔ for arrows, and delete. */
function MarkMenu({
  mark,
  place,
  onAction,
}: {
  mark: Mark;
  place: { left: number; top: number };
  onAction: (a: Action) => void;
}) {
  const item = (label: string, glyph: ReactNode, a: Action) => (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={() => onAction(a)}
      className="flex h-[26px] min-w-[26px] items-center justify-center rounded-md px-1.5 text-[13px] hover:bg-[#3b3f48]"
    >
      {glyph}
    </button>
  );
  return (
    <div
      role="toolbar"
      aria-label="Mark"
      className="absolute flex -translate-x-1/2 items-center gap-0.5 whitespace-nowrap rounded-[10px] bg-[#15171c] p-1 text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]"
      style={{ left: place.left, top: place.top, cursor: "default" }}
      onMouseDown={(e) => {
        e.stopPropagation();
        // Keeps the focus where it is: typing goes on after picking a colour.
        e.preventDefault();
      }}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      {mark.kind !== "blur" &&
        SWATCHES.map((c) => (
          <button
            key={c}
            type="button"
            aria-label={COLOR_NAMES[c]}
            aria-pressed={mark.color === c}
            title={COLOR_NAMES[c]}
            onClick={() => onAction({ type: "color", id: mark.id, color: c })}
            className="flex h-[26px] w-[22px] items-center justify-center"
          >
            <span
              className={`block h-3.5 w-3.5 rounded-full ${mark.color === c ? "outline-2 outline-offset-2 outline-white" : ""}`}
              style={{ background: COLORS[c], boxShadow: `inset 0 0 0 1.5px ${c === "white" ? "#9aa0a8" : "#fff"}` }}
            />
          </button>
        ))}
      {mark.kind !== "blur" && (
        <>
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-white/20" />
          {SIZES.map((sz) => (
            <button
              key={sz}
              type="button"
              aria-label={SIZE_NAMES[sz]}
              aria-pressed={sizeOf(mark) === sz}
              title={`${SIZE_NAMES[sz]} (⌘⇧> bigger, ⌘⇧< smaller)`}
              onClick={() => onAction({ type: "size", id: mark.id, size: sz })}
              className={`flex h-[26px] w-[24px] items-center justify-center rounded-md ${
                sizeOf(mark) === sz ? "bg-[#3b3f48]" : "hover:bg-[#3b3f48]"
              }`}
            >
              <SizeIcon size={sz} text={mark.kind === "text"} />
            </button>
          ))}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-white/20" />
        </>
      )}
      {mark.kind === "arrow" && (
        <>
          {item("Flip direction", "⇄", { type: "flip", id: mark.id })}
          {HEADS.map((h) => (
            <button
              key={h.heads}
              type="button"
              aria-label={h.label}
              aria-pressed={mark.heads === h.heads}
              title={h.label}
              onClick={() => onAction({ type: "heads", id: mark.id, heads: h.heads })}
              className={`flex h-[26px] min-w-[26px] items-center justify-center rounded-md px-1.5 text-[13px] ${
                mark.heads === h.heads ? "bg-[#3b3f48]" : "hover:bg-[#3b3f48]"
              }`}
            >
              {h.glyph}
            </button>
          ))}
        </>
      )}
      {item("Delete", <TrashIcon />, { type: "delete", id: mark.id })}
    </div>
  );
}

function TrashIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />
    </svg>
  );
}

/** The bar's tools, each with the letter key that picks it. */
/** The tools, each with its key; Arrow also answers to Figma's L (line) and ⇧L (arrow). */
const TOOLS: { tool: Tool; glyph: string; label: string; key: string; alias?: string }[] = [
  { tool: "arrow", glyph: "↗", label: "Arrow", key: "A", alias: "L" },
  { tool: "box", glyph: "▢", label: "Rectangle", key: "R" },
  { tool: "text", glyph: "T", label: "Text", key: "T" },
  { tool: "pencil", glyph: "✎", label: "Pencil", key: "P" },
  { tool: "blur", glyph: "▦", label: "Blur", key: "B" },
];

/** The floating bar: tools, Clipboard | folder with its line, and Done. Drag it by its background. */
function EditorBar({
  tool,
  onTool,
  goesTo,
  folderName,
  onGoesTo,
  error,
  busy,
  onDone,
}: {
  tool: Tool;
  onTool: (t: Tool) => void;
  goesTo: GoesTo;
  folderName: string;
  onGoesTo: (g: GoesTo) => void;
  error: string | null;
  busy: boolean;
  onDone: () => void;
}) {
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const grab = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    const move = (e: MouseEvent) => {
      if (!grab.current) return;
      const x = e.clientX - grab.current.x;
      const y = e.clientY - grab.current.y;
      // Never dragged out of the window.
      const maxX = window.innerWidth / 2 - 40;
      setOffset({ x: Math.max(-maxX, Math.min(maxX, x)), y: Math.max(-(window.innerHeight - 70), Math.min(0, y)) });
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
      className="fixed inset-x-0 bottom-3 mx-auto flex w-fit max-w-[calc(100vw-16px)] cursor-grab flex-wrap items-stretch justify-center gap-2.5 whitespace-nowrap rounded-[14px] bg-white/92 px-2 py-1.5 text-ink shadow-[0_0_0_0.5px_#d3d6dc,0_6px_20px_rgba(0,0,0,.16)] backdrop-blur-[10px]"
      style={{ transform: `translate(${offset.x}px, ${offset.y}px)` }}
      onMouseDown={(e) => {
        // The bar is never drawn on.
        e.stopPropagation();
        if ((e.target as HTMLElement).closest("button,label,input")) return;
        e.preventDefault();
        grab.current = { x: e.clientX - offset.x, y: e.clientY - offset.y };
      }}
    >
      <div className="flex gap-0.5 rounded-[9px] bg-[#eceef1] p-[3px]">
        {TOOLS.map((t) => (
          <button
            key={t.tool}
            type="button"
            aria-pressed={tool === t.tool}
            aria-label={t.label}
            aria-keyshortcuts={t.alias ? `${t.key} ${t.alias}` : t.key}
            title={`${t.label} (${t.key})`}
            onClick={() => onTool(t.tool)}
            className={`flex cursor-default items-center gap-1 rounded-[7px] px-2.5 py-1 text-[12px] ${
              tool === t.tool ? "bg-white font-semibold text-ink shadow-[0_0_0_0.5px_var(--color-line)]" : "text-muted"
            }`}
          >
            <span aria-hidden="true">{t.glyph}</span>
            {/* In a narrow window only the icon and key stay; the name is in the tooltip. */}
            <span className="max-[720px]:hidden">{t.label}</span>
            <kbd
              aria-hidden="true"
              className="ml-0.5 rounded-[4px] bg-black/[.06] px-1 font-sans text-[10px] font-medium leading-[15px] text-muted"
            >
              {t.key}
            </kbd>
          </button>
        ))}
      </div>
      {error && (
        // Above the bar, where it can't be missed (the bar's own captions are tooltips).
        <p
          role="alert"
          title={error}
          className="pointer-events-none absolute bottom-full left-1/2 mb-2 max-w-[min(420px,calc(100vw-32px))] -translate-x-1/2 truncate rounded-full bg-danger px-3 py-1.5 text-[12px] text-white shadow-[0_6px_18px_rgba(0,0,0,.25)]"
        >
          {error}
        </p>
      )}
      <GoesToToggle
        variant="bar"
        goesTo={goesTo}
        folderName={folderName}
        onChange={onGoesTo}
        hints={{
          clipboard: "Copies it to the clipboard: press ⌘V where you want it",
          folder: `Saves it to ${folderName}`,
        }}
      />
      <button
        type="button"
        disabled={busy}
        onClick={onDone}
        title="Done (Enter)"
        className="flex cursor-default items-center gap-1 rounded-[9px] bg-cursor px-3.5 text-[12px] font-semibold text-white disabled:opacity-60"
      >
        Done
        <span aria-hidden="true">↵</span>
      </button>
    </div>
  );
}
