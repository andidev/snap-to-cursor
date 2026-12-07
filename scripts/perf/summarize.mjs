#!/usr/bin/env node
// Turns the readings of win-baseline.ps1 / linux-baseline.sh into Markdown tables.
//
//   node scripts/perf/summarize.mjs <dir with groups.csv and procs.csv>
//
// Memory: Windows private bytes (PrivateMemorySize64), Linux Pss. Every cell is the median of
// the runs with the min–max spread in brackets. CPU is percent of one core over 10 s.
import { readFileSync } from "node:fs";
import { join } from "node:path";

const dir = process.argv[2];
if (!dir) throw new Error("usage: summarize.mjs <dir>");

function parseCsv(text) {
  const rows = [];
  let row = [], field = "", q = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (q) {
      if (c === '"' && text[i + 1] === '"') { field += '"'; i++; }
      else if (c === '"') q = false;
      else field += c;
    } else if (c === '"') q = true;
    else if (c === ",") { row.push(field); field = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(field); field = "";
      if (row.length > 1 || row[0] !== "") rows.push(row);
      row = [];
    } else field += c;
  }
  if (field !== "" || row.length) { row.push(field); rows.push(row); }
  const [head, ...body] = rows;
  return body.map((r) => Object.fromEntries(head.map((h, i) => [h, r[i]])));
}

const groups = parseCsv(readFileSync(join(dir, "groups.csv"), "utf8"));
const procs = parseCsv(readFileSync(join(dir, "procs.csv"), "utf8"));
const win = "private_mb" in groups[0];
const MEM = win ? "private_mb" : "pss_mb";
const MEM2 = win ? "ws_mb" : "rss_mb";

const SCEN = [
  ["S1_idle", "S1 idle"], ["S2_settings", "S2 settings"], ["S3_picker", "S3 picker"],
  ["S4_editor", "S4 screenshot editor"], ["S5_recording", "S5 recording"],
  ["S6_video_editor", "S6 video editor"], ["S7_idle_after", "**S7 idle again**"],
  ["S8_after_cycle_1", "S8 after cycle 1"], ["S8_after_cycle_2", "S8 after cycle 2"],
  ["S8_after_cycle_3", "S8 after cycle 3"], ["S9_late_idle", "S9 5 min later"],
];
const GROUPS = win
  ? [["all", "Total"], ["main", "Main"], ["wv-renderer", "Renderers"], ["wv-gpu", "GPU"],
     ["wv-browser", "Browser"], ["wv-utility", "Utility"], ["wv-crashpad", "Crashpad"]]
  : [["all", "Total"], ["main", "Main"], ["wk-web", "WebKitWebProcess"],
     ["wk-network", "WebKitNetworkProcess"]];

const median = (a) => { const s = [...a].sort((x, y) => x - y); const m = s.length >> 1; return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2; };
const fmt = (v, d = 0) => (v === undefined ? "–" : v.toFixed(d));
function cell(vals, d = 0) {
  if (!vals.length) return "–";
  const lo = Math.min(...vals), hi = Math.max(...vals);
  return vals.length === 1 ? fmt(vals[0], d) : `${fmt(median(vals), d)} (${fmt(lo, d)}–${fmt(hi, d)})`;
}
const runs = [...new Set(groups.map((g) => g.run))].sort();
const pick = (s, g, k) => groups.filter((r) => r.scenario === s && r.group === g).map((r) => Number(r[k]));
const present = SCEN.filter(([s]) => groups.some((r) => r.scenario === s));

