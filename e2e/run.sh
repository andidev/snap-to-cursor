#!/usr/bin/env bash
# One command for the iPhone end-to-end checks. See e2e/README.md.
#
#   e2e/run.sh                      # Chrome, all scenarios
#   E2E_BROWSERS="chrome safari" e2e/run.sh
#   e2e/run.sh photo video          # only these scenarios (pair runs first if not listed)
#
# Builds the phone page and a debug app, starts it (unless a debug app already answers on the
# loopback debug hooks), builds the UI tests, runs every scenario on the phone, stops the app.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${E2E_OUT:-$ROOT/e2e/out}"
TAURI="$ROOT/apps/desktop/src-tauri"
MCP_PORT="${E2E_MCP_PORT:-47801}"
BROWSERS="${E2E_BROWSERS:-chrome}"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
mkdir -p "$OUT"

# Every external command is bounded.
bounded() { local secs=$1; shift; perl -e 'alarm shift; exec @ARGV' "$secs" "$@"; }

debug_app_up() { curl -s -m 3 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$MCP_PORT/debug/status" 2>/dev/null | grep -q 200; }

APP_PID=""
cleanup() {
  if [[ -n "$APP_PID" ]]; then
    echo "stopping the debug app (pid $APP_PID)"
    kill "$APP_PID" 2>/dev/null || true
    wait "$APP_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

if debug_app_up; then
  echo "using the debug SnapToCursor already running on 127.0.0.1:$MCP_PORT"
else
  if lsof -nP -iTCP:"$MCP_PORT" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "port $MCP_PORT is taken by something without the debug hooks (a release SnapToCursor?). Quit it first." >&2
    exit 2
  fi
  echo "building the phone page…"
  (cd "$ROOT" && bounded 600 npx -y pnpm@10.29.3 --filter @snaptocursor/phone build >"$OUT/phone-build.log" 2>&1)
  echo "building the debug app…"
  (cd "$TAURI" && bounded 1200 cargo build >"$OUT/cargo-build.log" 2>&1)
  echo "starting the debug app…"
  "$TAURI/target/debug/snaptocursor" >"$OUT/app.log" 2>&1 &
  APP_PID=$!
  for _ in $(seq 1 30); do debug_app_up && break; sleep 1; done
  debug_app_up || { echo "the debug app did not come up; see $OUT/app.log" >&2; exit 2; }
fi

scenarios=("$@")
if [[ ${#scenarios[@]} -gt 0 && " ${scenarios[*]} " != *" pair "* ]]; then
  scenarios=(pair "${scenarios[@]}")
fi

status=0
first=1
for browser in $BROWSERS; do
  echo "=== $browser ==="
  build=()
  [[ $first == 1 ]] && build=(build)
  first=0
  E2E_BROWSER="$browser" bounded 3600 node "$ROOT/e2e/mac/orchestrator.mjs" "${build[@]+"${build[@]}"}" "${scenarios[@]+"${scenarios[@]}"}" || status=$?
done
exit "$status"
