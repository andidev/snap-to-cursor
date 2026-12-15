import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { useClickKeepsFocus } from "../clickFocus";
import { pickerMargin, pickerSize, setPickerMargin, toDisplay, type Margin } from "./edge";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PickerHighlight } from "./PickerHighlight";
import { HudToggle, soundRows, I, Icon, KEYBOARD, MIN_RECORD_PT, micIcon, nextStart, useRecordingState, type Source, type StatePayload } from "../recording/state";
import { shortcutSymbols } from "./shortcut";
import { skipHeld, skipKey } from "./platform";
import { rich, type TFn } from "@snaptocursor/i18n";
import { useT } from "../i18n";

/** A rect in overlay-local points (this display's top-left is 0, 0). */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface PickerShow {
  display: number;
  /** Increases with every ⌘⇧1; events of an older or closed session are ignored. */
  session: number;
  frame: Rect;
  /** `frozen://<display>?s=<session>`, or null while the grab is still running. */
  image: string | null;
  /** How far the overlay reaches past the display; sent when it shows, not with the image. */
  margin?: Margin;
  /** `video` when the record shortcut opened it; Photo otherwise. */
  mode?: "photo" | "video";
  /** False below macOS 15 (and where recording isn't available): no Video segment. */
  video?: boolean;
  /** Whether the mouse is on this display as the overlays show (then its toolbar shows at
   *  once); sent when the overlay shows, not with the image. */
  mouse?: boolean;
  /** Points at the display's bottom the Dock takes; sent when the overlay shows. */
  dock?: number;
  /** The two global shortcuts as Settings has them now (accelerators); sent when the overlay
   *  shows, so a changed shortcut shows in the next picker. */
  shortcuts?: Shortcuts;
}

interface Shortcuts {
  photo: string;
  video: string;
}

type Mode = "photo" | "video";

/** Rust: the open picker's mode changed (P or V on any overlay, or the other mode's shortcut). */
interface PickerModeEvent {
  session: number;
  mode: Mode;
}

/** The window under the mouse as `picker_hover` reports it: its visible rect, and which window it is
 *  (`frame` is the whole window in global points). */
