#!/usr/bin/env python3
"""Records the token test's three fixtures with the app's real recording pipeline.

For each bug (#jump, #double, #wrong) it opens fixture/index.html#<bug> in a throwaway
Chrome app window (its own profile under out/, so the owner's browser and tabs are never in
the shot), finds the window's id, and runs the `record_fixture` example: MacRecorder +
RecSession record that window for 7 s while synthetic clicks press the bug's button, then
export the MP4, contact sheet, events and tap into out/captures/rec_<id>/.

Writes out/captures/truth.json: each bug's recording folder, its recorded clicks, and its
known time, counted from when the first click shows in the MP4 itself (the click ring lands a
frame or two after the recorded click; see the README). Times are take time, the same clock as
the MP4 and the MCP overview.

Needs Screen Recording for the terminal's responsible app, and Accessibility for the
synthetic clicks. If a permission prompt appears, read it with scripts/dev/system-alerts.sh;
never click Allow from a script.

usage: python3 scripts/eval/recording-tokens/record_fixtures.py [--only jump,double,wrong]
"""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
TAURI = REPO / "apps/desktop/src-tauri"
OUT = HERE / "out"
CAPTURES = OUT / "captures"
PROFILE = OUT / "chrome-profile"
EXAMPLES = TAURI / "target/debug/examples"
CARGO_PATH = f"/opt/homebrew/opt/rustup/bin:{Path.home()}/.cargo/bin:" + os.environ.get("PATH", "")

TITLE = "Larkspur Goods - Checkout"
WIN_X, WIN_Y, WIN_W, WIN_H = 80, 80, 960, 660
DURATION_MS = 7000
CLICK_AT_MS = 2000

# Page coordinates (CSS px == points) of the button centres; see fixture/index.html.
BUTTONS = {"panel": (164, 116), "order": (164, 196), "coupon": (164, 276)}
HEADER = (620, 28)
# Chrome's app-window title bar (points), measured with `screencapture -l`.
TITLEBAR = 32

# What each bug is, which button shows it, the clicks (ms from the start), and how its known
# time follows from the recorded clicks.
BUGS = {
    "jump": {
        "button": "panel",
        "clicks_ms": [CLICK_AT_MS],
        "describe": "The 'Delivery options' panel does not slide open smoothly: it stays closed "
                    "for about 300 ms after the click, then jumps from 0 to 240 px wide in a "
                    "single frame.",
    },
    "double": {
        "button": "order",
        "clicks_ms": [CLICK_AT_MS, CLICK_AT_MS + 150],
        "describe": "'Place order' was clicked twice quickly and placed the same order twice "
                    "(two identical orders, #1042 and #1043, appear); the button should have "
                    "blocked the second click.",
    },
    "wrong": {
        "button": "coupon",
        "clicks_ms": [CLICK_AT_MS],
        "describe": "After 'Apply coupon SAVE10' the coupon line (-10.00) appears, but the "
                    "Total keeps showing 139.00 (wrong; it should be 129.00) for about 3 s, "
                    "then changes to 129.00.",
    },
}


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, text=True, **kw)


def build():
    run(["perl", "-e", "alarm 1200; exec @ARGV", "cargo", "build", "--examples",
         "--manifest-path", str(TAURI / "Cargo.toml")], env={**os.environ, "PATH": CARGO_PATH})


def chrome_pids():
    """Main Chrome processes started with our profile (not its helpers)."""
    out = subprocess.run(["pgrep", "-f", "--", f"--user-data-dir={PROFILE}"], text=True,
                         capture_output=True).stdout.split()
    pids = []
    for pid in out:
        args = subprocess.run(["ps", "-o", "args=", "-p", pid], text=True,
                              capture_output=True).stdout
        if "--type=" not in args and "Google Chrome" in args:
            pids.append(int(pid))
    return pids


def stop_chrome():
    for pid in chrome_pids():
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    for _ in range(50):
        if not chrome_pids():
            return
        time.sleep(0.2)


def windows(pid):
    out = run(["swift", str(HERE / "windows.swift"), str(pid)], capture_output=True).stdout
    return [json.loads(line) for line in out.splitlines() if line.strip()]


def open_fixture(bug):
    url = (HERE / "fixture/index.html").as_uri() + "#" + bug
    run(["open", "-na", "Google Chrome", "--args", f"--user-data-dir={PROFILE}",
         "--no-first-run", "--no-default-browser-check", "--disable-features=Translate",
         f"--app={url}", f"--window-position={WIN_X},{WIN_Y}",
         f"--window-size={WIN_W},{WIN_H}"])
    deadline = time.time() + 30
    while time.time() < deadline:
        for pid in chrome_pids():
            for w in windows(pid):
                if w["layer"] == 0 and w["title"] == TITLE and w["w"] > 400:
                    time.sleep(1.0)  # let the page paint
                    return pid, w
        time.sleep(0.5)
    raise SystemExit(f"the fixture window for #{bug} did not appear")


