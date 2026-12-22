#!/usr/bin/env bash
# The timing contract (FRIDAY Live I0), end to end: the real daemon and friday-ctl on a private
# HOME with the fake model as the only provider, an ask whose answer is held 30 s
# (FAKE_MODEL_DELAY_answer=30), then `friday-ctl cancel`. Requires, from timings.jsonl:
#   - the stages of the held ask are all there, by one request id: press (the hotkey stamp,
#     passed in FRIDAY_PRESS_BOOT_MS), admission, context, feedback, cancel_ack, termination,
#     release (dispatch and verification only if the fake model's ask reached a dispatch,
#     which a held answer does not: said, not faked);
#   - admission, context and feedback come in that order on the ask's own clock (`at`), and the
#     cancel stages in order, measured from the cancel;
#   - the cancel is acknowledged in under 1 s (the provider is still held);
#   - the lines hold ids, stage names, milliseconds and two context booleans only (no text);
#   - with ask-timings off nothing is written, and neither in private mode (the marker
#     `friday private on` writes first, written after the daemon is up): not for the ask that
#     runs then, and a later ask outside private mode is timed again.
# Every run must also have reached the model (its call log), so an ask that never ran cannot
# pass for "nothing written". Linux only (the press stamp reads /proc/uptime, the same
# CLOCK_BOOTTIME the daemon reads).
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
# Milliseconds since boot, from /proc/uptime (10 ms steps): the host's press stamp.
boot_ms() { local up _; read -r up _ </proc/uptime; echo $((10#${up/./} * 10)); }
# wait_for <tries> <cmd...>: run cmd every 50 ms until it succeeds (a bounded wait, never a bare sleep).
wait_for() { local n=$1; shift; for _ in $(seq "$n"); do "$@" && return 0; sleep 0.05; done; return 1; }
st() { jq -r "$1" "$P/state/state.json" 2>/dev/null; }
is_active() { [[ "$(st '.current.active // false')" == true ]]; }
is_idle() { [[ "$(st '.current // "none"')" == none ]]; }
is_running() { [[ "$(st .status)" == running ]]; }
calls_grew() { [[ -s "$P/calls" ]] && (($(wc -l <"$P/calls") > before)); }
has_stage() { [[ -s "$T" ]] && jq -e --arg s "$1" 'select(.stage==$s)' "$T" >/dev/null 2>&1 && [[ -n "$(jq -r --arg s "$1" 'select(.stage==$s) | .ms' "$T")" ]]; }

# start <name> [env...]: the fake model (answer held 30 s) and a daemon on it; sets P, T, ctl.
start() {
  local name=$1; shift
  P="$W/$name"; T="$P/state/timings.jsonl"; mkdir -p "$P/home" "$P/config/friday" "$P/state" "$P/run"
  env FAKE_MODEL_PAUSE=0 FAKE_MODEL_CALL_LOG="$P/calls" FAKE_MODEL_DELAY_answer=30 \
    "$PY" tests/e2e/fake_model.py "$P/port" "$P/model.log" >>"$P/fake.log" 2>&1 </dev/null &
  FAKE=$!
  wait_for 300 test -s "$P/port" || { echo "the fake model never started" >&2; exit 1; }
  local port; port=$(cat "$P/port")
  mkdir -p "$W/bin"; printf '#!/bin/sh\necho "[]"\n' >"$W/bin/hyprctl"; chmod +x "$W/bin/hyprctl"
  ctl=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
    PATH="$W/bin:$PATH" XDG_RUNTIME_DIR="$P/run" "$@"
    FRIDAY_STATE_FILE="$P/state/state.json" FRIDAY_MEMORY_DIR="$P/memory" FRIDAY_LISTEN=127.0.0.1:0
    HOME="$P/home" XDG_CONFIG_HOME="$P/config" LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$port/v1")
  "${ctl[@]}" "$DAEMON_BIN" >"$P/daemon.log" 2>&1 </dev/null &
  DAEMON=$!
  wait_for 240 is_running || { echo "the daemon never reached running" >&2; exit 1; }
}
stop() { stop_procs $DAEMON $FAKE; DAEMON="" FAKE=""; }
# held_ask: one ask the model holds, then cancelled; waits (bounded) for it to be current, to
# reach the model, and to end. Needs the call log to have grown: an ask that never ran fails.
held_ask() {
  before=0; [[ -s "$P/calls" ]] && before=$(wc -l <"$P/calls")
  "${ctl[@]}" FRIDAY_PRESS_BOOT_MS="$(boot_ms)" "$CTL_BIN" goal "What does the Rust error E0308 mean?" >/dev/null 2>&1 || true
  wait_for 200 is_active || { fail "the ask never became the current goal"; return 1; }
  wait_for 200 calls_grew || { fail "the ask never reached the model (calls file: $(wc -c <"$P/calls" 2>/dev/null || echo 0) bytes, was $before lines)"; return 1; }
  "${ctl[@]}" timeout 20 "$CTL_BIN" cancel >/dev/null 2>&1 || true
  wait_for 200 is_idle || { fail "the cancelled ask never ended"; return 1; }
}

echo "a held ask, then cancelled"
start on
held_ask || exit 1
wait_for 100 has_stage release || fail "no release line within 5 s of the end"
[[ -s "$T" ]] && pass "timings.jsonl was written" || { fail "no timings.jsonl"; exit 1; }
id=$(jq -r 'select(.stage=="feedback") | .goal_id' "$T" | head -1)
[[ -n "$id" ]] && pass "the stages are keyed by one request id" || { fail "no feedback line with a goal id"; exit 1; }
of() { jq -r --arg id "$id" --arg s "$1" --arg k "$2" 'select(.goal_id==$id and .stage==$s) | .[$k]' "$T" | head -1; }
num() { [[ "$1" =~ ^[0-9]+$ ]]; }   # a value that is a whole number of milliseconds, not empty
for s in press admission context feedback cancel_ack termination release; do
  num "$(of "$s" ms)" && pass "stage $s recorded ($(of "$s" ms) ms)" || fail "stage $s missing or empty"
done
for s in dispatch verification; do
  if num "$(of "$s" ms)"; then pass "stage $s recorded ($(of "$s" ms) ms)"
  else echo "  note stage $s not reached (the fake model's held ask sends no action); the unit tests cover it"; fi
done
a=$(of admission at) c=$(of context at) f=$(of feedback at)
if num "$a" && num "$c" && num "$f"; then
  ((a <= c && c <= f)) && pass "admission ($a) <= context ($c) <= feedback ($f) on the ask's own clock" || fail "stage order: admission $a, context $c, feedback $f"
else fail "an at value is missing: admission '$a' context '$c' feedback '$f'"; fi
ack=$(of cancel_ack ms) term=$(of termination ms) rel=$(of release ms)
if num "$ack" && num "$term" && num "$rel"; then
  ((ack <= term && term <= rel)) && pass "cancel_ack ($ack) <= termination ($term) <= release ($rel) ms from the cancel" || fail "cancel stage order: $ack $term $rel"
  ((ack < 1000)) && pass "the cancel was acknowledged in $ack ms (< 1000) while the provider was held" || fail "cancel_ack took $ack ms"
else fail "a cancel stage is missing: $ack $term $rel"; fi
press=$(of press ms)
num "$press" && ((press < 60000)) && pass "press: the hotkey stamp reached the daemon in $press ms" || fail "press: '$press'"
bad=$(jq -r 'keys[] | select(. as $k | ["ts","goal_id","stage","ms","at","screen","selection"] | index($k) | not)' "$T" | sort -u | tr '\n' ' ')
[[ -z "$bad" ]] && pass "every line holds only ts, goal_id, stage, ms, at (and the two context booleans)" || fail "unexpected fields: $bad"
if grep -q "E0308" "$T"; then fail "the question's text is in timings.jsonl"; else pass "no question text in timings.jsonl"; fi
stop

echo "ask-timings off"
start off FRIDAY_FEATURES_OFF=ask-timings
held_ask || exit 1
# (the ask went through the model and ended; with the switch off nothing was ever tracked)
[[ ! -s "$T" ]] && pass "nothing is written with ask-timings off" || fail "timings.jsonl has $(wc -l <"$T") lines with the switch off"
stop

echo "private mode (the marker is written after the daemon started)"
start private
printf 'FRIDAY_PRIVATE=1\n' >"$P/config/friday/friday.env"
held_ask || exit 1
# The ask ended (cancelled) while the marker was there: it left no line at all.
[[ ! -s "$T" ]] && pass "the private ask wrote no line (marker still present)" || fail "private mode left $(wc -l <"$T") lines before the marker was removed"
rm -f "$P/config/friday/friday.env"
# A positive barrier: the writer is in order, so once a later ask outside private mode has its
# line, a line from the private ask would be there too.
held_ask || exit 1
wait_for 100 has_stage release || fail "the ask after private mode was not timed"
n_fb=$(jq -r 'select(.stage=="feedback") | .goal_id' "$T" 2>/dev/null | wc -l | tr -d ' ')
n_ask=$(jq -r 'select(.stage=="ask") | .goal_id' "$T" 2>/dev/null | wc -l | tr -d ' ')
[[ "$n_fb" == 1 && "$n_ask" == 1 ]] && pass "only the ask outside private mode was timed (1 feedback, 1 context line)" || fail "private mode left lines: $n_fb feedback, $n_ask context lines"
stop

hermetic_check
((fails == 0)) || { echo "timings: $fails check(s) failed" >&2; exit 1; }
echo "timings ok"
