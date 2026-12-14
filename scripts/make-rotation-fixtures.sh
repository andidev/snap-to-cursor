#!/usr/bin/env bash
# Regenerates the phone-style rotated videos in apps/desktop/src-tauri/tests/fixtures/: the same
# 3 s 640x360 H.264 test pattern stored landscape, with a display rotation as a phone writes it.
#   portrait-90.mov   rotated 90 degrees (displays 360x640)
#   portrait-270.mov  rotated -90 degrees (displays 360x640)
#   upside-down.mov   rotated 180 degrees (displays 640x360, turned over)
# Needs ffmpeg (any platform).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/apps/desktop/src-tauri/tests/fixtures"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

ffmpeg -hide_banner -loglevel error -y -f lavfi -i testsrc=size=640x360:rate=30 -t 3 \
  -c:v libx264 -pix_fmt yuv420p "$WORK/land.mp4"
for pair in 90:portrait-90 -90:portrait-270 180:upside-down; do
  ffmpeg -hide_banner -loglevel error -y -display_rotation "${pair%%:*}" -i "$WORK/land.mp4" \
    -c copy "$OUT/${pair#*:}.mov"
done
