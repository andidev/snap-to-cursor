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
import { useClickKeepsFocus } from "../clickFocus";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { drawDoc, drawPreview, flatten, fontSize, stepBox, strokeWidth, textFont, tintOf } from "./draw";
import { layoutText, LINE_HEIGHT } from "./text";
import { gestureMark, gestureMarks, handleAt, handleCursor, handles, markBounds, moveBy, withoutBend, type Gesture, type Mods, type Tool } from "./gesture";
import { bendSpots } from "./curve";
import { modPrefix, shiftPrefix } from "./platform";
import {
  arrowPoints,
  BOX_FILLS,
  COLORS,
  fillOf,
  History,
  hitTest,
  isEmptyHighlight,
  isHighlight,
  MARKER_COLORS,
  SIZES,
  sizeOf,
  stepSize,
  withSize,
  type Action,
  type ArrowMark,
  type Box,
  type BoxFill,
  type BoxMark,
  type Color,
  type Doc,
  type Heads,
  type Mark,
  type Measure,
  type Pt,
  type Size,
  STEP_STYLES,
  type StepMark,
  type StepStyle,
} from "./marks";

import { HIDE_LOOKS, type HideLook } from "./hide";
import { BAR_ROOM_PT, BarDivider, barTip, DoneButton, PILL_BOTTOM, EDITOR_BACKDROP, EditorChrome, FrostedBar, keyCap, TOOL_GROUP, toolButton } from "./FrostedBar";
import VideoEditor from "../recording/VideoEditor";
import { CROP_ICON, CroppedMask, CropOverlay, type CropControl } from "./crop";
import { rich, type TFn } from "@snaptocursor/i18n";
import { useT } from "../i18n";

