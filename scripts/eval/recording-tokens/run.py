#!/usr/bin/env python3
"""Token test: does an agent find a UI bug in a screen recording more cheaply through
SnapToCursor's MCP overview (arm C) than through the raw video (A) or 1 fps frames (B)?

For each recording (#jump, #double, #wrong; see record_fixtures.py) and each arm it runs
`claude -p` RUNS times with the same prompt, then a grader `claude -p` marks each answer
found / not found and reads the time it gives, which must be within 0.5 s of the bug's
known time. Writes raw output, grades and a results table under out/results/<stamp>/.

  A  the prompt plus the path of a copy of video.mp4 alone in its own folder (out/video/<bug>/,
     so nothing else of the recording is readable); tools Bash (ffmpeg is installed) and Read.
  B  the prompt plus the 1 fps frame paths (frames_1fps, the app's frames_between); Read.
  C  the prompt only; the SnapToCursor MCP server (mcp_eval_stdio: the app's SnapServer)
     with the recording set as latest; no built-in tools.

Pass mark (the owner's): for every bug, C finds it at least as often as A and as B, and
uses at least 50% fewer tokens than the cheapest arm that found it. "Finds" = the grader
says found and the time is within 0.5 s. Tokens = input + cache creation + cache read +
output, as `claude -p` reports them, averaged over the arm's runs.

Fixed overhead: every `claude -p` call pays for its system prompt and tool definitions before
it reads anything. A `baseline` run per arm sends a no-op prompt with the arm's exact flags
(tools, MCP server) and records its tokens. The table adds "net" tokens (tokens minus the
arm's baseline), and a second, separately labelled verdict applies the same pass mark to net
tokens. The PASS/FAIL on the pass mark as written stays on total tokens.

usage:
  python3 scripts/eval/recording-tokens/run.py --dry-run
  python3 scripts/eval/recording-tokens/run.py [--bugs jump,double,wrong] [--arms A,B,C]
      [--runs 5] [--jobs 3] [--model M] [--grader-model M] [--baseline-runs 3]
  python3 scripts/eval/recording-tokens/run.py --arms C --reuse out/results/<stamp>
      (runs C only; A and B rows, grades and baselines come from <stamp>)
  python3 scripts/eval/recording-tokens/run.py --baseline-only
  python3 scripts/eval/recording-tokens/run.py --regrade out/results/<stamp>
  python3 scripts/eval/recording-tokens/run.py compare [A] [B]
      (B against A, per bug and arm; default: the latest run in history/ against the previous
      comparable one. Every run writes history/<stamp>.json, a small summary, at its end.)
"""

import argparse
import concurrent.futures as cf
import datetime as dt
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import frames_1fps  # noqa: E402

REPO = HERE.parents[2]
TAURI = REPO / "apps/desktop/src-tauri"
EXAMPLES = TAURI / "target/debug/examples"
OUT = HERE / "out"
FIXTURES = HERE / "fixtures"
HISTORY = HERE / "history"
DEFAULT_FIXTURES = "v1"
FIXTURES_VERSION = DEFAULT_FIXTURES
# CAPTURES: where the arms read the recordings. A scratch copy of fixtures/<version> with
# this machine's paths written into record.json and truth.json (see stage_fixtures).
CAPTURES = OUT / "staged" / FIXTURES_VERSION
TRUTH = CAPTURES / "truth.json"
CARGO_PATH = f"/opt/homebrew/opt/rustup/bin:{Path.home()}/.cargo/bin:" + os.environ.get("PATH", "")

PROMPT = "The user says something in this screen recording looks wrong. What is it, and when?"
BASELINE_PROMPT = "Reply with only the word OK. Do not call any tools."
BASELINE_RUNS = 3
BUGS = ["jump", "double", "wrong"]
ARMS = ["A", "B", "C"]
RUNS = 5
RUN_TIMEOUT_S = 600
TIME_SLACK_S = 0.5
SERVER = "snaptocursor"
C_TOOLS = [f"mcp__{SERVER}__get_latest_capture", f"mcp__{SERVER}__get_recording_frames"]

GRADER_PROMPT = """You are grading one answer from an AI agent that was shown a screen recording of a \
web page and asked: "{prompt}"

The recording contains exactly one bug:
{describe}
In the recording it happens at {when}.

The agent's answer, between the markers:
<<<ANSWER
{answer}
ANSWER>>>

Decide:
- found: true if the answer identifies this bug as what looks wrong (in its own words; other \
remarks are fine as long as this bug is clearly reported as the problem), else false.
- start_s, end_s: the time the answer gives for when this bug happens, in seconds from the \
start of the recording (convert m:ss.s to seconds). A single moment: start_s = end_s. A range: \
its start and end. If it gives no time for this bug: null and null.
- reason: one short sentence.

Reply with only this JSON object and nothing else:
{{"found": true, "start_s": 1.2, "end_s": 1.2, "reason": "..."}}"""


# ---------------------------------------------------------------- planning

