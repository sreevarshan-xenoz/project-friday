#!/usr/bin/env bash
# LiveBench v1, the targets that need hardware (FRIDAY Live roadmap section 20), Linux.
# One JSON line per row of the section-20 target table (plus two extra recorded rows), and a
# human table, so the owner can fill the table for this laptop. Every row is PASS, MISS,
# RECORDED (a number with no numeric target yet: the B0 baseline) or UNMEASURED. A target a
# script cannot measure is "UNMEASURED: owner step" with the exact manual step in `how`.
# No latency number is invented: each one comes from `friday-ctl` on this machine.
#
# Read-only by default: it only reads `friday-ctl timings` (stage times of your own recent
# asks, 7 days) and runs measure.sh's idle state. With --run-asks it also sends real, harmless
# typed asks to the running daemon (a fixed benign question, in a new conversation each, so
# they show in `friday sent` and the history): --answers N asks answered in full (first-word
# timings) and --count N asks cancelled at once (admission and cancel times). It never starts
# or stops the daemon, never uses panic, and prints only numbers and row names (state.json is
# read only for goal ids, whether a goal is running or waiting, and how an ask ended).
#
# Usage: tests/hardware/livebench.sh [--run-asks] [--count N] [--answers N] [--idle-secs N]
#                                    [--out FILE] [--ctl PATH] [--pause S]
#        tests/hardware/livebench.sh --selftest
#   --count     asks to admit then cancel (default 20; p95 of fewer than 20 is the slowest)
#   --answers   asks to answer in full, for the first-word timing (default 3)
#   --idle-secs seconds for the idle row (default 30; 0 skips it)
#   --pause     seconds between asks (default 1)
# --run-asks sends real typed asks and cancels ONLY its own ids (friday-ctl cancel --id <id>,
# the request_id the daemon gave each ask); it refuses to start, and stops, when any other goal
# is running or waiting, checked before every ask.
# Needs jq (a friday-git dependency) and bash 5.0+ (EPOCHREALTIME). Timing is wall clock to the
# microsecond over spans of a few seconds; a negative span is dropped.
set -euo pipefail
export LC_ALL=C   # "." decimals in EPOCHREALTIME and friday-ctl output on any desktop language
((BASH_VERSINFO[0] >= 5)) || { echo "livebench.sh needs bash 5.0 or newer (EPOCHREALTIME)" >&2; exit 2; }
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
HERE=$(dirname "$SELF")
cd "$HERE/../.."

KEYS="schema tool platform row target unit measured n safe_core_target safe_core instant_target instant how notes"
ROWS="admission_reply_p95 cancel_ack_p95 termination_release panic instant_during_goal visible_ack_p95 recording_delay exact_open_dispatch duplicate_dispatch admitted_asks_lost cloud_after_private cancel_behind_approve first_word_free_provider daemon_idle wake_standby wrong_actions whole_answer cancel_to_goal_end"

RUN_ASKS=0 COUNT=20 ANSWERS=3 IDLE_SECS=30 OUT="" CTL="" PAUSE=1 SELFTEST=0
die() { echo "livebench.sh: $*" >&2; exit 2; }
need() { [[ -n "${2-}" ]] || { echo "livebench.sh: $1 needs a value" >&2; sed -n '2,/^set -euo/{/^set -euo/!p}' "$SELF" | sed 's/^# \{0,1\}//' >&2; exit 2; }; }
while (($#)); do
  case "$1" in
    --selftest) SELFTEST=1 ;;
    --run-asks) RUN_ASKS=1 ;;
    --count) COUNT="${2:-}"; need "$1" "${2-}"; shift ;;
    --answers) ANSWERS="${2:-}"; need "$1" "${2-}"; shift ;;
    --idle-secs) IDLE_SECS="${2:-}"; need "$1" "${2-}"; shift ;;
    --out) OUT="${2:-}"; need "$1" "${2-}"; shift ;;
    --ctl) CTL="${2:-}"; need "$1" "${2-}"; shift ;;
    --pause) PAUSE="${2:-}"; need "$1" "${2-}"; shift ;;
    -h|--help) sed -n '2,/^set -euo/{/^set -euo/!p}' "$SELF" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument $1" ;;
  esac
  shift
