import { describe, expect, it } from "vitest";
import { Translator } from "../src";

// Fluent needs a select's variants on their own lines.
const en = [
  "hello = Hello, { $name }!",
  "phones = { $n ->",
  "    [one] One phone",
  "   *[other] { $n } phones",
  "}",
  "only-en = Only English",
  "",
].join("\n");

describe("Translator", () => {
  it("formats with arguments", () => {
    const out = new Translator("en", en).t("hello", { name: "Ana" });
    expect(out).toBe("Hello, Ana!");
    expect(out).not.toContain("⁨");
  });
  it("formats plurals", () => {
    const tr = new Translator("en", en);
    expect(tr.t("phones", { n: 1 })).toBe("One phone");
    expect(tr.t("phones", { n: 2 })).toBe("2 phones");
  });
  it("falls back to English for a missing message", () => {
    expect(new Translator("de", en, "hello = Hallo, { $name }!").t("only-en")).toBe("Only English");
  });
  it("falls back when a placeable fails", () => {
    expect(new Translator("de", en, "hello = Hallo, { $nope }!").t("hello", { name: "Ana" })).toBe(
      "Hello, Ana!",
    );
  });
  it("shows the id when English lacks it", () => {
    expect(new Translator("en", en).t("missing")).toBe("missing");
  });
  it("pseudo-localizes text but not arguments", () => {
    const out = new Translator("en-XA", en).t("hello", { name: "Ana" });
    expect(out.startsWith("⟦Ĥéļļö")).toBe(true);
    expect(out.endsWith("⟧")).toBe(true);
    expect(out).toContain("Ana");
  });
});
