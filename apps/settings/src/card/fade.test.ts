import { describe, expect, it } from "vitest";
import { FADE_MS, fadeDeadline } from "./fade";

describe("fadeDeadline", () => {
  it("fades a finished card 4 s after it shows", () => {
    expect(FADE_MS).toBe(4000);
    expect(fadeDeadline("done", 1000, 0)).toBe(5000);
  });
  it("adds the time the pointer was over it", () => {
    expect(fadeDeadline("done", 1000, 700)).toBe(5700);
  });
  it("keeps progress, failure and held cards", () => {
    expect(fadeDeadline("progress", 1000, 0)).toBeNull();
    expect(fadeDeadline("failed", 1000, 0)).toBeNull();
    // A held capture waits for its Paste.
    expect(fadeDeadline("held", 1000, 0)).toBeNull();
  });
});