const out = [];
out.push(`Runs: ${runs.length} (${runs.join(", ")}). Memory: ${win ? "private bytes" : "Pss"}, MB.`, "");
out.push(`| Scenario | ${GROUPS.map(([, n]) => n).join(" | ")} | Webview processes |`);
out.push(`|---|${GROUPS.map(() => "---").join("|")}|---|`);
for (const [s, name] of present) {
  out.push(`| ${name} | ${GROUPS.map(([g]) => cell(pick(s, g, MEM))).join(" | ")} | ${cell(pick(s, "all", "webview_procs"))} |`);
}
out.push("", `${win ? "Working set" : "Rss"} (MB), total of all processes:`, "");
out.push("| Scenario | Total | Main |", "|---|---|---|");
for (const [s, name] of present) out.push(`| ${name} | ${cell(pick(s, "all", MEM2))} | ${cell(pick(s, "main", MEM2))} |`);
out.push("", "CPU (% of one core over 10 s):", "");
out.push(`| Scenario | ${GROUPS.map(([, n]) => n).join(" | ")} |`, `|---|${GROUPS.map(() => "---").join("|")}|`);
for (const [s, name] of present) out.push(`| ${name} | ${GROUPS.map(([g]) => cell(pick(s, g, "cpu_pct"), 1)).join(" | ")} |`);

// Per process: a stable name across scenarios and runs. WebView2 renderers by their
// --renderer-client-id (creation order); WebKitWebProcess by its first argument (its id).
// Optional window names: a second argument `names.csv` with lines `<process key>,<window>`
// (from win-map-renderers.ps1 / linux-map-web-processes.sh, keyed like below).
const names = process.argv[3]
  ? Object.fromEntries(readFileSync(process.argv[3], "utf8").split(/\r?\n/).filter((l) => l && !l.startsWith("#")).map((l) => l.split(",").map((s) => s.trim())))
  : {};
function key(p) {
  let k;
  if (p.group === "wv-renderer") k = `renderer #${(p.cmdline.match(/--renderer-client-id=(\d+)/) || [])[1]}`;
  else if (p.group === "wv-utility") k = `utility ${(p.cmdline.match(/--utility-sub-type=([\w.]+)/) || [, "?"])[1]}`;
  else if (p.group === "wk-web") k = `WebKitWebProcess ${p.cmdline.trim().split(/\s+/)[1] ?? "?"}`;
  else k = p.group.replace(/^wv-/, "");
  return names[k] ? `${k} (${names[k]})` : k;
}
const PER = ["S1_idle", "S3_picker", "S4_editor", "S5_recording", "S6_video_editor", "S7_idle_after",
  "S8_after_cycle_1", "S8_after_cycle_2", "S8_after_cycle_3", "S9_late_idle"].filter((s) => procs.some((p) => p.scenario === s));
const keys = [...new Set(procs.map(key))].sort((a, b) => {
  const base = (k) => k.replace(/ \(.*\)$/, "");
  const n = (k) => Number((base(k).match(/(\d+)$/) || [, 1e9])[1]);
  return base(a).replace(/\d+$/, "").localeCompare(base(b).replace(/\d+$/, "")) || n(a) - n(b);
});
out.push("", `Per process (${win ? "private bytes" : "Pss"}, MB, median of runs; – = not alive):`, "");
out.push(`| Process | ${PER.map((s) => s.replace(/_.*/, "").replace("S8", "S8." + (s.match(/(\d)$/) || [, ""])[1]).replace(/\.$/, "")).join(" | ")} |`);
out.push(`|---|${PER.map(() => "---").join("|")}|`);
for (const k of keys) {
  out.push(`| ${k} | ${PER.map((s) => { const v = procs.filter((p) => p.scenario === s && key(p) === k).map((p) => Number(p[MEM])); return v.length ? fmt(median(v)) : "–"; }).join(" | ")} |`);
}
// The picker's own timings, from the app's stderr (win-baseline.ps1 -AppLog, linux-baseline.sh).
import { readdirSync } from "node:fs";
const logs = readdirSync(dir).filter((f) => /^app-run\d+\.log$/.test(f));
if (logs.length) {
  const t = {};
  for (const f of logs) {
    for (const m of readFileSync(join(dir, f), "utf8").matchAll(/shortcut.{1,3}(overlay visible|frozen ready) (\d+) ms/g)) {
      (t[m[1]] ??= []).push(Number(m[2]));
    }
  }
  out.push("", `Picker timings over all picker opens (${logs.length} runs), ms:`, "");
  for (const [k, v] of Object.entries(t)) out.push(`- shortcut→${k}: median ${median(v)}, ${Math.min(...v)}–${Math.max(...v)} (n=${v.length})`);
}
console.log(out.join("\n"));
