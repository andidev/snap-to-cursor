#!/usr/bin/env bash
# What a change needs from CI, from the paths it touches (one per line on stdin):
#   docs   only documentation no test or scanner reads: skip the tests and CodeQL
#   readme documentation plus README.md, which the i18n test checks (its Languages list and badge)
#   code   anything else: run everything
# An empty list (a scheduled or manual run) is `code`. site/ is code: the i18n test reads
# site/index.html, and CodeQL scans its script.
set -euo pipefail

scope=docs
any=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  any=true
  case "$path" in
    README.md) scope=readme ;;
    docs/* | LICENSE | *.md) ;;
    *) echo code; exit 0 ;;
  esac
done
if [ "$any" = false ]; then echo code; else echo "$scope"; fi
