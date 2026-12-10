#!/usr/bin/env bash
# Prints the text and buttons of system alerts on screen: permission prompts (Screen
# Recording, Microphone, Accessibility), other TCC dialogs and app alerts. For tests and
# checklists, so an agent can see what macOS is asking without a screenshot.
#
#   scripts/dev/system-alerts.sh              # what's on screen now; exit 1 if nothing
#   scripts/dev/system-alerts.sh --wait 10    # wait up to 10 s for an alert to appear
#
# Read-only: it never clicks a button. Answering a prompt is the owner's call.
# Reading the text needs Accessibility for the app running it (Terminal, iTerm or
# Claude); without it the owner and size are still listed. Password fields are never
# read. macOS only.
set -euo pipefail

if [[ "$(uname)" != Darwin ]]; then
  echo "system-alerts.sh: macOS only" >&2
  exit 2
fi
src="$(cd "$(dirname "$0")" && pwd)/system-alerts.swift"
# Compiled once per version of the source and cached, so a run starts at once instead of
# after swift's ~5 s compile, which would miss an alert that comes and goes quickly.
bin="${TMPDIR:-/tmp}/snaptocursor-system-alerts-$(shasum "$src" | cut -c1-12)"
if [[ ! -x "$bin" ]]; then
  swiftc -O -o "$bin" "$src" 2>&1 >/dev/null | grep -v '^$' >&2 || true
fi
exec "$bin" "$@"
