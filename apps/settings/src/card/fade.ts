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

/** How long a card fades out once its time is up and the pointer is off it. */
export const LEAVE_MS = 1000;

/**
 * When a card whose countdown is up starts fading: at the deadline, or when the pointer last left
 * it (`hoveredAt`) if that was later. `null` while it has no deadline.
 */
function fadeFrom(deadline: number | null, hoveredAt: number | null): number | null {
  if (deadline === null) return null;
  return hoveredAt === null ? deadline : Math.max(deadline, hoveredAt);
}

/**
 * How opaque a card is: fully until its countdown is up, then fading out over `LEAVE_MS` while the
 * pointer is off it. The pointer back on it makes it opaque again, and the fade starts over when it
 * leaves.
 */
export function cardOpacity(deadline: number | null, now: number, hovered: boolean, hoveredAt: number | null): number {
  const from = fadeFrom(deadline, hoveredAt);
  if (from === null || hovered || now < from) return 1;
  return Math.max(0, 1 - (now - from) / LEAVE_MS);
}

/** Whether a card goes now: it has faded out (see `cardOpacity`). */
export function shouldExpire(deadline: number | null, now: number, hovered: boolean, hoveredAt: number | null): boolean {
  const from = fadeFrom(deadline, hoveredAt);
  return from !== null && !hovered && now >= from + LEAVE_MS;
}
