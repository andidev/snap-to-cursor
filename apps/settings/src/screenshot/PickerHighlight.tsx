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
const SHADE = "rgba(8,9,12,0.6)";
const GLOW = "0 0 28px 6px rgba(255,255,255,0.45), 0 0 2px 1px rgba(255,255,255,0.7)";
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

function Glow({ spot, dragging, radius }: { spot: Rect | null; dragging: boolean; radius: number }) {
  if (!spot) return null;
  const move = dragging ? "none" : glide(["left", "top", "width", "height", "border-radius"]);
  const len = Math.min(CORNER, spot.w / 3 + CORNER_GAP, spot.h / 3 + CORNER_GAP);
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
      <div
        data-testid={dragging ? "area" : "hover"}
        data-style="glow"
        className="pointer-events-none absolute"
        style={{ ...box(spot), borderRadius: radius, boxShadow: `${GLOW}, 0 0 0 100000px ${SHADE}`, transition: move }}
      />
      <div
        data-testid="viewfinder"
        className="pointer-events-none absolute"
        style={{
          left: spot.x - CORNER_GAP,
          top: spot.y - CORNER_GAP,
          width: spot.w + 2 * CORNER_GAP,
          height: spot.h + 2 * CORNER_GAP,
          filter: "drop-shadow(0 0 3px rgba(0,0,0,0.5))",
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