/** `screenshot_current`: what the editor starts from. */
interface EditorInit {
  /** `frozen://capture`. */
  image: string;
  width: number;
  height: number;
  /** The display's pixels per point (2 on Retina). */
  scale: number;
  /** The colour and size the last screenshot's marks had; null the first time. */
  mark_color?: string | null;
  mark_size?: string | null;
  folder_name: string;
  /** ⌘⇧1 already asked to finish before this window could hear it: run Done at once. */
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
const colorNames = (t: TFn): Record<Color, string> => ({
  red: t("editor-color-red"),
  yellow: t("editor-color-yellow"),
  blue: t("editor-color-blue"),
  green: t("editor-color-green"),
  black: t("editor-color-black"),
  white: t("editor-color-white"),
});
const sizeNames = (t: TFn): Record<Size, string> => ({
  s: t("editor-size-small"),
  m: t("editor-size-medium"),
  l: t("editor-size-large"),
});
const fillNames = (t: TFn): Record<BoxFill, { label: string; title: string }> => ({
  none: { label: t("editor-fill-none"), title: t("editor-fill-none-hint") },
  tint: { label: t("editor-fill-tint"), title: t("editor-fill-tint-hint") },
  solid: { label: t("editor-fill-solid"), title: t("editor-fill-solid-hint") },
  spotlight: { label: t("editor-fill-spotlight"), title: t("editor-fill-spotlight-hint") },
});
const hideNames = (t: TFn): Record<HideLook, { label: string; title: string }> => ({
  blur: { label: t("editor-hide-blur"), title: t("editor-hide-blur-hint") },
  erase: { label: t("editor-hide-erase"), title: t("editor-hide-erase-hint") },
  box: { label: t("editor-hide-box"), title: t("editor-hide-box-hint") },
});
/**
 * How the menu shows each size, in points: a line that thick for arrows, rectangles and pencil
 * lines, a letter that big for text (not dots, which read as more colour swatches).
 */
const SIZE_LINE: Record<Size, number> = { s: 1.5, m: 2.5, l: 4 };
const SIZE_LETTER: Record<Size, number> = { s: 10, m: 13, l: 17 };

/** How the size buttons look: lines (shapes), A's (text), S, M and L (both selected), or bands (highlights). */
type SizeLook = "line" | "letter" | "label" | "band";
/** The band heights the menu shows for a highlight's sizes, in points. */
const SIZE_BAND: Record<Size, number> = { s: 3, m: 5, l: 7 };
const sizeLabels = (t: TFn): Record<Size, string> => ({
  s: t("editor-size-s"),
  m: t("editor-size-m"),
  l: t("editor-size-l"),
});

/** A size button's picture: a line of that thickness, a letter of that size, or S, M or L. */
function SizeIcon({ size, look }: { size: Size; look: SizeLook }) {
  const t = useT();
  if (look === "label")
    return (
      <span aria-hidden="true" className="text-[12px] font-semibold leading-none">
        {sizeLabels(t)[size]}
      </span>
    );
  if (look === "letter")
    return (
      <span aria-hidden="true" className="font-bold leading-none" style={{ fontSize: SIZE_LETTER[size] }}>
        {t("editor-size-sample")}
      </span>
    );
  if (look === "band") return <span aria-hidden="true" className="block w-3.5 bg-current" style={{ height: SIZE_BAND[size] }} />;
  return <span aria-hidden="true" className="block w-3.5 rounded-full bg-current" style={{ height: SIZE_LINE[size] }} />;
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

/** Hide's last look, kept in this machine's web storage; blur until one is picked. */
const HIDE_KEY = "snaptocursor.editor.hide-look";
function rememberedHide(): HideLook {
  try {
    const v = localStorage.getItem(HIDE_KEY);
    return HIDE_LOOKS.includes(v as HideLook) ? (v as HideLook) : "blur";
  } catch {
    return "blur";
  }
}
function rememberHide(look: HideLook) {
  try {
    localStorage.setItem(HIDE_KEY, look);
  } catch {
    // Only the next screenshot's default.
  }
}

/** The Marker's last colour, kept like Hide's look, apart from the other marks'; yellow until one is picked. */
const MARKER_KEY = "snaptocursor.editor.marker-color";
function rememberedMarker(): Color {
  try {
    const v = localStorage.getItem(MARKER_KEY);
    return MARKER_COLORS.includes(v as Color) ? (v as Color) : "yellow";
  } catch {
    return "yellow";
  }
}
function rememberMarker(color: Color) {
  try {
    localStorage.setItem(MARKER_KEY, color);
  } catch {
    // Only the next screenshot's default.
  }
}

/** Rectangles' last fill, kept like Hide's look; no fill until one is picked. */
const FILL_KEY = "snaptocursor.editor.box-fill";
function rememberedFill(): BoxFill {
  try {
    const v = localStorage.getItem(FILL_KEY);
    return BOX_FILLS.includes(v as BoxFill) ? (v as BoxFill) : "none";
  } catch {
    return "none";
  }
}
function rememberFill(fill: BoxFill) {
  try {
    localStorage.setItem(FILL_KEY, fill);
  } catch {
    // Only the next screenshot's default.
  }
}

/** The step badges' last style, kept like Hide's look; numbers until one is picked. */
const STEP_KEY = "snaptocursor.editor.step-style";
function rememberedStep(): StepStyle {
  try {
    const v = localStorage.getItem(STEP_KEY);
    return STEP_STYLES.includes(v as StepStyle) ? (v as StepStyle) : "number";
  } catch {
    return "number";
  }
}
function rememberStep(style: StepStyle) {
  try {
    localStorage.setItem(STEP_KEY, style);
  } catch {
    // Only the next screenshot's default.
  }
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

async function loadBitmap(url: string, t: TFn): Promise<ImageBitmap> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(t("editor-load-failed", { status: String(res.status) }));
  return createImageBitmap(await res.blob());
}

/**
 * The screenshot editor (layout A): the capture fit to the window, marks drawn on it, and a
 * floating bar with the tools, Clipboard | folder and Done. Done flattens the marks into a PNG
 * for the app; Esc (or closing the window) discards everything.
 */
export default function Editor() {
  return new URLSearchParams(window.location.hash.split("?")[1]).get("kind") === "video" ? <VideoEditor /> : <ScreenshotEditor />;
}

function ScreenshotEditor() {
  const t = useT();
  const [init, setInit] = useState<EditorInit | null>(null);
  const [bitmap, setBitmap] = useState<ImageBitmap | null>(null);
  const [ready] = useState(() => deferred<ImageBitmap>());
  const history = useRef(new History({ marks: [], selected: [], lastColor: "red", lastSize: "m", lastHide: rememberedHide(), lastStep: rememberedStep(), lastMarker: rememberedMarker(), lastFill: rememberedFill() }));
  const [doc, setDoc] = useState<Doc>(history.current.doc);
  const [tool, setTool] = useState<Tool>("arrow");
  /** Crop is open: a mode over the tools, which come back as they were when it closes. */
  const [cropping, setCropping] = useState(false);
  const croppingRef = useRef(false);
  croppingRef.current = cropping;
  /** The open crop frame's Apply and Cancel. */
  const cropControl = useRef<CropControl | null>(null);
  /** Where the pointer rests over empty image with the Step tool: the preview badge goes there. */
  const [hover, setHover] = useState<Pt | null>(null);
  /** `select`: the unselected mark a draw started on, selected instead if the press stays a click. */
  /** The gesture in progress; `last` is where the pointer last was, to redraw when ⇧ or ⌥ change. */
  const gesture = useRef<(Gesture & { moved?: boolean; select?: string; last?: Pt }) | null>(null);
  /** The in-progress geometry of a drag; committed as one action on mouse-up. */
  /** The marks a drag in progress is drawing or moving, in place of their saved selves. */
  const [live, setLive] = useState<Mark[]>([]);
  const [edit, setEditState] = useState<TextEdit | null>(null);
  const editRef = useRef<TextEdit | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Done is running, or the editor is going away: input is ignored. */
  const finishing = useRef(false);
  const [cursor, setCursor] = useState("crosshair");
  /** The Discard button was clicked once: a second click, while it says "Discard?", discards. */
  const [discardAsked, setDiscardAsked] = useState(false);
  const discardTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Esc was pressed once with marks drawn: a second Esc, while this shows, discards. */
  const [escArmed, setEscArmed] = useState(false);
  // How to draw, for the first seconds of each screenshot: gone sooner at the first mark.
  const [startHint, setStartHint] = useState(false);
  useEffect(() => {
    if (!init) return;
    setStartHint(true);
    const t = setTimeout(() => setStartHint(false), START_HINT_MS);
    return () => clearTimeout(t);
  }, [init]);
  const escTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (escTimer.current) clearTimeout(escTimer.current);
    },
    [],
  );
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const canvas = useRef<HTMLCanvasElement>(null);
  const overlay = useRef<HTMLCanvasElement>(null);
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
      (view.h - MARGIN_PT - BAR_ROOM_PT) / height,
      1 / (window.devicePixelRatio || 1),
    ),
  );
  // The image sits centred in the window above the bar's room; the canvas fills the window, in
  // image pixels.
  const stageW = width * scale;
  const stageH = height * scale;
  const frame = {
    x: (view.w - stageW) / 2 / scale,
    y: (MARGIN_PT + (view.h - MARGIN_PT - BAR_ROOM_PT - stageH) / 2) / scale,
    w: width,
    h: height,
  };
  const canvasW = Math.max(1, Math.round(view.w / scale));
  const canvasH = Math.max(1, Math.round(view.h / scale));
  /** A text's letter size in image pixels. */
  const fontOf = (m: { size?: Size }) => fontSize(density, m.size);

  const apply = useCallback((a: Action) => setDoc(history.current.apply(a)), []);
  /** One action as itself, several as one undo step; none, nothing. */
  const applyAll = useCallback(
    (as: Action[]) => {
      if (as.length === 1) apply(as[0]);
      else if (as.length) apply({ type: "all", actions: as });
    },
    [apply],
  );

  // Hide's look, for the next screenshot too.
  useEffect(() => {
    if (doc.lastHide) rememberHide(doc.lastHide);
  }, [doc.lastHide]);

  // The Marker's colour, for the next screenshot too.
  useEffect(() => {
    if (doc.lastMarker) rememberMarker(doc.lastMarker);
  }, [doc.lastMarker]);

  // The step style, for the next screenshot too.
  useEffect(() => {
    if (doc.lastStep) rememberStep(doc.lastStep);
  }, [doc.lastStep]);

  // Rectangles' fill, for the next screenshot too.
  useEffect(() => {
    if (doc.lastFill) rememberFill(doc.lastFill);
  }, [doc.lastFill]);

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
  /** Opens Crop: the selection and any typing end first. */
  const openCrop = () => {
    endEdit();
    if (history.current.doc.selected.length) apply({ type: "select", ids: [] });
    setCropping(true);
  };
  const setEdit = (e: TextEdit | null) => {
    editRef.current = e;
    setEditState(e);
  };

  /** The box a text mark fills, laid out with the font it is drawn in. */
  const measure = useCallback(
    (m: TextMark | StepMark): Box => {
      if (m.kind === "step") return stepBox(m, density);
      const ctx = canvas.current?.getContext("2d");
      const px = fontSize(density, m.size);
      if (ctx) ctx.font = textFont(density, m.size);
      return layoutText(m, px, (s) => (ctx ? ctx.measureText(s).width : s.length * px * 0.6)).box;
    },
    [density],
  );

  // What is painted: the document, with the drag or the text being typed in place.
  const shown = useMemo(() => {
    const extra = live.length ? live : edit ? [edit.mark] : [];
    if (!extra.length) return doc.marks;
    const byId = new Map(extra.map((m) => [m.id, m]));
    const kept = doc.marks.map((m) => byId.get(m.id) ?? m);
    return [...kept, ...extra.filter((m) => !doc.marks.some((x) => x.id === m.id))];
  }, [doc.marks, live, edit]);

  useLayoutEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (ctx && bitmap) drawDoc(ctx, bitmap, shown, frame, density);
    // The frame follows the window's size, which `canvasW`/`canvasH` carry.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bitmap, shown, canvasW, canvasH, frame.x, frame.y, density]);

  // With the Step tool, a faint copy of the next badge follows the pointer, on a canvas of its
  // own so a move never repaints the image.
  useLayoutEffect(() => {
    const ctx = overlay.current?.getContext("2d");
    const preview: StepMark | undefined =
      tool === "step" && hover
        ? { id: "preview", kind: "step", at: hover, style: doc.lastStep ?? "number", color: doc.lastColor, size: doc.lastSize }
        : undefined;
    if (ctx) drawPreview(ctx, shown, preview, frame, density);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, canvasW, canvasH, frame.x, frame.y, density, hover, tool, doc.lastStep, doc.lastColor, doc.lastSize]);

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
    apply({ type: "select", ids: [m.id] });
  }, [apply]);

  const startText = (p: Pt) => {
    const d = history.current.doc;
    if (d.selected.length) apply({ type: "select", ids: [] });
    const size = d.lastSize ?? "m";
    const at = { x: p.x, y: p.y - (fontSize(density, size) * LINE_HEIGHT) / 2 };
    setEdit({ mark: withSize({ id: newId(), kind: "text", at, text: "", color: d.lastColor }, size), isNew: true });
  };

  // ---- Done and discard ---------------------------------------------------------------------

  const done = useCallback(async () => {
    if (finishing.current) return;
    // An open crop frame is what Done keeps.
    cropControl.current?.apply();
    finishing.current = true;
    setBusy(true);
    setError(null);
    endEdit();
    gesture.current = null;
    setLive([]);
    const { marks, crop } = history.current.doc;
    try {
      // No marks and no crop: the image as saved, byte for byte. The canvas's PNG would differ
      // from the pick's copy, and a clipboard history that compares bytes would keep both.
      const out = marks.length || crop
        ? await invoke<FinishOutcome>(
            "screenshot_done",
            await flatten(await ready.promise, marks, densityRef.current, crop),
          )
        : await invoke<FinishOutcome>("screenshot_done_unmarked");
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

  // The clipboard's copy follows the marks and the crop: a moment after each change, the
  // screenshot as it is now replaces it (only while the clipboard still holds ours; the app
  // checks).
  const copiedMarks = useRef<{ marks: Mark[]; crop?: Box } | null>(null);
  useEffect(() => {
    if (!init) return;
    const now = { marks: doc.marks, crop: doc.crop };
    if (copiedMarks.current === null) {
      // The pick's own copy is already there.
      copiedMarks.current = now;
      return;
    }
    if (copiedMarks.current.marks === now.marks && copiedMarks.current.crop === now.crop) return;
    const t = setTimeout(() => {
      if (finishing.current) return;
      ready.promise
        .then((img) => flatten(img, now.marks, densityRef.current, now.crop))
        .then((png) => {
          if (finishing.current) return;
          copiedMarks.current = now;
          return invoke("screenshot_copy_live", png);
        })
        .catch(() => {});
    }, LIVE_COPY_MS);
    return () => clearTimeout(t);
  }, [doc.marks, doc.crop, init, ready]);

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
        history.current = new History({ marks: [], selected: [], ...remembered, lastHide: rememberedHide(), lastStep: rememberedStep(), lastMarker: rememberedMarker(), lastFill: rememberedFill() });
        setDoc(history.current.doc);
        savedStyle.current = remembered;
        // A new screenshot: its pick's copy is the clipboard's.
        copiedMarks.current = null;
        setInit(i);
        densityRef.current = i.scale;
        loadBitmap(i.image, t).then(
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
  const hitAt = (p: Pt) => hitTest(history.current.doc.marks, p, tolerance, measure, density);

  /** The selected arrow's bend spot (middle of a stretch) under `p`, as the index a new bend
   *  takes in its `via`; -1 if none. */
  const bendAt = (m: Mark | undefined, p: Pt): number => {
    if (m?.kind !== "arrow") return -1;
    const r = HANDLE_PT / scale;
    return bendSpots(arrowPoints(m)).findIndex((q) => Math.hypot(q.x - p.x, q.y - p.y) <= r);
  };

  /** A press on the strip that drags the window (the Mac's title bar) is for the window. */
  const onTitleBar = (e: ReactMouseEvent) => !!(e.target as Element).closest?.("[data-tauri-drag-region]");

  const onMouseDown = (e: ReactMouseEvent) => {
    if (e.button !== 0 || !init || finishing.current || onTitleBar(e)) return;
    // Keeps the focus (and the text field's) where it is, and stops text selection.
    e.preventDefault();
    setHover(null);
    if (editRef.current) {
      // The press ends the typing and, with Arrow, Rectangle or Hide, goes on as any press:
      // a drag from empty space draws without a click elsewhere first.
      endEdit();
      if (tool === "text") return;
    }
    const p = toImage(e);
    const d = history.current.doc;
    // Handles and bends are for one selected mark; several only move together.
    const selected = d.selected.length === 1 ? d.marks.find((m) => m.id === d.selected[0]) : undefined;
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
    // The selected marks move together. ⇧ on another mark adds it and drags them all, as in
    // Figma; a press on any other mark selects it if it stays a click.
    const added = !!hit && e.shiftKey && !d.selected.includes(hit);
    if (hit && (d.selected.includes(hit) || added)) {
      const ids = added ? [...d.selected, hit] : d.selected;
      if (added) apply({ type: "select", ids });
      const marks = d.marks.filter((m) => ids.includes(m.id));
      // With ⌥, the drag leaves the marks where they are and moves copies of them.
      const copies = e.altKey ? marks.map(() => newId()) : undefined;
      gesture.current = { kind: "move", marks, down: p, hit, copies, shift: e.shiftKey, added };
      return;
    }
    if (tool === "text") {
      if (hit) {
        apply({ type: "select", ids: [hit] });
        return;
      }
      if (d.selected.length) apply({ type: "select", ids: [] });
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
      color: tool === "marker" ? (d.lastMarker ?? "yellow") : d.lastColor,
      size: d.lastSize,
      select: hit ?? undefined,
      look: tool === "blur" ? d.lastHide : undefined,
      style: tool === "step" ? (d.lastStep ?? "number") : undefined,
      fill: tool === "box" ? d.lastFill : undefined,
    };
  };

  const onDoubleClick = (e: ReactMouseEvent) => {
    if (!init || finishing.current || onTitleBar(e)) return;
    const p = toImage(e);
    // Double-clicking a bend point of the selected arrow removes that bend.
    const d = history.current.doc;
    const sel = d.selected.length === 1 ? d.marks.find((m) => m.id === d.selected[0]) : undefined;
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
    // The Step tool's first click already placed a badge: no text field on top of it.
    else if (tool !== "step") startText(p);
  };

  const pointer = useRef({ move: (_e: MouseEvent) => {}, up: (_e: MouseEvent) => {} });
  pointer.current.move = (e) => {
    const g = gesture.current;
    const p = toImage(e);
    if (!g) {
      const d = history.current.doc;
      const sel = d.selected.length === 1 ? d.marks.find((m) => m.id === d.selected[0]) : undefined;
      const h = sel ? handleAt(sel, p, HANDLE_PT / scale, measure) : -1;
      const over = hitAt(p);
      if (sel && h >= 0) setCursor(handleCursor(sel, h));
      else if (bendAt(sel, p) >= 0) setCursor("crosshair");
      else setCursor(over && d.selected.includes(over) ? "move" : tool === "text" ? "text" : "crosshair");
      // Not over the bar, the mark menu or the title strip, and not while text is edited: the
      // preview stays on the image.
      const onUi = !!(e.target as Element | null)?.closest?.("[data-editor-ui], [data-tauri-drag-region]");
      setHover(tool === "step" && !onUi && !editRef.current && !over && !(sel && h >= 0) && bendAt(sel, p) < 0 ? p : null);
      return;
    }
    // Resizing keeps its pointer, even once the mouse is off the handle.
    if (g.kind === "handle") setCursor(handleCursor(g.mark, g.handle, p));
    if (!g.moved) {
      g.moved = Math.max(Math.abs(p.x - g.down.x), Math.abs(p.y - g.down.y)) * scale >= DRAG_MIN_PT;
      if (!g.moved) return;
    }
    g.last = p;
    // Pencil and Marker keep the path, a point every couple of points' travel.
    if (g.kind === "draw" && (g.tool === "pencil" || g.tool === "marker")) {
      const pts = (g.points ??= []);
      const prev = pts[pts.length - 1] ?? g.down;
      if (Math.hypot(p.x - prev.x, p.y - prev.y) * scale >= PENCIL_STEP_PT) pts.push(p);
    }
    setLive(gestureMarks(g, p, modsOf(e)));
  };
  pointer.current.up = (e) => {
    const g = gesture.current;
    if (!g || e.button !== 0) return;
    gesture.current = null;
    setLive([]);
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
    const now = history.current.doc.selected;
    if (!moved) {
      // A click: select the mark it was on, or nothing. On a selected mark, just that one;
      // with ⇧, it toggles (a mark the press just added stays).
      let ids: string[];
      if (g.kind === "draw" && g.tool === "step" && !g.select) {
        // A click on empty image with the Step tool adds the next badge.
        apply({ type: "add", mark: gestureMark(g, g.down) });
        return;
      }
      if (g.kind === "draw") ids = g.select ? [g.select] : [];
      else if (g.kind === "move") ids = !g.shift ? [g.hit] : g.added ? now : now.filter((id) => id !== g.hit);
      else ids = now;
      if (ids.join() !== now.join()) apply({ type: "select", ids });
      return;
    }
    const ms = gestureMarks(g, p, modsOf(e));
    if (g.kind === "move" && g.copies) {
      // The copies are added and selected, the originals stay.
      applyAll([...ms.map((m): Action => ({ type: "add", mark: m })), { type: "select", ids: g.copies }]);
    } else if (g.kind === "draw") {
      // A ⇧ band dragged back to its start has no length and would paint nothing.
      if (!isEmptyHighlight(ms[0])) apply({ type: "add", mark: ms[0] });
    }
    else applyAll(ms.map((m): Action => ({ type: "update", mark: m })));
  };

  /** ⇧ or ⌥ pressed or let go mid-drag: the shape follows at once, as in Figma. */
  const modsChanged = (e: KeyboardEvent): boolean => {
    const g = gesture.current;
    if (e.key !== "Shift" && e.key !== "Alt") return false;
    if (g?.moved && g.last) setLive(gestureMarks(g, g.last, modsOf(e)));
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
    if (croppingRef.current) {
      // While cropping: Enter applies, Esc cancels, ⌫ resets, C or another tool's key leaves Crop. ⌘Z
      // leaves it and undoes, ⌘W discards as ever; other keys wait.
      const key = e.key.toLowerCase();
      if (mod && (key === "z" || key === "w")) {
        if (key === "z") setCropping(false);
      } else {
        e.preventDefault();
        if (e.key === "Enter") cropControl.current?.apply();
        else if (e.key === "Escape") cropControl.current?.cancel();
        else if (!mod && (e.key === "Backspace" || e.key === "Delete")) cropControl.current?.reset();
        else if (!mod && !e.altKey && key === "c") setCropping(false);
        else if (!mod && !e.altKey) {
          const picked = tools(t).find((b) => b.key === e.key.toUpperCase() || b.alias === e.key.toUpperCase());
          if (picked) {
            setCropping(false);
            setTool(picked.tool);
          }
        }
        return;
      }
    } else if (!mod && !e.altKey && e.key.toLowerCase() === "c") {
      e.preventDefault();
      openCrop();
      return;
    }
    const k = e.key.toLowerCase();
    const d0 = history.current.doc;
    const sel = d0.marks.filter((m) => d0.selected.includes(m.id));
    const nudge = NUDGE[e.key];
    if (nudge && sel.length && !mod && !gesture.current) {
      // Arrow keys move the selected marks 1 pixel, or 10 with ⇧.
      e.preventDefault();
      const by = e.shiftKey ? 10 : 1;
      applyAll(sel.map((m): Action => ({ type: "update", mark: moveBy(m, nudge.x * by, nudge.y * by) })));
      return;
    }
    const step = sizeStepOf(e);
    if (step) {
      e.preventDefault();
      // Each selected mark a size up or down; past small or large it stays put, and with nothing
      // to change there is no undo step.
      if (gesture.current) return;
      const changes = sel.flatMap((m): Action[] => {
        const size = sizeOf(m);
        const next = size && stepSize(size, step);
        return next && next !== size ? [{ type: "size", id: m.id, size: next }] : [];
      });
      applyAll(changes);
      return;
    }
    if (mod && k === "a") {
      // ⌘A: every mark.
      e.preventDefault();
      if (!gesture.current) apply({ type: "select", ids: d0.marks.map((m) => m.id) });
      return;
    }
    if (mod && k === "d") {
      // ⌘D: copies of the selected marks, a little down and to the right, selected.
      e.preventDefault();
      if (sel.length && !gesture.current) {
        const off = DUPLICATE_PT / scale;
        const copies = sel.map((m) => ({ ...moveBy(m, off, off), id: newId() }));
        applyAll([...copies.map((m): Action => ({ type: "add", mark: m })), { type: "select", ids: copies.map((m) => m.id) }]);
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
      if (d.selected.length) {
        // First, Esc only lets go of the selected marks.
        apply({ type: "select", ids: [] });
      } else if (d.marks.length && !escArmed) {
        // Marks would be lost: ask for a second Esc.
        setEscArmed(true);
        if (escTimer.current) clearTimeout(escTimer.current);
        escTimer.current = setTimeout(() => setEscArmed(false), ESC_AGAIN_MS);
      } else {
        discard();
      }
    } else if ((e.key === "Backspace" || e.key === "Delete") && sel.length) {
      e.preventDefault();
      applyAll(sel.map((m): Action => ({ type: "delete", id: m.id })));
    } else if (!mod && !e.altKey) {
      const picked = tools(t).find((b) => b.key === e.key.toUpperCase() || b.alias === e.key.toUpperCase());
      if (picked) {
        e.preventDefault();
        setTool(picked.tool);
      }
    }
  };

  useClickKeepsFocus();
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

  // The selected marks, in drawing order; none while a drag or typing is going on.
  const selected = !live.length && !edit ? doc.marks.filter((m) => doc.selected.includes(m.id)) : [];
  /** The box around all of them, for the menu. */
  const selectedBounds = selected.length ? unionBox(selected.map((m) => markBounds(m, measure, density))) : null;

  return (
    // The whole window is for drawing: marks may go past the image's edges, and the finished
    // image grows to fit them (transparent outside the capture). Clipped, never scrolled: with
    // `overflow: hidden` the webview scrolled it to keep a text field's caret in view past the
    // window's edge, moving the field and the image box but not the fixed canvases, so the caret,
    // the menus and every later mark landed off from what is painted.
    <div
      data-testid="editor-stage"
      className={`fixed inset-0 flex select-none items-center justify-center overflow-clip ${EDITOR_BACKDROP}`}
      style={{ cursor }}
      onMouseDown={onMouseDown}
      onMouseLeave={() => setHover(null)}
      onDoubleClick={onDoubleClick}
    >
      <EditorChrome />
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
        <canvas
          ref={overlay}
          width={canvasW}
          height={canvasH}
          className="pointer-events-none fixed inset-0 block"
          style={{ width: view.w, height: view.h }}
        />
      )}
      {init && (
        // Exactly over the image as the canvas draws it (`frame`, above the bar's room, not centred
        // in the window): the pointer and the selection go by this box.
        <div
          ref={stage}
          data-testid="editor-image"
          className="shrink-0"
          style={{ position: "absolute", left: frame.x * scale, top: frame.y * scale, width: stageW, height: stageH }}
        >
          {doc.crop && !cropping && <CroppedMask box={doc.crop} scale={scale} />}
          {live.length === 1 && live[0].kind === "text" && (
            // The text box being dragged out: its width, one line tall.
            <DashedOutline box={measure(live[0])} scale={scale} />
          )}
          {selected.length === 1 && (
            <Selection mark={selected[0]} scale={scale} bounds={markBounds(selected[0], measure, density)} measure={measure} />
          )}
          {selected.length > 1 &&
            // Several: each outlined, with no handles (they only move together).
            selected.map((m) => <DashedOutline key={m.id} box={markBounds(m, measure, density)} scale={scale} />)}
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
          {selectedBounds && (
            <MarkMenu marks={selected} place={menuPlace(selectedBounds, scale, stageW)} onActions={applyAll} />
          )}
          {edit && (
            // While typing, the text's own menu: a colour applies at once, Delete drops the text.
            // The typing (and its one undo step) goes on until the edit ends.
            <MarkMenu
              marks={[edit.mark]}
              place={menuPlace(measure(edit.mark), scale, stageW)}
              onActions={([a]) => {
                if (a?.type === "color") setEdit({ ...edit, mark: { ...edit.mark, color: a.color } });
                else if (a?.type === "size") setEdit({ ...edit, mark: withSize(edit.mark, a.size) });
                else if (a?.type === "delete") {
                  setEdit(null);
                  if (!edit.isNew) apply(a);
                }
              }}
            />
          )}
          {cropping && (
            <CropOverlay
              img={{ w: width, h: height }}
              bitmap={bitmap}
              scale={scale}
              initial={doc.crop ?? null}
              onApply={(b) => {
                apply({ type: "crop", box: b });
                setCropping(false);
              }}
              onCancel={() => setCropping(false)}
              control={cropControl}
            />
          )}
        </div>
      )}
      {startHint && !cropping && !escArmed && !edit && !doc.marks.length && !live.length && (
        <div
          data-testid="start-hint"
          style={{ bottom: PILL_BOTTOM }}
          className="pointer-events-none fixed inset-x-0 mx-auto w-fit rounded-full bg-hud/90 px-3 py-1.5 text-[12px] leading-4 text-hud-dim shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]"
        >
          {rich(t("editor-start-hint"), { b: (c) => <b className="font-semibold text-hud-fg">{c}</b> })}
        </div>
      )}
      {escArmed && (
        <div
          role="status"
          style={{ bottom: PILL_BOTTOM }}
          className="pointer-events-none fixed inset-x-0 mx-auto w-fit rounded-full bg-hud/90 px-3 py-1.5 text-[12px] leading-4 text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]"
        >
          {rich(t("editor-esc-again"), { b: (c) => <b>{c}</b> })}
        </div>
      )}
      <EditorBar
        tool={tool}
        onTool={(t) => {
          setCropping(false);
          setTool(t);
        }}
        cropping={cropping}
        onCrop={() => (cropping ? setCropping(false) : openCrop())}
        canUndo={history.current.canUndo && !edit}
        canRedo={history.current.canRedo && !edit}
        onUndo={() => {
          setCropping(false);
          setDoc(history.current.undo());
        }}
        onRedo={() => {
          setCropping(false);
          setDoc(history.current.redo());
        }}
        armed={discardAsked}
        onDiscard={() => {
          // A click always asks first (the button turns red and says "Discard?"); the second,
          // within a few seconds, discards. Esc keeps its own rule (asks only with marks).
          if (discardAsked) {
            discard();
            return;
          }
          setDiscardAsked(true);
          if (discardTimer.current) clearTimeout(discardTimer.current);
          discardTimer.current = setTimeout(() => setDiscardAsked(false), ESC_AGAIN_MS);
        }}
        folderName={init?.folder_name ?? t("settings-downloads")}
        error={error}
        busy={busy}
        onDone={() => void done()}
      />
    </div>
  );
}

/** How long after the last change the clipboard gets the screenshot as it is now. */
const LIVE_COPY_MS = 400;

/** How long the editor says how to draw, when it opens. */
const START_HINT_MS = 3000;

/**
 * Above the mark, or below it when there is no room; centred on the mark sideways. The menu keeps
 * itself inside the image (`stageW`) by its own width (see MarkMenu).
 */
function menuPlace(b: Box, scale: number, stageW: number): { left: number; top: number; stageW: number } {
  const above = b.y * scale - 44;
  return { left: (b.x + b.w / 2) * scale, top: above >= 8 ? above : (b.y + b.h) * scale + 12, stageW };
}

/** The centre for a menu `w` wide around `left`, kept 8 px inside 0…`stageW` where it fits. */
function menuLeft(left: number, w: number, stageW: number): number {
  const half = w / 2 + 8;
  return stageW < 2 * half ? stageW / 2 : Math.max(half, Math.min(stageW - half, left));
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
function Selection({ mark, scale, bounds, measure }: { mark: Mark; scale: number; bounds: Box; measure: Measure }) {
  const t = useT();
  // A pencil line and a badge have no handles, so the outline alone shows them selected.
  if (mark.kind === "pencil" || mark.kind === "step") return <DashedOutline box={bounds} scale={scale} />;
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
            title={t("editor-drag-to-bend")}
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
  const t = useT();
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    // Editing a text that is already there starts at its end.
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const fixed = edit.mark.width !== undefined;
  return (
    <textarea
      ref={ref}
      aria-label={t("editor-tool-text")}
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
        // Laid out in image pixels at the canvas's own letter size, then shrunk as the image is:
        // the system font spaces its letters tighter the bigger it is, so a field laid out at
        // the shrunk size ran wider than the painted text and its caret drifted past it.
        transform: `scale(${scale})`,
        transformOrigin: "0 0",
        // Auto width: room for the next letter, so the field never wraps on its own.
        width: fixed ? box.w : box.w + fontPx,
        height: Math.max(box.h, fontPx * LINE_HEIGHT),
        // After `font`, which as a shorthand would reset the line height.
        font,
        lineHeight: `${fontPx * LINE_HEIGHT}px`,
        whiteSpace: fixed ? "pre-wrap" : "pre",
        overflowWrap: fixed ? "anywhere" : "normal",
        caretColor: COLORS[edit.mark.color],
      }}
    />
  );
}

/** An arrow's head choices in its menu: the last one makes it a plain line. */
const heads = (t: TFn): { heads: Heads; glyph: string; label: string }[] => [
  { heads: "end", glyph: "→", label: t("editor-heads-end") },
  { heads: "both", glyph: "↔", label: t("editor-heads-both") },
  { heads: "none", glyph: "—", label: t("editor-heads-none") },
];

/** The box around several boxes. */
function unionBox(bs: Box[]): Box {
  const x = Math.min(...bs.map((b) => b.x));
  const y = Math.min(...bs.map((b) => b.y));
  const r = Math.max(...bs.map((b) => b.x + b.w));
  const btm = Math.max(...bs.map((b) => b.y + b.h));
  return { x, y, w: r - x, h: btm - y };
}

/** The value all of `xs` share, or undefined when they differ (or there are none). */
function shared<T>(xs: T[]): T | undefined {
  return xs.length && xs.every((x) => x === xs[0]) ? xs[0] : undefined;
}

/**
 * The small dark menu of the selected marks: what any of them has. Colours and sizes for all but
 * Hide, Hide's look (Blur, Erase, Box), the rectangles' fill (No fill, Tint, Solid), ⇄ and the heads for
 * the arrows among them, and delete. A choice applies to every mark
 * that has it (one undo step); it shows as chosen only when they all share it.
 */
function MarkMenu({
  marks,
  place,
  onActions,
}: {
  marks: Mark[];
  place: { left: number; top: number; stageW: number };
  onActions: (as: Action[]) => void;
}) {
  const t = useT();
  // Its own width, measured once laid out, keeps it on screen; 240 until then.
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(240);
  useLayoutEffect(() => {
    const w = ref.current?.offsetWidth;
    if (w && w !== width) setWidth(w);
  });
  const styled = marks.filter((m): m is Exclude<Mark, { kind: "blur" }> => m.kind !== "blur");
  const arrows = marks.filter((m): m is ArrowMark => m.kind === "arrow");
  const color = shared(styled.map((m) => m.color));
  const size = shared(styled.map((m) => sizeOf(m)));
  const arrowHeads = shared(arrows.map((m) => m.heads));
  const hides = marks.filter((m): m is Extract<Mark, { kind: "blur" }> => m.kind === "blur");
  const hideLook = shared(hides.map((m) => m.look ?? "blur"));
  const boxes = marks.filter((m): m is BoxMark => m.kind === "box");
  const boxFill = shared(boxes.map(fillOf));
  const boxColor = shared(boxes.map((m) => m.color)) ?? "white";
  // Sizes as lines for lines, letters for text; S, M and L when both are selected.
  const steps = marks.filter((m): m is StepMark => m.kind === "step");
  const stepStyle = shared(steps.map((m) => m.style));
  // Highlights only: their four colours, and sizes as bands. With other marks, all six colours;
  // black and white then recolour only the others (a highlight is never black or white).
  const allHighlights = styled.length > 0 && styled.every(isHighlight);
  const swatches = allHighlights ? SWATCHES.filter((c) => MARKER_COLORS.includes(c)) : SWATCHES;
  const look: SizeLook = allHighlights
    ? "band"
    : styled.every((m) => m.kind === "text")
      ? "letter"
      : styled.some((m) => m.kind === "text" || m.kind === "step")
        ? "label"
        : "line";
  const item = (label: string, glyph: ReactNode, as: Action[]) => (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={() => onActions(as)}
      className="flex h-[26px] min-w-[26px] items-center justify-center rounded-md px-1.5 text-[13px] hover:bg-hud-hover"
    >
      {glyph}
    </button>
  );
  return (
    <div
      role="toolbar"
      data-editor-ui
      aria-label={marks.length > 1 ? t("editor-marks", { count: marks.length }) : t("editor-mark")}
      className="absolute flex -translate-x-1/2 items-center gap-0.5 whitespace-nowrap rounded-[10px] bg-hud p-1 text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,.25)]"
      ref={ref}
      style={{ left: menuLeft(place.left, width, place.stageW), top: place.top, cursor: "default" }}
      onMouseDown={(e) => {
        e.stopPropagation();
        // Keeps the focus where it is: typing goes on after picking a colour.
        e.preventDefault();
      }}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      {styled.length > 0 &&
        swatches.map((c) => (
          <button
            key={c}
            type="button"
            aria-label={colorNames(t)[c]}
            aria-pressed={color === c}
            title={colorNames(t)[c]}
            onClick={() =>
              onActions(
                styled
                  .filter((m) => MARKER_COLORS.includes(c) || !isHighlight(m))
                  .map((m): Action => ({ type: "color", id: m.id, color: c })),
              )
            }
            className="flex h-[26px] w-[22px] items-center justify-center"
          >
            <span
              className={`block h-3.5 w-3.5 rounded-full ${color === c ? "outline-2 outline-offset-2 outline-white" : ""}`}
              // A border, not an inset shadow: on a 1× display WebKit rounds an inset shadow's
              // inner edge one way, so the ring came out thicker on two sides.
              style={{
                background: COLORS[c],
                backgroundClip: "padding-box",
                border: `1.5px solid ${c === "white" ? "#9aa0a8" : "#fff"}`,
              }}
            />
          </button>
        ))}
      {styled.length > 0 && (
        <>
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
          {SIZES.map((sz) => (
            <button
              key={sz}
              type="button"
              aria-label={sizeNames(t)[sz]}
              aria-pressed={size === sz}
              title={t("editor-size-hint", { size: sizeNames(t)[sz], keys: `${modPrefix()}${shiftPrefix()}` })}
              onClick={() => onActions(styled.map((m): Action => ({ type: "size", id: m.id, size: sz })))}
              className={`flex h-[26px] w-[24px] items-center justify-center rounded-md ${
                size === sz ? "bg-hud-lit" : "hover:bg-hud-hover"
              }`}
            >
              <SizeIcon size={sz} look={look} />
            </button>
          ))}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
        </>
      )}
      {boxes.length > 0 && (
        <>
          {BOX_FILLS.map((fill) => (
            <button
              key={fill}
              type="button"
              aria-label={fillNames(t)[fill].label}
              aria-pressed={boxFill === fill}
              title={fillNames(t)[fill].title}
              onClick={() => onActions(boxes.map((m): Action => ({ type: "fill", id: m.id, fill })))}
              className={`flex h-[26px] items-center gap-1.5 rounded-md px-2 text-[12px] ${
                boxFill === fill ? "bg-hud-on font-semibold text-hud-on-fg" : "hover:bg-hud-hover"
              }`}
            >
              {fill === "spotlight" ? (
                // A lit square in the mark's colour inside a dimmed one: grey, not black, so it
                // shows on the dark bar as well as on the pressed (light) button.
                <span aria-hidden="true" className="flex h-3 w-3 items-center justify-center rounded-[2px]" style={{ background: "#6b717c" }}>
                  <span
                    className="block h-[6px] w-[6px] rounded-[1px]"
                    style={{ background: "#fff", boxShadow: `0 0 0 1.5px ${COLORS[boxColor]}` }}
                  />
                </span>
              ) : (
                <span
                  aria-hidden="true"
                  className="block h-3 w-3 rounded-[2px]"
                  style={
                    fill === "tint"
                      ? { background: tintOf(boxColor), border: `1.5px solid ${COLORS[boxColor]}` }
                      : fill === "solid"
                        ? { background: COLORS[boxColor], border: `1.5px solid ${COLORS[boxColor]}` }
                        : { border: "1.5px solid currentColor" }
                  }
                />
              )}
              {fillNames(t)[fill].label}
            </button>
          ))}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
        </>
      )}
      {steps.length > 0 && (
        <>
          {STEP_STYLES.map((style) => {
            const name = style === "number" ? t("editor-step-numbers") : t("editor-step-letters");
            return (
              <button
                key={style}
                type="button"
                aria-label={name}
                aria-pressed={stepStyle === style}
                title={name}
                onClick={() => onActions(steps.map((m): Action => ({ type: "style", id: m.id, style })))}
                className={`flex h-[26px] min-w-[26px] items-center justify-center rounded-md px-1.5 text-[13px] font-semibold ${
                  stepStyle === style ? "bg-hud-lit" : "hover:bg-hud-hover"
                }`}
              >
                {style === "number" ? "1" : "A"}
              </button>
            );
          })}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
        </>
      )}
      {hides.length > 0 && (
        <>
          {HIDE_LOOKS.map((look) => (
            <button
              key={look}
              type="button"
              aria-label={hideNames(t)[look].label}
              aria-pressed={hideLook === look}
              title={hideNames(t)[look].title}
              onClick={() => onActions(hides.map((m): Action => ({ type: "look", id: m.id, look })))}
              className={`flex h-[26px] items-center justify-center rounded-md px-2 text-[12px] ${
                hideLook === look ? "bg-hud-on font-semibold text-hud-on-fg" : "hover:bg-hud-hover"
              }`}
            >
              {hideNames(t)[look].label}
            </button>
          ))}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-hud-sep" />
        </>
      )}
      {arrows.length > 0 && (
        <>
          {item(
            t("editor-flip"),
            "⇄",
            arrows.map((m): Action => ({ type: "flip", id: m.id })),
          )}
          {heads(t).map((h) => (
            <button
              key={h.heads}
              type="button"
              aria-label={h.label}
              aria-pressed={arrowHeads === h.heads}
              title={h.label}
              onClick={() => onActions(arrows.map((m): Action => ({ type: "heads", id: m.id, heads: h.heads })))}
              className={`flex h-[26px] min-w-[26px] items-center justify-center rounded-md px-1.5 text-[13px] ${
                arrowHeads === h.heads ? "bg-hud-lit" : "hover:bg-hud-hover"
              }`}
            >
              {h.glyph}
            </button>
          ))}
        </>
      )}
      {item(
        marks.length > 1 ? t("editor-delete-all") : t("editor-delete"),
        <TrashIcon />,
        marks.map((m): Action => ({ type: "delete", id: m.id })),
      )}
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

/** A 16 pt line icon on the 24 grid, in the button's colour. */
function ToolIcon({ d }: { d: ReactNode }) {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {d}
    </svg>
  );
}

const TOOL_ICONS: Record<Tool, ReactNode> = {
  arrow: <path d="M6 18L18 6M9.5 6H18v8.5" />,
  box: <rect x="4" y="5.5" width="16" height="13" rx="2" />,
  text: <path d="M5.5 7V5.5h13V7M12 5.5v13M9 18.5h6" />,
  step: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M10.5 9.5L12.5 8v8" />
    </>
  ),
  pencil: <path d="M4.5 19.5l1-4L16 5l3 3L8.5 18.5zM14 7l3 3" />,
  marker: <path d="M4 20h8M8.5 15.5L16.5 5l3 3-9.5 8.5H8.5z" />,
  blur: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="2" />
      <path d="M4 9.5h16M4 14.5h16M9.5 4v16M14.5 4v16" />
    </>
  ),
};

