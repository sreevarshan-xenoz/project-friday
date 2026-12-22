#!/usr/bin/env bash
# The baseline (FRIDAY Live roadmap B0): the numbers of today's code, taken before any path
# changes, so later PRs compare against them. It runs the neighbours (ask.sh, core-eval.sh,
# idle.sh, zero-poll.sh), `friday-ctl timings`, the model calls an "open Firefox" ask makes,
# and a hold-then-cancel run: an ask whose model reply is held 30 s (FAKE_MODEL_DELAY_<stage>),
# then `friday-ctl cancel`, timing the ack and how long the goal takes to end.
# Informational: it writes the numbers and exits 0 unless a neighbour script failed to run.
# Counts and milliseconds only (no dates, versions or machine facts); lines are "key: value".
# A piece that needs product code that doesn't exist yet says "not available yet".
#
# Usage: tests/e2e/baseline.sh [bin-dir]   (default target/debug; needs jq)
# BASELINE_OUT=<file> writes there (default tests/e2e/baseline-linux.txt); IDLE_SECS as idle.sh.
# Linux only (idle.sh reads /proc). Every daemon runs on a temp HOME with the fake model.
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon" CTL_BIN="$BIN/friday-ctl"
if [[ ! -x "$DAEMON_BIN" || ! -x "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
PY=$(command -v python3 || command -v python)
OUT="${BASELINE_OUT:-tests/e2e/baseline-linux.txt}"
HOLD_CAP_MS=10000   # how long a held goal is given to end after its cancel

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON=""
cleanup() {
  local rc=$? d
  if ((rc != 0)); then for d in "$W" "$W"/*/; do hermetic_diag "${d%/}" "exit status $rc" || true; done; fi
  stop_procs $DAEMON $FAKE; rm -rf "$W"
}
trap cleanup EXIT
now_ms() { echo $(($(date +%s%N) / 1000000)); }
: >"$W/result"
put() { echo "$1: $2" >>"$W/result"; echo "  $1: $2"; }

# --- the neighbours -------------------------------------------------------------------
echo "ask.sh"
t=$(now_ms); rc=0; bash tests/e2e/ask.sh "$BIN" >"$W/ask.out" 2>&1 || rc=$?
put ask.checks_ok "$(grep -c '^  ok' "$W/ask.out" || true)"
put ask.checks_failed "$(grep -c 'FAIL' "$W/ask.out" || true)"
put ask.exit "$rc"
put ask.wall_ms "$(($(now_ms) - t))"

echo "core-eval.sh"
t=$(now_ms); rc=0; bash tests/e2e/core-eval.sh "$BIN" >"$W/eval.out" 2>&1 || rc=$?
read -r passed total < <(sed -n 's|^core ask: \([0-9]*\)/\([0-9]*\) passed.*|\1 \2|p' "$W/eval.out" | head -1) || true
put core_eval.passed "${passed:-unknown}"
put core_eval.total "${total:-unknown}"
read -r p50 p95 < <(sed -n 's|^latency.*p50 \([0-9]*\) ms, p95 \([0-9]*\) ms.*|\1 \2|p' "$W/eval.out" | head -1) || true
put core_eval.own_path_p50_ms "${p50:-unknown}"
put core_eval.own_path_p95_ms "${p95:-unknown}"
put core_eval.exit "$rc"
put core_eval.wall_ms "$(($(now_ms) - t))"

echo "idle.sh"
rc=0; bash tests/e2e/idle.sh "$BIN" >"$W/idle.out" 2>&1 || rc=$?
read -r cpu wake mem < <(sed -n 's|^idle for [0-9]*s: cpu \([0-9.]*\)% (max [0-9.]*), wakeups \([0-9.]*\)/s (max [0-9.]*), memory \([0-9]*\) MB.*|\1 \2 \3|p' "$W/idle.out" | head -1) || true
put idle.cpu_percent "${cpu:-unknown}"
put idle.wakeups_per_s "${wake:-unknown}"
put idle.memory_mb "${mem:-unknown}"
put idle.exit "$rc"

echo "zero-poll.sh"
rc=0; bash tests/zero-poll.sh >"$W/zp.out" 2>&1 || rc=$?
zp=$(sed -n 's|^zero-poll ok: \([0-9]*\) short timers.*|\1|p' "$W/zp.out" | head -1)
put zero_poll.short_timers "${zp:-unknown}"
put zero_poll.exit "$rc"

# --- one daemon on a fake model, for the rest --------------------------------------------
# start_pair <name> [env...]: a fake model (with the call log, and the given env, e.g.
# FAKE_MODEL_DELAY_answer=30) and a daemon on it, in $W/<name>/. Sets FAKE, DAEMON, PORT, P (the dir).
start_pair() {
  P="$W/$1"; shift
  mkdir -p "$P/home" "$P/config"
  env FAKE_MODEL_PAUSE=0 FAKE_MODEL_CALL_LOG="$P/calls" "$@" \
    "$PY" tests/e2e/fake_model.py "$P/port" "$P/model.log" >>"$P/fake.log" 2>&1 </dev/null &
  FAKE=$!
  for _ in $(seq 300); do [[ -s "$P/port" ]] && break; sleep 0.1; done
  [[ -s "$P/port" ]] || { echo "the fake model never started" >&2; exit 1; }
  PORT=$(cat "$P/port")
  # No session bus, compositor or runtime folder of this desktop, and a hyprctl that sees no
  # windows: "open Firefox" lists windows, and a live session's titles must never reach model.log.
  mkdir -p "$W/bin" "$W/run"; printf '#!/bin/sh\necho "[]"\n' >"$W/bin/hyprctl"; chmod +x "$W/bin/hyprctl"
  ctl=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
    PATH="$W/bin:$PATH" XDG_RUNTIME_DIR="$W/run"
    FRIDAY_STATE_FILE="$P/state.json" FRIDAY_MEMORY_DIR="$P/memory" FRIDAY_LISTEN=127.0.0.1:0
    HOME="$P/home" XDG_CONFIG_HOME="$P/config" XDG_DATA_HOME="$P/data" XDG_DATA_DIRS="$W/empty-menu" FRIDAY_TEST_APP_DIRS="$W/empty-menu" LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
  "${ctl[@]}" "$DAEMON_BIN" >"$P/daemon.log" 2>&1 </dev/null &
  DAEMON=$!
  for _ in $(seq 120); do [[ "$(jq -r .status "$P/state.json" 2>/dev/null)" == running ]] && break; sleep 0.5; done
  [[ "$(jq -r .status "$P/state.json" 2>/dev/null)" == running ]] || { echo "the daemon never reached running" >&2; exit 1; }
}
stop_pair() { stop_procs $DAEMON $FAKE; DAEMON="" FAKE=""; }
calls_of() { grep -c "^$2 " "$1/calls" 2>/dev/null || true; }

echo "timings and model calls"
start_pair main
for q in "What does the Rust error E0308 mean?" "Summarise this text: the quick brown fox." "What does chmod 700 do?"; do
  timeout 90 "${ctl[@]}" "$CTL_BIN" goal --wait "$q" >/dev/null 2>&1 || true
done
timings=$("${ctl[@]}" timeout 60 "$CTL_BIN" timings 2>&1 || true)
# "  the first word, from the ask: 0.6 s / 0.7 s (3)": seconds to 0.1 s, median / p95; kept as milliseconds.
stage_ms() { sed -n "s|^ *$1: \([0-9.]*\) s / \([0-9.]*\) s.*|\1 \2|p" <<<"$timings" | head -1 | awk '{printf "%d %d\n", $1 * 1000, $2 * 1000}'; }
read -r a b < <(stage_ms "the first word, from the ask") || true
put timings.first_word_p50_ms "${a:-unknown}"; put timings.first_word_p95_ms "${b:-unknown}"
read -r a b < <(stage_ms "the whole answer") || true
put timings.whole_answer_p50_ms "${a:-unknown}"; put timings.whole_answer_p95_ms "${b:-unknown}"
# The timing contract's stages (I0), already in milliseconds: "  admission, from the ask: 3 ms / 9 ms (3)".
contract_ms() { sed -n "s|^ *$1: \([0-9]*\) ms / \([0-9]*\) ms.*|\1 \2|p" <<<"$2" | head -1; }
for pair in "admission, from the ask:admission" "collecting context:context" "first acknowledgement, from the ask:feedback"; do
  read -r a b < <(contract_ms "${pair%%:*}" "$timings") || true
  put "stage.${pair##*:}_p50_ms" "${a:-unknown}"; put "stage.${pair##*:}_p95_ms" "${b:-unknown}"
done
stop_pair

# What "open Firefox" costs in model calls (the fake model answers each desktop step by
# listing the windows, then "done"; the count is of requests, by stage).
start_pair open
timeout 120 "${ctl[@]}" "$CTL_BIN" goal --wait "open Firefox" >/dev/null 2>&1 || true
for stage in investigation step locate answer; do put "open_firefox.model_calls_$stage" "$(calls_of "$P" $stage)"; done
put open_firefox.model_calls_total "$(wc -l <"$P/calls" 2>/dev/null | tr -d ' ' || true)"
stop_pair

# --- hold-then-cancel ---------------------------------------------------------------------
# An ask whose model reply is held 30 s at <stage>, then `friday-ctl cancel` (the goal in flight,
# by state.json `current`): the ack is when cancel returns; the end is when state.json's
# `current` is empty with the goal's outcome "cancelled" (capped at HOLD_CAP_MS).
echo "hold then cancel"
for stage in investigation answer; do
  start_pair "hold-$stage" "FAKE_MODEL_DELAY_$stage=30"
  "${ctl[@]}" "$CTL_BIN" goal "What does the Rust error E0308 mean?" >/dev/null 2>&1 || true
  for _ in $(seq 100); do [[ "$(jq -r '.current.active // false' "$P/state.json" 2>/dev/null)" == true ]] && break; sleep 0.05; done
  # the ask has reached the model (its call is logged) before the cancel
  for _ in $(seq 100); do [[ -s "$P/calls" ]] && break; sleep 0.05; done
  if [[ "$(jq -r '.current.active // false' "$P/state.json" 2>/dev/null)" != true ]]; then
    put "cancel_after_hold_$stage.ack_ms" "unknown (the held ask never became the current goal)"
  else
    t=$(now_ms); rc=0; "${ctl[@]}" timeout 20 "$CTL_BIN" cancel >/dev/null 2>&1 || rc=$?
    ack=$(($(now_ms) - t))
    ended=">$HOLD_CAP_MS"
    while (($(now_ms) - t < HOLD_CAP_MS)); do
      if [[ "$(jq -r '.current // "none"' "$P/state.json" 2>/dev/null)" == none ]]; then ended=$(($(now_ms) - t)); break; fi
      sleep 0.02
    done
    put "cancel_after_hold_$stage.ack_ms" "$ack"
    put "cancel_after_hold_$stage.cancel_exit" "$rc"
    put "cancel_after_hold_$stage.goal_ended_ms" "$ended"
    put "cancel_after_hold_$stage.last_outcome" "$(jq -r '.last_goal.outcome // "none"' "$P/state.json" 2>/dev/null)"
    # The daemon's own stages of that cancel, from the cancel's arrival (ms).
    # the release line follows the goal's end by a moment: a bounded wait for it
    for _ in $(seq 100); do
      held=$("${ctl[@]}" timeout 60 "$CTL_BIN" timings 2>&1 || true)
      grep -q "cancel, everything released" <<<"$held" && break
      sleep 0.05
    done
    for pair in "cancel acknowledged:cancel_ack" "cancel, work ended:termination" "cancel, everything released:release"; do
      read -r a _ < <(contract_ms "${pair%%:*}" "$held") || true
      put "cancel_after_hold_$stage.stage_${pair##*:}_ms" "${a:-unknown}"
    done
  fi
  stop_pair
done

# --- cancel by id, and cancel while queued (K3) -------------------------------------------
# Two asks with the answer held: the first runs, the second waits (state.json `queue`).
# `friday-ctl cancel --id` for the waiting one ends it as cancelled (it never reaches the model:
# the answer calls stay at 1); then `cancel --id` for the running one.
echo "cancel by id and while queued"
start_pair hold-queued "FAKE_MODEL_DELAY_answer=30"
"${ctl[@]}" "$CTL_BIN" goal "What does the Rust error E0308 mean? (first)" >/dev/null 2>&1 || true
for _ in $(seq 200); do [[ "$(calls_of "$P" answer)" -ge 1 ]] && break; sleep 0.05; done
"${ctl[@]}" "$CTL_BIN" goal "What does the Rust error E0308 mean? (second)" >/dev/null 2>&1 || true
for _ in $(seq 100); do [[ -n "$(jq -r '.queue[0].id // empty' "$P/state.json" 2>/dev/null)" ]] && break; sleep 0.05; done
qid=$(jq -r '.queue[0].id // empty' "$P/state.json" 2>/dev/null)
rid=$(jq -r '.current.id // empty' "$P/state.json" 2>/dev/null)
if [[ -z "$qid" || -z "$rid" ]]; then
  put cancel_while_queued.ack_ms "unknown (the second ask never waited)"
else
  t=$(now_ms); rc=0; "${ctl[@]}" timeout 20 "$CTL_BIN" cancel --id "$qid" >/dev/null 2>&1 || rc=$?
  ack=$(($(now_ms) - t))
  ended=">$HOLD_CAP_MS"
  while (($(now_ms) - t < HOLD_CAP_MS)); do
    if [[ "$(jq -r '.last_goal.id // ""' "$P/state.json" 2>/dev/null)" == "$qid" ]]; then ended=$(($(now_ms) - t)); break; fi
    sleep 0.02
  done
  put cancel_while_queued.ack_ms "$ack"
  put cancel_while_queued.cancel_exit "$rc"
  put cancel_while_queued.goal_ended_ms "$ended"
  put cancel_while_queued.last_outcome "$(jq -r '.last_goal.outcome // "none"' "$P/state.json" 2>/dev/null)"
  put cancel_while_queued.model_calls_answer "$(calls_of "$P" answer)"
  t=$(now_ms); rc=0; "${ctl[@]}" timeout 20 "$CTL_BIN" cancel --id "$rid" >/dev/null 2>&1 || rc=$?
  ack=$(($(now_ms) - t))
  ended=">$HOLD_CAP_MS"
  while (($(now_ms) - t < HOLD_CAP_MS)); do
    if [[ "$(jq -r '.last_goal.id // ""' "$P/state.json" 2>/dev/null)" == "$rid" ]]; then ended=$(($(now_ms) - t)); break; fi
    sleep 0.02
  done
  put cancel_by_id.ack_ms "$ack"
  put cancel_by_id.cancel_exit "$rc"
  put cancel_by_id.goal_ended_ms "$ended"
  put cancel_by_id.last_outcome "$(jq -r '.last_goal.outcome // "none"' "$P/state.json" 2>/dev/null)"
fi
stop_pair
hermetic_check

mkdir -p "$(dirname "$OUT")"
cp "$W/result" "$OUT"
echo "baseline written to $OUT"
if grep -q 'unknown' "$OUT"; then echo "baseline: some values are unknown (see $OUT)" >&2; fi
