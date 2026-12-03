import type { CSSProperties } from "react";
import type { Rect } from "./Picker";

/**
 * How the picker shows what would be taken. Both keep it in its own colours:
 * - `glow`: the rest is shaded dark, with a soft white light and viewfinder corners around it.
 * - `frosted`: the rest is blurred and darkened; costs more, so it is a choice.
 */
export type PickerStyle = "glow" | "frosted";
export const PICKER_STYLES: PickerStyle[] = ["glow", "frosted"];
export const STYLE_NAMES: Record<PickerStyle, string> = { glow: "Glow", frosted: "Frosted" };

/** The dark laid over everything outside what would be taken (glow style). */
const SHADE = "rgba(8,9,12,0.8)";
/**
 * When the whole display would be taken: a thin translucent band along its edges that fades out
 * within about 50 points, so full screen reads as selected without covering anything.
 */
// A see-through white line at the very edge shows on dark wallpapers; the dark band fading inward
// shows on light ones.
const FULL_SCREEN_EDGE = "inset 0 0 0 3px rgba(255,255,255,0.35), inset 0 0 40px 10px rgba(8,9,12,0.7)";
/** How the highlight moves between windows: short enough never to lag behind the mouse. */
const GLIDE_MS = 120;
const glide = (props: string[]) => props.map((p) => `${p} ${GLIDE_MS}ms ease-out`).join(", ");
/**
 * macOS doesn't tell apps a window's corner radius; this is close to a normal window's. A window
 * that fills the display is full screen, which is square.
 */
const WINDOW_RADIUS = 12;
/** Viewfinder corners, like the ones on the app icon: length, thickness, gap from the edge. */
const CORNER = 34;
const CORNER_WIDTH = 4;
const CORNER_GAP = 8;
/** At full screen the corners sit this far inside the display's edges, so they stay visible. */
const EDGE_MARGIN = 6;
const BLUR_PX = 16;

export function windowRadius(r: Rect) {
  return r.w >= window.innerWidth && r.h >= window.innerHeight ? 0 : WINDOW_RADIUS;
}

const box = (r: Rect): CSSProperties => ({ left: r.x, top: r.y, width: r.w, height: r.h });

interface Props {
  style: PickerStyle;
  image: string | null;
  /** The window under the mouse or the dragged area; null over the desktop (the whole display). */
  spot: Rect | null;
  /** True while dragging: the highlight follows the mouse at once, with square corners. */
  dragging: boolean;
}

export function PickerHighlight({ style, image, spot, dragging }: Props) {
  const radius = spot && !dragging ? windowRadius(spot) : 0;
  // Before the frozen image arrives there is nothing to blur: frosted shades like glow until then.
  if (style === "frosted" && image) return <Frosted image={image} spot={spot} dragging={dragging} radius={radius} />;
  return <Glow spot={spot} dragging={dragging} radius={radius} />;
}

/**
 * Where the viewfinder corners go around `r`: just outside it, where the display's edge crops
 * them if the window reaches it. Only the whole display (or a full-screen window) has its corners
 * moved inside, since there would be nothing left of them.
 */
export function viewfinderBox(r: Rect): Rect {
  const W = window.innerWidth;
  const H = window.innerHeight;
  if (r.w < W || r.h < H) {
    return { x: r.x - CORNER_GAP, y: r.y - CORNER_GAP, w: r.w + 2 * CORNER_GAP, h: r.h + 2 * CORNER_GAP };
  }
  const left = Math.max(EDGE_MARGIN, r.x - CORNER_GAP);
  const top = Math.max(EDGE_MARGIN, r.y - CORNER_GAP);
  const right = Math.min(W - EDGE_MARGIN, r.x + r.w + CORNER_GAP);
  const bottom = Math.min(H - EDGE_MARGIN, r.y + r.h + CORNER_GAP);
  return { x: left, y: top, w: Math.max(0, right - left), h: Math.max(0, bottom - top) };
}

