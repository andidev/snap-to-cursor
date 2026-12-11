import { afterEach, describe, expect, it } from "vitest";
import { describeDelivery, describeFailure, describePairFailure } from "../src/errors";
import { computerKind, hostPlatform, pasteKeys } from "../src/platform";

function servedBy(platform: string | null) {
  document.head.querySelector('meta[name="snaptocursor-platform"]')?.remove();
  if (platform === null) return;
  const meta = document.createElement("meta");
  meta.name = "snaptocursor-platform";
  meta.content = platform;
  document.head.append(meta);
}

afterEach(() => servedBy(null));

describe("hostPlatform", () => {
  it("is a Mac without the tag, as from an app before Windows support", () => {
    expect(hostPlatform()).toBe("mac");
    expect(computerKind()).toBe("mac");
    expect(pasteKeys()).toBe("⌘V");
  });

  it("reads Windows from the tag", () => {
    servedBy("windows");
    expect(hostPlatform()).toBe("windows");
    expect(computerKind()).toBe("pc");
    expect(pasteKeys()).toBe("Ctrl+V");
  });

  it("reads Linux from the tag", () => {
    servedBy("linux");
    expect(hostPlatform()).toBe("linux");
    expect(computerKind()).toBe("pc");
    expect(pasteKeys()).toBe("Ctrl+V");
  });

  it("treats an unknown value as a Mac", () => {
    servedBy("beos");
    expect(hostPlatform()).toBe("mac");
  });
});

describe("Windows wording", () => {
  it("says PC and Ctrl+V", () => {
    servedBy("windows");
    expect(describeFailure({ network: true })).toBe(
      "Can't reach your PC. Check that it's on the same Wi-Fi and SnapToCursor is running.",
    );
    expect(describePairFailure({ status: 500 })).toBe("Your PC couldn't take the request (error 500). Try again.");
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "no_target" })).toBe(
      "Copied on your PC. Press Ctrl+V to paste.",
    );
  });

  it("names the administrator app that won't take the keys", () => {
    servedBy("windows");
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "elevated", app: "Registry Editor" })).toBe(
      "Copied on your PC. Registry Editor runs as administrator, so press Ctrl+V there yourself.",
    );
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "elevated" })).toBe(
      "Copied on your PC. The app in front runs as administrator, so press Ctrl+V there yourself.",
    );
  });

  it("says when keyboard access is missing", () => {
    servedBy("linux");
    expect(describeDelivery({ mode: "paste", result: "copied", reason: "no_keyboard" })).toBe(
      "Copied on your PC. Allow keyboard access in SnapToCursor's Settings to paste for you.",
    );
  });

  it("adds a note to a paste, such as a photo that went as a file", () => {
    servedBy("windows");
    const note = "Windows can't read HEIC photos without the HEIF Image Extensions, so it went as a file.";
    expect(describeDelivery({ mode: "paste", result: "pasted", app: "Notepad", message: note })).toBe(
      `Pasted into Notepad. ${note}`,
    );
  });
});
