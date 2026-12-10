import type { CSSProperties } from "react";
import { pickerSize } from "./edge";
import type { Rect } from "./Picker";

/**
 * How the picker shows what would be taken, in its own colours: the rest shaded dark, with a soft
 * white light and viewfinder corners around it.
 */

/** The dark laid over everything outside what would be taken. */
const SHADE = "rgba(8,9,12,0.8)";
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

export function windowRadius(r: Rect) {
  return r.w >= pickerSize().w && r.h >= pickerSize().h ? 0 : WINDOW_RADIUS;
}

const box = (r: Rect): CSSProperties => ({ left: r.x, top: r.y, width: r.w, height: r.h });

interface Props {
  /** The window under the mouse or the dragged area; null over the desktop (the whole display). */
  spot: Rect | null;
  /** True while dragging: the highlight follows the mouse at once, with square corners. */
  dragging: boolean;
}

export function PickerHighlight({ spot, dragging }: Props) {
  const radius = spot && !dragging ? windowRadius(spot) : 0;
  return <Glow spot={spot} dragging={dragging} radius={radius} />;
}

/**
 * Where the viewfinder corners go around `r`: just outside it, where the display's edge crops
 * them if the window reaches it. Only the whole display (or a full-screen window) has its corners
 * moved inside, since there would be nothing left of them.
 */
export function viewfinderBox(r: Rect): Rect {
  const W = pickerSize().w;
  const H = pickerSize().h;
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
  // Over the desktop the whole display would be taken: nothing is shaded, and the corners sit at
  // the display's edges.
  const frame = viewfinderBox(spot ?? { x: 0, y: 0, w: pickerSize().w, h: pickerSize().h });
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