type Hover = Rect & { window?: { id: number; title: string; frame: Rect } };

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
  const [hover, setHover] = useState<Hover | null>(null);
  const [mode, setMode] = useState<Mode>("photo");
  const [video, setVideo] = useState(false);
  /** The mouse is on this display (it showed there, or moved here): the toolbar shows here. */
  const [here, setHere] = useState(false);
  /** The mouse is over the toolbar: a click there only acts on it, so nothing is highlighted. */
  const [onBar, setOnBar] = useState(false);
  const onBarRef = useRef(false);
  /** The Dock's height at this display's bottom: the toolbar sits above it. */
  const [dock, setDock] = useState(0);
  /** Each mode's global shortcut, shown in its segment. */
  const [shortcuts, setShortcuts] = useState<Shortcuts | null>(null);
  const [drag, setDrag] = useState<{ start: Pt; end: Pt } | null>(null);
  /** Where the hint goes: the mouse, once it has moved over this overlay. */
  const [at, setAt] = useState<Pt | null>(null);
  /** Space held while dragging: the whole area follows the mouse. */
  const [moving, setMoving] = useState(false);
  /** The skip key down (`skipKey`: ⌘ on the Mac, Alt elsewhere): letting go of the pick skips
   *  the editor. Read at the release, this only drives the hint. */
  const [alt, setAlt] = useState(false);
  const altRef = useRef(false);
  /** Keys reach only the overlay with the keyboard; mouse moves tell the one under the mouse. */
  const syncAlt = useCallback((on: boolean) => {
    if (on === altRef.current) return;
    altRef.current = on;
    setAlt(on);
  }, []);
  /** ⇧ down: a click on a window records the window alone. Read at the release, this only
   *  drives the hint; kept in step where ⌥ is. */
  const [shift, setShift] = useState(false);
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
  /** What the key handlers and `finish` need to know without being rebuilt. */
  const pick = useRef({ mode: "photo" as Mode, video: false, frame: { x: 0, y: 0, w: 0, h: 0 } as Rect });
  const hoverRaw = useRef<Hover | null>(null);
  /** A mode for a session whose show hasn't arrived yet (Rust's events can cross). */
  const early = useRef<PickerModeEvent | null>(null);
  /** Video mode's Mic, Show clicks and start, as Rust last sent them. */
  const rec = useRecordingState();
  const recRef = useRef(rec);
  recRef.current = rec;

  /** Shows `next` if this picker can: Video only where it is offered. */
  const applyMode = useCallback((next: Mode) => {
    if (done.current || (next === "video" && !pick.current.video)) return false;
    pick.current.mode = next;
    setMode(next);
    return true;
  }, []);

  /** P, V or a click on the segment: shown here at once, and sent to Rust for the others. */
  const chooseMode = useCallback(
    (next: Mode) => {
      if (!applyMode(next)) return;
      invoke("picker_set_mode", { session: session.current, mode: next }).catch(() => {});
    },
    [applyMode],
  );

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
    let live = true;
    const onShow = (p: PickerShow) => {
      if (p.display !== display || p.session <= closed.current || p.session < session.current) return;
      if (p.margin) {
        setPickerMargin(p.margin);
        setMargin(pickerMargin());
      }
      if (p.session > session.current) {
        // A new session: start clean, with or without its image yet.
        session.current = p.session;
        done.current = false;
        const video = p.video === true;
        const wanted = early.current?.session === p.session ? early.current.mode : p.mode;
        early.current = null;
        const mode = video && wanted === "video" ? "video" : "photo";
        pick.current = { mode, video, frame: p.frame };
        setVideo(video);
        setMode(mode);
        setHere(p.mouse === true);
        setDock(p.dock ?? 0);
        setShortcuts(p.shortcuts ?? null);
        onBarRef.current = false;
        setOnBar(false);
        hoverRaw.current = null;
        down.current = null;
        setMoving(false);
        setDrag(null);
        setHover(null);
        setAt(null);
        setImage(p.image);
      } else {
        // The same session's null (from showing the overlay) can arrive after its image: keep it.
        if (p.image !== null) setImage(p.image);
        if (p.mouse !== undefined) setHere(p.mouse);
        if (p.dock !== undefined) setDock(p.dock);
        if (p.shortcuts !== undefined) setShortcuts(p.shortcuts);
      }
    };
    const unlisteners: Promise<() => void>[] = [
      listen<PickerShow>("picker:show", (e) => onShow(e.payload)),
      listen<PickerModeEvent>("picker:mode", (e) => {
        const { session: s, mode: m } = e.payload;
        if (s <= closed.current) return;
        if (s > session.current) early.current = e.payload;
        else if (s === session.current) applyMode(m);
      }),
      listen<PickerHide>("picker:hide", (e) => {
        if (e.payload.display !== display) return;
        closed.current = Math.max(closed.current, e.payload.session);
        if (e.payload.session >= session.current) close();
      }),
    ];
    // An overlay built for a display connected since launch shows before this page has
    // loaded, and its show went out unheard: once listening, ask what it should show.
    void Promise.all(unlisteners)
      .then(() => invoke<PickerShow | null>("picker_current", { display }))
      .then((p) => {
        if (live && p) onShow(p);
      })
      .catch(() => {});
    return () => {
      live = false;
      for (const u of unlisteners) void u.then((f) => f());
    };
  }, [display, close, applyMode]);

  const finish = useCallback(
    (gesture: Gesture, skipEditor: boolean, windowOnly = false) => {
      if (done.current) return;
      const hovered = hoverRaw.current;
      close();
      // A failure is already logged by the app, and the overlay is closed either way.
      if (pick.current.mode === "video" && pick.current.video) {
        const { source, frame } = toSource(gesture, display, pick.current.frame, hovered, windowOnly);
        invoke("recording_ready", { source, frame, skipEditor }).catch(() => {});
      } else invoke("picker_finish", { display, gesture: { ...gesture, skipEditor } }).catch(() => {});
    },
    [display, close],
  );

  /** Enter, F or the toolbar's F: the whole display. Without a mouse move yet, the overlay
   *  holding the keyboard is the one under the mouse. */
  const wholeDisplay = useCallback((skipEditor = altRef.current) => {
    const p = mouse.current ?? { x: pickerSize().w / 2, y: pickerSize().h / 2 };
    finish({ kind: "enter", x: p.x, y: p.y }, skipEditor);
  }, [finish]);

  /**
   * Enter or F from the keyboard. The overlay holding the keyboard need not be the one under the
   * mouse (on a second display, F took the main one). Rust is always asked, so no mouse event
   * the page might miss decides it: it hands the key to the overlay under the mouse, and this
   * one acts only when Rust says it's this one (or can't tell).
   */
  const wholeDisplayKey = useCallback(
    (key: "Enter" | "f", skipEditor: boolean) => {
      if (done.current) return;
      invoke<boolean>("picker_key_elsewhere", { display, key, alt: skipEditor })
        .then((sent) => {
          if (!sent) wholeDisplay(skipEditor);
        })
        .catch(() => wholeDisplay(skipEditor));
    },
    [display, wholeDisplay],
  );

  /** Esc or the toolbar's Esc: nothing is taken. */
  const cancel = useCallback(() => {
    if (done.current) return;
    close();
    invoke("picker_cancel").catch(() => {});
  }, [close]);

  useClickKeepsFocus();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      syncAlt(skipHeld(e));
      setShift(e.shiftKey);
      keepModifier(e);
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
      if (e.key === "Escape") {
        cancel();
      } else if (e.key === "Enter" || (plain && e.key.toLowerCase() === "f" && !down.current)) {
        wholeDisplayKey(e.key === "Enter" ? "Enter" : "f", skipHeld(e));
      } else if (plain && (e.key.toLowerCase() === "p" || e.key.toLowerCase() === "v")) {
        // Either key flips the mode: the segment shows the global shortcuts, these are the
        // quick way to switch. A held key flips once.
        if (e.repeat) return;
        chooseMode(pick.current.mode === "video" ? "photo" : "video");
      } else if (e.code === "Space" || e.key === " ") {
        e.preventDefault();
        if (down.current) setMoving(true);
      } else if (plain && !e.repeat && pick.current.mode === "video") {
        // Video mode's toggles: M the mic, A computer audio, C Show clicks, T when the recording starts.
        const key = e.key.toLowerCase();
        if (key === "m") toggleMic();
        else if (key === "a") toggleComputerAudio();
        else if (key === "c" && recRef.current?.clicks !== false) toggleClicks();
        else if (key === "t") cycleStart(recRef.current);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      syncAlt(skipHeld(e));
      setShift(e.shiftKey);
      keepModifier(e);
      if (e.code === "Space" || e.key === " ") setMoving(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKeyUp);
    const onBlur = () => {
      syncAlt(false);
      setShift(false);
    };
    window.addEventListener("blur", onBlur);
    // Linux: the window takes Enter and F from the page (WebKitGTK may drop them) and sends them.
    // Also an Enter or F that another overlay had the keyboard for (`picker_key_elsewhere`).
    // The skip key comes with it (`alt`): this overlay never saw the key press.
    const unlisten = listen<{ key: string; alt: boolean }>("picker:key", (e) => {
      const { key, alt } = e.payload;
      if (key === "Enter" || (key === "f" && !down.current)) wholeDisplay(alt === true);
    });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
      void unlisten.then((f) => f());
    };
  }, [wholeDisplay, wholeDisplayKey, cancel, chooseMode, syncAlt]);

  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  /** At most one hover query per animation frame, and one in flight. */
  const queueHover = () => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const p = mouse.current;
      if (!p || down.current || done.current || hoverBusy.current || onBarRef.current) return;
      hoverBusy.current = true;
      invoke<Hover | null>("picker_hover", { display, x: p.x, y: p.y })
        .then((r) => {
          if (!down.current && !onBarRef.current) {
            hoverRaw.current = r ?? null;
            setHover(r ?? null);
          }
        })
        .catch(() => {
          hoverRaw.current = null;
          setHover(null);
        })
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
    setHere(true);
    syncAlt(skipHeld(e));
    setShift(e.shiftKey);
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
    if (isDrag(start, end)) finish({ kind: "drag", x: start.x, y: start.y, x2: end.x, y2: end.y }, skipHeld(e), e.shiftKey);
    else finish({ kind: "click", x: end.x, y: end.y }, skipHeld(e), e.shiftKey);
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
  useFrameLog(image !== null);

  return (
    <div
      data-testid="picker"
      className="fixed inset-0 select-none overflow-hidden"
      style={{ cursor: "crosshair" }}
      onMouseDown={onMouseDown}
      onMouseLeave={() => {
        setHover(null);
        setAt(null);
        setHere(false);
        onBarRef.current = false;
        setOnBar(false);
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
      <PickerHighlight spot={spot} dragging={area !== null} />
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
          {image && at && !moving && <Loupe image={image} at={at} size={pickerSize()} />}
        </>
      )}
      {!area && at && !onBar && !done.current && <Hint at={at} window={hover !== null} video={mode === "video"} alt={alt} shift={shift} />}
      {!area && here && !done.current && session.current > closed.current && (
        <Toolbar
          mode={mode}
          video={video}
          dock={dock}
          shortcuts={shortcuts}
          onMode={chooseMode}
          rec={rec}
          onWhole={(skipEditor) => wholeDisplay(skipEditor)}
          onCancel={cancel}
          onOver={(over) => {
            onBarRef.current = over;
            setOnBar(over);
            if (over) {
              hoverRaw.current = null;
              setHover(null);
            }
          }}
        />
      )}
      </div>
    </div>
  );
}

