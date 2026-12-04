// The picker overlay reaches a little past its display on the sides with no other display next
// to it (the app sends how far with each show): macOS gave a click right on the screen's edge
// to the menu bar, and the web view ignores clicks within about a point of its window's edge.
// Inside the page, the display starts `left`, `top` points in; a point in the margin is on the
// display's edge. Each overlay is its own page, so one margin per page.
import type { Pt } from "./marks";

/** How far the overlay reaches past its display on each side, in points. */
export type Margin = { left: number; top: number; right: number; bottom: number };

const NONE: Margin = { left: 0, top: 0, right: 0, bottom: 0 };
let margin: Margin = NONE;

/** The overlay's margin, as the app last sent it; none until then. */
export function pickerMargin(): Margin {
  return margin;
}

/** Keeps the margin the app sent with a show (none for anything that isn't one). */
export function setPickerMargin(m: Partial<Margin> | null | undefined) {
  const side = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v > 0 ? v : 0);
  margin = m ? { left: side(m.left), top: side(m.top), right: side(m.right), bottom: side(m.bottom) } : NONE;
}

/** The display's size in points: the overlay window less its margin. */
export function pickerSize(): { w: number; h: number } {
  const m = margin;
  return { w: window.innerWidth - m.left - m.right, h: window.innerHeight - m.top - m.bottom };
}

/**
 * A point in the overlay window as a point on its display, kept on it: the margin counts as
 * the edge. Just inside the right and bottom edges, which belong to the next display over.
 */
export function toDisplay(clientX: number, clientY: number): Pt {
  const { w, h } = pickerSize();
  const clamp = (v: number, max: number) => Math.max(0, Math.min(max - 0.01, v));
  return { x: clamp(clientX - margin.left, w), y: clamp(clientY - margin.top, h) };
}