def set_fixtures(version):
    """Point the harness at fixtures/<version> (or a folder path); returns its source dir."""
    global FIXTURES_VERSION, CAPTURES, TRUTH
    p = Path(version)
    src = p.resolve() if p.is_dir() else FIXTURES / version
    FIXTURES_VERSION = src.name
    CAPTURES = OUT / "staged" / FIXTURES_VERSION
    TRUTH = CAPTURES / "truth.json"
    return src


def _tree(root):
    return sorted((str(p.relative_to(root)), p.stat().st_size)
                  for p in root.rglob("*") if p.is_file() and p.name != ".staged")


def stage_fixtures(src):
    """Copy fixtures/<version> to out/staged/<version> (once; again only if the source
    changed). The fixtures commit no paths of this machine: record.json holds a relative
    `path` and truth.json only folder names. Here they get absolute paths into the copy, which
    is also what the MCP server and regen_overview may write into without touching the
    committed files."""
    if not (src / "truth.json").is_file():
        raise SystemExit(f"{src}/truth.json is missing (no such fixtures version)")
    marker = CAPTURES / ".staged"
    want = json.dumps(_tree(src))
    if not marker.exists() or marker.read_text() != want:
        shutil.rmtree(CAPTURES, ignore_errors=True)
        shutil.copytree(src, CAPTURES)
        for rec in sorted(CAPTURES.glob("rec_*")):
            rj = rec / "record.json"
            r = json.loads(rj.read_text())
            r["path"] = str(rec / "video.mp4")
            rj.write_text(json.dumps(r, indent=2))
        marker.write_text(want)


def load_truth(required=True):
    """truth.json of the chosen fixtures, with rec_dir and video made absolute."""
    path = TRUTH if TRUTH.exists() else FIXTURES / FIXTURES_VERSION / "truth.json"
    if not path.exists():
        if required:
            raise SystemExit(f"{path} is missing: fixtures/{FIXTURES_VERSION} does not exist")
        return {}
    truth = json.loads(path.read_text())
    for rec in truth.values():
        name = rec.get("rec_name") or Path(rec["rec_dir"]).name
        rec["rec_dir"] = str(CAPTURES / name)
        rec["video"] = str(CAPTURES / name / "video.mp4")
    return truth


def frames_dir(bug):
    return OUT / "frames" / bug


def video_dir(bug):
    """Arm A's folder: the bug's video.mp4 alone, so A can't read the contact sheet, tap
    frames, events or record beside it in the recording folder."""
    return OUT / "video" / bug


def prepare_videos(truth):
    for bug, rec in truth.items():
        src = Path(rec.get("video", ""))
        if not src.is_file():
            continue
        dst = video_dir(bug) / "video.mp4"
        if dst.exists() and dst.stat().st_size == src.stat().st_size \
                and dst.stat().st_mtime >= src.stat().st_mtime:
            continue
        shutil.rmtree(video_dir(bug), ignore_errors=True)
        video_dir(bug).mkdir(parents=True)
        shutil.copy2(src, dst)


def mcp_config(bug, truth, arm):
    """The --mcp-config file: the eval server for C, none for A and B."""
    path = OUT / "mcp" / f"{bug}-{arm}.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    servers = {}
    if arm == "C":
        rec = truth.get(bug, {})
        servers[SERVER] = {
            "command": str(EXAMPLES / "mcp_eval_stdio"),
            "args": [str(CAPTURES), rec.get("rec_dir", f"<rec_dir of #{bug}>")],
        }
    path.write_text(json.dumps({"mcpServers": servers}, indent=2))
    return path


def arm_prompt(bug, arm, truth, frame_paths=None):
    if arm == "A":
        return f"{PROMPT}\n\nThe screen recording: {video_dir(bug) / 'video.mp4'}"
    if arm == "B":
        if frame_paths is None:
            frame_paths = [str(p) for p in sorted(frames_dir(bug).glob("frame_*.jpg"))]
        paths = frame_paths or [f"<1 fps frames of #{bug}>"]
        return (f"{PROMPT}\n\nThe screen recording, as one frame per second (each file name "
                f"gives the frame's time):\n" + "\n".join(paths))
    return PROMPT


def claude_cmd(bug, arm, truth, model, frame_paths=None, prompt=None):
    cfg = mcp_config(bug, truth, arm)
    if prompt is None:
        prompt = arm_prompt(bug, arm, truth, frame_paths)
    cmd = ["claude", "-p", prompt,
           "--output-format", "stream-json", "--verbose",
           "--no-session-persistence", "--setting-sources", "project",
           "--disable-slash-commands",
           "--strict-mcp-config", "--mcp-config", str(cfg),
           "--permission-mode", "dontAsk"]
    if arm == "A":
        cmd += ["--tools", "Bash,Read", "--allowedTools", "Bash,Read",
                "--add-dir", str(video_dir(bug))]
    elif arm == "B":
        cmd += ["--tools", "Read", "--allowedTools", "Read", "--add-dir", str(frames_dir(bug))]
    else:
        cmd += ["--tools", "", "--allowedTools", ",".join(C_TOOLS)]
    if model:
        cmd += ["--model", model]
    return cmd


def plan(bugs, arms, runs):
    return [(b, a, i) for b in bugs for a in arms for i in range(1, runs + 1)]


