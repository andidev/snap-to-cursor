#!/usr/bin/env bash
# Maps SnapToCursor's WebKitWebProcesses to its windows, on Linux.
#
#   scripts/perf/linux-map-web-processes.sh <path to snaptocursor> <out dir>
#
# WebKitGTK gives no pid per web view, so this starts the app with SNAPTOCURSOR_PERF_PIDS=1
# (src/perf_pids.rs logs `perf-pids failed <window>` when a window's web process ends), waits
# 30 s like S1, then ends the web processes one at a time and reads which window reported it.
# Web processes are named by their first argument, as in summarize.mjs. Writes
# <out>/web-process-map.csv. The app's pages are dead afterwards: it quits the app at the end.
# Run inside the desktop session, with no other SnapToCursor running.
set -euo pipefail
EXE=$(readlink -f "$1"); OUT=$2
mkdir -p "$OUT"
LOG=$OUT/map-app.log
if pgrep -x snaptocursor >/dev/null; then echo "another SnapToCursor is running: quit it first" >&2; exit 1; fi
SNAPTOCURSOR_PERF_PIDS=1 systemd-run --user --scope --quiet --unit="app-gnome-SnapToCursorMap-$RANDOM" \
  --setenv=SNAPTOCURSOR_PERF_PIDS=1 "$EXE" >"$LOG" 2>&1 </dev/null &
sleep 30
MAIN=$(pgrep -x -f "$EXE" | head -1)
echo "process,pid,windows" >"$OUT/web-process-map.csv"
for pid in $(cat /proc/"$MAIN"/task/*/children); do
  [[ $(cat /proc/"$pid"/comm) == WebKitWebProces* ]] || continue
  name="WebKitWebProcess $(tr '\0' ' ' </proc/"$pid"/cmdline | awk '{print $2}')"
  before=$(grep -c '^perf-pids failed ' "$LOG" || true)
  kill "$pid"; sleep 3
  wins=$(grep '^perf-pids failed ' "$LOG" | tail -n +"$((before + 1))" | awk '{print $3}' | tr '\n' ' ')
  echo "$name ($pid): ${wins:-none}"
  echo "$name,$pid,${wins% }" >>"$OUT/web-process-map.csv"
done
kill "$MAIN"
