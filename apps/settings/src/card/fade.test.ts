import { describe, expect, it } from "vitest";
import { FADE_MS, LEAVE_MS, cardOpacity, fadeDeadline, shouldExpire } from "./fade";

describe("fadeDeadline", () => {
  it("fades a finished card 4 s after it shows", () => {
    expect(FADE_MS).toBe(4000);
    expect(fadeDeadline("done", 1000)).toBe(5000);
  });
  it("keeps progress, failure and held cards", () => {
    expect(fadeDeadline("progress", 1000)).toBeNull();
    expect(fadeDeadline("failed", 1000)).toBeNull();
    // A held capture waits for its Paste.
    expect(fadeDeadline("held", 1000)).toBeNull();
  });
});

describe("shouldExpire", () => {
  it("goes a second after the countdown is up", () => {
    expect(LEAVE_MS).toBe(1000);
    expect(shouldExpire(5000, 5999, false, null)).toBe(false);
    expect(shouldExpire(5000, 6000, false, null)).toBe(true);
  });
  it("stays under the pointer once the time is up, and goes a second after it leaves", () => {
    expect(shouldExpire(5000, 9000, true, 9000)).toBe(false);
    expect(shouldExpire(5000, 9500, false, 9000)).toBe(false);
    expect(shouldExpire(5000, 10000, false, 9000)).toBe(true);
  });
  it("left before the time is up, it fades from the deadline", () => {
    expect(shouldExpire(5000, 5500, false, 4500)).toBe(false);
    expect(shouldExpire(5000, 6000, false, 4500)).toBe(true);
  });
  it("never goes without a deadline", () => {
    expect(shouldExpire(null, 9000, false, null)).toBe(false);
  });
});

describe("cardOpacity", () => {
  it("is opaque until the countdown is up, then fades over a second", () => {
    expect(cardOpacity(5000, 4000, false, null)).toBe(1);
    expect(cardOpacity(5000, 5500, false, null)).toBe(0.5);
    expect(cardOpacity(5000, 6000, false, null)).toBe(0);
  });
  it("is opaque again under the pointer, and the fade starts over when it leaves", () => {
    expect(cardOpacity(5000, 5500, true, 5500)).toBe(1);
    expect(cardOpacity(5000, 5750, false, 5500)).toBe(0.75);
  });
  it("stays opaque without a deadline", () => {
    expect(cardOpacity(null, 9000, false, null)).toBe(1);
  });
});
