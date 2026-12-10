import { describe, expect, it } from "vitest";
import { loadTranslator } from "../src/i18n";

describe("loadTranslator", () => {
  it("?lang=en-XA wins", async () => {
    expect((await loadTranslator(["de-DE"], "?lang=en-XA")).locale).toBe("en-XA");
  });
  it("falls back to English", async () => {
    expect((await loadTranslator(["sv-SE"], "")).locale).toBe("en");
  });
});