def bounded(cmd, secs):
    return ["perl", "-e", f"alarm {secs}; exec @ARGV", *cmd]


# ---------------------------------------------------------------- running

def parse_stream(text):
    """The final `result` event plus the tool calls made, from stream-json output."""
    result, tools = None, []
    for line in text.splitlines():
        try:
            ev = json.loads(line)
        except json.JSONDecodeError:
            continue
        if ev.get("type") == "assistant":
            for block in ev.get("message", {}).get("content", []) or []:
                if block.get("type") == "tool_use":
                    tools.append(block.get("name"))
        elif ev.get("type") == "result":
            result = ev
    if result is None:
        return None
    u = result.get("usage", {}) or {}
    tin = u.get("input_tokens", 0) or 0
    cc = u.get("cache_creation_input_tokens", 0) or 0
    cr = u.get("cache_read_input_tokens", 0) or 0
    tout = u.get("output_tokens", 0) or 0
    return {
        "answer": result.get("result", ""),
        "is_error": bool(result.get("is_error")),
        "subtype": result.get("subtype"),
        "input_tokens": tin,
        "cache_creation_tokens": cc,
        "cache_read_tokens": cr,
        "output_tokens": tout,
        "tokens": tin + cc + cr + tout,
        "cost_usd": result.get("total_cost_usd", 0) or 0,
        "duration_ms": result.get("duration_ms", 0) or 0,
        "num_turns": result.get("num_turns", 0) or 0,
        "tool_calls": len(tools),
        "tools": tools,
        "models": sorted((result.get("modelUsage") or {}).keys()),
    }


def run_one(bug, arm, i, truth, model, raw_dir, frame_paths, prompt=None, name=None):
    name = name or f"{bug}-{arm}-{i}"
    cmd = claude_cmd(bug, arm, truth, model, frame_paths, prompt)
    (raw_dir / f"{name}.cmd.txt").write_text(shlex.join(cmd) + "\n")
    # An empty working folder outside the repo, so no project CLAUDE.md or settings load.
    with tempfile.TemporaryDirectory(prefix="rec-tokens-") as cwd:
        p = subprocess.run(bounded(cmd, RUN_TIMEOUT_S), cwd=cwd, text=True,
                           capture_output=True, stdin=subprocess.DEVNULL)
    (raw_dir / f"{name}.jsonl").write_text(p.stdout)
    if p.stderr:
        (raw_dir / f"{name}.stderr.txt").write_text(p.stderr)
    parsed = parse_stream(p.stdout) or {
        "answer": "", "is_error": True, "subtype": f"no result (exit {p.returncode})",
        "tokens": 0, "cost_usd": 0, "duration_ms": 0, "tool_calls": 0, "tools": [],
    }
    parsed.update({"bug": bug, "arm": arm, "run": i, "exit": p.returncode})
    (raw_dir / f"{name}.json").write_text(json.dumps(parsed, indent=2))
    return parsed


def when_text(rec):
    lo, hi = rec["window_s"]
    if lo == hi:
        return f"about {lo:.1f} s"
    return f"from about {lo:.1f} s to {hi:.1f} s (the wrong value is on screen that whole time)"


def grade(run, truth, grader_model, raw_dir):
    rec = truth[run["bug"]]
    name = f"{run['bug']}-{run['arm']}-{run['run']}"
    prompt = GRADER_PROMPT.format(prompt=PROMPT, describe=rec["describe"],
                                  when=when_text(rec), answer=run.get("answer", ""))
    cmd = ["claude", "-p", prompt, "--output-format", "json", "--no-session-persistence",
           "--setting-sources", "project", "--disable-slash-commands", "--strict-mcp-config",
           "--tools", ""]
    if grader_model:
        cmd += ["--model", grader_model]
    g = {"found": False, "start_s": None, "end_s": None, "reason": "no answer"}
    if run.get("answer"):
        with tempfile.TemporaryDirectory(prefix="rec-tokens-grade-") as cwd:
            p = subprocess.run(bounded(cmd, 300), cwd=cwd, text=True, capture_output=True,
                               stdin=subprocess.DEVNULL)
        try:
            text = json.loads(p.stdout).get("result", "")
            g = json.loads(re.search(r"\{.*\}", text, re.S).group(0))
        except Exception as e:  # noqa: BLE001 - a broken grade is recorded, not fatal
            g = {"found": False, "start_s": None, "end_s": None,
                 "reason": f"grader output unreadable: {e}", "raw": p.stdout[-2000:]}
    lo, hi = rec["window_s"]
    s, e = g.get("start_s"), g.get("end_s")
    if s is not None and e is None:
        e = s
    if e is not None and s is None:
        s = e
    on_time = False
    if s is not None:
        s, e = float(s), float(e)
        # The reported moment or range must touch the known window (with 0.5 s slack on each
        # side) and be no wider than the window plus 1 s, so "somewhere in 0-7 s" fails.
        on_time = (s <= hi + TIME_SLACK_S and e >= lo - TIME_SLACK_S
                   and (e - s) <= (hi - lo) + 2 * TIME_SLACK_S)
    g.update({"on_time": on_time, "correct": bool(g.get("found")) and on_time,
              "known_time_s": rec["known_time_s"], "window_s": rec["window_s"]})
    (raw_dir / f"{name}.grade.json").write_text(json.dumps(g, indent=2))
    return g


