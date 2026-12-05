#!/usr/bin/env python3
"""Token test: does an agent find a UI bug in a screen recording more cheaply through
SnapToCursor's MCP overview (arm C) than through the raw video (A) or 1 fps frames (B)?

For each recording (#jump, #double, #wrong; see record_fixtures.py) and each arm it runs
`claude -p` RUNS times with the same prompt, then a grader `claude -p` marks each answer
found / not found and reads the time it gives, which must be within 0.5 s of the bug's
known time. Writes raw output, grades and a results table under out/results/<stamp>/.

  A  the prompt plus the path of video.mp4; tools Bash (ffmpeg is installed) and Read.
  B  the prompt plus the 1 fps frame paths (frames_1fps, the app's frames_between); Read.
  C  the prompt only; the SnapToCursor MCP server (mcp_eval_stdio: the app's SnapServer)
     with the recording set as latest; no built-in tools.

Pass mark (the owner's): for every bug, C finds it at least as often as A and as B, and
uses at least 50% fewer tokens than the cheapest arm that found it. "Finds" = the grader
says found and the time is within 0.5 s. Tokens = input + cache creation + cache read +
output, as `claude -p` reports them, averaged over the arm's runs.

usage:
  python3 scripts/eval/recording-tokens/run.py --dry-run
  python3 scripts/eval/recording-tokens/run.py [--bugs jump,double,wrong] [--arms A,B,C]
      [--runs 5] [--jobs 3] [--model M] [--grader-model M]
  python3 scripts/eval/recording-tokens/run.py --regrade out/results/<stamp>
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
CAPTURES = OUT / "captures"
TRUTH = CAPTURES / "truth.json"
CARGO_PATH = f"/opt/homebrew/opt/rustup/bin:{Path.home()}/.cargo/bin:" + os.environ.get("PATH", "")

PROMPT = "The user says something in this screen recording looks wrong. What is it, and when?"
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

def load_truth(required=True):
    if TRUTH.exists():
        return json.loads(TRUTH.read_text())
    if required:
        raise SystemExit(f"{TRUTH} is missing: run record_fixtures.py first")
    return {}


def frames_dir(bug):
    return OUT / "frames" / bug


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
    rec = truth.get(bug, {})
    if arm == "A":
        return f"{PROMPT}\n\nThe screen recording: {rec.get('video', f'<video.mp4 of #{bug}>')}"
    if arm == "B":
        if frame_paths is None:
            frame_paths = [str(p) for p in sorted(frames_dir(bug).glob("frame_*.jpg"))]
        paths = frame_paths or [f"<1 fps frames of #{bug}>"]
        return (f"{PROMPT}\n\nThe screen recording, as one frame per second (each file name "
                f"gives the frame's time):\n" + "\n".join(paths))
    return PROMPT


def claude_cmd(bug, arm, truth, model, frame_paths=None):
    cfg = mcp_config(bug, truth, arm)
    cmd = ["claude", "-p", arm_prompt(bug, arm, truth, frame_paths),
           "--output-format", "stream-json", "--verbose",
           "--no-session-persistence", "--setting-sources", "project",
           "--disable-slash-commands",
           "--strict-mcp-config", "--mcp-config", str(cfg),
           "--permission-mode", "dontAsk"]
    rec = truth.get(bug, {})
    if arm == "A":
        cmd += ["--tools", "Bash,Read", "--allowedTools", "Bash,Read",
                "--add-dir", rec.get("rec_dir", f"<rec_dir of #{bug}>")]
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


def run_one(bug, arm, i, truth, model, raw_dir, frame_paths):
    name = f"{bug}-{arm}-{i}"
    cmd = claude_cmd(bug, arm, truth, model, frame_paths)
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


# ---------------------------------------------------------------- reporting

def mean(xs):
    xs = list(xs)
    return sum(xs) / len(xs) if xs else 0.0


def summarize(rows, bugs, arms):
    table, verdicts = {}, {}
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
            }
        c = table.get((b, "C"))
        others = [table[(b, a)] for a in ("A", "B") if (b, a) in table]
        if c is None or not others:
            verdicts[b] = (None, "C or both baselines missing")
            continue
        rate = lambda t: t["correct"] / t["n"]  # noqa: E731
        as_often = all(rate(c) >= rate(o) for o in others) and c["correct"] > 0
        finders = [o for o in others if o["correct"] > 0]
        if finders:
            cheapest = min(o["tokens"] for o in finders)
            cheap = c["tokens"] <= 0.5 * cheapest
            why = (f"C {c['correct']}/{c['n']} vs " +
                   ", ".join(f"{a} {table[(b, a)]['correct']}/{table[(b, a)]['n']}"
                             for a in ("A", "B") if (b, a) in table) +
                   f"; C {c['tokens']:.0f} tokens vs cheapest finder {cheapest:.0f} "
                   f"({c['tokens'] / cheapest:.0%})")
        else:
            cheap = True
            why = (f"C {c['correct']}/{c['n']}; neither A nor B found it, so no token bar")
        verdicts[b] = (as_often and cheap, why)
    return table, verdicts


def report(rows, bugs, arms, meta):
    table, verdicts = summarize(rows, bugs, arms)
    lines = ["| Bug | Arm | Found | On time | Correct | Tokens (mean) | Cost $ (mean) "
             "| Time s (mean) | Tool calls (mean) | Errors |",
             "|---|---|---|---|---|---|---|---|---|---|"]
    for (b, a), t in table.items():
        lines.append(f"| {b} | {a} | {t['found']}/{t['n']} | {t['on_time']}/{t['n']} "
                     f"| {t['correct']}/{t['n']} | {t['tokens']:.0f} | {t['cost_usd']:.4f} "
                     f"| {t['duration_s']:.1f} | {t['tool_calls']:.1f} | {t['errors']} |")
    lines.append("")
    ok = [v[0] for v in verdicts.values()]
    overall = "PASS" if ok and all(v is True for v in ok) else "FAIL"
    for b, (v, why) in verdicts.items():
        lines.append(f"- **{b}**: {'PASS' if v else 'FAIL'} ({why})")
    lines.append("")
    lines.append(f"**Overall: {overall}** (pass mark: C finds every bug at least as often as A "
                 f"and B, with at least 50% fewer tokens than the cheapest arm that found it)")
    md = "\n".join(lines)
    header = (f"# Recording token test, {meta['stamp']}\n\n"
              f"Prompt: `{PROMPT}`\n\nModel: {meta.get('model') or 'default'}; grader: "
              f"{meta.get('grader_model') or 'default'}; runs per arm: {meta['runs']}.\n\n")
    return header + md + "\n", overall, table, verdicts


# ---------------------------------------------------------------- main

def build():
    subprocess.run(["perl", "-e", "alarm 1200; exec @ARGV", "cargo", "build", "--examples",
                    "--manifest-path", str(TAURI / "Cargo.toml")], check=True,
                   env={**os.environ, "PATH": CARGO_PATH})


def main():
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
    args = ap.parse_args()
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
    if args.regrade:
        res_dir = Path(args.regrade)
        meta = json.loads((res_dir / "meta.json").read_text())
        raw_dir = res_dir / "raw"
        rows = [json.loads(p.read_text()) for p in sorted(raw_dir.glob("*-[ABC]-*.json"))
                if not p.name.endswith(".grade.json")]
        bugs = [b for b in BUGS if any(r["bug"] == b for r in rows)]
        arms = [a for a in ARMS if any(r["arm"] == a for r in rows)]
    else:
        if not args.no_build:
            build()
        stamp = dt.datetime.now().strftime("%Y-%m-%d_%H-%M-%S")
        res_dir = OUT / "results" / stamp
        raw_dir = res_dir / "raw"
        raw_dir.mkdir(parents=True)
        meta = {"stamp": stamp, "model": args.model, "grader_model": args.grader_model,
                "runs": args.runs, "bugs": bugs, "arms": arms, "prompt": PROMPT,
                "truth": {b: truth[b] for b in bugs}}
        (res_dir / "meta.json").write_text(json.dumps(meta, indent=2))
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
    md, overall, table, verdicts = report(rows, bugs, arms, meta)
    (res_dir / "results.md").write_text(md)
    (res_dir / "results.json").write_text(json.dumps({
        "meta": meta, "overall": overall,
        "table": [{"bug": b, "arm": a, **t} for (b, a), t in table.items()],
        "verdicts": {b: {"pass": v, "why": w} for b, (v, w) in verdicts.items()},
        "runs": rows,
    }, indent=2))
    print(md)
    print(f"Results: {res_dir}")


if __name__ == "__main__":
    main()
