import { describe, expect, it } from "vitest";
import { english, loadTranslator } from "../src/i18n";

describe("loadTranslator", () => {
  it("?lang=en-XA wins", async () => {
    expect((await loadTranslator(["de-DE"], "?lang=en-XA")).locale).toBe("en-XA");
  });
  it("falls back to English", async () => {
    expect((await loadTranslator(["sv-SE"], "")).locale).toBe("en");
  });
  it("follows the phone's language", async () => {
    const t = await loadTranslator(["de-DE", "en"], "");
    expect(t.locale).toBe("de");
    expect(t.t("phone-paste-again")).not.toBe(english.t("phone-paste-again"));
  });
  it("matches Brazilian Portuguese and Simplified Chinese", async () => {
    expect((await loadTranslator(["pt-PT"], "")).locale).toBe("pt-BR");
    expect((await loadTranslator(["zh-CN"], "")).locale).toBe("zh-Hans");
    expect((await loadTranslator(["ja-JP"], "")).locale).toBe("ja");
  });
});
