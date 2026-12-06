#!/usr/bin/env bash
# Measures SnapToCursor's memory and CPU on macOS across scenarios S1–S9
# (docs/perf/README.md). Needs an unlocked Mac with lit displays, and nobody using it
# for about 20 minutes per run.
#
#   scripts/perf/mac-baseline.sh <path to SnapToCursor.app> <run number> > run.tsv
#
# Output (TSV): scenario, pid, name, footprint_mb, cpu_pct (over a 10 s window).
#
# With PERF_DETAIL=<dir>: the app logs which page process serves each window to <dir>/pids.log,
# each reading also saves `footprint` (memory by category) of every page process to
# <dir>/<scenario>-<pid>.txt, and the run stops after S7.
set -euo pipefail

APP="$1"; RUN="$2"
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="${PERF_BIN:-$HERE/.bin}"
mkdir -p "$BIN"
[[ -x "$BIN/mac-procs" ]] || cc -O2 -o "$BIN/mac-procs" "$HERE/mac-procs.c"
[[ -x "$BIN/mac-input" ]] || swiftc -O -o "$BIN/mac-input" "$HERE/mac-input.swift"
IN="$BIN/mac-input"

K_1=18 K_2=19 K_F=3 K_R=15 K_ESC=53 K_RETURN=36

log() { echo "run $RUN: $*" >&2; }
# lsappinfo, not System Events: with a SnapToCursor editor in front (the menu bar said
# SnapToCursor), System Events still named the app that was in front before.
front_pid() { lsappinfo info -only pid "$(lsappinfo front)" | sed -n 's/.*pid = \([0-9]*\).*/\1/p'; }
# Keys that would do harm in another app (Esc, Return, letters) only go to SnapToCursor.
key_to_app() {
  local f; f="$(front_pid)"
  if [[ "$f" != "$PID" ]]; then "$IN" activate "$PID"; f="$(front_pid)"; fi
  if [[ "$f" != "$PID" ]]; then log "front app is pid $f, not SnapToCursor ($PID): stopping"; exit 3; fi
  "$IN" key "$@"
}
# Global shortcuts: SnapToCursor holds them, wherever the keyboard is.
shortcut() { "$IN" key "$1" cmd,shift; }

# Two readings 10 s apart: footprint from the second, CPU from the difference.
sample() {
  local label="$1" a b
  a="$("$BIN/mac-procs" "$PID")"; sleep 10; b="$("$BIN/mac-procs" "$PID")"
  awk -F'\t' -v s="$label" -v r="$RUN" 'NR==FNR { t[$1]=$3; next }
    { cpu = ($1 in t) ? ($3 - t[$1]) / 1e9 / 10 * 100 : 0
      printf "%s\t%s\t%s\t%s\t%.1f\t%.1f\n", r, s, $1, $4, $2 / 1048576, cpu }' \
    <(echo "$a") <(echo "$b")
  if [[ -n "$DETAIL" ]]; then
    echo "$b" | awk -F'\t' '$4 ~ /WebContent|GPU/ {print $1}' | while read -r p; do
      footprint --pid "$p" > "$DETAIL/$label-$p.txt" 2>&1 || true
    done
  fi
  log "$label: $(echo "$b" | awk -F'\t' '{m += $2} END {printf "%.0f MB in %d processes", m/1048576, NR}')"
}

# The main display's centre, in global points.
read -r _ DX DY DW DH _ < <("$IN" displays | head -1)
CX=$((DX + DW / 2)); CY=$((DY + DH / 2))

log "launching $APP"
DETAIL="${PERF_DETAIL:-}"
if [[ -n "$DETAIL" ]]; then
  mkdir -p "$DETAIL"
  # Through `open`, so macOS holds the app (not this shell) responsible for its page processes.
  open --env SNAPTOCURSOR_PERF_PIDS=1 --stderr "$DETAIL/pids.log" "$APP"
else
  open "$APP"
fi
for _ in $(seq 30); do PID="$(pgrep -f "^$APP/Contents/MacOS/snaptocursor" | head -1 || true)"; [[ -n "$PID" ]] && break; sleep 1; done
[[ -n "${PID:-}" ]] || { log "app did not start"; exit 1; }
sleep 30
sample S1_idle

log "S2: settings"
"$APP/Contents/MacOS/snaptocursor" >/dev/null 2>&1 || true   # a second instance shows Settings
sleep 10; sample S2_settings
close_settings() {
  osascript -e "tell application \"System Events\" to tell (first process whose unix id is $PID) to click (first button whose subrole is \"AXCloseButton\") of window 1" >/dev/null
}
close_settings
sleep 10

# One screenshot and one recording, closed again: S3–S6, read only when $1 is 1.
use_cycle() {
  local measure="$1"
  maybe_sample() { if [[ "$measure" == 1 ]]; then sample "$1"; else sleep 10; fi; }
  log "S3: picker"
  "$IN" move "$CX" "$CY"; shortcut "$K_2"; sleep 10; maybe_sample S3_picker

  log "S4: editor with 10 marks"
  "$IN" drag $((CX - 400)) $((CY - 250)) $((CX + 400)) $((CY + 250)); sleep 4
  key_to_app "$K_R"
  for i in $(seq 0 9); do
    x=$((CX - 300 + i * 50)); y=$((CY - 180 + (i % 3) * 60))
    "$IN" drag "$x" "$y" $((x + 60)) $((y + 40))
  done
  sleep 10; maybe_sample S4_editor
  key_to_app "$K_ESC"; sleep 1; key_to_app "$K_ESC"; sleep 1; key_to_app "$K_ESC"
  sleep 10

  log "S5: recording the main display for 15 s+"
  "$IN" move "$CX" "$CY"; shortcut "$K_1"; sleep 4
  key_to_app "$K_F"; sleep 4
  key_to_app "$K_RETURN"; sleep 3
  maybe_sample S5_recording
  sleep 2; shortcut "$K_1"

  log "S6: video editor"
  sleep 10; maybe_sample S6_video_editor
  key_to_app "$K_ESC"; sleep 2
  [[ "$(front_pid)" == "$PID" ]] && key_to_app "$K_ESC" || true
}

use_cycle 1

log "S7: back to idle"
sleep 60; sample S7_idle_after
if [[ -n "$DETAIL" ]]; then
  # Settings once more: how long a window closed earlier takes to open again (pids.log).
  "$APP/Contents/MacOS/snaptocursor" >/dev/null 2>&1 || true
  sleep 5; close_settings; sleep 3
  kill "$PID"; sleep 3; exit 0
fi

# S8: the same use three more times. Climbing per cycle is a leak; level is a cache.
for c in 1 2 3; do
  log "S8: cycle $c"
  use_cycle 0
  sleep 60; sample "S8_after_cycle_$c"
done

log "S9: 5 minutes later"
sleep 300; sample S9_late_idle

log "quitting"
kill "$PID"; sleep 3
