import { describe, expect, it } from "vitest";
import { checkComplete, checkFtl, checkIdsUsed, lintLiterals } from "../src/check";

describe("checkFtl", () => {
  it("flags junk", () => {
    const problems = checkFtl({ "en/a.ftl": "x = ok", "de/a.ftl": "x = {" });
    expect(problems).toHaveLength(1);
    expect(problems[0].file).toBe("de/a.ftl");
  });
  it("flags an id English lacks", () => {
    expect(checkFtl({ "en/a.ftl": "x = X", "de/a.ftl": "y = Y" })).toHaveLength(1);
  });
  it("flags an id defined in two files of one language", () => {
    const problems = checkFtl({ "en/a.ftl": "x = One", "en/b.ftl": "x = Two" });
    expect(problems).toEqual([{ file: "en/b.ftl", message: "x is also in en/a.ftl" }]);
  });
  it("flags a variable English lacks", () => {
    expect(checkFtl({ "en/a.ftl": "x = Hi { $a }", "de/a.ftl": "x = Hallo { $b }" })).toHaveLength(1);
  });
});

describe("checkIdsUsed", () => {
  it("flags unused and unknown ids", () => {
    const problems = checkIdsUsed({ "en/a.ftl": "used = U\nunused = N" }, { "a.tsx": 't("used"); t("ghost")' });
    expect(problems).toHaveLength(2);
    expect(problems.map((p) => p.message).join(" ")).toMatch(/unused[\s\S]*ghost|ghost[\s\S]*unused/);
  });
});

describe("lintLiterals", () => {
  it("flags JSX text and labelled attributes", () => {
    expect(lintLiterals({ "a.tsx": '<b title="Close">Save</b>' })).toHaveLength(2);
  });
  it("allows symbols and brand names", () => {
    expect(lintLiterals({ "a.tsx": "<><b>× · 3</b><i>SnapToCursor</i></>" })).toEqual([]);
  });
  it("flags a unit", () => {
    expect(lintLiterals({ "a.tsx": "<b>3 s</b>" })).toHaveLength(1);
  });
});

describe("checkIdsUsed in Rust", () => {
  it("counts an ID written as a full literal anywhere in a .rs file", () => {
    const en = { "en/desktop.ftl": "tray-quit = Quit\n" };
    expect(checkIdsUsed(en, { "app.rs": 'let quit = tray_item(app, "quit", "tray-quit")?;' })).toEqual([]);
  });
  it("still needs t( in TypeScript", () => {
    const en = { "en/phone.ftl": "phone-ok = OK\n" };
    expect(checkIdsUsed(en, { "App.tsx": 'const id = "phone-ok";' })).toEqual([
      { file: "en/phone.ftl", message: "phone-ok is never used" },
    ]);
  });
});

describe("checkComplete", () => {
  const en = "x = Hi { $a }, <b>{ $n ->\n    [one] one\n   *[other] many\n}</b>\ny = Y\n";
  it("passes a full translation", () => {
    const de = "x = Hallo { $a }, <b>{ $n ->\n    [one] eins\n   *[other] viele\n}</b>\ny = J\n";
    expect(checkComplete({ "en/a.ftl": en, "de/a.ftl": de }, ["en", "de"])).toEqual([]);
  });
  it("flags a missing message, file, variable, tag and select key", () => {
    const de = "x = Hallo, { $n ->\n   *[other] viele\n}\n";
    const messages = checkComplete({ "en/a.ftl": en, "en/b.ftl": "z = Z", "de/a.ftl": de }, ["en", "de"]).map(
      (p) => `${p.file} ${p.message}`,
    );
    expect(messages).toEqual([
      "de/a.ftl x has vars [n], English has [a,n]",
      "de/a.ftl x has tags [], English has [</b>,<b>]",
      "de/a.ftl x has selects [*other], English has [one,*other]",
      "de/a.ftl y is not translated",
      "de/b.ftl is missing",
    ]);
  });
  it("ignores languages that don't ship", () => {
    expect(checkComplete({ "en/a.ftl": en, "fr/a.ftl": "" }, ["en"])).toEqual([]);
  });
});