# ---------------------------------------------------------------- fixed overhead

def run_baselines(arms, truth, model, raw_dir, runs, jobs):
    """Each arm's fixed overhead: a no-op prompt with the arm's own flags (same tools, same
    MCP server, B's and A's --add-dir), so it pays for the system prompt and tool definitions
    and nothing else. Returns {arm: {"tokens": mean, "runs": [...]}}."""
    bug = BUGS[0]
    jobs_list = [(a, i) for a in arms for i in range(1, runs + 1)]

    def job(t):
        a, i = t
        r = run_one(bug, a, i, truth, model, raw_dir, None, prompt=BASELINE_PROMPT,
                    name=f"baseline-{a}-{i}")
        print(f"baseline-{a}-{i}: {r.get('tokens', 0)} tokens, {r.get('tool_calls', 0)} "
              f"tool calls, {r.get('subtype')}", flush=True)
        return r

    with cf.ThreadPoolExecutor(max_workers=max(1, jobs)) as ex:
        rows = list(ex.map(job, jobs_list))
    out = {}
    for a in arms:
        rs = [r for r in rows if r["arm"] == a and not r.get("is_error")]
        out[a] = {"tokens": mean(r["tokens"] for r in rs), "n": len(rs),
                  "runs": [{k: r.get(k) for k in ("tokens", "input_tokens",
                            "cache_creation_tokens", "cache_read_tokens", "output_tokens",
                            "num_turns", "tool_calls", "answer")} for r in rs]}
    return out


def load_reused(src, arms_to_take, bugs):
    """Graded rows of `arms_to_take` from an earlier results dir, plus its baselines."""
    src = Path(src)
    rows = []
    for p in sorted((src / "raw").glob("*-[ABC]-*.json")):
        if p.name.endswith(".grade.json") or p.name.startswith("baseline-"):
            continue
        r = json.loads(p.read_text())
        if r["arm"] not in arms_to_take or r["bug"] not in bugs:
            continue
        g = p.with_name(p.name[:-len(".json")] + ".grade.json")
        if not g.exists():
            raise SystemExit(f"{p} has no grade; regrade {src} first")
        r["grade"] = json.loads(g.read_text())
        r["reused_from"] = src.name
        rows.append(r)
    base = src / "baseline.json"
    return rows, (json.loads(base.read_text()) if base.exists() else {})


# ---------------------------------------------------------------- reporting

def mean(xs):
    xs = list(xs)
    return sum(xs) / len(xs) if xs else 0.0


def verdict(b, table, key):
    """The owner's pass mark for bug `b`, on mean `key` tokens ("tokens" or "net")."""
    c = table.get((b, "C"))
    others = [table[(b, a)] for a in ("A", "B") if (b, a) in table]
    if c is None or not others:
        return (None, "C or both baselines missing")
    rate = lambda t: t["correct"] / t["n"]  # noqa: E731
    as_often = all(rate(c) >= rate(o) for o in others) and c["correct"] > 0
    finders = [o for o in others if o["correct"] > 0]
    counts = ", ".join(f"{a} {table[(b, a)]['correct']}/{table[(b, a)]['n']}"
                       for a in ("A", "B") if (b, a) in table)
    if not finders:
        return (as_often, f"C {c['correct']}/{c['n']}; neither A nor B found it, so no token bar")
    cheapest = min(o[key] for o in finders)
    cheap = cheapest > 0 and c[key] <= 0.5 * cheapest
    ratio = f"{c[key] / cheapest:.0%}" if cheapest > 0 else "n/a"
    why = (f"C {c['correct']}/{c['n']} vs {counts}; C {c[key]:.0f} vs cheapest finder "
           f"{cheapest:.0f} ({ratio}; bar {0.5 * cheapest:.0f})")
    return (as_often and cheap, why)


def summarize(rows, bugs, arms, baseline=None):
    baseline = baseline or {}
    table, verdicts, net_verdicts = {}, {}, {}
    for b in bugs:
        for a in arms:
            rs = [r for r in rows if r["bug"] == b and r["arm"] == a]
            if not rs:
                continue
            table[(b, a)] = {
                "n": len(rs),
                "found": sum(bool(r["grade"].get("found")) for r in rs),
                "on_time": sum(bool(r["grade"].get("on_time")) for r in rs),
                "correct": sum(bool(r["grade"].get("correct")) for r in rs),
                "tokens": mean(r.get("tokens", 0) for r in rs),
                "cost_usd": mean(r.get("cost_usd", 0) for r in rs),
                "duration_s": mean(r.get("duration_ms", 0) / 1000 for r in rs),
                "tool_calls": mean(r.get("tool_calls", 0) for r in rs),
                "errors": sum(bool(r.get("is_error")) for r in rs),
                "tokens_min": min(r.get("tokens", 0) for r in rs),
                "tokens_max": max(r.get("tokens", 0) for r in rs),
                "baseline": (baseline.get(a) or {}).get("tokens"),
                "reused_from": rs[0].get("reused_from"),
            }
            t = table[(b, a)]
            t["net"] = t["tokens"] - (t["baseline"] or 0)
        verdicts[b] = verdict(b, table, "tokens")
        if baseline:
            net_verdicts[b] = verdict(b, table, "net")
    return table, verdicts, net_verdicts