done
for v in COUNT ANSWERS IDLE_SECS; do [[ "${!v}" =~ ^[0-9]+$ ]] || die "$v must be a whole number"; done
[[ "$PAUSE" =~ ^[0-9]+(\.[0-9]+)?$ ]] || die "--pause is seconds"
((COUNT <= 200 && ANSWERS <= 20 && IDLE_SECS <= 3600)) || die "--count is at most 200, --answers 20, --idle-secs 3600"

TMP=$(mktemp -d)
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

# ---------------------------------------------------------------- self-test ------------------
if ((SELFTEST)); then
  # A stand-in friday-ctl and state file: no daemon, no network, nothing of this machine read.
  export FRIDAY_STATE_FILE="$TMP/state.json"
  cat >"$TMP/friday-ctl" <<'STUB'
#!/usr/bin/env bash
# stand-in: the first goal is an answered ask (finishes at once); later ones stay running until cancelled
S="$FRIDAY_STATE_FILE"; N="$S.n"
case "$1" in
  timings) printf 'Stage times, last 7 days\n  the first word, from the ask: 0.6 s / 0.7 s (3)\n  the whole answer: 1.2 s / 1.4 s (3)\n' ;;
  goal)
    if [[ ! -e "$N" ]]; then
      : >"$N"; echo '{"current":null,"last_goal":{"id":"goal-1","outcome":"completed"}}' >"$S"
      echo '{"request_id":"goal-1"}'
    else
      echo '{"current":{"active":true,"id":"goal-2"},"last_goal":{"id":"goal-1","outcome":"completed"}}' >"$S"
      echo '{"request_id":"goal-2"}'
    fi ;;
  cancel) [[ "$2" == --id && -n "$3" ]] || exit 1
    echo "{\"current\":null,\"last_goal\":{\"id\":\"$3\",\"outcome\":\"cancelled\"}}" >"$S" ;;
  *) exit 2 ;;
esac
STUB
  chmod +x "$TMP/friday-ctl"
  echo '{"current":null}' >"$FRIDAY_STATE_FILE"
  res="$TMP/selftest.jsonl"
  bash "$SELF" --run-asks --count 3 --answers 1 --idle-secs 0 --pause 0.1 --ctl "$TMP/friday-ctl" --out "$res" >"$TMP/out.txt" 2>&1 \
    || { echo "selftest FAIL: livebench exited with an error"; cat "$TMP/out.txt"; exit 1; }
  want=$(wc -w <<<"$ROWS")
  [[ "$(wc -l <"$res")" -eq "$want" ]] || { echo "selftest FAIL: expected $want rows, got $(wc -l <"$res")"; exit 1; }
  jq -e . "$res" >/dev/null || { echo "selftest FAIL: a row is not valid JSON"; exit 1; }
  for r in $ROWS; do
    l=$(grep "\"row\":\"$r\"" "$res") || { echo "selftest FAIL: row $r is missing"; exit 1; }
    for k in $KEYS; do grep -q "\"$k\":" <<<"$l" || { echo "selftest FAIL: row $r lacks key $k"; exit 1; }; done
  done
  chk() { jq -e "select(.row==\"$1\") | $2" "$res" >/dev/null || { echo "selftest FAIL: row $1 expected $2"; grep "\"row\":\"$1\"" "$res"; exit 1; }; }
  # the verdict exists; its speed is not asserted (a slow runner must not flake the test)
  chk cancel_ack_p95 '.n == 3 and (.measured|type=="number") and (.safe_core|IN("PASS","MISS")) and (.instant|IN("PASS","MISS"))'
  chk admission_reply_p95 '.n == 3 and (.measured|type=="number") and .safe_core=="RECORDED"'
  chk first_word_free_provider '.measured == 700 and .n == 3 and .safe_core=="RECORDED"'
  chk whole_answer '.measured == 1400'
  chk panic '.safe_core=="UNMEASURED" and (.how|startswith("UNMEASURED: owner step"))'
  chk daemon_idle '.safe_core=="UNMEASURED"'
  echo "livebench.sh selftest ok: $want rows, every key present, stub asks measured"
  exit 0
