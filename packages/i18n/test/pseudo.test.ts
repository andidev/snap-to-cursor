import { describe, expect, it } from "vitest";
import { pseudoText } from "../src";

describe("pseudoText", () => {
  it("accents letters and pads by 35%", () => {
    expect(pseudoText("Settings")).toBe("Šéţţîñĝš~~~");
  });
  it("keeps markup tags, so rich() still finds them", () => {
    expect(pseudoText("Press <b>Esc</b> <field></field>")).toMatch(/^Þŕéšš <b>Éšç<\/b> <field><\/field>~+$/);
  });
  it("leaves empty text empty", () => {
    expect(pseudoText("")).toBe("");
  });
});
