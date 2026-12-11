/** How long a finished card stays before it fades. */
export const FADE_MS = 4000;

/** Where a card's job stands, as Rust's `CardStatus` names it (`state`). */
export type CardStatus = "progress" | "done" | "held" | "failed";

/**
 * When a card shown at `shownAt` is due to go: `null` for one still working, failed or held
 * (waiting for its Paste), which stays until it ends or is closed. The countdown runs on while
 * the pointer is over the card; see `shouldExpire`.
 */
export function fadeDeadline(status: CardStatus, shownAt: number): number | null {
  if (status === "progress" || status === "failed" || status === "held") return null;
  return shownAt + FADE_MS;
}

/** How long a card whose time is up stays after the pointer leaves it. */
export const LEAVE_MS = 1000;

/**
 * Whether a card goes now: its countdown is up, the pointer isn't over it, and the pointer left it
 * (`hoveredAt`, when it was last over it) at least `LEAVE_MS` ago. A card whose time ran out under
 * the pointer stays until the pointer has been off it for a second.
 */
export function shouldExpire(deadline: number | null, now: number, hovered: boolean, hoveredAt: number | null): boolean {
  if (deadline === null || now < deadline || hovered) return false;
  return hoveredAt === null || now >= hoveredAt + LEAVE_MS;
}