const sizeStyle = (z: { w: number; h: number }) => ({ width: z.w, height: z.h });

/** Room the size label needs at the screen's edge. */
const LABEL_ROOM = { w: 250, h: 24 };

/** Room the hint needs beside the mouse before it flips to the other side. */
const HINT_ROOM = { w: 340, h: 56 };

/** The picker's gesture as what Rust's recording takes (global points). A click on a window
 *  records the area it covers, so whatever shows there is in the video (a screenshot taken
 *  meanwhile, its editor); with `windowOnly` (⇧ held) it records that window alone. */
function toSource(
  g: Gesture,
  display: number,
  frame: Rect,
  hovered: Hover | null,
  windowOnly = false,
): { source: Source; frame?: Rect } {
  if (g.kind === "drag") {
    const r = dragRect({ x: g.x, y: g.y }, { x: g.x2, y: g.y2 });
    // Too small to record: a slip of the hand while clicking, so it is the click.
    if (r.w < MIN_RECORD_PT || r.h < MIN_RECORD_PT)
      return toSource({ kind: "click", x: g.x, y: g.y }, display, frame, hovered, windowOnly);
    return { source: { area: { display, rect: { ...r, x: r.x + frame.x, y: r.y + frame.y } } } };
  }
  if (g.kind === "click" && hovered) {
    if (hovered.window && windowOnly) {
      const { id, title, frame: wf } = hovered.window;
      return { source: { window: { id, title } }, frame: wf };
    }
    // The highlighted rect, as an area: it stays put if the window moves.
    const global = { x: hovered.x + frame.x, y: hovered.y + frame.y, w: hovered.w, h: hovered.h };
    return { source: { area: { display, rect: global } } };
  }
  return { source: { display: { id: display } } };
}

