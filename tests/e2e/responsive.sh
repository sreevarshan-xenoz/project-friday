#!/usr/bin/env bash
# Responsiveness: "degrade, never freeze" (FRIDAY Live roadmap T2, docs/roadmap/friday-live.md
# 19.1-19.4). The real daemon and friday-ctl on a private HOME, the fake model as the only
# provider, and 16 scenarios: the owner's 8 with the provider held 30 s
# (FAKE_MODEL_DELAY_<stage>=30), then the controls (status, a local command, cancel) under 8
# kinds of load. Each scenario records ONE of pass | fail | skipped | unsupported:
#   skipped      a tool is missing or the run cannot be made here: NOT a pass, the run fails
#   unsupported  only a gap declared in the roadmap (none on Linux for Safe-Core)
# Prints "Linux N/16 pass (F fail, S skipped, U unsupported)" and a table, and exits non-zero
# unless all 16 pass. The recorder writes tab-separated lines (scenario, result, ms, detail) to
# $FRIDAY_RESPONSIVE_OUT (default a temp file, printed), and the table to $GITHUB_STEP_SUMMARY.
#
# Bounds are functional ("< 1 s" proves a control did not wait for the 30 s hold), not latency
# claims; durations come from /proc/uptime (monotonic, 10 ms steps). Nothing waits on a fixed sleep
# for correctness: each wait polls a condition (every 20 ms) up to a hard timeout. The one fixed
# wait, s07's 1.5 s, is a dwell for a negative assertion (a second desktop call must NOT start),
# after a positive barrier has said the step is at the adapter's door.
#
# Hermetic: a temp HOME and runtime dir per scenario, `env -i` for the daemon and friday-ctl,
# loopback only (a dead proxy is set, so a held provider cannot fall back to a hosted free tier),
# no audio (the player is a stand-in that plays nothing), stops each process by its own PID.
# Nothing here runs `friday panic`, a lock, a power or an input command.
#
# Usage: tests/e2e/responsive.sh [bin-dir]   (default target/debug; needs jq, python3)
#   FRIDAY_RESPONSIVE_ONLY="3 5"   run only those scenario numbers
#   FRIDAY_RESPONSIVE_CPU=1        also run the CPU-busy load (always in CI: CI=true)
#   FRIDAY_RESPONSIVE_ALLOW_SKIP=1 a skipped scenario is a warning (local runs only, never in CI)
#   FRIDAY_VOICE_DIR=<dir>         an installed voice (friday-ctl say --setup tinyvoca): the speech
#                                  scenarios (2, 13) use the real `friday-ctl say` with a stand-in player
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 2
BIN="${1:-target/debug}"
DAEMON_BIN="$PWD/$BIN/friday-linux-daemon" CTL_BIN="$PWD/$BIN/friday-ctl"
[[ "$BIN" == /* ]] && DAEMON_BIN="$BIN/friday-linux-daemon" CTL_BIN="$BIN/friday-ctl"
if [[ ! -x "$DAEMON_BIN" || ! -x "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
PY=$(command -v python3 || command -v python)
command -v jq >/dev/null || { echo "responsive.sh needs jq" >&2; exit 2; }
REPO=$PWD
ONLY=" ${FRIDAY_RESPONSIVE_ONLY:-} "
BOUND_MS=1000       # a control must answer in under this while the provider is held
LOADED_MS=2000      # ...and under this on a busy CPU, or while speech is synthesised

W=$(mktemp -d)
# shellcheck source=tests/e2e/hermetic.sh
source tests/e2e/hermetic.sh
hermetic_setup "$W"
RESULTS="${FRIDAY_RESPONSIVE_OUT:-$(mktemp -t friday-responsive.XXXXXX)}"
: >"$RESULTS"
FAKE="" DAEMON="" SAY="" BUSY="" CARGO=""
cleanup() {
  local rc=$?
  trap - EXIT INT TERM
  down
  # shellcheck disable=SC2086
  stop_groups $BUSY $CARGO
  ((rc == 0)) || hermetic_diag "$W" "exit status $rc" || true
  rm -rf "$W"
}
# stop_groups <pgid>...: each was started under setsid, so TERM (then KILL) reaches its whole group,
# the `timeout` wrapper and the program under it alike.
stop_groups() {
  local g
  for g in "$@"; do kill -TERM -- "-$g" 2>/dev/null || true; done
  for g in "$@"; do
    for _ in $(seq 50); do kill -0 -- "-$g" 2>/dev/null || break; sleep 0.1; done
    kill -KILL -- "-$g" 2>/dev/null || true
  done
}
# A signal runs the same cleanup (the daemon, the fake model, the speaker, the busy loops, the
# stand-in agent, the work folder), then ends with the signal's usual status.
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

now_ms() { local u; read -r u _ </proc/uptime; u=${u/./}; echo $((10#$u * 10)); }
# wait_until <secs> <command...>: polls every 20 ms until it succeeds; 1 on the hard timeout.
wait_until() {
  local end=$(($(now_ms) + $1 * 1000)); shift
  until "$@"; do
    (($(now_ms) < end)) || return 1
    sleep 0.02
  done
}

# ---- the recorder: one line per scenario, then the summary -------------------------------
FAILS=() WHY="" DETAIL=""
bad() { FAILS+=("$*"); }
# need_lt <what> <ms> <bound>: a failure unless it took less than the bound.
need_lt() { (($2 < $3)) || bad "$1 took $2 ms (bound $3 ms)"; }
record() { printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "${4//$'\t'/ }" >>"$RESULTS"; }
# run <number> <name> <function>: the function returns 0, or 77 with $WHY for "skipped";
# it calls bad "..." for each thing that is wrong, and may set $DETAIL.
run() {
  local num=$1 name=$2 fn=$3 t rc=0 result detail
  if [[ "$ONLY" != "  " && "$ONLY" != *" $num "* ]]; then return 0; fi
  FAILS=() WHY="" DETAIL=""
  t=$(now_ms)
  "$fn" || rc=$?
  down
  if ((rc == 77)); then result=skipped detail=$WHY
  elif ((${#FAILS[@]} > 0)); then result=fail detail=$(printf '%s; ' "${FAILS[@]}")
  elif ((rc != 0)); then result=fail detail="the scenario broke (exit $rc)"
  else result=pass detail=$DETAIL; fi
  record "$num-$name" "$result" "$(($(now_ms) - t))" "$detail"
  printf '  %-7s %s-%s (%s ms) %s\n' "$result" "$num" "$name" "$(($(now_ms) - t))" "$detail"
}

# ---- one daemon and one fake model per scenario -----------------------------------------
FAKE_ENV=() DAEMON_ENV=()
P="" denv=() ctlbin="$W/ctlbin"
mkdir -p "$ctlbin"; ln -s "$CTL_BIN" "$ctlbin/friday-ctl"
# A player that plays nothing: it drains its input at about real time, so a sentence takes as
# long to "play" as to hear and the speaker is only ever stopped, never finished early.
cat >"$W/nobin/pw-play" <<EOF
#!$PY
import os, sys, time
open(os.environ.get("FAKE_PLAYER_MARK", "/dev/null"), "a").close()
while sys.stdin.buffer.read(4800):
    time.sleep(0.1)
EOF
printf '#!/bin/sh\nexit 0\n' >"$W/nobin/notify-send"
chmod +x "$W/nobin/pw-play" "$W/nobin/notify-send"

# desk_shims <dir> [hang]: stand-ins for the programs the desktop tool runs. Every call is
# appended to <dir>/calls; the windows listing (the first desktop step) logs "begin"/"end" lines to
# <dir>/seq and, with "hang", stays until <dir>/release exists (60 s at most); `playerctl`, the
# program that acts, touches <dir>/started.
desk_shims() {
  local d=$1 wait=""
  mkdir -p "$d"
  if [[ "${2:-}" == hang ]]; then
    wait="n=0; while [ ! -e $d/release ] && [ \$n -lt 1200 ]; do n=\$((n+1)); sleep 0.05; done; "
  fi
  cat >"$d/hyprctl" <<EOF
#!/bin/sh
echo "hyprctl \$*" >> $d/calls
case "\$*" in
  "-j clients") echo "begin \$\$" >> $d/seq; touch $d/started; ${wait}echo "end \$\$" >> $d/seq; echo '[]' ;;
  *) echo '{}' ;;
esac
EOF
  cat >"$d/playerctl" <<EOF
#!/bin/sh
echo "playerctl \$*" >> $d/calls
touch $d/started
EOF
  chmod +x "$d/hyprctl" "$d/playerctl"
}

# up <name> [desk|hang]: the fake model (FAKE_ENV) and the daemon (DAEMON_ENV) in $W/<name>.
up() {
  P="$W/$1"
  mkdir -p "$P/home/config" "$P/run" "$P/bin"
  [[ "${2:-}" == desk ]] && desk_shims "$P/bin"
  [[ "${2:-}" == hang ]] && desk_shims "$P/bin" hang
  env -i PATH="/usr/bin:/bin" FAKE_MODEL_PAUSE=0 FAKE_MODEL_CALL_LOG="$P/calls" "${FAKE_ENV[@]}" \
    "$PY" tests/e2e/fake_model.py "$P/port" "$P/model.log" >"$P/fake.log" 2>&1 </dev/null &
  FAKE=$!
  wait_until 30 test -s "$P/port" || { bad "the fake model never started"; return 1; }
  local port; port=$(<"$P/port")
  local dead=http://127.0.0.1:9
  denv=(env -i PATH="$P/bin:$W/nobin:$ctlbin:/usr/bin:/bin" HOME="$P/home" XDG_CONFIG_HOME="$P/home/config"
    XDG_RUNTIME_DIR="$P/run" FRIDAY_STATE_FILE="$P/state.json" XDG_DATA_HOME="$P/home/data" XDG_DATA_DIRS="$W/empty-menu" FRIDAY_TEST_APP_DIRS="$W/empty-menu")
  [[ "${2:-}" == desk || "${2:-}" == hang ]] && DAEMON_ENV+=(HYPRLAND_INSTANCE_SIGNATURE=e2e)
  # The daemon: the fake model is its only provider; a held one makes it fall back to the hosted
  # free tiers, which a dead proxy turns into a local refusal (nothing leaves this machine).
  "${denv[@]}" FRIDAY_MEMORY_DIR="$P/memory" FRIDAY_LISTEN=127.0.0.1:0 FRIDAY_OPENCODE_CLI=off \
    LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$port/v1" \
    HTTP_PROXY=$dead HTTPS_PROXY=$dead ALL_PROXY=$dead NO_PROXY=127.0.0.1,localhost \
    http_proxy=$dead https_proxy=$dead all_proxy=$dead no_proxy=127.0.0.1,localhost \
    "${DAEMON_ENV[@]}" "$DAEMON_BIN" >"$P/daemon.log" 2>&1 </dev/null &
  DAEMON=$!
  wait_until 60 st_is '.status' running || { bad "the daemon never reported running"; return 1; }
}
# down: stop what up started (by PID), release any held stand-in, and check nothing left the machine.
down() {
  [[ -n "$P" ]] || return 0
  [[ -d "$P/bin" ]] && : >"$P/bin/release"
  [[ -d "$P/agent" ]] && : >"$P/agent/release"
  if [[ -n "$SAY" ]]; then stop_procs "$SAY"; SAY=""; fi
  # shellcheck disable=SC2086
  stop_procs $DAEMON $FAKE
  DAEMON="" FAKE=""
  if [[ -s "$P/egress.jsonl" ]]; then
    local rc=0
    jq -e 'select(.local != true and .outcome == "ok")' "$P/egress.jsonl" >/dev/null || rc=$?
    case $rc in
      0) bad "a request to a hosted provider succeeded (nothing may leave this machine)" ;;
      1 | 4) ;;   # no such line
      *) bad "egress.jsonl could not be read (jq exit $rc)" ;;
    esac
  fi
  # What a failed scenario's stack logged (the tails of its daemon and fake-model logs).
  ((${#FAILS[@]} == 0)) || hermetic_diag "$P" "a failed scenario's stack" || true
  P="" FAKE_ENV=() DAEMON_ENV=()
}
ctl() { "${denv[@]}" timeout 30 "$CTL_BIN" "$@"; }
# fri <words>: `friday ask` the way the shell runs it, on the private HOME.
fri() { "${denv[@]}" PATH="$W/nobin:$ctlbin:/usr/bin:/bin" timeout 30 bash "$REPO/packaging/linux/friday" ask "$@"; }
st() { jq -r "$1" "$P/state.json" 2>/dev/null; }
st_is() { [[ "$(st "$1")" == "$2" ]]; }
calls() { local n; n=$(grep -c "^${1:-}" "$P/calls" 2>/dev/null) || n=0; echo "$n"; }
held_at() { (($(calls "$1 ") >= ${2:-1})); }   # the fake model has the stage's call (the barrier: no sleep)
ended() { st_is '.last_goal.id' "$1"; }

# admit <text>: ask it like `friday-ctl goal`; sets ADM (running | queued | busy) and RID.
admit() {
  local out t; t=$(now_ms)
  out=$(ctl goal "$1" 2>&1); ADM_RC=$?
  ADM_MS=$(($(now_ms) - t))
  ADM=$(jq -r '.admission // empty' <<<"$out" 2>/dev/null) RID=$(jq -r '.request_id // empty' <<<"$out" 2>/dev/null)
  [[ -n "$ADM" ]] || { [[ "$out" == *busy* ]] && ADM=busy; }
}
# cancel_by_id <id>: the cancel and the goal's terminal state; sets ACK_MS and END_MS.
cancel_by_id() {
  local t; t=$(now_ms)
  ctl cancel --id "$1" >"$P/cancel.out" 2>&1 || bad "cancel --id $1 failed: $(head -c 200 "$P/cancel.out")"
  ACK_MS=$(($(now_ms) - t))
  wait_until 10 ended "$1" || bad "the cancelled goal never reached a terminal state"
  END_MS=$(($(now_ms) - t))
}
# local_cmd <words>: a question this computer answers itself; sets LOCAL_MS; 0 when it did.
local_cmd() {
  local t f="$P/home/.local/state/friday/last-answer.md"
  rm -f "$f"
  t=$(now_ms); fri "$1" >/dev/null 2>&1; LOCAL_MS=$(($(now_ms) - t))
  grep -q 'nothing was sent' "$f" 2>/dev/null
}
# controls_during <label> <bound ms>: with a goal held ($RID), the three controls still answer:
# status (system-info), a local command (and the model gets no new call), and cancel (the goal
# reaches `cancelled`). Sets DETAIL.
controls_during() {
  local label=$1 bound=$2 before t status_ms
  before=$(wc -l <"$P/calls")
  t=$(now_ms)
  ctl system-info >"$P/info.out" 2>&1 || bad "$label: system-info failed: $(head -c 200 "$P/info.out")"
  status_ms=$(($(now_ms) - t)); need_lt "$label: status" "$status_ms" "$bound"
  local_cmd "what time is it" || bad "$label: 'what time is it' was not answered locally"
  need_lt "$label: a local command" "$LOCAL_MS" "$bound"
  (($(wc -l <"$P/calls") == before)) || bad "$label: the local command made a model call"
  cancel_by_id "$RID"
  need_lt "$label: cancel acknowledged" "$ACK_MS" "$bound"; need_lt "$label: cancel to a terminal state" "$END_MS" "$bound"
  st_is '.last_goal.outcome' cancelled || bad "$label: the goal ended $(st '.last_goal.outcome'), not cancelled"
  DETAIL="status $status_ms ms, local command $LOCAL_MS ms, cancel $ACK_MS ms (terminal $END_MS ms)"
}
# hold_a_goal <name> [desk|hang] <delay env...>: a stack whose goal is held at the model, the goal asked.
hold_goal() { # <stage> <goal text>: asks it and waits for the fake model to hold its call
  admit "$2"
  [[ "$ADM" == running ]] || { bad "the goal was not admitted as running ($ADM)"; return 1; }
  wait_until 30 held_at "$1" || { bad "the goal never reached the held $1 call"; return 1; }
}

# voice_ready: the speech scenarios need an installed voice, as the real `friday-ctl say` does.
voice_ready() {
  if [[ -z "${FRIDAY_VOICE_DIR:-}" ]]; then
    WHY="no installed voice (FRIDAY_VOICE_DIR unset; friday-ctl say --setup tinyvoca installs one)"; return 1
  fi
  if ! env -i PATH="/usr/bin:/bin" FRIDAY_VOICE_DIR="$FRIDAY_VOICE_DIR" "$CTL_BIN" say --voices >/dev/null 2>&1; then
    WHY="no installed voice in FRIDAY_VOICE_DIR"; return 1
  fi
}
LONG_TEXT="This is a long sentence that FRIDAY reads aloud for a test. Here is another one to keep it going for a while. And a third one, so that playback lasts long enough to be stopped. A fourth, with a few more words in it. And a fifth, just to be sure."
# start_speech: the real `friday-ctl say` with the stand-in player; waits until it is "playing".
start_speech() {
  rm -f "$P/player.started"
  env -i PATH="$W/nobin:/usr/bin:/bin" HOME="$P/home" XDG_CONFIG_HOME="$P/home/config" XDG_RUNTIME_DIR="$P/run" \
    FRIDAY_VOICE_DIR="$FRIDAY_VOICE_DIR" FAKE_PLAYER_MARK="$P/player.started" "$CTL_BIN" say "$LONG_TEXT" \
    >"$P/say.out" 2>&1 </dev/null &
  SAY=$!
  wait_until 60 test -e "$P/player.started" || { bad "the speech never started playing"; return 1; }
}
stop_speech() { # <bound ms>: friday-ctl say --stop, and the speaker and its player end
  local t; t=$(now_ms)
  env -i PATH="/usr/bin:/bin" HOME="$P/home" XDG_RUNTIME_DIR="$P/run" timeout 30 "$CTL_BIN" say --stop >/dev/null 2>&1 \
    || bad "say --stop failed"
  SAY_STOP_MS=$(($(now_ms) - t))
  if wait_until 5 bash -c "! kill -0 $SAY 2>/dev/null"; then SAY=""   # only a dead speaker is forgotten: down() stops any other
  else bad "the speaker was still running after say --stop"; fi
  SAY_END_MS=$(($(now_ms) - t))
  need_lt "say --stop" "$SAY_STOP_MS" "$1"; need_lt "speech ended after say --stop" "$SAY_END_MS" "$1"
}

# =========================================================================================
# 19.1: the owner's 8 scenarios, the provider held 30 s
# =========================================================================================

# 1. panic and cancel: a cancel (and so what panic does to the goal in flight; the panic switch
# itself is the CLI's, never run here) ends a goal held at the investigation, a desktop step and
# the answer in under a second.
s01() {
  local stage goal out=""
  for stage in investigation step answer; do
    FAKE_ENV=("FAKE_MODEL_DELAY_$stage=30")
    goal="What does the Rust error E0308 mean?"
    if [[ $stage == step ]]; then up "s01-$stage" desk; goal="open Firefox"; else up "s01-$stage"; fi
    hold_goal "$stage" "$goal" || { down; continue; }
    cancel_by_id "$RID"
    need_lt "held at $stage: cancel acknowledged" "$ACK_MS" "$BOUND_MS"
    need_lt "held at $stage: cancel to a terminal state" "$END_MS" "$BOUND_MS"
    st_is '.last_goal.outcome' cancelled || bad "held at $stage: ended $(st '.last_goal.outcome'), not cancelled"
    out+="$stage ${ACK_MS}/${END_MS} ms, "
    down
  done
  DETAIL="cancel ack/terminal: ${out%, }"
}

# 2. stop speech: friday-ctl say --stop ends a speaker (and its player) while the provider is held.
s02() {
  voice_ready || return 77
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up s02
  hold_goal answer "What does the Rust error E0308 mean?" || return 0
  start_speech || return 0
  # stop_running waits up to 1 s for the speaker to end on its own before it sends TERM.
  stop_speech "$LOADED_MS"
  DETAIL="say --stop $SAY_STOP_MS ms, speaker gone $SAY_END_MS ms (real friday-ctl say, stand-in player)"
}

# 3. independent deterministic commands: `friday ask` answers the time and the date on this
# computer, with the provider held: no model call, nothing sent.
s03() {
  local before t
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up s03
  hold_goal answer "What does the Rust error E0308 mean?" || return 0
  before=$(wc -l <"$P/calls")
  if ! { local_cmd "what time is it" && grep -q "^It's [0-9]" "$P/home/.local/state/friday/last-answer.md"; }; then
    bad "the time was not answered locally"
  fi
  need_lt "the time" "$LOCAL_MS" "$BOUND_MS"; t=$LOCAL_MS
  if ! { local_cmd "what is today's date" && grep -q "^Today is " "$P/home/.local/state/friday/last-answer.md"; }; then
    bad "the date was not answered locally"
  fi
  need_lt "the date" "$LOCAL_MS" "$BOUND_MS"
  (($(wc -l <"$P/calls") == before)) || bad "the local commands made $(($(wc -l <"$P/calls") - before)) model call(s)"
  st_is '.current.active' true || bad "the held goal was disturbed"
  DETAIL="time $t ms, date $LOCAL_MS ms, 0 model calls"
}

# fill_queue: 1 held + 4 queued + 1 more. IDS[0] runs, IDS[1..4] wait, the sixth is busy.
IDS=()
fill_queue() {
  local n
  IDS=()
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up "$1"
  hold_goal answer "What does the Rust error E0308 mean? (ask 1)" || return 1
  IDS+=("$RID")
  for n in 2 3 4 5; do
    admit "What does the Rust error E0308 mean? (ask $n)"
    [[ "$ADM" == queued ]] || { bad "ask $n was $ADM, not queued"; return 1; }
    need_lt "ask $n admitted" "$ADM_MS" "$BOUND_MS"
    IDS+=("$RID")
  done
}
# 4. a new goal gets queued or busy: 1 running + 4 waiting (FRIDAY_GOAL_QUEUE default), the 6th is busy.
s04() {
  fill_queue s04 || return 0
  admit "What does the Rust error E0308 mean? (ask 6)"
  [[ "$ADM" == busy && $ADM_RC -ne 0 ]] || bad "the 6th ask was '$ADM' (exit $ADM_RC), not busy"
  need_lt "the busy answer" "$ADM_MS" "$BOUND_MS"
  wait_until 10 bash -c "[[ \$(jq -r '.queue | length' '$P/state.json') == 4 ]]" || bad "state.json queue is not 4 long"
  DETAIL="1 running + 4 queued + busy (answered in $ADM_MS ms)"
}

# 5. queued goals cancel: the one at position 2 ends cancelled without starting; the rest are unaffected.
s05() {
  local want
  fill_queue s05 || return 0
  cancel_by_id "${IDS[2]}"
  need_lt "queued cancel acknowledged" "$ACK_MS" "$BOUND_MS"; need_lt "queued cancel to a terminal state" "$END_MS" "$BOUND_MS"
  st_is '.last_goal.outcome' cancelled || bad "position 2 ended $(st '.last_goal.outcome')"
  [[ "$(st '.last_goal.started_ms')" == null ]] || bad "the cancelled queued ask had started"
  st_is '.current.id' "${IDS[0]}" || bad "the running goal changed"
  want=$(printf '%s\n' "${IDS[1]}" "${IDS[3]}" "${IDS[4]}")
  wait_until 10 bash -c "[[ \$(jq -r '[.queue[].id] | .[]' '$P/state.json') == '$want' ]]" || bad "the queue is not the other three, in order"
  # ...and when the running one is cancelled, the next one in line starts.
  cancel_by_id "${IDS[0]}"
  wait_until 10 st_is '.current.id' "${IDS[1]}" || bad "after the running goal's cancel the next ask did not start"
  DETAIL="position 2 cancelled in $ACK_MS ms; the other three kept their places"
}

# 6. a late response cannot authorise an obsolete action: the model's reply to a cancelled step
# arrives after the cancel; the desktop adapter is never called. A control run with no cancel
# proves the stand-in would have recorded the action.
s06() {
  local done_at
  up s06-control desk
  admit "pause the music"
  wait_until 30 ended "$RID" || bad "the control run never ended"
  grep -q '^playerctl pause' "$P/bin/calls" 2>/dev/null || bad "control: the stand-in recorded no pause (the rig cannot see an action)"
  down
  FAKE_ENV=(FAKE_MODEL_DELAY_step=8); up s06 desk
  hold_goal step "pause the music" || return 0
  done_at=$(($(now_ms) + 8500))   # the held reply is released 8 s after its call arrived
  cancel_by_id "$RID"
  need_lt "cancel acknowledged" "$ACK_MS" "$BOUND_MS"
  st_is '.last_goal.outcome' cancelled || bad "ended $(st '.last_goal.outcome'), not cancelled"
  while (($(now_ms) < done_at)); do sleep 0.05; done
  [[ ! -s "$P/bin/calls" ]] || ! grep -q '^playerctl' "$P/bin/calls" || bad "the late reply acted: $(grep '^playerctl' "$P/bin/calls")"
  DETAIL="reply released after the cancel: 0 adapter calls (control run: 1 pause recorded)"
}

# 7. conflicting desktop operations never run at once: a cancelled goal's desktop call is still
# hanging (`terminating`), and the next goal's desktop step waits for it (or is refused): the
# adapter log never shows two calls at once.
s07() {
  local a b begins ends
  up s07 hang
  admit "open Firefox"; a=$RID
  wait_until 30 test -e "$P/bin/started" || { bad "the desktop call never started"; return 0; }
  cancel_by_id "$a"
  need_lt "cancel acknowledged" "$ACK_MS" "$BOUND_MS"
  [[ "$(st '.last_goal.cancel')" == terminating ]] || bad "the cancelled goal says $(st '.last_goal.cancel'), not terminating"
  admit "open Firefox"; b=$RID
  [[ "$ADM" == running ]] || bad "the next goal was $ADM"
  # Its model reply for the desktop step has arrived (the fake model answers at once): the step
  # is at the adapter's door. Give it a moment: a second call must still not start.
  wait_until 30 held_at step 2 || bad "the next goal never reached its desktop step"
  sleep 1.5
  begins=$(grep -c '^begin' "$P/bin/seq"); ends=$(grep -c '^end' "$P/bin/seq")
  ((begins == 1 && ends == 0)) || bad "while the first call hung, the adapter log shows $begins begin(s) and $ends end(s)"
  st_is '.current.id' "$b" || bad "the next goal is not the one waiting: $(st '.current.id')"
  : >"$P/bin/release"    # the first call returns: the desktop is released
  wait_until 30 ended "$b" || bad "the next goal never ended after the release"
  # Never two at once: begin and end alternate.
  awk '{ if ($1 == "begin") { if (open) bad = 1; open = 1 } else open = 0 } END { exit bad }' "$P/bin/seq" \
    || bad "the adapter log interleaves: $(tr '\n' ' ' <"$P/bin/seq")"
  DETAIL="2nd desktop call waited for the 1st to return (adapter log: $(awk '{ printf "%s ", $1 }' "$P/bin/seq" | sed 's/ $//'))"
}

# 8. human takeover is authoritative: a pause during a held desktop step is acknowledged at once,
# the goal ends paused, and the step the model answers later is never run.
s08() {
  local t paused_ms
  FAKE_ENV=(FAKE_MODEL_DELAY_step=8); up s08 desk
  hold_goal step "pause the music" || return 0
  t=$(now_ms)
  ctl pause --id "$RID" >"$P/pause.out" 2>&1 || bad "pause failed: $(head -c 200 "$P/pause.out")"
  ACK_MS=$(($(now_ms) - t)); need_lt "pause acknowledged" "$ACK_MS" "$BOUND_MS"
  [[ "$(jq -r .pause "$P/pause.out" 2>/dev/null)" == acknowledged ]] || bad "pause said: $(head -c 200 "$P/pause.out")"
  # It takes effect at the next boundary: when the held model call returns (8 s here, 15 s at most).
  wait_until 30 st_is '.current.phase' paused || bad "the goal never reached paused (phase $(st '.current.phase'))"
  paused_ms=$(($(now_ms) - t))
  [[ ! -s "$P/bin/calls" ]] || ! grep -q '^playerctl' "$P/bin/calls" || bad "the desktop acted after the pause"
  DETAIL="pause acknowledged in $ACK_MS ms; goal paused after $paused_ms ms (at the held reply); 0 adapter calls"
}

# =========================================================================================
# 19.2: under load, the controls still answer: degrade, never freeze
# =========================================================================================

# 9. slow provider: the answer held 30 s.
s09() {
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up s09
  hold_goal answer "What does the Rust error E0308 mean?" || return 0
  controls_during "slow provider" "$BOUND_MS"
}

# 10. an active coding agent: a stand-in opencode (an ACP agent, as the supervisor drives it) keeps
# a run open and streams steps; with the run active, a held goal's controls still answer.
s10() {
  local a n
  mkdir -p "$W/s10/bin" "$W/s10/agent" "$W/s10/work"
  cat >"$W/s10/bin/opencode" <<EOF
#!$PY
import json, os, sys, time
base = os.environ["FAKE_AGENT_DIR"]
def send(o):
    sys.stdout.write(json.dumps(o) + "\\n")
    sys.stdout.flush()
def update(u):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "fake", "update": u}})
for line in sys.stdin:
    m = json.loads(line)
    method, mid = m.get("method"), m.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": "fake"}})
    elif method == "session/prompt":
        open(os.path.join(base, "started"), "w").close()
        end, n = time.time() + 60, 0
        while time.time() < end and not os.path.exists(os.path.join(base, "release")):
            n += 1
            update({"sessionUpdate": "tool_call", "toolCallId": "t%d" % n, "title": "Read file", "kind": "read", "status": "pending"})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t%d" % n, "status": "completed"})
            time.sleep(0.05)
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
EOF
  chmod +x "$W/s10/bin/opencode"
  FAKE_ENV=(FAKE_MODEL_DELAY_step=30); DAEMON_ENV=(FAKE_AGENT_DIR="$W/s10/agent"); up s10 desk
  admit "have opencode fix the tests in $P/work"
  [[ "$ADM" == running ]] || { bad "the agent goal was $ADM"; return 0; }
  a=$RID
  wait_until 30 ended "$a" || bad "the agent goal never ended"
  st_is '.last_goal.outcome' completed || bad "the agent goal ended $(st '.last_goal.outcome'): $(st '.last_goal.error')"
  wait_until 30 test -e "$P/agent/started" || { bad "the stand-in agent never started its run"; return 0; }
  hold_goal step "open Firefox" || return 0
  controls_during "active coding agent" "$BOUND_MS"
  # The run was still open and streaming through all of it.
  [[ "$(jq -r '.[0].state' "$P/agents-live.json" 2>/dev/null)" == running ]] || bad "the agent run was not running at the end"
  n=$(cat "$P/agents/"*.jsonl 2>/dev/null | grep -c step_done) || true
  ((${n:-0} > 0)) || bad "the agent run logged no steps (it was not streaming)"
  DETAIL="$DETAIL; agent run open, ${n:-0} steps logged"
}

# 12. large memory retrieval: 50,000 synthetic episodes in the journal; five asks in a row each
# recall from it (about a second apiece), and the controls answer all the while.
s12() {
  local ids=() n probes=0 t status_ms=0 worst_status=0 worst_local=0
  mkdir -p "$W/s12/memory"
  "$PY" - "$W/s12/memory/episodes.jsonl" <<'EOF'
import json, sys
goal = {"id": "", "description": "", "context": None, "created_at_ms": 1700000000000, "confidence": 0.5}
ep = {"id": "", "goal": goal, "world_before": None, "plan": None,
      "execution_result": {"success": True, "output": "completed", "error": None, "duration_ms": 0, "metadata": {}},
      "verification_result": {"verified": True, "tool_success": True, "checks": [], "confidence": 0.5},
      "reflection": "", "world_after": None, "trace": {"goal_id": "", "nodes": []}, "confidence": 0.5,
      "outcome": "Success", "started_ms": 0, "finished_ms": 0, "tags": []}
with open(sys.argv[1], "w") as out:
    for i in range(50000):
        goal.update(id=f"goal_seed-{i}", description=f"What does the Rust error E0308 mean in module{i % 977} for crate{i}?")
        ep.update(id=f"cog_ep_seed-{i}", reflection=f"Pattern mismatched types seen in module{i % 977}: expected type{i % 31} found type{i % 37}.",
                  started_ms=1700000000000 + i, finished_ms=1700000000100 + i)
        out.write(json.dumps(ep, separators=(",", ":")) + "\n")
EOF
  up s12
  grep -q '50000 episode(s) replayed' "$P/daemon.log" || bad "the journal was not replayed: $(grep 'episode(s) replayed' "$P/daemon.log" | head -c 200)"
  for n in 1 2 3 4 5; do
    admit "What does the Rust error E0308 mean? (ask $n)"
    [[ "$ADM" == running || "$ADM" == queued ]] || bad "ask $n was $ADM"
    ids+=("$RID")
  done
  cancel_by_id "${ids[3]}"     # a queued ask, while the others retrieve
  need_lt "cancel acknowledged" "$ACK_MS" "$BOUND_MS"; need_lt "cancel to a terminal state" "$END_MS" "$BOUND_MS"
  st_is '.last_goal.outcome' cancelled || bad "the queued ask ended $(st '.last_goal.outcome'), not cancelled"
  # While the asks recall, probe the controls until the last one has ended.
  until ended "${ids[4]}" || ((probes >= 40)); do
    probes=$((probes + 1))
    t=$(now_ms); ctl system-info >/dev/null 2>&1 || bad "system-info failed during retrieval"
    status_ms=$(($(now_ms) - t)); ((status_ms > worst_status)) && worst_status=$status_ms
    local_cmd "what time is it" || bad "a local command was not answered during retrieval"
    ((LOCAL_MS > worst_local)) && worst_local=$LOCAL_MS
  done
  wait_until 60 ended "${ids[4]}" || bad "the last ask never ended"
  ((probes >= 1)) || bad "no control was probed while the asks recalled (the asks ended first)"
  need_lt "worst status during retrieval" "$worst_status" "$BOUND_MS"; need_lt "worst local command during retrieval" "$worst_local" "$BOUND_MS"
  st_is '.last_goal.outcome' completed || bad "the last ask ended $(st '.last_goal.outcome')"
  DETAIL="50,000 episodes; $probes probes while 4 asks recalled: worst status $worst_status ms, worst local command $worst_local ms; a queued cancel $ACK_MS ms"
}

# 11. heavy event traffic: 5,000 events and a 1,000-command burst while a goal is held. The K1/K2
# tests do exactly this against the real daemon (a lag never ends the ingress or the writer; a full
# queue answers busy; cancel and an ordinary command still answer after the flood), so they are
# run here by name and their result is the scenario's.
s11() {
  local rc=0
  command -v cargo >/dev/null || { WHY="cargo not found (the K1/K2 tests are cargo tests)"; return 77; }
  # Each within the CI step's 10-minute budget (the test binaries are built by the job's `cargo test
  # --all`; on a cold local build run `cargo test -p friday-mobile --no-run` first).
  cargo_run 240 "$W/s11-flood.log" test -p friday-mobile --test lag_safe_ingress --test transport_queues || rc=$?
  ((rc == 0)) || bad "lag_safe_ingress / transport_queues failed (exit $rc): $(grep -E '^test .*FAILED|panicked' "$W/s11-flood.log" | head -3 | tr '\n' ' ')"
  rc=0
  cargo_run 240 "$W/s11-lib.log" test -p friday-mobile --lib the_writer_survives_a_flood_and_counts_the_lag || rc=$?
  ((rc == 0)) || bad "the 5,000-event writer test failed (exit $rc)"
  n=$(cat "$W/s11-flood.log" "$W/s11-lib.log" | grep -c '^test .* \.\.\. ok$') || true
  ((n == 3)) || bad "expected 3 passing tests (K1 lag, K2 flood, the 5,000-event writer), saw $n"
  DETAIL="K1/K2 cargo tests: $n passed (3,000-command burst, 4 clients x 1,000 commands, 5,000 events)"
}
# cargo_run <secs> <log> <cargo args...>: cargo under a time limit, in its own process group and
# waited for with `wait`, so a signal to this script can stop it.
cargo_run() {
  local secs=$1 log=$2 rc=0
  shift 2
  setsid timeout "$secs" cargo "$@" >"$log" 2>&1 &
  CARGO=$!
  wait "$CARGO" || rc=$?
  stop_groups "$CARGO"; CARGO=""
  return $rc
}

# 13. speech playback: the real friday-ctl say plays (stand-in player) while a goal is held; the
# controls still answer, and the speech still stops.
s13() {
  voice_ready || return 77
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up s13
  hold_goal answer "What does the Rust error E0308 mean?" || return 0
  start_speech || return 0
  controls_during "speech playback" "$LOADED_MS"
  local detail=$DETAIL
  stop_speech "$LOADED_MS"
  DETAIL="$detail; say --stop $SAY_STOP_MS ms"
}

# 14. hung accessibility adapter: a desktop call that does not return. Cancel is answered at once
# as `terminating`, the controls answer, and the desktop is released when the call returns.
s14() {
  up s14 hang
  admit "open Firefox"
  wait_until 30 test -e "$P/bin/started" || { bad "the desktop call never started"; return 0; }
  controls_during "hung adapter" "$BOUND_MS"
  [[ "$(st '.last_goal.cancel')" == terminating ]] || bad "cancel said $(st '.last_goal.cancel'), not terminating"
  : >"$P/bin/release"
  wait_until 30 bash -c "[[ \$(jq -r '.last_goal.released_ms | type' '$P/state.json') == number ]]" || bad "the desktop was never reported released"
  DETAIL="$DETAIL; released $(st '.last_goal.released_ms') ms after the cancel"
}

# 15. CPU busy: one busy loop per core for at most 10 s (bounded); the controls answer in under 2 s.
# Only in CI by default (a laptop is not loaded for a test); FRIDAY_RESPONSIVE_CPU=1 forces it.
s15() {
  local n i
  if [[ -z "${CI:-}" && "${FRIDAY_RESPONSIVE_CPU:-}" != 1 ]]; then
    WHY="not run locally (set FRIDAY_RESPONSIVE_CPU=1; it runs in CI)"; return 77
  fi
  FAKE_ENV=(FAKE_MODEL_DELAY_answer=30); up s15
  hold_goal answer "What does the Rust error E0308 mean?" || return 0
  n=$(nproc)
  for ((i = 0; i < n; i++)); do
    setsid timeout 10 sh -c 'while :; do :; done' &   # its own group: the loop dies with its wrapper
    BUSY+=" $!"
  done
  controls_during "busy CPU ($n loops)" "$LOADED_MS"
  # shellcheck disable=SC2086
  stop_groups $BUSY; BUSY=""
}

# 16. offline: the provider cannot be reached (and no hosted one either): the controls and the local
# commands answer, an ask ends in an honest failure instead of hanging, and the next ask is taken.
s16() {
  local t status_ms n t0 asks=""
  DAEMON_ENV=(LLAMACPP_BASE_URL=http://127.0.0.1:1/v1); up s16
  for n in 1 2; do
    admit "What does the Rust error E0308 mean? (ask $n)"
    t0=$(now_ms)
    [[ "$ADM" == running ]] || bad "ask $n was $ADM while offline"
    t=$(now_ms); ctl system-info >"$P/info.out" 2>&1 || bad "system-info failed offline"
    status_ms=$(($(now_ms) - t)); need_lt "offline: status" "$status_ms" "$BOUND_MS"
    local_cmd "what time is it" || bad "offline: 'what time is it' was not answered locally"
    need_lt "offline: a local command" "$LOCAL_MS" "$BOUND_MS"
    wait_until 30 ended "$RID" || bad "ask $n never ended"
    asks+=" $(($(now_ms) - t0))"
    st_is '.last_goal.outcome' failed || bad "ask $n ended $(st '.last_goal.outcome'), not an honest failure"
    [[ -n "$(st '.last_goal.error // empty')" ]] || bad "ask $n failed without saying why"
  done
  t=$(now_ms); ctl cancel >"$P/cancel.out" 2>&1; need_lt "offline: cancel with nothing running" $(($(now_ms) - t)) "$BOUND_MS"
  grep -q 'no goal is running' "$P/cancel.out" || bad "cancel with nothing running said: $(head -c 100 "$P/cancel.out")"
  DETAIL="status $status_ms ms, local command $LOCAL_MS ms, 2 asks failed honestly (ms to the failure:$asks): $(st '.last_goal.error' | cut -c1-40)"
}

# ---- main ---------------------------------------------------------------------------------
echo "responsiveness (provider held 30 s, then under load)"
run 1 panic-and-cancel s01
run 2 stop-speech s02
run 3 local-commands s03
run 4 queue-busy s04
run 5 queued-cancel s05
run 6 late-response s06
run 7 desktop-exclusive s07
run 8 human-takeover s08
run 9 load-slow-provider s09
run 10 load-coding-agent s10
run 11 load-event-traffic s11
run 12 load-memory-retrieval s12
run 13 load-speech-playback s13
run 14 load-hung-adapter s14
run 15 load-cpu-busy s15
run 16 load-offline s16

# ---- the accounting (roadmap 19.4) --------------------------------------------------------
# A coding-agent CLI started by anything here is a failure of its own, in the table.
hermetic_check || record "0-hermetic" fail 0 "a coding-agent CLI was started: $(head -3 "$W/agent-calls" 2>/dev/null | tr '\n' ' ')"
total=16 pass=0 fail=0 skipped=0 unsupported=0
while IFS=$'\t' read -r _ result _; do
  case "$result" in pass) pass=$((pass + 1)) ;; fail) fail=$((fail + 1)) ;; skipped) skipped=$((skipped + 1)) ;;
    unsupported) unsupported=$((unsupported + 1)) ;; esac
done <"$RESULTS"
summary="Linux $pass/$total pass ($fail fail, $skipped skipped, $unsupported unsupported)"
table() {
  echo "### Responsiveness: $summary"
  echo
  echo "| scenario | result | ms | detail |"
  echo "|---|---|---|---|"
  while IFS=$'\t' read -r name result ms detail; do echo "| $name | $result | $ms | ${detail//|/\\|} |"; done <"$RESULTS"
}
echo "$summary"
table
[[ -z "${GITHUB_STEP_SUMMARY:-}" ]] || table >>"$GITHUB_STEP_SUMMARY"
echo "results: $RESULTS"
if ((fail > 0)); then exit 1; fi
if ((pass < total)); then
  if [[ "${FRIDAY_RESPONSIVE_ALLOW_SKIP:-}" == 1 && -z "${CI:-}" ]]; then
    echo "warning: $((total - pass)) scenario(s) were skipped or unsupported; allowed for this local run only" >&2
    exit 0
  fi
  [[ "${FRIDAY_RESPONSIVE_ALLOW_SKIP:-}" != 1 ]] || echo "FRIDAY_RESPONSIVE_ALLOW_SKIP is ignored in CI" >&2
  echo "FAIL: a skipped or unsupported scenario is not a pass ($pass/$total)" >&2
  exit 1
fi
