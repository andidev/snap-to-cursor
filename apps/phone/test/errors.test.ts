import { describe, expect, it } from "vitest";
import { describeDelivery, describeFailure, describePairFailure } from "../src/errors";
import { english } from "../src/i18n";

const t = english.t.bind(english);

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
    expect(describeFailure(f, t)).toBe(copy);
  });
});

describe("describeDelivery", () => {
  it("shows a failure as the Mac words it, with no captures-folder note", () => {
    const gone = "The folder Receipts is gone. Choose another in SnapToCursor's Settings.";
    expect(describeDelivery({ mode: "folder", result: "failed", message: gone, kind: "config" }, t)).toBe(gone);
    expect(describeDelivery({ mode: "folder", result: "failed", message: "Disk full.", kind: "os" }, t)).toBe("Disk full.");
    expect(describeDelivery({ mode: "folder", result: "failed" }, t)).toBe("Your Mac couldn't deliver it.");
  });

  it("a save into Downloads after the custom folder failed says why", () => {
    const why = "The folder Receipts is gone, so it was saved to Downloads. Choose another in SnapToCursor's Settings.";
    expect(describeDelivery({ mode: "folder", result: "saved", folder: "Downloads", message: why }, t)).toBe(why);
    expect(describeDelivery({ mode: "folder", result: "saved", folder: "Receipts" }, t)).toBe("Saved to Receipts");
  });

  it("copied without a reason uses the no-target copy", () => {
    expect(describeDelivery({ mode: "paste", result: "copied" }, t)).toBe("Copied on your Mac. Press ⌘V to paste.");
  });

  it("copied while the Mac is locked asks to unlock", () => {
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "locked" }, t)).toBe(
      "Copied on your Mac. Unlock it and press ⌘V to paste.",
    );
  });
});

describe("describePairFailure", () => {
  it("never talks about uploads", () => {
    expect(describePairFailure({ status: 405 }, t)).toBe(
      "Your Mac's SnapToCursor is too old to pair this way. Update it, or scan the QR code in its Settings.",
    );
    expect(describePairFailure({ status: 404 }, t)).toContain("too old");
    expect(describePairFailure({ status: 500 }, t)).toBe("Your Mac couldn't take the request (error 500). Try again.");
    expect(describePairFailure({ network: true }, t)).toMatch(/Can't reach your Mac/);
  });

  it("asks a phone that has to wait its turn to try again later", () => {
    expect(describePairFailure({ status: 429 }, t)).toMatch(/^Another phone is asking to pair right now/);
  });
});

describe("the computer's name", () => {
  it("says PC on Windows", () => {
    const meta = document.createElement("meta");
    meta.name = "snaptocursor-platform";
    meta.content = "windows";
    document.head.append(meta);
    try {
      expect(describeFailure({ network: true }, t)).toBe(
        "Can't reach your PC. Check that it's on the same Wi-Fi and SnapToCursor is running.",
      );
    } finally {
      meta.remove();
    }
  });
});