function Glow({ spot, dragging, radius }: { spot: Rect | null; dragging: boolean; radius: number }) {
  // Over the desktop the whole display would be taken: nothing is shaded, the corners sit at the
  // display's edges, and a faint band runs along them.
  const fullScreen = !spot || (spot.w >= window.innerWidth && spot.h >= window.innerHeight);
  const frame = viewfinderBox(spot ?? { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight });
  const move = dragging ? "none" : glide(["left", "top", "width", "height", "border-radius"]);
  const len = Math.min(CORNER, frame.w / 3, frame.h / 3);
  const corner = (pos: CSSProperties, sides: string, round: string): CSSProperties => ({
    position: "absolute",
    width: len,
    height: len,
    borderStyle: "solid",
    borderColor: "#fff",
    borderWidth: sides,
    [round]: radius + CORNER_GAP,
    ...pos,
  });
  const w = `${CORNER_WIDTH}px`;
  return (
    <>
      {spot && (
        <div
          data-testid={dragging ? "area" : "hover"}
          data-style="glow"
          className="pointer-events-none absolute"
          style={{ ...box(spot), borderRadius: radius, boxShadow: `0 0 0 100000px ${SHADE}`, transition: move }}
        />
      )}
      <div
        data-testid="full-screen-edge"
        className="pointer-events-none absolute inset-0"
        style={{ boxShadow: FULL_SCREEN_EDGE, opacity: fullScreen && !dragging ? 1 : 0, transition: `opacity ${GLIDE_MS}ms ease-out` }}
      />
      <div
        data-testid="viewfinder"
        className="pointer-events-none absolute"
        style={{
          ...box(frame),
          transition: dragging ? "none" : glide(["left", "top", "width", "height"]),
        }}
      >
        <div style={corner({ left: 0, top: 0 }, `${w} 0 0 ${w}`, "borderTopLeftRadius")} />
        <div style={corner({ right: 0, top: 0 }, `${w} ${w} 0 0`, "borderTopRightRadius")} />
        <div style={corner({ left: 0, bottom: 0 }, `0 0 ${w} ${w}`, "borderBottomLeftRadius")} />
        <div style={corner({ right: 0, bottom: 0 }, `0 ${w} ${w} 0`, "borderBottomRightRadius")} />
      </div>
    </>
  );
}

function Frosted({ image, spot, dragging, radius }: { image: string; spot: Rect | null; dragging: boolean; radius: number }) {
  const W = window.innerWidth;
  const H = window.innerHeight;
  const clip = spot
    ? `inset(${spot.y}px ${W - spot.x - spot.w}px ${H - spot.y - spot.h}px ${spot.x}px round ${radius}px)`
    : "inset(0px 0px 0px 0px round 0px)";
  return (
    <>
      {/* The blurred copy, slightly enlarged so the blur doesn't darken the screen's edges. */}
      <img
        data-testid="frosted"
        src={image}
        alt=""
        draggable={false}
        className="pointer-events-none absolute inset-0 h-full w-full"
        style={{
          filter: `blur(${BLUR_PX}px) brightness(0.72)`,
          transform: "scale(1.04)",
          opacity: spot ? 1 : 0,
          transition: "opacity 150ms ease-out",
        }}
      />
      {/* The sharp image, cut to what would be taken. */}
      <img
        src={image}
        alt=""
        draggable={false}
        className="pointer-events-none absolute inset-0 h-full w-full"
        style={{ clipPath: clip, transition: dragging ? "none" : glide(["clip-path"]) }}
      />
      {spot && (
        <div
          data-testid={dragging ? "area" : "hover"}
          data-style="frosted"
          className="pointer-events-none absolute"
          style={{
            ...box(spot),
            borderRadius: radius,
            boxShadow: "0 0 0 1.5px rgba(255,255,255,0.9), 0 20px 60px rgba(0,0,0,0.45)",
            transition: dragging ? "none" : glide(["left", "top", "width", "height", "border-radius"]),
          }}
        />
      )}
    </>
  );
}
