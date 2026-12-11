import { describe, expect, it } from "vitest";
import { FADE_MS, fadeDeadline, shouldExpire } from "./fade";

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
    expect(shouldExpire(5000, 4999, false)).toBe(false);
    expect(shouldExpire(5000, 5000, false)).toBe(true);
  });
  it("stays under the pointer once the time is up, and goes as soon as it leaves", () => {
    expect(shouldExpire(5000, 9000, true)).toBe(false);
    expect(shouldExpire(5000, 9000, false)).toBe(true);
  });
  it("never goes without a deadline", () => {
    expect(shouldExpire(null, 9000, false)).toBe(false);
  });
});
