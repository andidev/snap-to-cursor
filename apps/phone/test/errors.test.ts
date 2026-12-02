import { describe, expect, it } from "vitest";
import { describeDelivery, describeFailure, describePairFailure } from "../src/errors";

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

describe("describeDelivery", () => {
  it("covers no-suffix configuration messages", () => {
    const failed = (message: string) =>
      describeDelivery({ mode: "downloads", result: "failed", message });
    expect(failed("No Downloads folder found.")).toBe("No Downloads folder found.");
    expect(failed("No custom folder set. Choose one in SnapToCursor's Settings.")).toBe(
      "No custom folder set. Choose one in SnapToCursor's Settings.",
    );
    expect(failed("Disk full.")).toBe("Disk full. It's also in SnapToCursor's captures folder.");
  });

  it("adds the captures-folder note by kind", () => {
    const gone = "The folder Receipts is gone. Choose another in SnapToCursor's Settings.";
    expect(describeDelivery({ mode: "folder", result: "failed", message: gone, kind: "config" })).toBe(gone);
    expect(
      describeDelivery({ mode: "folder", result: "failed", message: "SnapToCursor can't write to Receipts.", kind: "os" }),
    ).toBe("SnapToCursor can't write to Receipts. It's also in SnapToCursor's captures folder.");
    // An "os" kind wins over the fallback string list.
    expect(describeDelivery({ mode: "downloads", result: "failed", message: "No Downloads folder found.", kind: "os" })).toBe(
      "No Downloads folder found. It's also in SnapToCursor's captures folder.",
    );
  });

  it("copied without a reason uses the no-target copy", () => {
    expect(describeDelivery({ mode: "paste", result: "copied" })).toBe("Copied on your Mac. Press ⌘V to paste.");
  });

  it("copied while the Mac is locked asks to unlock", () => {
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "locked" })).toBe(
      "Copied on your Mac. Unlock it and press ⌘V to paste.",
    );
  });
});

describe("describePairFailure", () => {
  it("never talks about uploads", () => {
    expect(describePairFailure({ status: 405 })).toBe(
      "Your Mac's SnapToCursor is too old to pair this way. Update it, or scan the QR code in its Settings.",
    );
    expect(describePairFailure({ status: 404 })).toContain("too old");
    expect(describePairFailure({ status: 500 })).toBe("Your Mac couldn't take the request (error 500). Try again.");
    expect(describePairFailure({ network: true })).toMatch(/Can't reach your Mac/);
  });
});
