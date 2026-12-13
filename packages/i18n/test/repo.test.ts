import { readdirSync, readFileSync, statSync } from "node:fs";
import path, { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { checkComplete, checkFtl, checkIdsUsed, lintLiterals } from "../src/check";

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
const languages: { tag: string; name: string; status: string }[] = JSON.parse(
  readFileSync(join(root, "locales/languages.json"), "utf8"),
);
const shipped = languages.filter((l) => l.status === "shipped").map((l) => l.tag);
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
  it("ships only complete languages", () => {
    expect(checkComplete(ftl, shipped)).toEqual([]);
  });
  it("lists every language folder in locales/languages.json", () => {
    const folders = [...new Set(Object.keys(ftl).map((f) => f.split("/")[0]))].sort();
    expect(folders).toEqual(languages.map((l) => l.tag).sort());
  });
  it("uses every English message, and only those", () => {
    expect(checkIdsUsed(english, code)).toEqual([]);
  });
  it("has no hard-coded text in JSX", () => {
    expect(lintLiterals(tsx)).toEqual([]);
  });
});

/** Everything outside the apps that lists the shipped languages agrees with locales/languages.json. */
describe("the shipped languages", () => {
  const text = (p: string) => readFileSync(join(root, p), "utf8");
  const names = languages.filter((l) => l.status === "shipped").map((l) => l.name);

  it("are the README's Languages list", () => {
    const section = text("README.md").split(/^## Languages$/m)[1].split(/^## /m)[0];
    expect([...section.matchAll(/^\* (.+)$/gm)].map((m) => m[1])).toEqual(names);
  });
  it("are counted by the README's languages badge", () => {
    const badge = text("README.md").match(/img\.shields\.io\/badge\/languages-(\d+)-blue" alt="Languages: (\d+)"/);
    expect(badge?.slice(1)).toEqual([String(names.length), String(names.length)]);
  });
  it("are the website's FAQ answer", () => {
    const html = text("site/index.html");
    const entry = html.slice(html.indexOf("Which languages does SnapToCursor speak?"));
    const answer = entry.slice(0, entry.indexOf("</details>"));
    expect([...answer.matchAll(/<span lang="([^"]+)">([^<]+)<\/span>/g)].map((m) => [m[1], m[2]])).toEqual(
      languages.filter((l) => l.status === "shipped").map((l) => [l.tag, l.name]),
    );
  });
  it("each have a macOS mic prompt, bundled and listed in CFBundleLocalizations", () => {
    const conf = JSON.parse(text("apps/desktop/src-tauri/tauri.conf.json"));
    const plist = text("apps/desktop/src-tauri/Info.plist");
    const listed = [...plist.split("<key>CFBundleLocalizations</key>")[1].split("</array>")[0].matchAll(/<string>(.+)<\/string>/g)];
    expect(listed.map((m) => m[1])).toEqual(shipped);
    expect(conf.bundle.macOS.files).toEqual(
      Object.fromEntries(
        shipped.map((tag) => [`Resources/${tag}.lproj/InfoPlist.strings`, `../../../locales/macos/${tag}.lproj/InfoPlist.strings`]),
      ),
    );
    for (const tag of shipped) {
      expect(text(`locales/macos/${tag}.lproj/InfoPlist.strings`)).toMatch(/^"NSMicrophoneUsageDescription" = ".+";$/m);
    }
  });
  it("are the Windows installer's languages", () => {
    const nsis: Record<string, string> = {
      en: "English",
      es: "Spanish",
      "pt-BR": "PortugueseBR",
      de: "German",
      fr: "French",
      ja: "Japanese",
      "zh-Hans": "SimpChinese",
      sv: "Swedish",
    };
    const conf = JSON.parse(text("apps/desktop/src-tauri/tauri.windows.conf.json"));
    expect(conf.bundle.windows.nsis.languages).toEqual(shipped.map((tag) => nsis[tag] ?? `no NSIS name for ${tag}`));
  });
});

/** The Linux launcher (the .desktop entry Tauri writes for the deb and the AppImage). */
describe("the Linux launcher", () => {
  // Desktop Entry locale keys are POSIX (lang_COUNTRY), not BCP 47.
  const keys: Record<string, string[]> = {
    es: ["es"],
    "pt-BR": ["pt_BR"],
    de: ["de"],
    fr: ["fr"],
    ja: ["ja"],
    "zh-Hans": ["zh_CN", "zh_SG"],
    sv: ["sv"],
  };
  it("describes the app in each shipped language", () => {
    const conf = JSON.parse(readFileSync(join(root, "apps/desktop/src-tauri/tauri.linux.conf.json"), "utf8"));
    const template = conf.bundle.linux.deb.desktopTemplate as string;
    const desktop = readFileSync(join(root, "apps/desktop/src-tauri", template), "utf8");
    const listed = [...desktop.matchAll(/^Comment\[([^\]]+)\]=.+$/gm)].map((m) => m[1]);
    expect(listed).toEqual(shipped.filter((t) => t !== "en").flatMap((t) => keys[t] ?? [`no .desktop key for ${t}`]));
    expect(desktop).toMatch(/^Comment=\{\{comment\}\}$/m);
  });
});