/** Crop's key, as the tools have theirs. */
const CROP_KEY = "C";

const UNDO_ICON = <path d="M9 14L4.5 9.5 9 5M4.5 9.5H14a5.5 5.5 0 0 1 0 11h-3" />;
const REDO_ICON = <path d="M15 14l4.5-4.5L15 5M19.5 9.5H10a5.5 5.5 0 0 0 0 11h3" />;
/** A trash can, as on the recording pill and the mark menu: Discard deletes the capture. */
const DISCARD_ICON = <path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13" />;

/** The tools, each with its key; Arrow also answers to Figma's L (line) and ⇧L (arrow). */
const tools = (t: TFn): { tool: Tool; label: string; key: string; alias?: string; title?: string }[] => [
  { tool: "arrow", label: t("editor-tool-arrow"), key: "A", alias: "L" },
  { tool: "box", label: t("editor-tool-rectangle"), key: "R" },
  { tool: "text", label: t("editor-tool-text"), key: "T" },
  { tool: "step", label: t("editor-tool-step"), key: "N", title: t("editor-tool-step-hint") },
  { tool: "pencil", label: t("editor-tool-pencil"), key: "P" },
  { tool: "marker", label: t("editor-tool-marker"), key: "M", title: t("editor-tool-marker-hint") },
  { tool: "blur", label: t("editor-tool-hide"), key: "H", title: t("editor-tool-hide-hint") },
];