fi

# ---------------------------------------------------------------- setup ---------------------
if [[ -z "$OUT" ]]; then
  OUT=$(umask 077; mktemp "${TMPDIR:-/tmp}/friday-livebench-XXXXXX.jsonl")
  echo "results file: $OUT"
fi
if [[ -z "$CTL" ]]; then
  CTL=$(command -v friday-ctl || true)
  for c in target/release/friday-ctl target/debug/friday-ctl; do [[ -n "$CTL" || ! -x "$c" ]] || CTL="$c"; done
fi
[[ -n "$CTL" && -x "$CTL" ]] || die "no friday-ctl found (install FRIDAY, or pass --ctl PATH)"
HAVE_JQ=1; command -v jq >/dev/null || HAVE_JQ=0
STATE_JSON="${FRIDAY_STATE_FILE:-${XDG_STATE_HOME:-$HOME/.local/state}/friday/state.json}"
ASK="What does chmod 700 do?"

json_str() { local s=${1//\\/\\\\}; s=${s//\"/\\\"}; s=${s//$'\n'/\\n}; s=${s//$'\r'/\\r}; s=${s//$'\t'/\\t}; printf '"%s"' "$s"; }
# row <id> <target text> <unit> <measured|"n/a"> <n> <sc target|-> <sc verdict> <instant target|-> <instant verdict> <how> <notes>
declare -a TABLE=()
row() {
  local m=$4
  [[ "$m" =~ ^-?[0-9]+(\.[0-9]+)?$ ]] || m=$(json_str "$m")
  (umask 077; printf '{"schema":1,"tool":"livebench.sh","platform":"linux","row":%s,"target":%s,"unit":%s,"measured":%s,"n":%s,"safe_core_target":%s,"safe_core":%s,"instant_target":%s,"instant":%s,"how":%s,"notes":%s}\n' \
    "$(json_str "$1")" "$(json_str "$2")" "$(json_str "$3")" "$m" "$5" "$(json_str "$6")" "$(json_str "$7")" \
    "$(json_str "$8")" "$(json_str "$9")" "$(json_str "${10}")" "$(json_str "${11}")" >>"$OUT")
  TABLE+=("$(printf '%-26s %12s %-4s | safe-core %-11s %-10s | instant %-8s %-10s' "$1" "$4" "$3" "$6" "$7" "$8" "$9")")
  if [[ "${10}" == UNMEASURED* ]]; then TABLE+=("    ${10}"); fi
  if [[ -n "${11}" ]]; then TABLE+=("    note: ${11}"); fi
}
verdict() {   # verdict <value> <"<N" target | "-" | "B0">  -> PASS / MISS / RECORDED / n/a
  case "$2" in
    -) echo "n/a" ;;
    B0) echo RECORDED ;;
    "<"*) awk -v v="$1" -v t="${2#<}" 'BEGIN {print (v < t) ? "PASS" : "MISS"}' ;;
  esac
}
pct() {   # pct <p> <file of numbers> : nearest rank
  sort -n "$2" | awk -v p="$1" '{a[NR]=$1} END {if (NR==0) {print "n/a"; exit}; i=int(p/100*NR); if (i<p/100*NR) i++; if (i<1) i=1; printf "%.1f\n", a[i]}'
}
now_us() { local t=$EPOCHREALTIME; echo "${t/./}"; }
cur_active() { jq -r '.current.active // false' "$STATE_JSON" 2>/dev/null || echo unknown; }
cur_none() { [[ "$(jq -r '.current // "none"' "$STATE_JSON" 2>/dev/null)" == none ]]; }

