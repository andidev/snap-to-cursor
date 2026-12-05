#!/usr/bin/env python3
"""Token test, arm B: 1 fps stills of a video, through the app's own `frames_between`
(the `frames_1fps` example; no ffmpeg). Prints one JPEG path per line.

usage: python3 scripts/eval/recording-tokens/frames_1fps.py VIDEO OUT_DIR [--fps 1] [--build]
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TAURI = HERE.parents[2] / "apps/desktop/src-tauri"
BIN = TAURI / "target/debug/examples/frames_1fps"
CARGO_PATH = f"/opt/homebrew/opt/rustup/bin:{Path.home()}/.cargo/bin:" + os.environ.get("PATH", "")


def build():
    subprocess.run(["perl", "-e", "alarm 1200; exec @ARGV", "cargo", "build", "--example",
                    "frames_1fps", "--manifest-path", str(TAURI / "Cargo.toml")],
                   check=True, env={**os.environ, "PATH": CARGO_PATH})


def frames(video, out_dir, fps=1.0):
    """Writes the stills and returns their paths, in time order."""
    if not BIN.exists():
        build()
    res = subprocess.run(["perl", "-e", "alarm 300; exec @ARGV", str(BIN), str(video),
                          str(out_dir), str(fps)], check=True, text=True, capture_output=True)
    if res.stderr:
        sys.stderr.write(res.stderr)
    return [line for line in res.stdout.splitlines() if line.strip()]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("video")
    ap.add_argument("out_dir")
    ap.add_argument("--fps", type=float, default=1.0)
    ap.add_argument("--build", action="store_true", help="rebuild the example first")
    a = ap.parse_args()
    if a.build:
        build()
    for p in frames(a.video, a.out_dir, a.fps):
        print(p)


if __name__ == "__main__":
    main()