/** The hint's emphasised words. */
const HINT_BOLD = { b: (c: ReactNode) => <b className="font-semibold text-white">{c}</b> };

/** What a click and a drag take, next to the mouse. */
function Hint({
  at,
  window: overWindow,
  video,
  alt,
  shift,
}: {
  at: Pt;
  window: boolean;
  video: boolean;
  alt: boolean;
  shift: boolean;
}) {
  const t = useT();
  const flipX = at.x + 16 + HINT_ROOM.w > pickerSize().w;
  const flipY = at.y + 20 + HINT_ROOM.h > pickerSize().h;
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
      {rich(t("picker-hint", { target: overWindow ? "window" : "screen", then: video ? "records" : "nothing" }), HINT_BOLD)}
      {video && overWindow && (
        <div>
          {shift
            ? t("picker-window-only-held")
            : rich(t("picker-window-only-hint", { key: shortcutSymbols("Shift") }), HINT_BOLD)}
        </div>
      )}
      <div>
        {alt
          ? t("picker-skip-held", { then: video ? "records" : "nothing" })
          : rich(t("picker-skip-hint", { key: shortcutSymbols(skipKey()) }), HINT_BOLD)}
      </div>
    </div>
  );
}

/** ⌥ and ⇧ alone are the picker's: on Windows a lone Alt went on to the window, which went into
 *  menu mode, and the page got no keys or moves until a click (the hint stayed as it was). */