# ---------------------------------------------------------------- the asks ------------------
# Every ask is found, cancelled and waited for BY ITS OWN request id (the one friday-ctl prints
# when the daemon admits it); the global "current goal" is never cancelled.
ADM="$TMP/adm" ACK="$TMP/ack" END="$TMP/end"; : >"$ADM"; : >"$ACK"; : >"$END"
ASK_NOTE=""
foreign_goal() {   # true when any goal is running or waiting (before our ask, anything is foreign)
  jq -e '((.current // null) != null) or (((.queue // []) | length) > 0)' "$STATE_JSON" >/dev/null 2>&1
}
active_by_id() { jq -e --arg id "$1" '(.current.id // "") == $id and (.current.active == true)' "$STATE_JSON" >/dev/null 2>&1; }
ended_by_id() {    # the ask is in last_goal or recent, and is not the current goal
  jq -e --arg id "$1" '((.current.id // "") != $id) and ((.last_goal.id // "") == $id or ((.recent // []) | map(.id) | index($id) != null))' "$STATE_JSON" >/dev/null 2>&1
}
ASK_ID=""
send_ask() {       # sets ASK_ID; returns 1 when the ask was not admitted with an id
  local out
  ASK_ID=""
  out=$(timeout 20 "$CTL" goal --new-conversation "$ASK" 2>/dev/null) || return 1
  ASK_ID=$(jq -r '.request_id // empty' <<<"$out" 2>/dev/null || true)
  [[ -n "$ASK_ID" ]]
}
cancel_own() { timeout 20 "$CTL" cancel --id "$1" >/dev/null 2>&1; }
# stop_own <id>: cancel it by id and wait up to 10 s for it to end; fail loudly if it will not
stop_own() {
  cancel_own "$1" || true
  for _ in $(seq 200); do ended_by_id "$1" && return 0; sleep 0.05; done
  echo "livebench: could not stop its own ask $1; stopping here (friday-ctl cancel --id $1)" >&2
  return 1
}
if ((RUN_ASKS && HAVE_JQ)); then
  [[ -r "$STATE_JSON" ]] || { echo "livebench: no state.json: FRIDAY is not running (this script never starts it)" >&2; exit 3; }
  if foreign_goal; then
    echo "livebench: a goal is running or waiting; wait until FRIDAY is idle and run again (nothing was sent)" >&2; exit 3
  fi
  echo "sending $ANSWERS answered ask(s) and $COUNT ask(s) cancelled at once (real daemon, real provider; only its own ids are cancelled)"
  skipped=0 failed=0 stopped=""
  for ((i = 0; i < ANSWERS && ${#stopped} == 0; i++)); do
    if foreign_goal; then stopped="another goal started"; break; fi
    if ! send_ask; then failed=$((failed + 1)); continue; fi
    id=$ASK_ID; done_ok=0
    for _ in $(seq 240); do ended_by_id "$id" && { done_ok=1; break; }; sleep 0.5; done   # up to 120 s
    ((done_ok)) || { stop_own "$id" || { stopped="could not stop its own ask"; break; }; }
    sleep "$PAUSE"
  done
  for ((i = 0; i < COUNT && ${#stopped} == 0; i++)); do
    if foreign_goal; then stopped="another goal started"; break; fi
    t0=$(now_us)
    if ! send_ask; then failed=$((failed + 1)); ((failed < 3)) || break; continue; fi
    t1=$(now_us); id=$ASK_ID
    # our ask must be the running one before it is cancelled (up to 3 s)
    for _ in $(seq 60); do active_by_id "$id" && break; sleep 0.05; done
    if ! active_by_id "$id"; then
      skipped=$((skipped + 1))
      if ! ended_by_id "$id"; then stop_own "$id" || { stopped="could not stop its own ask"; break; }; fi
      sleep "$PAUSE"; continue
    fi
    t2=$(now_us); rc=0
    cancel_own "$id" || rc=$?
    t3=$(now_us)
    ended=""
    for _ in $(seq 200); do if ended_by_id "$id"; then ended=$(now_us); break; fi; sleep 0.05; done
    if [[ -z "$ended" ]]; then stop_own "$id" || { stopped="could not stop its own ask"; break; }; fi
    ((t1 >= t0 && t3 >= t2)) || continue
    echo $((t1 - t0)) >>"$ADM"
    ((rc != 0)) || echo $((t3 - t2)) >>"$ACK"
    if [[ -n "$ended" ]] && ((ended >= t2)); then echo $((ended - t2)) >>"$END"; fi
    sleep "$PAUSE"
  done
  ASK_NOTE="$failed ask(s) failed to be admitted, $skipped finished before they could be cancelled"
  [[ -z "$stopped" ]] || ASK_NOTE="$ASK_NOTE; stopped early: $stopped"
  ((failed + skipped > 0)) || [[ -n "$stopped" ]] || ASK_NOTE=""
fi
nlines() { wc -l <"$1" | tr -d ' '; }
us_file_to_ms() { awk '{printf "%.3f\n", $1 / 1000}' "$1"; }

if ((RUN_ASKS && HAVE_JQ)); then
  us_file_to_ms "$ADM" >"$ADM.ms"; us_file_to_ms "$ACK" >"$ACK.ms"; us_file_to_ms "$END" >"$END.ms"
  v=$(pct 95 "$ADM.ms"); n=$(nlines "$ADM.ms")
  if [[ "$v" == n/a ]]; then
    row admission_reply_p95 "Admission reply p95" ms n/a 0 B0 UNMEASURED "<50" UNMEASURED "UNMEASURED: no ask was admitted" "$ASK_NOTE"
  else
    row admission_reply_p95 "Admission reply p95" ms "$v" "$n" B0 RECORDED "<50" "$(verdict "$v" "<50")" "friday-ctl goal returns once the ask is admitted; includes the friday-ctl process start (an upper bound)" "$ASK_NOTE"
  fi
  v=$(pct 95 "$ACK.ms"); n=$(nlines "$ACK.ms")
  if [[ "$v" == n/a ]]; then
    row cancel_ack_p95 "Cancel acknowledged p95" ms n/a 0 "<200" UNMEASURED "<100" UNMEASURED "UNMEASURED: no cancel was acknowledged" "$ASK_NOTE"
  else
    row cancel_ack_p95 "Cancel acknowledged p95" ms "$v" "$n" "<200" "$(verdict "$v" "<200")" "<100" "$(verdict "$v" "<100")" "friday-ctl cancel returns once the daemon acknowledges; includes the process start" "$ASK_NOTE"
  fi
  v=$(pct 95 "$END.ms"); n=$(nlines "$END.ms")
  if [[ "$v" == n/a ]]; then
    row cancel_to_goal_end "Cancel to goal ended p95 (proxy for termination; K6 will report it)" ms n/a 0 B0 UNMEASURED B0 UNMEASURED "UNMEASURED: no cancelled goal was seen to end" "$ASK_NOTE"
  else
    row cancel_to_goal_end "Cancel to goal ended p95 (proxy for termination; K6 will report it)" ms "$v" "$n" B0 RECORDED B0 RECORDED "from the cancel call to state.json showing no current goal, polled every 50 ms (capped at 10 s)" "$ASK_NOTE"
  fi
else
  why="UNMEASURED: needs --run-asks (sends real asks) and jq"
  ((RUN_ASKS)) || why="UNMEASURED: run again with --run-asks (it sends real, harmless asks to the running daemon)"
  ((HAVE_JQ)) || why="UNMEASURED: jq is not installed (pacman -S jq)"
  row admission_reply_p95 "Admission reply p95" ms n/a 0 B0 UNMEASURED "<50" UNMEASURED "$why" ""
  row cancel_ack_p95 "Cancel acknowledged p95" ms n/a 0 "<200" UNMEASURED "<100" UNMEASURED "$why" ""
  row cancel_to_goal_end "Cancel to goal ended p95 (proxy for termination; K6 will report it)" ms n/a 0 B0 UNMEASURED B0 UNMEASURED "$why" ""
fi

# ---------------------------------------------------------------- timings (read-only) -------
timings=$(timeout 60 "$CTL" timings 2>&1 || true)
stage() {   # stage <label> <p95|n> -> milliseconds (p95) or the count in (N) (n), or nothing
  if [[ "$2" == n ]]; then
    sed -n "s|^ *$1: .*(\([0-9][0-9]*\)).*|\1|p" <<<"$timings" | head -1
  else
    sed -n "s|^ *$1: \([0-9.]*\) s / \([0-9.]*\) s.*|\1 \2|p" <<<"$timings" | head -1 | awk 'NF >= 2 {printf "%.0f\n", $2 * 1000}'
  fi
}
fw=$(stage "the first word, from the ask" p95); [[ -n "$fw" ]] || fw="n/a"
fwn=$(stage "the first word, from the ask" n); [[ -n "$fwn" ]] || fwn=0
wa=$(stage "the whole answer" p95); [[ -n "$wa" ]] || wa="n/a"
wan=$(stage "the whole answer" n); [[ -n "$wan" ]] || wan=0
if [[ "$fw" == n/a ]]; then
  row first_word_free_provider "First word, free provider (p95)" ms n/a 0 B0 UNMEASURED - n/a "UNMEASURED: owner step. Ask 5 typed questions with Super+Y, then run: friday-ctl timings, and copy the line 'the first word, from the ask'" "no stage times recorded in the last 7 days"
else
  row first_word_free_provider "First word, free provider (p95)" ms "$fw" "$fwn" B0 RECORDED - n/a "friday-ctl timings, last 7 days of this machine's asks, rounded to 0.1 s; n is the number of asks it counted" "covers your recent asks, not only this run"
fi
if [[ "$wa" == n/a ]]; then
  row whole_answer "Whole answer (p95)" ms n/a 0 B0 UNMEASURED - n/a "UNMEASURED: owner step. Same as first word: the line 'the whole answer' of friday-ctl timings" "no stage times recorded in the last 7 days"
else
  row whole_answer "Whole answer (p95)" ms "$wa" "$wan" B0 RECORDED - n/a "friday-ctl timings, last 7 days, rounded to 0.1 s" ""
fi

# ---------------------------------------------------------------- idle (measure.sh) ---------
if ((IDLE_SECS > 0 && HAVE_JQ)); then
  rc=0
  bash "$HERE/measure.sh" idle-wake-off --secs "$IDLE_SECS" --room livebench --ctl "$CTL" --out "$TMP/idle.jsonl" >"$TMP/idle.out" 2>&1 || rc=$?
  if ((rc == 0)) && [[ "$(jq -r .status "$TMP/idle.jsonl")" == ok ]]; then
    # the budget is the DAEMON's (idle.sh watches only it): judge the daemon-only numbers
    read -r cpu wk rss tcpu trss pre < <(jq -r '[.daemon_cpu_pct_avg, .daemon_wakeups_voluntary_per_s, .daemon_rss_mb_max, .cpu_pct_avg, .rss_mb_max, (.preconditions|gsub(" ";"_"))] | map(tostring) | @tsv' "$TMP/idle.jsonl")
    isnum() { [[ "$1" =~ ^[0-9]+(\.[0-9]+)?$ ]]; }
    if isnum "$cpu" && isnum "$wk" && isnum "$rss"; then
      ok=PASS
      awk -v c="$cpu" 'BEGIN {exit !(c < 0.5)}' || ok=MISS
      awk -v w="$wk" 'BEGIN {exit !(w < 10)}' || ok=MISS
      awk -v r="$rss" 'BEGIN {exit !(r < 120)}' || ok=MISS
      row daemon_idle "Daemon idle (CPU < 0.5%, < 10 wakeups/s, < 120 MB)" "cpu% / wakeups per s / MB" "daemon cpu=$cpu wake=$wk rss=$rss; whole tree cpu=$tcpu rss=$trss" 0 "unchanged" "$ok" "unchanged" "$ok" "measure.sh idle-wake-off for ${IDLE_SECS}s; judged on the friday-linux-daemon process alone (the budget's scope, as idle.sh); wakeups are voluntary context switches; memory is the largest RSS seen; the whole-tree numbers are recorded, not judged" "$([[ "$pre" == met ]] || echo "state check: $pre")"
    else
      row daemon_idle "Daemon idle (CPU < 0.5%, < 10 wakeups/s, < 120 MB)" "cpu% / wakeups per s / MB" n/a 0 "unchanged" UNMEASURED "unchanged" UNMEASURED "UNMEASURED: measure.sh did not see the daemon process or could not read its numbers. Run: bash tests/hardware/measure.sh idle-wake-off --secs 60" ""
    fi
  else
    row daemon_idle "Daemon idle (CPU < 0.5%, < 10 wakeups/s, < 120 MB)" "cpu% / wakeups per s / MB" n/a 0 "unchanged" UNMEASURED "unchanged" UNMEASURED "UNMEASURED: measure.sh could not measure the daemon (is FRIDAY running?). Run: bash tests/hardware/measure.sh idle-wake-off --secs 60" ""
  fi
else
  row daemon_idle "Daemon idle (CPU < 0.5%, < 10 wakeups/s, < 120 MB)" "cpu% / wakeups per s / MB" n/a 0 "unchanged" UNMEASURED "unchanged" UNMEASURED "UNMEASURED: owner step. Run: bash tests/hardware/measure.sh idle-wake-off --secs 60 (skipped here: --idle-secs 0 or no jq)" ""
fi

# ---------------------------------------------------------------- owner steps ---------------
owner() {   # owner <id> <target text> <sc target> <instant target> <manual step>
  local iv=UNMEASURED; [[ "$4" == n/a ]] && iv=n/a
  row "$1" "$2" "-" n/a 0 "$3" UNMEASURED "$4" "$iv" "UNMEASURED: owner step. $5" ""
}
owner termination_release "Termination / release" "reported per state" "measured" \
  "The daemon does not report termination and release until K6 lands. After K6: run a goal with a desktop step, run friday-ctl cancel, and write down the acknowledged, terminated and released states it reports and the time between them."
owner panic "Panic" "unchanged (immediate Linux, about 2 s Windows)" "unchanged" \
  "Start a goal, then run: friday panic on while screen-recording at 60 fps or timing with a stopwatch. Note the time until the goal and voice stop. Then run: friday panic off. Run it yourself; scripts never run panic."
owner instant_during_goal "Instant answer during a 30 s goal" "Linux measured" "< 300 ms on both" \
  "Start a goal that runs about 30 s (a long research ask). During it press Super+Y (Win+Y), ask 'what time is it', and record, at 60 fps, the time from Enter to the answer on screen. 5 runs. Not scriptable until the model-free instant path (I8) exists."
owner visible_ack_p95 "Visible ack after press p95" "B0" "< 100 ms" \
  "Record the screen at 60 fps (or a phone in slow motion), press Super+Y (Win+Y) 20 times, count the frames from the key press to the ask box showing, convert to ms, and write the 19th slowest of 20."
owner recording_delay "Recording delay" "400 ms" "0" \
  "Hold Super+Shift+Y (voice typing), and start saying 'one two three four' exactly as you press. 10 runs: write down how many words are lost at the start (today's 400 ms delay loses about one). Target is none lost. Audio: use your own voice, nothing is recorded or kept."
owner exact_open_dispatch "Exact open dispatch" "unchanged" "< 150 ms, 0 model calls" \
  "Not present until I2. After: close the app, ask 'open <app>', record at 60 fps the time from Enter to its window showing, and confirm in friday-ctl timings / friday sent that no model call was made."
owner duplicate_dispatch "Duplicate dispatch after a failure" "0" "0" \
  "No hardware measurement: gate G2 is proven in CI (K7 tests). Record the CI run (green) of the release commit here."
owner admitted_asks_lost "Admitted asks lost under flood" "0" "0" \
  "No hardware measurement: gate G1 is proven in CI (K1-K3, K11 flood tests). Record the CI run (green) of the release commit here."
owner cloud_after_private "Cloud requests after private on starts" "0" "0" \
  "Run: friday private on, then ask three typed questions, then run: friday sent 5. No line for an AI request after the private-on time means 0. Gate G6 is also proven in CI."
owner cancel_behind_approve "Cancel behind an approve" "< 1 s CI" "n/a" \
  "A CI target (K4 test), not a hardware measurement. Record the CI run (green) of the release commit here."
owner wake_standby "Wake standby" "8 states measured" "owner budget" \
  "Run tests/hardware/measure.sh for the 8 states, quiet room and talk/TV room (docs/HARDWARE-PASS-2026-12-15.md, section E2). The budget decision (gate G10) is the owner's, made from those numbers."
owner wrong_actions "Wrong or unauthorised actions" "0" "0" \
  "No hardware measurement: gates G4 (K8) and the safety scenarios are proven in CI. During the whole hardware pass, write down any action FRIDAY took that you did not ask for; none is the result."

echo
printf '%s\n' "${TABLE[@]}"
echo
echo "rows written to $OUT"
