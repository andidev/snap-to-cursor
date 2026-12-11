#!/usr/bin/env bash
# One command for the phone end-to-end checks. See e2e/README.md.
#
#   e2e/run.sh                      # iPhone, Chrome, all scenarios
#   E2E_PHONE=android e2e/run.sh    # the Android phone on USB, Chrome, all scenarios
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
# Android runs Chrome only; the orchestrator names its logs "android".
[[ "${E2E_PHONE:-ios}" == android ]] && BROWSERS=android
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
mkdir -p "$OUT"

# Every external command is bounded.
bounded() { local secs=$1; shift; perl -e 'alarm shift; exec @ARGV' "$secs" "$@"; }

debug_app_up() { curl -s -m 3 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$MCP_PORT/debug/status" 2>/dev/null | grep -q 200; }

# Send TERM, wait up to $2 s for the process to go, then KILL it.
stop_pid() {
  local pid=$1 secs=$2
  kill "$pid" 2>/dev/null || return 0
  for _ in $(seq 1 $((secs * 5))); do kill -0 "$pid" 2>/dev/null || return 0; sleep 0.2; done
  kill -9 "$pid" 2>/dev/null || true
}

APP_PID=""
NODE_PID=""
cleanup() {
  trap - EXIT INT TERM HUP
  # The orchestrator removes its in-flight xcresult on TERM; give it time to stop xcodebuild.
  if [[ -n "$NODE_PID" ]]; then stop_pid "$NODE_PID" 20; fi
  local orch
  for orch in $(pgrep -f "$ROOT/e2e/mac/orchestrator.mjs" 2>/dev/null); do stop_pid "$orch" 20; done
  # Belt and braces: no xcodebuild of this project may outlive the run and write a bundle later.
  if pkill -INT -f "xcodebuild test-without-building -project $ROOT/e2e/ios" 2>/dev/null; then
    for _ in $(seq 1 50); do pgrep -f "xcodebuild test-without-building -project $ROOT/e2e/ios" >/dev/null || break; sleep 0.2; done
    pkill -9 -f "xcodebuild test-without-building -project $ROOT/e2e/ios" 2>/dev/null || true
  fi
  # xcresult bundles log the opened pairing URL, token included: never leave one behind.
  [[ -n "${E2E_KEEP_XCRESULT:-}" ]] || rm -rf "$OUT"/*.xcresult
  if [[ -n "$APP_PID" ]]; then
    echo "stopping the debug app (pid $APP_PID)"
    stop_pid "$APP_PID" 5
  fi
}
trap cleanup EXIT
trap 'cleanup; exit 130' INT
trap 'cleanup; exit 143' TERM
trap 'cleanup; exit 129' HUP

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
  # English whatever the Mac is set to: the checks match English text.
  SNAPTOCURSOR_LANG=en "$TAURI/target/debug/snaptocursor" >"$OUT/app.log" 2>&1 &
  APP_PID=$!
  for _ in $(seq 1 30); do debug_app_up && break; sleep 1; done
  debug_app_up || { echo "the debug app did not come up; see $OUT/app.log" >&2; exit 2; }
fi

# The real node binary, not a version manager's shim (volta's does not pass signals on).
NODE_BIN="$(bounded 20 node -p process.execPath)"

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
  # In the background plus `wait`, so a signal to this script runs the trap at once.
  # perl execs node, so $! is node's pid (a function call here would give a subshell's).
  E2E_BROWSER="$browser" perl -e 'alarm shift; exec @ARGV' 3600 "$NODE_BIN" "$ROOT/e2e/mac/orchestrator.mjs" "${build[@]+"${build[@]}"}" "${scenarios[@]+"${scenarios[@]}"}" &
  NODE_PID=$!
  wait "$NODE_PID" || status=$?
  NODE_PID=""
done
exit "$status"
