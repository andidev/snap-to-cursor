#!/usr/bin/env bash
# Checks that each SnapToCursor window that works by keys gets the keyboard back after a
# system prompt closes over it (macOS otherwise hands it to the app from before).
#
#   scripts/dev/prompt-focus-check.sh /path/to/SnapToCursor.app
#
# The app must be running from that path, with Screen Recording allowed and nothing of it open.
# Instead of a real permission prompt, which only the owner answers, it shows a harmless alert
# from the same system process (UserNotificationCenter) that closes by itself. For each window:
# open it, check SnapToCursor is in front, show the alert, check it is in front again, close the
# window with Esc (sent to SnapToCursor's process only, and only while it is in front). Last,
# an alert over Settings that is left open for Finder must leave the keyboard with Finder.
#
# It drives the mouse and keyboard (⌘⇧2, ⌘⇧1, a drag in the middle of the main display) for
# about 30 s: leave the Mac alone meanwhile. Uses the default shortcuts. The running app needs
# Accessibility for posting the keys (Terminal, iTerm or Claude). macOS only. Exit 1 on a FAIL.
set -uo pipefail

if [[ "$(uname)" != Darwin || $# -ne 1 ]]; then
  echo "usage (macOS): scripts/dev/prompt-focus-check.sh /path/to/SnapToCursor.app" >&2
  exit 2
fi
app="$(cd "$1" && pwd)"
src="$(cd "$(dirname "$0")" && pwd)/prompt-focus-check.swift"
bin="${TMPDIR:-/tmp}/snaptocursor-prompt-focus-check-$(shasum "$src" | cut -c1-12)"
if [[ ! -x "$bin" ]]; then
  swiftc -O -o "$bin" "$src" 2>&1 >/dev/null | grep -v '^$' >&2 || true
fi
own=dev.andidev.snaptocursor
pid="$(pgrep -f "$app/Contents/MacOS/snaptocursor" | head -1)"
if [[ -z "$pid" ]]; then
  echo "SnapToCursor isn't running from $app" >&2
  exit 2
fi

front() { lsappinfo info -only bundleID "$(lsappinfo front)" | sed -nE 's/.*bundleID="([^"]*)".*/\1/p'; }
esc() {
  [[ "$(front)" == "$own" ]] || { "$bin" activate "$pid"; sleep 0.6; }
  if [[ "$(front)" == "$own" ]]; then
    "$bin" pidkey "$pid" 53
  else
    echo "  could not bring SnapToCursor forward to close it; close it by hand" >&2
  fi
  sleep 0.8
}
failed=0
trial() {
  sleep 1.2
  local before after
  before="$(front)"
  if [[ "$before" != "$own" ]]; then
    echo "SKIP $1: $before had the keyboard before the alert"
    return
  fi
  "$bin" alert 2
  sleep 1
  after="$(front)"
  if [[ "$after" == "$own" ]]; then
    echo "PASS $1"
  else
    echo "FAIL $1: the keyboard went to $after"
    failed=1
  fi
}
read -r w h <<<"$(osascript -l JavaScript -e 'ObjC.import("AppKit"); const f = $.NSScreen.mainScreen.frame; `${f.size.width} ${f.size.height}`')"
x1=$((${w%.*} / 3)); y1=$((${h%.*} / 3)); x2=$((x1 * 2)); y2=$((y1 * 2))

"$bin" hotkey 19 # ⌘⇧2
trial "screenshot picker"
esc
"$bin" hotkey 19
sleep 1
"$bin" drag "$x1" "$y1" "$x2" "$y2"
trial "screenshot editor"
esc
"$bin" hotkey 18 # ⌘⇧1
sleep 1
"$bin" drag "$x1" "$y1" "$x2" "$y2"
trial "recording ready control"
esc
# A second launch shows Settings (the single-instance plugin).
open -n -a "$app"
trial "Settings"
# A prompt left open for another app (here Finder, as if clicked): that app keeps the keyboard.
"$bin" activate "$pid"
sleep 0.8
if [[ "$(front)" == "$own" ]]; then
  "$bin" alert 3 &
  sleep 1
  "$bin" activate "$(pgrep -x Finder | head -1)"
  sleep 1
  during="$(front)"
  wait
  sleep 0.5
  if [[ "$during" == com.apple.finder && "$(front)" == com.apple.finder ]]; then
    echo "PASS a prompt left open for another app"
  else
    echo "FAIL a prompt left open for another app: $during, then $(front) had the keyboard"
    failed=1
  fi
else
  echo "SKIP a prompt left open for another app: Settings didn't come forward"
fi
osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to click (first button of window \"SnapToCursor Settings\" whose subrole is \"AXCloseButton\")" >/dev/null 2>&1
exit "$failed"
