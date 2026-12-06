#!/usr/bin/env bash
# One memory + CPU reading of every SnapToCursor process on Linux (perf baseline method).
#
#   linux-readings.sh <scenario> <run> [groups.csv] [procs.csv]
#
# Env: SECONDS_WINDOW (default 10), APP_EXE (only the app whose /proc/<pid>/exe is this path).
#
# Finds the snaptocursor process (not the --mcp-stdio shim), walks its process tree by PPid
# (WebKitGTK's WebKitWebProcess / WebKitNetworkProcess are its children, sometimes behind a
# bwrap sandbox), and records:
#   - memory at the END of the CPU window (as the Mac script does): Pss and Rss from
#     /proc/<pid>/smaps_rollup (a process gone by then counts 0);
#   - CPU over SECONDS_WINDOW: (utime+stime) delta from /proc/<pid>/stat / wall time, in
#     percent of ONE core (100 = one core busy, as top shows it). A process that exits during
#     the window counts up to its last sample; one that starts during it is ignored.
# Groups: main, wk-web (WebKitWebProcess), wk-network, other; plus "all".
# Prints a table, appends one row per group to groups.csv and one per process (with its
# full command line) to procs.csv.
set -euo pipefail
scenario=$1 run=${2:-1} csv=${3:-} pcsv=${4:-}
win=${SECONDS_WINDOW:-10}
hz=$(getconf CLK_TCK)

root=""
for p in $(pgrep -x snaptocursor || true); do
  exe=$(readlink "/proc/$p/exe" 2>/dev/null || true)
  [[ -n "${APP_EXE:-}" && "$exe" != "$APP_EXE" ]] && continue
  tr '\0' ' ' < "/proc/$p/cmdline" | grep -q -- '--mcp-stdio' && continue
  [[ -n "$root" ]] && { echo "more than one app process" >&2; exit 1; }
  root=$p
done
[[ -z "$root" ]] && { echo "app not running" >&2; exit 1; }

# The tree, breadth first.
pids=($root); i=0
while (( i < ${#pids[@]} )); do
  for c in $(cat /proc/${pids[$i]}/task/*/children 2>/dev/null); do pids+=("$c"); done
  i=$((i + 1))
done

group() {
  local comm; comm=$(cat "/proc/$1/comm" 2>/dev/null || echo gone)
  case "$comm" in
    snaptocursor) echo main ;;
    WebKitWebProces*) echo wk-web ;;
    WebKitNetworkPr*) echo wk-network ;;
    *) echo "other" ;;
  esac
}
cpu() { awk '{ sub(/.*\) /, ""); print $12 + $13 }' "/proc/$1/stat" 2>/dev/null || echo; }
kb() { awk -v k="$2:" '$1 == k { print $2 }' "/proc/$1/smaps_rollup" 2>/dev/null || echo 0; }

declare -A G PSS RSS C0 C1 CMD
t0=$(date +%s.%N)
for p in "${pids[@]}"; do
  G[$p]=$(group "$p"); C0[$p]=$(cpu "$p"); C1[$p]=${C0[$p]}
  CMD[$p]=$(tr '\0' ' ' < "/proc/$p/cmdline" 2>/dev/null | sed 's/ $//')
done
sleep "$win"
for p in "${pids[@]}"; do
  c=$(cpu "$p"); [[ -n "$c" ]] && C1[$p]=$c
  PSS[$p]=$(kb "$p" Pss); RSS[$p]=$(kb "$p" Rss)
done
wall=$(echo "$(date +%s.%N) - $t0" | bc -l)
stamp=$(date +%Y-%m-%dT%H:%M:%S)

webs=0
for p in "${pids[@]}"; do [[ ${G[$p]} == wk-* ]] && webs=$((webs + 1)); done

lines=()
for g in main wk-web wk-network other all; do
  n=0 pss=0 rss=0 ticks=0
  for p in "${pids[@]}"; do
    [[ $g != all && ${G[$p]} != "$g" ]] && continue
    n=$((n + 1)); pss=$((pss + ${PSS[$p]:-0})); rss=$((rss + ${RSS[$p]:-0}))
    ticks=$((ticks + ${C1[$p]:-0} - ${C0[$p]:-0}))
  done
  (( n == 0 )) && continue
  lines+=("$stamp,$scenario,$run,$g,$n,$(echo "scale=1; $pss/1024" | bc),$(echo "scale=1; $rss/1024" | bc),$(echo "scale=2; $ticks*100/$hz/$wall" | bc -l),$webs")
done
{ echo "time,scenario,run,group,procs,pss_mb,rss_mb,cpu_pct,webview_procs"; printf '%s\n' "${lines[@]}"; } | column -t -s,
if [[ -n "$csv" ]]; then
  [[ -s "$csv" ]] || echo "time,scenario,run,group,procs,pss_mb,rss_mb,cpu_pct,webview_procs" > "$csv"
  printf '%s\n' "${lines[@]}" >> "$csv"
fi
if [[ -n "$pcsv" ]]; then
  [[ -s "$pcsv" ]] || echo "time,scenario,run,pid,ppid,name,group,pss_mb,rss_mb,cpu_pct,cmdline" > "$pcsv"
  for p in "${pids[@]}"; do
    ppid=$(awk '/^PPid:/ { print $2 }' "/proc/$p/status" 2>/dev/null || echo)
    printf '%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,"%s"\n' "$stamp" "$scenario" "$run" "$p" "$ppid" \
      "$(cat /proc/$p/comm 2>/dev/null || echo gone)" "${G[$p]}" \
      "$(echo "scale=1; ${PSS[$p]:-0}/1024" | bc)" "$(echo "scale=1; ${RSS[$p]:-0}/1024" | bc)" \
      "$(echo "scale=2; (${C1[$p]:-0}-${C0[$p]:-0})*100/$hz/$wall" | bc -l)" "${CMD[$p]//\"/\'}" >> "$pcsv"
  done
fi
echo "webview processes: $webs"
