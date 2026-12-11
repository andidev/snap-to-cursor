/** How long a finished card stays before it fades, while the pointer isn't over it. */
export const FADE_MS = 4000;

/** Where a card's job stands, as Rust's `CardStatus` names it (`state`). */
export type CardStatus = "progress" | "done" | "held" | "failed";

/**
 * When a card shown at `shownAt` goes, the time the pointer spent over it (`hoveredMs`) added:
 * `null` for one still working, failed or held (waiting for its Paste), which stays until it
 * ends or is closed.
 */
export function fadeDeadline(status: CardStatus, shownAt: number, hoveredMs: number): number | null {
  if (status === "progress" || status === "failed" || status === "held") return null;
  return shownAt + FADE_MS + hoveredMs;
}
