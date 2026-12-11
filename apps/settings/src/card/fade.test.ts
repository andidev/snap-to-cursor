import { describe, expect, it } from "vitest";
import { FADE_MS, LEAVE_MS, fadeDeadline, shouldExpire } from "./fade";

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
  it("goes when the countdown is up", () => {
    expect(shouldExpire(5000, 4999, false, null)).toBe(false);
    expect(shouldExpire(5000, 5000, false, null)).toBe(true);
  });
  it("stays under the pointer once the time is up, and goes a second after it leaves", () => {
    expect(LEAVE_MS).toBe(1000);
    expect(shouldExpire(5000, 9000, true, 9000)).toBe(false);
    expect(shouldExpire(5000, 9500, false, 9000)).toBe(false);
    expect(shouldExpire(5000, 10000, false, 9000)).toBe(true);
  });
  it("left just before the time is up, it stays the second out", () => {
    expect(shouldExpire(5000, 5000, false, 4500)).toBe(false);
    expect(shouldExpire(5000, 5500, false, 4500)).toBe(true);
  });
  it("never goes without a deadline", () => {
    expect(shouldExpire(null, 9000, false, null)).toBe(false);
  });
});
