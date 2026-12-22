#!/usr/bin/env bash
# The timing contract (FRIDAY Live I0), end to end: the real daemon and friday-ctl on a private
# HOME with the fake model as the only provider, an ask whose answer is held 30 s
# (FAKE_MODEL_DELAY_answer=30), then `friday-ctl cancel`. Requires, from timings.jsonl:
#   - the stages of the held ask are all there, by one request id: press (the hotkey stamp,
#     passed in FRIDAY_PRESS_BOOT_MS), admission, context, feedback, cancel_ack, termination,
#     release;
#   - admission, context and feedback come in that order on the ask's own clock (`at`), and the
#     cancel stages in order, measured from the cancel;
#   - the cancel is acknowledged in under 1 s (the provider is still held);
#   - the lines hold ids, stage names, milliseconds and two context booleans only (no text);
#   - with ask-timings off nothing is written.
# Linux only (the press stamp reads /proc/uptime, the same CLOCK_BOOTTIME the daemon reads).
#
# Usage: tests/e2e/timings.sh [bin-dir]   (default target/debug; needs jq, python3)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon" CTL_BIN="$BIN/friday-ctl"
if [[ ! -x "$DAEMON_BIN" || ! -x "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
command -v jq >/dev/null || { echo "timings.sh needs jq" >&2; exit 2; }
PY=$(command -v python3 || command -v python)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON=""
cleanup() { local rc=$?; ((rc == 0)) || hermetic_diag "$W" "exit status $rc" || true; stop_procs $DAEMON $FAKE; rm -rf "$W"; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }
now_ms() { echo $(($(date +%s%N) / 1000000)); }
# Milliseconds since boot, from /proc/uptime (10 ms steps): the host's press stamp.
boot_ms() { local up _; read -r up _ </proc/uptime; echo $((10#${up/./} * 10)); }

# run <name> [env...]: a held ask, cancelled; leaves $P/state/timings.jsonl.
run() {
  local name=$1; shift
  P="$W/$name"; mkdir -p "$P/home" "$P/config" "$P/state" "$P/run"
  env FAKE_MODEL_PAUSE=0 FAKE_MODEL_CALL_LOG="$P/calls" FAKE_MODEL_DELAY_answer=30 \
    "$PY" tests/e2e/fake_model.py "$P/port" "$P/model.log" >>"$P/fake.log" 2>&1 </dev/null &
  FAKE=$!
  for _ in $(seq 300); do [[ -s "$P/port" ]] && break; sleep 0.1; done
  [[ -s "$P/port" ]] || { echo "the fake model never started" >&2; exit 1; }
  local port; port=$(cat "$P/port")
  mkdir -p "$W/bin"; printf '#!/bin/sh\necho "[]"\n' >"$W/bin/hyprctl"; chmod +x "$W/bin/hyprctl"
  ctl=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
    PATH="$W/bin:$PATH" XDG_RUNTIME_DIR="$P/run" "$@"
    FRIDAY_STATE_FILE="$P/state/state.json" FRIDAY_MEMORY_DIR="$P/memory" FRIDAY_LISTEN=127.0.0.1:0
    HOME="$P/home" XDG_CONFIG_HOME="$P/config" LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$port/v1")
  "${ctl[@]}" "$DAEMON_BIN" >"$P/daemon.log" 2>&1 </dev/null &
  DAEMON=$!
  for _ in $(seq 120); do [[ "$(jq -r .status "$P/state/state.json" 2>/dev/null)" == running ]] && break; sleep 0.5; done
  [[ "$(jq -r .status "$P/state/state.json" 2>/dev/null)" == running ]] || { echo "the daemon never reached running" >&2; exit 1; }
  "${ctl[@]}" FRIDAY_PRESS_BOOT_MS="$(boot_ms)" "$CTL_BIN" goal "What does the Rust error E0308 mean?" >/dev/null 2>&1 || true
  for _ in $(seq 200); do [[ "$(jq -r '.current.active // false' "$P/state/state.json" 2>/dev/null)" == true ]] && break; sleep 0.05; done
  for _ in $(seq 200); do [[ -s "$P/calls" ]] && break; sleep 0.05; done   # the ask has reached the model
  "${ctl[@]}" timeout 20 "$CTL_BIN" cancel >/dev/null 2>&1 || true
  for _ in $(seq 200); do [[ "$(jq -r '.current // "none"' "$P/state/state.json" 2>/dev/null)" == none ]] && break; sleep 0.05; done
  sleep 0.3   # the release line follows the goal's end by a moment
  stop_procs $DAEMON $FAKE; DAEMON="" FAKE=""
}

echo "a held ask, then cancelled"
run on
T="$W/on/state/timings.jsonl"
[[ -s "$T" ]] && pass "timings.jsonl was written" || { fail "no timings.jsonl"; exit 1; }
id=$(jq -r 'select(.stage=="feedback") | .goal_id' "$T" | head -1)
[[ -n "$id" ]] && pass "the stages are keyed by one request id" || { fail "no feedback line with a goal id"; exit 1; }
of() { jq -r --arg id "$id" --arg s "$1" --arg k "$2" 'select(.goal_id==$id and .stage==$s) | .[$k]' "$T" | head -1; }
for s in press admission context feedback cancel_ack termination release; do
  [[ -n "$(of "$s" ms)" ]] && pass "stage $s recorded" || fail "stage $s missing"
done
a=$(of admission at) c=$(of context at) f=$(of feedback at)
((a <= c && c <= f)) && pass "admission ($a) <= context ($c) <= feedback ($f) on the ask's own clock" || fail "stage order: admission $a, context $c, feedback $f"
ack=$(of cancel_ack ms) term=$(of termination ms) rel=$(of release ms)
((ack <= term && term <= rel)) && pass "cancel_ack ($ack) <= termination ($term) <= release ($rel) ms from the cancel" || fail "cancel stage order: $ack $term $rel"
((ack < 1000)) && pass "the cancel was acknowledged in $ack ms (< 1000) while the provider was held" || fail "cancel_ack took $ack ms"
press=$(of press ms)
((press >= 0 && press < 60000)) && pass "press: the hotkey stamp reached the daemon in $press ms" || fail "press: $press"
bad=$(jq -r --arg id "$id" 'select(.goal_id==$id) | keys[] | select(. as $k | ["ts","goal_id","stage","ms","at","screen","selection"] | index($k) | not)' "$T" | sort -u | tr '\n' ' ')
[[ -z "$bad" ]] && pass "the lines hold only ts, goal_id, stage, ms, at (and the two context booleans)" || fail "unexpected fields: $bad"
if grep -q "E0308" "$T"; then fail "the question's text is in timings.jsonl"; else pass "no question text in timings.jsonl"; fi

echo "ask-timings off"
run off FRIDAY_FEATURES_OFF=ask-timings
[[ ! -s "$W/off/state/timings.jsonl" ]] && pass "nothing is written with ask-timings off" || fail "timings.jsonl has $(wc -l <"$W/off/state/timings.jsonl") lines with the switch off"

hermetic_check
((fails == 0)) || { echo "timings: $fails check(s) failed" >&2; exit 1; }
echo "timings ok"
