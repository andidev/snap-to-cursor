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
  it("shows a failure as the Mac words it, with no captures-folder note", () => {
    const gone = "The folder Receipts is gone. Choose another in SnapToCursor's Settings.";
    expect(describeDelivery({ mode: "folder", result: "failed", message: gone, kind: "config" })).toBe(gone);
    expect(describeDelivery({ mode: "folder", result: "failed", message: "Disk full.", kind: "os" })).toBe("Disk full.");
    expect(describeDelivery({ mode: "folder", result: "failed" })).toBe("Your Mac couldn't deliver it.");
  });

  it("a save into Downloads after the custom folder failed says why", () => {
    const why = "The folder Receipts is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings.";
    expect(describeDelivery({ mode: "folder", result: "saved", folder: "Downloads", message: why })).toBe(why);
    expect(describeDelivery({ mode: "folder", result: "saved", folder: "Receipts" })).toBe("Saved to Receipts");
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
