import { describe, expect, it } from "vitest";
import { checkFtl, checkIdsUsed, lintLiterals } from "../src/check";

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