function keepModifier(e: KeyboardEvent) {
  if (e.key === "Alt" || e.key === "Shift") e.preventDefault();
}

/** Video mode's toggles. Each window's picker can call them: Rust keeps the one setting, and
 *  every picker gets the new state from `recording://state`. */
function toggleMic() {
  // The first turn-on asks for the microphone; the prompt shows over the picker.
  invoke("recording_toggle_mic").catch(() => {});
}
function toggleComputerAudio() {
  invoke("recording_toggle_computer_audio").catch(() => {});
}
function toggleClicks() {
  invoke("recording_toggle_clicks").catch(() => {});
}
/** Now → the countdown → on a key → now. */
function cycleStart(s: StatePayload | null) {
  if (s) invoke("set_recording_start", { start: nextStart(s.start) }).catch(() => {});
}

/** The start button's label and tooltip, by the start and the countdown's length. */
function startLabel(start: StatePayload["start"], n: number, t: TFn): string {
  if (start === "now") return t("picker-start-now");
  if (start === "countdown") return t("picker-start-countdown", { seconds: String(n) });
  return t("picker-start-key");
}
function startTitle(start: StatePayload["start"], n: number, t: TFn): string {
  if (start === "now") return t("picker-start-now-hint");
  if (start === "countdown") return t("picker-start-countdown-hint", { seconds: String(n) });
  return t("picker-start-key-hint");
}

/** The magnifier's size (points) and zoom: enough to put an edge on the exact pixel. */
const LOUPE_PT = 112;
const LOUPE_ZOOM = 6;
/** How far the magnifier sits from the mouse, so the drag's corner stays in view. */
const LOUPE_OFFSET = 24;

/**
 * While an area is dragged: the frozen image around the mouse, enlarged, with a crosshair on the
 * point under it and its position, so an edge can be put on the exact pixel. Kept on screen: near
 * the right or bottom edge it flips to the other side of the mouse.
 */
function Loupe({ image, at, size }: { image: string; at: { x: number; y: number }; size: { w: number; h: number } }) {
  // Below the size label, which sits just past the drag's corner (its 24 pt and a gap).
  const below = LOUPE_OFFSET + LABEL_ROOM.h + 6;
  const room = LOUPE_PT + below + 22;
  const left = at.x + LOUPE_OFFSET + LOUPE_PT > size.w ? at.x - LOUPE_OFFSET - LOUPE_PT : at.x + LOUPE_OFFSET;
  const top = at.y + room > size.h ? at.y - LOUPE_OFFSET - LOUPE_PT - 22 : at.y + below;
  const half = LOUPE_PT / 2;
  return (
    <div data-testid="loupe" className="pointer-events-none absolute flex flex-col items-center gap-1" style={{ left, top }}>
      <div
        className="relative overflow-hidden rounded-full shadow-[0_0_0_2px_rgba(255,255,255,0.92),0_0_0_3px_rgba(0,0,0,0.35),0_6px_18px_rgba(0,0,0,0.35)]"
        style={{
          width: LOUPE_PT,
          height: LOUPE_PT,
          backgroundImage: `url(${image})`,
          backgroundRepeat: "no-repeat",
          backgroundSize: `${size.w * LOUPE_ZOOM}px ${size.h * LOUPE_ZOOM}px`,
          backgroundPosition: `${half - at.x * LOUPE_ZOOM}px ${half - at.y * LOUPE_ZOOM}px`,
          imageRendering: "pixelated",
        }}
      >
        <span className="absolute top-0 bottom-0 w-px bg-cursor/80" style={{ left: half }} />
        <span className="absolute right-0 left-0 h-px bg-cursor/80" style={{ top: half }} />
      </div>
      <span className="rounded bg-black/75 px-1.5 py-0.5 font-mono text-[11px] text-white">
        {`${Math.round(at.x)}, ${Math.round(at.y)}`}
      </span>
    </div>
  );
}

