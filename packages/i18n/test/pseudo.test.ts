import { describe, expect, it } from "vitest";
import { pseudoText } from "../src";

describe("pseudoText", () => {
  it("accents letters and pads by 35%", () => {
    expect(pseudoText("Settings")).toBe("Šéţţîñĝš~~~");
  });
  it("leaves empty text empty", () => {
    expect(pseudoText("")).toBe("");
  });
});