def record(bug, pid, win):
    spec = BUGS[bug]
    # The page starts below Chrome's app-window title bar.
    top = win["y"] + TITLEBAR
    left = win["x"]
    bx, by = BUTTONS[spec["button"]]
    cmd = [str(EXAMPLES / "record_fixture"), "--captures", str(CAPTURES),
           "--window-id", str(win["id"]), "--title", TITLE, "--pid", str(pid),
           "--duration-ms", str(DURATION_MS),
           "--prime", f"{left + HEADER[0]},{top + HEADER[1]}"]
    for ms in spec["clicks_ms"]:
        cmd += ["--click", f"{left + bx},{top + by}@{ms}"]
    res = run(["perl", "-e", "alarm 120; exec @ARGV", *cmd], capture_output=True)
    sys.stderr.write(res.stderr)
    return json.loads(res.stdout)



def video_click_time(video, take_click_s, probe_dir):
    """When the first click shows in the video itself (s): the first 30 fps frame, from 1 s
    before the recorded click on, whose JPEG size jumps (the cursor lands on the button and
    the click ring appears). Frames come from the app's own frames_between (frames_1fps)."""
    shutil.rmtree(probe_dir, ignore_errors=True)
    out = run([str(EXAMPLES / "frames_1fps"), str(video), str(probe_dir), "30"],
              capture_output=True).stdout.split()
    sizes = [os.path.getsize(p) for p in out]
    shutil.rmtree(probe_dir, ignore_errors=True)
    start = max(1, int((take_click_s - 1.0) * 30))
    for i in range(start, len(sizes)):
        if abs(sizes[i] - sizes[i - 1]) / sizes[i - 1] > 0.015:
            return i / 30
    raise SystemExit(f"no click found in {video}")


def truth_for(bug, rec):
    media = rec["media"]
    clicks = [c["t_ms"] / 1000 for c in media["clicks"]]
    rec_dir = Path(rec["path"]).parent
    want = len(BUGS[bug]["clicks_ms"])
    if len(clicks) != want:
        raise SystemExit(f"#{bug} recorded {len(clicks)} clicks, expected {want}")
    # Known times are video times (what all three arms see as "when"), measured from the
    # video: the click ring shows a frame or two after the recorded click (see the README).
    vclick = video_click_time(rec_dir / "video.mp4", clicks[0], OUT / "probe")
    gap = clicks[-1] - clicks[0]
    if bug == "jump":
        lo = hi = vclick + 0.30
    elif bug == "double":
        lo = hi = vclick + gap
    else:  # wrong: 139.00 is on screen from the click for 3 s
        lo, hi = vclick, vclick + 3.0
    return {
        "bug": bug,
        "rec_dir": str(rec_dir),
        "rec_name": rec_dir.name,
        "video": str(rec_dir / "video.mp4"),
        "duration_s": media["duration_ms"] / 1000,
        "size": [media["width"], media["height"]],
        "clicks_s": clicks,
        "video_click_s": round(vclick, 3),
        "click_lag_s": round(clicks[0] - vclick, 3),
        "known_time_s": round(lo, 2),
        # Any answer inside [lo - 0.5, hi + 0.5] is on time.
        "window_s": [round(lo, 2), round(hi, 2)],
        "describe": BUGS[bug]["describe"],
        "export": media["export"],
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="jump,double,wrong")
    ap.add_argument("--no-build", action="store_true")
    args = ap.parse_args()
    bugs = [b for b in args.only.split(",") if b]
    if not args.no_build:
        build()
    CAPTURES.mkdir(parents=True, exist_ok=True)
    truth_path = CAPTURES / "truth.json"
    truth = json.loads(truth_path.read_text()) if truth_path.exists() else {}
    for bug in bugs:
        stop_chrome()
        pid, win = open_fixture(bug)
        print(f"#{bug}: window {win['id']} at {win['x']},{win['y']} {win['w']}x{win['h']}",
              file=sys.stderr)
        try:
            rec = record(bug, pid, win)
        finally:
            stop_chrome()
        old = truth.get(bug)
        if old and Path(old["rec_dir"]).exists():
            shutil.rmtree(old["rec_dir"])
        truth[bug] = truth_for(bug, rec)
        print(json.dumps(truth[bug], indent=2))
        truth_path.write_text(json.dumps(truth, indent=2))
    shutil.rmtree(PROFILE, ignore_errors=True)


if __name__ == "__main__":
    main()