/** How far the toolbar sits above the display's bottom edge, or above the Dock. */
const TOOLBAR_BOTTOM = 28;
/** Where recording is offered, the room under the toolbar for Video mode's options row (its
 *  34 pt and an 8 pt gap, so the two read as two bars), kept in both modes so the toolbar stays
 *  put when the mode changes. */
const OPTIONS_ROOM = 42;

/** A key, as on the keyboard. */
function Cap({ k, on }: { k: string; on?: boolean }) {
  return (
    <kbd
      className={`inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-[4px] px-1 font-sans text-[10px] font-semibold leading-none ${
        on ? "bg-hud-on-key text-hud-on-key-fg" : "bg-hud-key text-hud-key-fg"
      }`}
    >
      {k}
    </kbd>
  );
}

/**
 * Always there while picking, like the ⌘⇧5 toolbar: bottom centre of the display under the mouse,
 * above the Dock. Photo | Video (where recording is offered) with their global shortcuts, Full
 * screen and cancel with their keys, each a button. In Video mode a row under it has Mic, Show
 * clicks and when the recording starts (now, after the countdown, or on a key), with their keys:
 * the toolbar itself is the same in both modes, so nothing in it moves when the mode changes.
 */
function Toolbar({
  mode,
  video,
  dock,
  shortcuts,
  rec,
  onMode,
  onWhole,
  onCancel,
  onOver,
}: {
  mode: Mode;
  video: boolean;
  dock: number;
  shortcuts: Shortcuts | null;
  rec: StatePayload | null;
  onMode: (m: Mode) => void;
  /** With the skip key held at the click: skip the editor. */
  onWhole: (skipEditor: boolean) => void;
  onCancel: () => void;
  onOver: (over: boolean) => void;
}) {
  const t = useT();
  const action = (key: string, label: string, title: string, onClick: (e: ReactMouseEvent) => void) => (
    <button
      type="button"
      tabIndex={-1}
      title={title}
      onClick={onClick}
      className="flex h-[26px] cursor-pointer items-center gap-[5px] rounded-md px-[7px] text-hud-dim hover:bg-hud-hover hover:text-hud-fg"
    >
      <Cap k={key} />
      {label}
    </button>
  );
  const recToggles = (s: StatePayload) => {
    const micDenied = s.mic_wanted && s.mic_permission === "denied";
    // On and allowed, but the mic isn't connected: the take starts without it.
    const micMissing = s.mic_wanted && !micDenied && !!s.mic_missing;
    const tip = (text: string, key: string) => t("picker-with-key", { text, key });
    return (
      <>
        <HudToggle
          on={s.mic_wanted}
          tone={micDenied || micMissing ? "warn" : undefined}
          // On and allowed: the live input level fills the icon.
          icon={micIcon(s.mic_wanted, micDenied || micMissing, s.mic)}
          label={t("picker-mic")}
          title={tip(micDenied ? t("picker-mic-denied") : micMissing ? t("picker-mic-missing") : s.mic_wanted ? t("picker-mic-on") : t("picker-mic-off"), "M")}
          onClick={toggleMic}
          after={<Cap k="M" />}
        />
        <HudToggle
          on={s.computer_audio}
          icon={s.computer_audio ? I.speaker : I.speakerOff}
          label={t("picker-computer-audio")}
          title={tip(
            s.computer_audio ? t("picker-computer-audio-on") : t("picker-computer-audio-off"),
            "A",
          )}
          onClick={toggleComputerAudio}
          after={<Cap k="A" />}
        />
        {s.clicks !== false && (
          <HudToggle
            on={s.show_clicks}
            icon={I.clicks}
            label={t("picker-show-clicks")}
            title={tip(t("picker-show-clicks-hint"), "C")}
            onClick={toggleClicks}
            after={<Cap k="C" />}
          />
        )}
        <span className="mx-1 h-4 w-px bg-hud-sep" />
        {/* Three choices in turn, not on or off: never lit, its label says which. */}
        <button
          type="button"
          tabIndex={-1}
          aria-label={t("picker-start-label", { start: startLabel(s.start, s.countdown_s, t) })}
          title={t("picker-with-key", { text: startTitle(s.start, s.countdown_s, t), key: "T" })}
          onClick={() => cycleStart(s)}
          className="flex h-[26px] cursor-pointer items-center gap-[5px] rounded-md px-[7px] text-hud-fg hover:bg-hud-hover"
        >
          {s.start === "key" ? <Icon d={KEYBOARD} /> : s.start === "countdown" ? I.timer : I.play}
          {t("picker-start-label", { start: startLabel(s.start, s.countdown_s, t) })}
          <Cap k="T" />
        </button>
      </>
    );
  };
  const seg = (name: Mode, label: string, accelerator: string | undefined, icon: React.ReactNode) => {
    const keys = accelerator ? shortcutSymbols(accelerator) : null;
    return (
      <button
        type="button"
        tabIndex={-1}
        aria-pressed={mode === name}
        // Without the key symbols, which a screen reader would read out.
        aria-label={label}
        title={keys ? t("picker-mode-hint-keys", { mode: label, keys }) : t("picker-mode-hint", { mode: label })}
        onClick={() => onMode(name)}
        className={`flex h-[26px] cursor-pointer items-center gap-[5px] rounded-md px-[7px] ${
          mode === name ? "bg-hud-on font-semibold text-hud-on-fg" : "text-hud-fg hover:bg-hud-hover"
        }`}
      >
        {icon}
        {label}
        {keys && <Cap k={keys} on={mode === name} />}
      </button>
    );
  };
  const bar = (testId: string, bottom: number, children: React.ReactNode) => (
    <div
      data-testid={testId}
      className="pointer-events-auto absolute flex -translate-x-1/2 items-center gap-0.5 whitespace-nowrap rounded-[10px] bg-hud p-1 text-[12px] text-hud-fg shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,0.25)]"
      style={{ left: "50%", bottom, cursor: "default" }}
      // A press here is on the toolbar, not a pick.
      onMouseDown={(e) => e.stopPropagation()}
      onMouseEnter={() => onOver(true)}
      onMouseLeave={() => onOver(false)}
    >
      {children}
    </div>
  );
  return (
    <>
      {bar(
        "toolbar",
        video ? soundRows(dock).toggles + OPTIONS_ROOM : TOOLBAR_BOTTOM + dock,
        <>
          {video && (
            <>
              <span role="radiogroup" aria-label={t("picker-take")} className="flex items-center gap-0.5">
                {seg("photo", t("picker-photo"), shortcuts?.photo, I.camera)}
                {seg("video", t("picker-video"), shortcuts?.video, I.video)}
              </span>
              <span className="mx-1 h-4 w-px bg-hud-sep" />
            </>
          )}
          {action("F", t("picker-full-screen"), t("picker-full-screen-hint"), (e) => onWhole(skipHeld(e)))}
          {action("Esc", t("picker-cancel"), t("picker-cancel-hint"), onCancel)}
        </>,
      )}
      {video && mode === "video" && rec && bar("toolbar-options", soundRows(dock).toggles, recToggles(rec))}
      {/* A mic that is on but not connected, said up front (a native title draws behind the
          overlay on macOS): in the note row under the options, which has room below it. */}
      {video && mode === "video" && rec?.mic_wanted && rec.mic_permission !== "denied" && rec.mic_missing && (
        <div
          data-testid="mic-missing-note"
          className="pointer-events-none absolute z-10 -translate-x-1/2 whitespace-nowrap rounded-md bg-hud px-2 py-1 text-[11.5px] text-white shadow-[0_0_0_0.5px_var(--color-hud-edge),0_6px_18px_rgba(0,0,0,0.25)]"
          style={{ left: "50%", bottom: soundRows(dock).note }}
        >
          {t("picker-mic-missing")}
        </div>
      )}
    </>
  );
}

/**
 * While the picker shows a frozen image, measures how long each frame takes and, when it closes,
 * prints the result in the terminal (`screenshot: overlay …`), to compare the styles' cost. Dev
 * builds only.
 */
function useFrameLog(open: boolean) {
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
        line: `glow: first frame ${first.toFixed(0)} ms, ${frames.length} frames, avg ${avg.toFixed(1)} ms, worst ${worst.toFixed(0)} ms, ${slow} over 25 ms`,
      }).catch(() => {});
    };
  }, [open]);
}
