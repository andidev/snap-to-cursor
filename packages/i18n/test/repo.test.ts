import { readdirSync, readFileSync, statSync } from "node:fs";
import path, { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { checkFtl, checkIdsUsed, lintLiterals } from "../src/check";

const root = resolve(__dirname, "../../..");

/** `full` relative to `root`, with `/` between parts on every OS. */
export function repoPath(root: string, full: string, p: typeof path = path): string {
  return p.relative(root, full).split(p.sep).join("/");
}

/** Files under `dir` (relative to the repo root) whose names match `pattern`, read. */
function read(dir: string, pattern: RegExp): Record<string, string> {
  const out: Record<string, string> = {};
  const visit = (path: string) => {
    for (const name of readdirSync(path)) {
      const full = join(path, name);
      if (statSync(full).isDirectory()) visit(full);
      else if (pattern.test(name)) out[repoPath(root, full)] = readFileSync(full, "utf8");
    }
  };
  visit(join(root, dir));
  return out;
}

const ftl = Object.fromEntries(
  Object.entries(read("locales", /\.ftl$/)).map(([path, text]) => [path.replace(/^locales\//, ""), text]),
);
const english = Object.fromEntries(Object.entries(ftl).filter(([path]) => path.startsWith("en/")));
const tsx = { ...read("apps/phone/src", /\.tsx$/), ...read("apps/settings/src", /\.tsx$/) };
const code = {
  ...read("apps/phone/src", /\.tsx?$/),
  ...read("apps/settings/src", /\.tsx?$/),
  ...read("apps/desktop/src-tauri/src", /\.rs$/),
};

describe("repoPath", () => {
  it("names files with / on Windows too", () => {
    expect(repoPath("D:\\a\\repo", "D:\\a\\repo\\locales\\en\\desktop.ftl", path.win32)).toBe(
      "locales/en/desktop.ftl",
    );
  });
});

// Turned on by Task 9 of docs/superpowers/plans/2026-12-11-translations-infrastructure.md, once
// every string has moved to locales/.
describe("the repo", () => {
  it("has valid .ftl files that agree with English", () => {
    expect(checkFtl(ftl)).toEqual([]);
  });
  it("uses every English message, and only those", () => {
    expect(checkIdsUsed(english, code)).toEqual([]);
  });
  it("has no hard-coded text in JSX", () => {
    expect(lintLiterals(tsx)).toEqual([]);
  });
});
