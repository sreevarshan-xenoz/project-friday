#!/usr/bin/env bash
# Chaos, hermetic: the real daemon and friday-ctl with the fake model
# (fake_model.py), and things going wrong on purpose. Each case must end in a
# plain sentence (no stack trace, no raw error), a non-zero exit when there is
# no answer, and a daemon that is still running (and answers once the fault is
# gone). Only chmod, killing the fake model's own process and the fake model's
# own switches are used: nothing real is filled, blocked or broken.
#   (a) the model server dies mid-answer
#   (b) the model server was never started
#   (c) the state folder can't be written (read-only)
#   (d) the model answers with 1 MB of text
#
# Usage: tests/e2e/chaos.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon" CTL_BIN="$BIN/friday-ctl"
[[ -x "$DAEMON_BIN" && -x "$CTL_BIN" ]] || {
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
}
PY=$(command -v python3)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON="" DAEMON2=""
cleanup() { kill $DAEMON $DAEMON2 $FAKE 2>/dev/null || true; wait 2>/dev/null || true; chmod -R u+w "$W" 2>/dev/null || true; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

# A port the fake model keeps across restarts.
PORT=$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
start_fake() { # extra env assignments as arguments
  rm -f "$W/port"; : >"$W/model.log"
  env FAKE_MODEL_PORT="$PORT" "$@" "$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" &
  FAKE=$!
  for _ in $(seq 100); do [[ -s "$W/port" ]] && return 0; sleep 0.1; done
  echo "the fake model never started" >&2; exit 1
}
stop_fake() { kill $FAKE 2>/dev/null || true; wait $FAKE 2>/dev/null || true; FAKE=""; }

env_for() { # state dir -> the daemon's and ctl's environment, one word a line
  printf '%s\n' env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy \
    FRIDAY_STATE_FILE="$1/state.json" FRIDAY_MEMORY_DIR="$1/memory" FRIDAY_LISTEN=127.0.0.1:0 \
    HOME="$1/home" XDG_CONFIG_HOME="$1/config" \
    LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1"
}
mkdir -p "$W/s1"
mapfile -t run < <(env_for "$W/s1")
"${run[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/s1/state.json" 2>/dev/null && break; sleep 0.5; done
grep -q '"status": *"running"' "$W/s1/state.json" 2>/dev/null || { echo "the daemon never started" >&2; tail -20 "$W/daemon.log" >&2; exit 1; }

# Plain: none of the raw things a person must never see.
plain() { # text label
  if grep -qiE 'panicked|stack backtrace|traceback|RUST_BACKTRACE|os error|ECONNREFUSED|HTTP request failed|error sending request' <<<"$1"; then
    fail "$2: not plain: ${1:0:200}"; else pass "$2: plain message"; fi
}
alive() { # pid label log
  if kill -0 "$1" 2>/dev/null; then pass "$2: daemon still running"; else fail "$2: daemon died"; fi
  if grep -qi 'panicked' "$3"; then fail "$2: the daemon panicked"; else pass "$2: no panic in the daemon log"; fi
}
ask() { # state-dir secs question -> sets rc, out (the JSON line friday-ctl prints)
  local envs; mapfile -t envs < <(env_for "$1")
  rc=0; out=$("${envs[@]}" timeout "$2" "$CTL_BIN" goal --json "$3" 2>&1) || rc=$?
}
# Every plain failure from failures.rs; the free providers' own busy message names the fix too.
sentence='Couldn.t reach|None of your AI providers|didn.t answer in time|couldn.t answer|free models are busy|friday setup-ai'

echo "(a) the model server dies mid-answer"
start_fake FAKE_MODEL_PAUSE=1
( ask "$W/s1" 90 "Summarise this text: one two three four five six seven." ; echo "$rc" >"$W/a.rc"; printf '%s' "$out" >"$W/a.out" ) &
ASK=$!
for _ in $(seq 200); do grep -q '"stream": *true' "$W/model.log" 2>/dev/null && break; sleep 0.1; done
sleep 1.5
kill -9 $FAKE 2>/dev/null || true; wait $FAKE 2>/dev/null || true; FAKE=""
wait $ASK || true
rc=$(cat "$W/a.rc"); out=$(cat "$W/a.out")
if [[ "$rc" == 0 ]]; then
  pass "(a) the ask finished cleanly (exit 0)"
elif [[ "$rc" != 124 ]]; then
  pass "(a) the ask ended with a failure (exit $rc)"
else
  fail "(a) the ask timed out (exit 124): ${out:0:200}"
fi
plain "$out" "(a)"
alive $DAEMON "(a)" "$W/daemon.log"
start_fake
ask "$W/s1" 90 "What does the Rust error E0308 mean?"
if [[ $rc == 0 && "$out" == *FAKE-MODEL-ANSWER* ]]; then pass "(a) the next ask works once the model is back"
else fail "(a) after the model came back: rc=$rc ${out:0:200}"; fi

echo "(b) the model was never started (what it answers depends on the hosted free models reachable from here, so only the daemon staying up is a gate)"
stop_fake
t0=$SECONDS
ask "$W/s1" 90 "Why does my git push fail?"
plain "$out" "(b)"
if [[ "$rc" == 0 ]]; then
  echo "  skip (b) informational: daemon answered via hosted fallback with network available ($((SECONDS - t0)) s)"
elif [[ "$rc" != 124 ]] && (( SECONDS - t0 < 80 )); then
  pass "(b) failed at once with exit $rc ($((SECONDS - t0)) s)"
  if grep -qE "$sentence" <<<"$out"; then pass "(b) says what went wrong in a sentence"; else echo "  note (b) informational: no failures.rs sentence: ${out:0:200}"; fi
else
  echo "  note (b) informational: rc=$rc in $((SECONDS - t0)) s: ${out:0:200}"
fi
alive $DAEMON "(b)" "$W/daemon.log"

echo "(c) the state folder can't be written"
mkdir -p "$W/s2/memory"
mapfile -t run2 < <(env_for "$W/s2")
"${run2[@]}" "$DAEMON_BIN" >"$W/daemon2.log" 2>&1 &
DAEMON2=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/s2/state.json" 2>/dev/null && break; sleep 0.5; done
start_fake
chmod -R a-w "$W/s2"
t0=$SECONDS
ask "$W/s2" 30 "What does chmod 600 do?"
elapsed=$((SECONDS - t0))
plain "$out" "(c)"
if [[ $rc != 0 && $rc != 124 ]] && (( elapsed < 30 )); then
  pass "(c) failed fast with exit $rc in ${elapsed}s"
else
  fail "(c) expected fast non-zero exit (<30s), got rc=$rc in ${elapsed}s: ${out:0:200}"
fi
if grep -qiE 'state folder|read-only|permissions' <<<"$out"; then
  pass "(c) plain message explains the state folder problem"
else
  fail "(c) missing plain state-folder message: ${out:0:200}"
fi
alive $DAEMON2 "(c)" "$W/daemon2.log"
if [[ $(grep -c 'listening\|starting' "$W/daemon2.log" || true) -le 3 ]]; then pass "(c) no restart loop"; else fail "(c) the daemon log repeats its start-up"; fi
chmod -R u+w "$W/s2"
t1=$SECONDS
ask "$W/s2" 30 "What does chmod 600 do?"
rec=$((SECONDS - t1))
if [[ $rc == 0 && "$out" == *FAKE-MODEL-ANSWER* ]] && (( rec < 30 )); then
  pass "(c) the next ask recovered in ${rec}s once writable"
else
  fail "(c) recovery ask failed (rc=$rc, ${rec}s): ${out:0:200}"
fi
kill $DAEMON2 2>/dev/null || true; wait $DAEMON2 2>/dev/null || true; DAEMON2=""

echo "(d) the model answers with 1 MB of text"
stop_fake
start_fake FAKE_MODEL_BIG=1
ask "$W/s1" 120 "Write a very long answer"
plain "${out:0:2000}" "(d)"
answer_len=$("$PY" -c 'import json,sys; d=json.loads(sys.stdin.read()); r=d.get("result") or ""; print(len(r))' <<<"$out" 2>/dev/null || echo -1)
has_note=$("$PY" -c 'import json,sys; d=json.loads(sys.stdin.read()); r=d.get("result") or ""; print("yes" if "[answer cut at 20,000 characters]" in r else "no")' <<<"$out" 2>/dev/null || echo no)
echo "       answer length is $answer_len characters (note=$has_note)"
if [[ $rc == 0 && $answer_len -gt 0 && $answer_len -le 20100 && "$has_note" == "yes" ]]; then
  pass "(d) the answer was cut ($answer_len characters, cut note present)"
else
  fail "(d) rc=$rc, answer_len=$answer_len, note=$has_note (expected <= 20100 with cut note)"
fi
rss=$(awk '/VmRSS/ {print int($2/1024)}' /proc/$DAEMON/status 2>/dev/null || echo 0)
(( rss < 400 )) && pass "(d) daemon memory ${rss} MB" || fail "(d) daemon memory ${rss} MB"
alive $DAEMON "(d)" "$W/daemon.log"

echo
hermetic_check || fails=$((fails + 1))
if [[ $fails -eq 0 ]]; then echo "chaos: all checks passed"; else echo "chaos: $fails failed"; exit 1; fi