/**
 * The floating bar: Discard, the tools, Undo and Redo, and Done. Drag it by its background. The
 * tools are icons with their keys; each name shows over it on hover (with the keys only where
 * the button shows none), so the bar stays the same width whichever tool is picked and has room
 * for more.
 */
function EditorBar({
  tool,
  onTool,
  cropping,
  onCrop,
  canUndo,
  canRedo,
  onUndo,
  onRedo,
  armed,
  onDiscard,
  folderName,
  error,
  busy,
  onDone,
}: {
  tool: Tool;
  onTool: (t: Tool) => void;
  cropping: boolean;
  onCrop: () => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  /** A first click on Discard asked: the next discards. */
  armed: boolean;
  onDiscard: () => void;
  folderName: string;
  error: string | null;
  busy: boolean;
  onDone: () => void;
}) {
  const t = useT();
  return (
    <FrostedBar error={error}>
      <button
        type="button"
        aria-label={t("editor-discard")}
        {...barTip(t("editor-discard"), "Esc")}
        onClick={onDiscard}
        className={armed ? `${toolButton(false)} !bg-danger font-semibold !text-white` : toolButton(false)}
      >
        <ToolIcon d={DISCARD_ICON} />
        {armed && <span>{t("editor-discard-ask")}</span>}
      </button>
      <BarDivider />
      <div className={TOOL_GROUP}>
        {tools(t).map((b) => (
          <button
            key={b.tool}
            type="button"
            aria-pressed={!cropping && tool === b.tool}
            aria-label={b.label}
            aria-keyshortcuts={b.alias ? `${b.key} ${b.alias}` : b.key}
            aria-description={b.title}
            {...barTip(b.title ?? b.label)}
            onClick={() => onTool(b.tool)}
            className={toolButton(!cropping && tool === b.tool)}
          >
            <ToolIcon d={TOOL_ICONS[b.tool]} />
            <kbd aria-hidden="true" className={keyCap(!cropping && tool === b.tool)}>
              {b.key}
            </kbd>
          </button>
        ))}
        {/* Crop is a mode over the tools, not one of them: they come back as they were. */}
        <button
          type="button"
          aria-pressed={cropping}
          aria-label={t("editor-tool-crop")}
          aria-keyshortcuts="C"
          aria-description={t("editor-tool-crop-hint")}
          {...barTip(t("editor-tool-crop-hint"))}
          onClick={onCrop}
          className={toolButton(cropping)}
        >
          <ToolIcon d={CROP_ICON} />
          <kbd aria-hidden="true" className={keyCap(cropping)}>
            {CROP_KEY}
          </kbd>
        </button>
      </div>
      <BarDivider />
      <button type="button" aria-label={t("editor-undo")} {...barTip(t("editor-undo"), `${modPrefix()}Z`)} disabled={!canUndo} onClick={onUndo} className={toolButton(false)}>
        <ToolIcon d={UNDO_ICON} />
      </button>
      <button type="button" aria-label={t("editor-redo")} {...barTip(t("editor-redo"), `${shiftPrefix()}${modPrefix()}Z`)} disabled={!canRedo} onClick={onRedo} className={toolButton(false)}>
        <ToolIcon d={REDO_ICON} />
      </button>
      <DoneButton busy={busy} onDone={onDone} folder={folderName} />
    </FrostedBar>
  );
}
