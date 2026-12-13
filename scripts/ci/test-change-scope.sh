#!/usr/bin/env bash
# Checks scripts/ci/change-scope.sh against sample lists of changed paths.
set -euo pipefail
here=$(dirname "$0")
fail=0
check() {
  local want=$1 got
  shift
  got=$(printf '%s\n' "$@" | bash "$here/change-scope.sh")
  if [ "$got" != "$want" ]; then
    echo "FAIL: [$*] gave $got, want $want"
    fail=1
  fi
}
check docs docs/translating.md
check docs CONTRIBUTING.md docs/perf/README.md LICENSE
check docs e2e/README.md
check readme README.md
check readme README.md docs/release.md CHANGELOG.md
check code README.md site/index.html
check code site/style.css
check code docs/translating.md locales/en/desktop.ftl
check code .github/workflows/test.yml
check code docs/perf/data/mac-2026-12-07-after/x.json apps/phone/src/i18n.ts
check code ""
[ "$fail" = 0 ] && echo "change-scope: all cases pass"
exit "$fail"
