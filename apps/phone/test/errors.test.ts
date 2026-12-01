import { describe, expect, it } from "vitest";
import { describeFailure } from "../src/errors";

describe("describeFailure", () => {
  it.each([
    [{ network: true }, "Can't reach your Mac. Check that it's on the same Wi-Fi and SnapToCursor is running."],
    [{ status: 401 }, "This phone isn't paired. Scan the QR code in SnapToCursor's settings on your Mac."],
    [{ status: 404 }, "This request is gone — the agent may have stopped waiting."],
    [{ status: 409 }, "This request was already answered."],
    [{ status: 413 }, "That file is too big (limit 1 GB)."],
    [{ status: 415 }, "That's the wrong kind of file for this request."],
    [{ status: 500 }, "Upload failed (error 500). Try again."],
  ])("%j", (f, copy) => {
    expect(describeFailure(f)).toBe(copy);
  });
});
