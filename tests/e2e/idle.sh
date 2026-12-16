#!/usr/bin/env bash
# The idle promise, as a test: the real daemon sits with nothing to do and must
# stay near zero. After it is up and settled it is watched for IDLE_SECS
# (default 30; CI uses 60) and the run fails if, over that time, it used more
# CPU, woke up more often or held more memory than the budget:
#   CPU      average percent of one core          (IDLE_CPU_MAX,   default 0.5)
#   wakeups  voluntary context switches per second (IDLE_WAKE_MAX,  default 10)
#   memory   resident set in MB                    (IDLE_RSS_MAX,   default 120)
# The budgets are for the debug build CI runs (measured: 0.0% CPU, about 0
# wakeups a second, 46 MB; before the stop-flag poll was removed it woke
# about 20 times a second); a release build is lower still.
# Linux only (reads /proc). Usage: tests/e2e/idle.sh [bin-dir]  (default target/debug)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
[[ -r /proc/self/stat ]] || { echo "idle budget needs /proc (Linux)"; exit 0; }
DAEMON_BIN="$BIN/friday-linux-daemon"
[[ -x "$DAEMON_BIN" ]] || { echo "no daemon in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon)" >&2; exit 2; }
SECS="${IDLE_SECS:-30}"
CPU_MAX="${IDLE_CPU_MAX:-0.5}" WAKE_MAX="${IDLE_WAKE_MAX:-10}" RSS_MAX="${IDLE_RSS_MAX:-120}"

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
DAEMON=""
cleanup() { [[ -z "$DAEMON" ]] || kill "$DAEMON" 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"; }
trap cleanup EXIT

env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy \
  HOME="$W" FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0 \
  "$DAEMON_BIN" >"$W/daemon.log" 2>&1 &
DAEMON=$!
for _ in $(seq 150); do
  [[ "$(jq -r .status "$W/state.json" 2>/dev/null)" == running ]] && break
  kill -0 "$DAEMON" 2>/dev/null || { echo "the daemon exited at start"; tail -5 "$W/daemon.log"; exit 1; }
  sleep 0.2
done
[[ "$(jq -r .status "$W/state.json" 2>/dev/null)" == running ]] || { echo "the daemon never reached running"; exit 1; }
sleep 5   # let start-up work finish

ticks_per_s=$(getconf CLK_TCK)
cpu_ticks() { awk '{print $14 + $15}' "/proc/$DAEMON/stat"; }
switches() { cat /proc/$DAEMON/task/*/status 2>/dev/null | awk '/^voluntary_ctxt_switches/ {s += $2} END {print s + 0}'; }
rss_mb() { awk '/^VmRSS/ {print int($2 / 1024)}' "/proc/$DAEMON/status"; }

c0=$(cpu_ticks) s0=$(switches)
sleep "$SECS"
c1=$(cpu_ticks) s1=$(switches)
rss=$(rss_mb)
cpu=$(awk -v a="$c0" -v b="$c1" -v t="$ticks_per_s" -v s="$SECS" 'BEGIN {printf "%.2f", (b - a) / t / s * 100}')
wake=$(awk -v a="$s0" -v b="$s1" -v s="$SECS" 'BEGIN {d = b - a; if (d < 0) d = 0; printf "%.1f", d / s}')
echo "idle for ${SECS}s: cpu ${cpu}% (max $CPU_MAX), wakeups ${wake}/s (max $WAKE_MAX), memory ${rss} MB (max $RSS_MAX)"

fails=0
awk -v v="$cpu" -v m="$CPU_MAX" 'BEGIN {exit !(v <= m)}' || { echo "  FAIL cpu over budget"; fails=$((fails + 1)); }
awk -v v="$wake" -v m="$WAKE_MAX" 'BEGIN {exit !(v <= m)}' || { echo "  FAIL wakeups over budget"; fails=$((fails + 1)); }
(( rss <= RSS_MAX )) || { echo "  FAIL memory over budget"; fails=$((fails + 1)); }
hermetic_check || fails=$((fails + 1))
(( fails == 0 )) && echo "idle budget ok" || exit 1