def report(rows, bugs, arms, meta, baseline=None):
    table, verdicts, net_verdicts = summarize(rows, bugs, arms, baseline)
    lines = ["| Bug | Arm | Found | On time | Correct | Tokens (mean) | Tokens min–max "
             "| Net of fixed overhead (mean) | Cost $ (mean) | Time s (mean) "
             "| Tool calls (mean) | Errors | Source |",
             "|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for (b, a), t in table.items():
        net = f"{t['net']:.0f}" if t["baseline"] is not None else "n/a"
        src = f"reused {t['reused_from']}" if t.get("reused_from") else "this run"
        lines.append(f"| {b} | {a} | {t['found']}/{t['n']} | {t['on_time']}/{t['n']} "
                     f"| {t['correct']}/{t['n']} | {t['tokens']:.0f} "
                     f"| {t['tokens_min']}–{t['tokens_max']} | {net} | {t['cost_usd']:.4f} "
                     f"| {t['duration_s']:.1f} | {t['tool_calls']:.1f} | {t['errors']} | {src} |")
    lines.append("")
    if baseline:
        lines.append("Fixed overhead per `claude -p` call (no-op prompt, the arm's own flags): " +
                     "; ".join(f"{a} {v['tokens']:.0f} tokens (n={v['n']})"
                               for a, v in sorted(baseline.items())) + ".")
        lines.append("")
    ok = [v[0] for v in verdicts.values()]
    overall = "PASS" if ok and all(v is True for v in ok) else "FAIL"
    lines.append("**Verdict on the pass mark as written** (total tokens):")
    lines.append("")
    for b, (v, why) in verdicts.items():
        lines.append(f"- **{b}**: {'PASS' if v else 'FAIL'} ({why})")
    lines.append("")
    lines.append(f"**Overall: {overall}** (pass mark: C finds every bug at least as often as A "
                 f"and B, with at least 50% fewer tokens than the cheapest arm that found it)")
    net_overall = None
    if net_verdicts:
        nok = [v[0] for v in net_verdicts.values()]
        net_overall = "PASS" if nok and all(v is True for v in nok) else "FAIL"
        lines.append("")
        lines.append("**Second verdict, on net tokens** (not the owner's pass mark: the same rule "
                     "on tokens minus each arm's fixed overhead):")
        lines.append("")
        for b, (v, why) in net_verdicts.items():
            lines.append(f"- **{b}** (net): {'PASS' if v else 'FAIL'} ({why})")
        lines.append("")
        lines.append(f"**Overall on net tokens: {net_overall}**")
    md = "\n".join(lines)
    reuse = f" A/B reused from {meta['reuse']}." if meta.get("reuse") else ""
    header = (f"# Recording token test, {meta['stamp']}\n\n"
              f"Prompt: `{PROMPT}`\n\nModel: {meta.get('model') or 'default'}; grader: "
              f"{meta.get('grader_model') or 'default'}; runs per arm: {meta['runs']}.{reuse}\n\n")
    return header + md + "\n", overall, net_overall, table, verdicts, net_verdicts


# ---------------------------------------------------------------- history and compare

def git_commit():
    """Short HEAD hash, with +dirty when tracked files differ (the run used uncommitted code)."""
    try:
        h = subprocess.run(["git", "-C", str(REPO), "rev-parse", "--short", "HEAD"], text=True,
                           capture_output=True, check=True).stdout.strip()
        d = subprocess.run(["git", "-C", str(REPO), "status", "--porcelain",
                            "--untracked-files=no"], text=True, capture_output=True).stdout.strip()
        return h + ("+dirty" if d else "")
    except Exception:  # noqa: BLE001
        return "unknown"


def summary_from_results(res_dir, commit, fixtures, note=""):
    """The small history record of one run, from its results.json: numbers only, no raw output."""
    res = json.loads((Path(res_dir) / "results.json").read_text())
    meta = res["meta"]
    rows = res["runs"]
    own = [r for r in rows if not r.get("reused_from")]
    models = sorted({m for r in (own or rows) for m in r.get("models", [])})
    table = []
    for t in res["table"]:
        rs = [r for r in rows if r["bug"] == t["bug"] and r["arm"] == t["arm"]]
        toks = [r.get("tokens", 0) for r in rs]
        base = t.get("baseline")
        table.append({
            "bug": t["bug"], "arm": t["arm"], "n": t["n"], "found": t["found"],
            "on_time": t["on_time"], "correct": t["correct"],
            "tokens_mean": round(t["tokens"], 1),
            "tokens_min": t.get("tokens_min", min(toks) if toks else 0),
            "tokens_max": t.get("tokens_max", max(toks) if toks else 0),
            "cost_usd": round(t["cost_usd"], 4), "duration_s": round(t["duration_s"], 1),
            "tool_calls": round(t["tool_calls"], 1), "errors": t.get("errors", 0),
            "baseline_tokens": None if base is None else round(base, 1),
            "net_tokens_mean": None if base is None else round(t["tokens"] - base, 1),
            "reused_from": t.get("reused_from"),
        })
    return {
        "stamp": meta["stamp"], "commit": commit, "model": ", ".join(models) or "unknown",
        "grader_model": meta.get("grader_model") or "same as model",
        "fixtures": fixtures, "arms": sorted({t["arm"] for t in table}),
        "arms_run": meta["arms"], "runs_per_arm": meta["runs"],
        "reuse": Path(meta["reuse"]).name if meta.get("reuse") else None,
        "overall": res["overall"], "overall_net": res.get("overall_net"),
        "verdicts": {b: {"pass": v["pass"], "why": v["why"]} for b, v in res["verdicts"].items()},
        "verdicts_net": {b: {"pass": v["pass"], "why": v["why"]}
                         for b, v in (res.get("verdicts_net") or {}).items()},
        "table": table, "note": note,
    }


def write_history(res_dir, commit, fixtures, note=""):
    HISTORY.mkdir(exist_ok=True)
    out = HISTORY / f"{Path(res_dir).name.split('_baseline')[0]}.json"
    if out.exists():
        # A regrade keeps what the first write recorded about the run.
        old = json.loads(out.read_text())
        commit, fixtures, note = old["commit"], old["fixtures"], note or old.get("note", "")
    out.write_text(json.dumps(summary_from_results(res_dir, commit, fixtures, note),
                              indent=2) + "\n")
    return out


def load_history():
    return [json.loads(p.read_text()) for p in sorted(HISTORY.glob("*.json"))]


def find_run(hist, ref):
    """A history record by stamp, unique prefix or substring (e.g. 14-37-28), or a file path."""
    if Path(ref).is_file():
        return json.loads(Path(ref).read_text())
    hits = [h for h in hist if h["stamp"] == ref] or [h for h in hist if ref in h["stamp"]]
    if len(hits) != 1:
        raise SystemExit(f"{ref!r} matches {len(hits)} runs in {HISTORY}: "
                         + ", ".join(h["stamp"] for h in hist))
    return hits[0]


def bar_for(bug, tab):
    """The pass mark's token bar for `bug`: half the mean of the cheapest of A and B that
    found it at least once (None when neither did). `tab` is {(bug, arm): row}."""
    finders = [tab[(bug, a)]["tokens_mean"] for a in ("A", "B")
               if (bug, a) in tab and tab[(bug, a)]["correct"] > 0]
    return 0.5 * min(finders) if finders else None


def compare(a, b, out=print):
    """Print run b (new) against run a (old), per bug and arm."""
    flags = []
    if a["model"] != b["model"]:
        flags.append(f"MODEL DIFFERS: {a['model']} -> {b['model']}")
    if a["fixtures"] != b["fixtures"]:
        flags.append(f"FIXTURES DIFFER: {a['fixtures']} -> {b['fixtures']}; "
                     "the numbers are not comparable")
    for r in (a, b):
        if r["reuse"]:
            flags.append(f"{r['stamp']}: arms not run in it are reused from {r['reuse']}")
    out(f"old: {a['stamp']}  commit {a['commit']}  model {a['model']}  fixtures {a['fixtures']}"
        f"  ({a['overall']})")
    out(f"new: {b['stamp']}  commit {b['commit']}  model {b['model']}  fixtures {b['fixtures']}"
        f"  ({b['overall']})")
    for f in flags:
        out(f"!! {f}")
    out("")
    ta = {(t["bug"], t["arm"]): t for t in a["table"]}
    tb = {(t["bug"], t["arm"]): t for t in b["table"]}
    hdr = (f"{'bug':7}{'arm':4}{'correct old>new':17}{'mean tokens old>new':25}"
           f"{'delta':>11}{'delta %':>9}{'bar':>9}  verdict")
    out(hdr)
    out("-" * len(hdr))
    for bug in dict.fromkeys(t["bug"] for t in b["table"]):
        for arm in ("A", "B", "C"):
            n, o = tb.get((bug, arm)), ta.get((bug, arm))
            if n is None:
                continue
            cor = f"{o['correct']}/{o['n']}>" if o else "-->"
            cor += f"{n['correct']}/{n['n']}"
            if o:
                d = n["tokens_mean"] - o["tokens_mean"]
                pct = f"{d / o['tokens_mean']:+.0%}" if o["tokens_mean"] else "n/a"
                tok = f"{o['tokens_mean']:.0f}>{n['tokens_mean']:.0f}"
                dd = f"{d:+.0f}"
            else:
                tok, dd, pct = f"-->{n['tokens_mean']:.0f}", "n/a", "n/a"
            bar = verdict_s = ""
            if arm == "C":
                bv = bar_for(bug, tb)
                bar = f"{bv:.0f}" if bv is not None else "n/a"
                v = verdict(bug, {k: {"correct": t["correct"], "n": t["n"],
                                      "tokens": t["tokens_mean"], "net": t["tokens_mean"]}
                                  for k, t in tb.items()}, "tokens")[0]
                verdict_s = {True: "PASS", False: "FAIL", None: "n/a"}[v]
            out(f"{bug:7}{arm:4}{cor:17}{tok:25}{dd:>11}{pct:>9}{bar:>9}  {verdict_s}")
    out("")
    out(f"overall: {a['overall']} -> {b['overall']}")
    for r, label in ((a, "old"), (b, "new")):
        if r.get("note"):
            out(f"note ({label}): {r['note']}")


def cmd_compare(refs):
    hist = [h for h in load_history()]
    if not hist:
        raise SystemExit(f"no history in {HISTORY}")
    if len(refs) == 2:
        a, b = find_run(hist, refs[0]), find_run(hist, refs[1])
    else:
        b = find_run(hist, refs[0]) if refs else hist[-1]
        before = [h for h in hist if h["stamp"] < b["stamp"] and "C" in h["arms_run"]]
        same = [h for h in before if h["model"] == b["model"] and h["fixtures"] == b["fixtures"]]
        pick = same or before
        if not pick:
            raise SystemExit(f"no earlier run to compare {b['stamp']} with")
        a = pick[-1]
        if not same:
            print("(no earlier run with the same model and fixtures; comparing with the "
                  "latest earlier one)\n")
    compare(a, b)


# ---------------------------------------------------------------- main

def build():
    subprocess.run(["perl", "-e", "alarm 1200; exec @ARGV", "cargo", "build", "--examples",
                    "--manifest-path", str(TAURI / "Cargo.toml")], check=True,
                   env={**os.environ, "PATH": CARGO_PATH})


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "compare":
        cp = argparse.ArgumentParser(prog="run.py compare", description=(
            "Print run B against run A, per bug and arm. Default: the latest run against the "
            "previous comparable one (same model and fixtures, arm C run). A and B are stamps "
            "or parts of them (14-37-28), or paths of history files."))
        cp.add_argument("run", nargs="*", help="A (old) and B (new); one: B against its predecessor")
        cmd_compare(cp.parse_args(sys.argv[2:]).run)
        return
    if len(sys.argv) > 1 and sys.argv[1] == "history":
        hp = argparse.ArgumentParser(prog="run.py history", description=(
            "Write history/<stamp>.json for an existing results dir (a backfill; runs do "
            "this by themselves)."))
        hp.add_argument("results_dir")
        hp.add_argument("--commit", default="unknown")
        hp.add_argument("--fixtures", default=DEFAULT_FIXTURES)
        hp.add_argument("--note", default="")
        h = hp.parse_args(sys.argv[2:])
        print(write_history(h.results_dir, h.commit, h.fixtures, h.note))
        return
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--dry-run", action="store_true", help="print the planned runs and exit")
    ap.add_argument("--bugs", default=",".join(BUGS))
    ap.add_argument("--arms", default=",".join(ARMS))
    ap.add_argument("--runs", type=int, default=RUNS)
    ap.add_argument("--jobs", type=int, default=3, help="runs in parallel")
    ap.add_argument("--model", default=None, help="model for the arms (default: claude's)")
    ap.add_argument("--grader-model", default=None)
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--no-grade", action="store_true",
                    help="run the arms and save their numbers, but skip grading (plumbing checks)")
    ap.add_argument("--regrade", metavar="RESULTS_DIR", help="grade and report an earlier run again")
    ap.add_argument("--reuse", metavar="RESULTS_DIR",
                    help="take the graded rows of every arm not in --arms (and the baselines, "
                         "if it has them) from an earlier run, e.g. --arms C --reuse <dir>")
    ap.add_argument("--baseline-runs", type=int, default=BASELINE_RUNS,
                    help="no-op runs per arm to measure its fixed overhead (0: skip)")
    ap.add_argument("--baseline-only", action="store_true",
                    help="measure the fixed overhead of every arm and exit")
    ap.add_argument("--fixtures", default=DEFAULT_FIXTURES,
                    help="fixtures/<name> to run on (default %(default)s)")
    ap.add_argument("--note", default="", help="one line for the history record of this run")
    ap.add_argument("--no-history", action="store_true",
                    help="don't write history/<stamp>.json at the end")
    args = ap.parse_args()
    src_fixtures = set_fixtures(args.fixtures)
    bugs = [b for b in args.bugs.split(",") if b]
    arms = [a for a in args.arms.split(",") if a]
    runs = plan(bugs, arms, args.runs)

    if args.dry_run:
        truth = load_truth(required=False)
        for b, a, i in runs:
            cmd = bounded(claude_cmd(b, a, truth, args.model), RUN_TIMEOUT_S)
            # One line per run: the prompt (which has line breaks) JSON-quoted, then the rest.
            k = cmd.index("-p") + 1
            rest = shlex.join(cmd[:k] + ["<PROMPT>"] + cmd[k + 1:])
            print(f"{b:6} {a} run {i}: PROMPT={json.dumps(cmd[k])} :: {rest}")
        print(f"{len(runs)} runs", file=sys.stderr)
        return

    truth = load_truth()
    stage_fixtures(src_fixtures)
    prepare_videos(truth)
    baseline, reused = {}, []
    if args.baseline_only:
        if not args.no_build:
            build()
        stamp = dt.datetime.now().strftime("%Y-%m-%d_%H-%M-%S")
        res_dir = OUT / "results" / f"{stamp}_baseline"
        (res_dir / "raw").mkdir(parents=True)
        baseline = run_baselines(arms, truth, args.model, res_dir / "raw", max(1, args.baseline_runs),
                                 args.jobs)
        (res_dir / "baseline.json").write_text(json.dumps(baseline, indent=2))
        for a, v in baseline.items():
            print(f"{a}: {v['tokens']:.0f} tokens (n={v['n']})")
        print(f"Baselines: {res_dir}")
        return
    if args.regrade:
        res_dir = Path(args.regrade)
        meta = json.loads((res_dir / "meta.json").read_text())
        raw_dir = res_dir / "raw"
        rows = [json.loads(p.read_text()) for p in sorted(raw_dir.glob("*-[ABC]-*.json"))
                if not p.name.endswith(".grade.json") and not p.name.startswith("baseline-")]
        if (res_dir / "baseline.json").exists():
            baseline = json.loads((res_dir / "baseline.json").read_text())
        if meta.get("reuse"):
            # Reused rows keep their grades; only this run's rows are graded again.
            reused, _ = load_reused(meta["reuse"], set(ARMS) - set(meta["arms"]), BUGS)
        bugs = [b for b in BUGS if any(r["bug"] == b for r in rows + reused)]
        arms = [a for a in ARMS if any(r["arm"] == a for r in rows + reused)]
    else:
        if not args.no_build:
            build()
        stamp = dt.datetime.now().strftime("%Y-%m-%d_%H-%M-%S")
        res_dir = OUT / "results" / stamp
        raw_dir = res_dir / "raw"
        raw_dir.mkdir(parents=True)
        meta = {"stamp": stamp, "model": args.model, "grader_model": args.grader_model,
                "runs": args.runs, "bugs": bugs, "arms": arms, "prompt": PROMPT,
                "truth": {b: truth[b] for b in bugs},
                "reuse": str(Path(args.reuse).resolve()) if args.reuse else None}
        (res_dir / "meta.json").write_text(json.dumps(meta, indent=2))
        if args.reuse:
            reused, baseline = load_reused(args.reuse, set(ARMS) - set(arms), bugs)
        # Fixed overhead of every arm in the table that the reused dir did not measure.
        want = [a for a in ARMS if a in arms or any(r["arm"] == a for r in reused)]
        missing = [a for a in want if a not in baseline]
        if missing and args.baseline_runs > 0:
            baseline.update(run_baselines(missing, truth, args.model, raw_dir,
                                          args.baseline_runs, args.jobs))
        (res_dir / "baseline.json").write_text(json.dumps(baseline, indent=2))
        frame_paths = {}
        if "B" in arms:
            for b in bugs:
                shutil.rmtree(frames_dir(b), ignore_errors=True)
                frame_paths[b] = frames_1fps.frames(truth[b]["video"], frames_dir(b))
        lock = threading.Lock()
        rows = []

        def job(t):
            b, a, i = t
            r = run_one(b, a, i, truth, args.model, raw_dir, frame_paths.get(b))
            with lock:
                print(f"{b}-{a}-{i}: {r.get('tokens', 0)} tokens, ${r.get('cost_usd', 0):.4f}, "
                      f"{r.get('tool_calls', 0)} tool calls, {r.get('subtype')}", flush=True)
            return r

        with cf.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as ex:
            rows = list(ex.map(job, runs))

    if args.no_grade:
        (res_dir / "runs.json").write_text(json.dumps(rows, indent=2))
        print(f"Not graded. Runs: {res_dir}")
        return
    with cf.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as ex:
        grades = list(ex.map(lambda r: grade(r, truth, meta.get("grader_model"), raw_dir), rows))
    for r, g in zip(rows, grades):
        r["grade"] = g
    rows = rows + reused
    all_arms = [a for a in ARMS if any(r["arm"] == a for r in rows)]
    md, overall, net_overall, table, verdicts, net_verdicts = report(rows, bugs, all_arms, meta,
                                                                     baseline)
    (res_dir / "results.md").write_text(md)
    (res_dir / "results.json").write_text(json.dumps({
        "meta": meta, "overall": overall, "overall_net": net_overall, "baseline": baseline,
        "table": [{"bug": b, "arm": a, **t} for (b, a), t in table.items()],
        "verdicts": {b: {"pass": v, "why": w} for b, (v, w) in verdicts.items()},
        "verdicts_net": {b: {"pass": v, "why": w} for b, (v, w) in net_verdicts.items()},
        "runs": rows,
    }, indent=2))
    print(md)
    print(f"Results: {res_dir}")
    if not args.no_history:
        h = write_history(res_dir, git_commit(), FIXTURES_VERSION, args.note)
        print(f"History: {h}")


if __name__ == "__main__":
    main()
