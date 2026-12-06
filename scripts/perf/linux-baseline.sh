#!/usr/bin/env bash
# Measures SnapToCursor's memory and CPU on Linux (GNOME) across scenarios S1–S9
# (docs/perf/README.md), with the same steps and timings as scripts/perf/mac-baseline.sh.
#
#   scripts/perf/linux-baseline.sh <path to snaptocursor> <run number> <out dir>
#
# Run it inside the desktop session (DBUS_SESSION_BUS_ADDRESS, WAYLAND_DISPLAY or DISPLAY set),
# with no other SnapToCursor running and nobody using the desktop for about 20 minutes.
# Input goes through Mutter's RemoteDesktop API (linux-input.py), so this is GNOME only; the
# shortcuts reach the app as GNOME custom shortcuts (`snaptocursor --screenshot/--record`) on
# Wayland, or as its own grabs on Xorg. Readings (linux-readings.sh) go to <out>/groups.csv
# and <out>/procs.csv. The app is started in a systemd scope as GNOME autostart would.
set -euo pipefail
EXE=$(readlink -f "$1"); RUN=$2; OUT=$3
HERE="$(cd "$(dirname "$0")" && pwd)"
IN="python3 $HERE/linux-input.py"
mkdir -p "$OUT"
export APP_EXE=$EXE

log() { echo "run $RUN: $*" >&2; }
sample() {
  "$HERE/linux-readings.sh" "$1" "$RUN" "$OUT/groups.csv" "$OUT/procs.csv" \
    | awk -v s="$1" -v r="$RUN" '/ all |webview/ { print "run " r ": " s " " $0 }' >&2
}
shortcut() { $IN chord Alt_L Shift_L "$1"; }   # the default shortcuts on Linux

read -r DX DY DW DH < <($IN screen)
CX=$((DX + DW / 2)); CY=$((DY + DH / 2))

pkill -x -f "$EXE" 2>/dev/null || true
if pgrep -x snaptocursor >/dev/null; then log "another SnapToCursor is running: quit it first"; exit 1; fi
sleep 3
log "launching $EXE"
systemd-run --user --scope --quiet --unit="app-gnome-SnapToCursorPerf-$RANDOM" "$EXE" \
  >/tmp/perf-snaptocursor.log 2>&1 </dev/null &
sleep 30
sample S1_idle

log "S2: settings"
"$EXE" >/dev/null 2>&1 || true   # a second instance shows Settings
sleep 10; sample S2_settings
$IN chord Alt_L F4               # Settings has the keyboard after it was shown
sleep 10

use_cycle() {
  local measure=$1
  maybe_sample() { if [[ $measure == 1 ]]; then sample "$1"; else sleep 10; fi; }
  log "S3: picker"
  $IN move "$CX" "$CY"; shortcut 2; sleep 10; maybe_sample S3_picker

  log "S4: editor with 10 marks"
  $IN drag $((CX - 400)) $((CY - 250)) $((CX + 400)) $((CY + 250)); sleep 4
  $IN key r
  for i in $(seq 0 9); do
    x=$((CX - 300 + i * 50)); y=$((CY - 180 + (i % 3) * 60))
    $IN drag "$x" "$y" $((x + 60)) $((y + 40))
  done
  sleep 10; maybe_sample S4_editor
  $IN key Escape; sleep 1; $IN key Escape; sleep 1; $IN key Escape
  sleep 10

  log "S5: recording the main display for 15 s+"
  $IN move "$CX" "$CY"; shortcut 1; sleep 4
  $IN key f; sleep 4
  $IN key Return; sleep 3
  maybe_sample S5_recording
  sleep 2; shortcut 1

  log "S6: video editor"
  sleep 10; maybe_sample S6_video_editor
  $IN key Escape; sleep 2
  $IN key Escape
}

use_cycle 1

log "S7: back to idle"
sleep 60; sample S7_idle_after

for c in 1 2 3; do
  log "S8: cycle $c"
  use_cycle 0
  sleep 60; sample "S8_after_cycle_$c"
done

log "S9: 5 minutes later"
sleep 300; sample S9_late_idle

log "quitting"
pkill -x -f "$EXE" || pkill -x snaptocursor; sleep 3
