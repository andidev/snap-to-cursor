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
