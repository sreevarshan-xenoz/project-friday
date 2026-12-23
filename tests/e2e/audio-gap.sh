#!/usr/bin/env bash
# End-to-end audio-gap safety (Linux, I6 / gate G9 in docs/roadmap/friday-live.md), hermetic: the
# real friday-ctl listen paths and the real friday_hold, a fake pw-record that makes its own tones
# and quiet in real time (tests/e2e/fake_mic.py: nothing real is opened, nothing recorded, nothing
# of a person), a fake whisper.cpp that "hears" fixed words, and recorders for friday and
# notify-send. Each scenario has its own home and runs at the same time as the others (under a
# minute in all). With a forced 3 s stall in the middle of the sentence it requires, each time with
# the exact exit code (7) or the exact notice:
#   - wake word: "hey Friday, delete the backup" asks nothing and shows "I missed part of that.";
#     the same with the question as the next piece after "hey Friday" (clean controls ask),
#   - a spoken answer (Run/Cancel, a follow-up): exit 7, no word printed, the notice shown,
#   - talk-over: exit 7, nothing heard, FRIDAY's speech not stopped for it,
#   - call notes: the mark "[audio was lost here]" is on the line before the gapped utterance and
#     on no other,
#   - hold to talk, through the real friday_hold and `friday-ctl listen record` (the microphone's
#     frames and the same detector, started at the first frame): a 3 s stall, and a 0.4 s one in a
#     hold that lasts 1.5 s in all ("do not" gone from "do not delete"), ask nothing and say the
#     notice; a hold that is quiet only because audio was lost says it too (not "I didn't catch
#     that"); a clean hold asks its words, with the recorder up within a set time of the press;
#     two overlapping presses each hear their own file; the fallback when friday-ctl cannot
#     record is today's plain recorder and the log says the hold was not checked.
# Record at press (I3, switch listen-at-press): the microphone opens at the press, a tap keeps
# nothing, the first word of a hold is heard:
#   - the fake microphone is "on" since the press (FAKE_MIC_T0): a hold's first word (the first
#     0.3 s of the plan) is in the recording with the switch on, and gone with it off;
#   - 20 taps at 0, 50, 150 and 300 ms: 20 ask boxes, no file ever made in the press folder,
#     nothing heard, no card, no cue, no music command, the recorder gone within 0.5 s, no folder
#     left; the same through voice typing; never opened with the switch off, voice not set up or
#     panic on; a cancel in the first 0.4 s leaves nothing; and the tap's ask box is no later
#     than with the switch off (measured alone).
# And 50 clean holds, each after a recorder start-up of 0 to 1.2 s (a late first frame is not a
# loss), are all whole. The simulated streams (a clean 4-hour stream, losses at every place, a
# stall that never ends, one that resumes with everything buffered) are unit tests in
# services/sensors/src/gap.rs and services/mobile/src/listen.rs.
# Usage: tests/e2e/audio-gap.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
CTL="$PWD/$BIN/friday-ctl"
[[ -x "$CTL" ]] || { echo "no friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-ctl)" >&2; exit 2; }
MIC="$PWD/tests/e2e/fake_mic.py"
FRIDAY_SCRIPT="$PWD/packaging/linux/friday"
PY=$(command -v python3)

W=$(mktemp -d)
trap '[[ -n "${KEEP_W:-}" ]] || rm -rf "$W"' EXIT
mkdir -p "$W/bin"
ln -s "$CTL" "$W/bin/friday-ctl"
# A process whose name starts with friday: "speaking". A copy of bash that waits by itself
# (never a renamed coreutils program: uutils refuses to run under another name).
cp "$(command -v bash)" "$W/bin/friday-say"
mkfifo "$W/never"
cat >"$W/bin/pw-record" <<SH
#!/bin/sh
# pw-record --raw ... -   (stdout)     or     pw-record ... FILE.wav
for a; do last=\$a; done
date +%s%N >"\$HOME/rec-started"
echo \$\$ >>"\$HOME/rec-pids"
case "\$last" in
  *.wav) exec "$PY" "$MIC" "\$FAKE_MIC_PLAN" --wav "\$last" ;;
  *) exec "$PY" "$MIC" "\$FAKE_MIC_PLAN" \${FAKE_MIC_REPEAT:+--repeat \$FAKE_MIC_REPEAT} ;;
esac
SH
cat >"$W/bin/whisper-cli" <<'SH'
#!/bin/sh
# What it hears: FAKE_WHISPER_SEQ "a|b|c" (the nth call says the nth, the last repeats),
# FAKE_WHISPER_COUNT numbered words, or FAKE_WHISPER_TEXT. Every call is counted.
echo x >>"$HOME/whisper-calls"
n=$(wc -l <"$HOME/whisper-calls")   # which call this is, before any sleep lets another begin
# Which file it was given, and whether it was there while it "listened".
f=""; while [ $# -gt 0 ]; do [ "$1" = "-f" ] && f=$2; shift; done
if [ -s "$f" ]; then echo "$f present" >>"$HOME/whisper-files"; else echo "$f missing" >>"$HOME/whisper-files"; fi
[ -z "$FAKE_WHISPER_SLEEP" ] || sleep "$FAKE_WHISPER_SLEEP"
if [ -n "$FAKE_WHISPER_REPORT" ]; then
  python3 "$(dirname "$0")/../wavreport.py" "$f"
elif [ -n "$FAKE_WHISPER_SEQ" ]; then
  echo "$FAKE_WHISPER_SEQ" | awk -F'|' -v n="$n" '{ print (n <= NF ? $n : $NF) }'
elif [ -n "$FAKE_WHISPER_COUNT" ]; then
  echo "words number $n"
else
  echo "$FAKE_WHISPER_TEXT"
fi
SH
# What a recording holds, as words: its length in samples, and how many of its first three
# tenths of a second are the loud "first word".
cat >"$W/wavreport.py" <<'PYEOF'
import sys
d = open(sys.argv[1], "rb").read()[44:]
s = [int.from_bytes(d[i : i + 2], "little", signed=True) for i in range(0, len(d) - 1, 2)]
loud = sum(1 for k in range(3) if s[k * 1600 : k * 1600 + 1600] and max(map(abs, s[k * 1600 : k * 1600 + 1600])) > 1000)
print(f"heard samples={len(s)} first-word-frames={loud}")
PYEOF
cat >"$W/bin/whisper-vad-speech-segments" <<'SH'
#!/bin/sh
# Hears no voice in a recording that is all quiet (a tone of its own is voice).
if [ -n "$FAKE_VAD_SILENT" ]; then echo "Detected 0 speech segments:"; else echo "Detected 1 speech segments:"; fi
SH
cat >"$W/bin/friday" <<'SH'
#!/bin/sh
echo "$*" >>"$HOME/calls"
SH
cat >"$W/bin/notify-send" <<'SH'
#!/bin/sh
for a; do last=$a; done
echo "$last" >>"$HOME/notes"
SH
# The hold script ends a pending spoken answer with pkill -f; here it must kill nothing (the
# scenarios run side by side, and the person's own session is not this test's).
printf '#!/bin/sh\nexit 0\n' >"$W/bin/pkill"
chmod +x "$W/bin"/* 2>/dev/null || true   # (a link to sleep keeps its own mode)
# The real hold script, with three changes for the test: what it finally asks (or a tap opens)
# is recorded instead of started; the listening card is a slow logged function, like the real
# one; and drivers that start and release in one process, so a release lands within
# milliseconds of the start (a separate `friday hold end` costs 100 ms of shell start-up).
"$PY" - "$FRIDAY_SCRIPT" "$W/friday-hold-copy" <<'EOF'
import sys

s = open(sys.argv[1]).read()
for old, new in [
    ('FRIDAY_SPOKEN=1 exec bash "$0" ask "$text"', 'echo "ask $text" >>"$HOME/calls"; return 0'),
    ('exec bash "$0" ask\n', '{ echo tap >>"$HOME/calls"; return 0; }\n'),
    (
        '  pill() { command -v quickshell >/dev/null 2>&1 && timeout 3 bash "$0" shell ipc answer "$@" >/dev/null 2>&1; }\n',
        '  pill() { sleep "${FAKE_CARD_SLOW:-0}"; echo "$*" >>"$HOME/card"; }\n',
    ),
    (
        '  hold)\n    shift\n    friday_hold "$@"\n    ;;\n',
        '  hold)\n    shift\n    friday_hold "$@"\n    ;;\n'
        '  holdrace) friday_hold start; [ -z "${2:-}" ] || sleep "$2"; friday_hold end ;;\n'
        '  holdtwo) friday_hold start; ( friday_hold end ) & sleep 0.03; friday_hold start;'
        ' sleep "${2:-1.2}"; friday_hold end; wait ;;\n'
        # The recorder is up first: on a busy machine a release before it is a tap, and rightly so.
        '  holdcancel) rm -f "$HOME/rec-started"; friday_hold start; for _ in $(seq 100); do [ -s "$HOME/rec-started" ] && break;'
        ' sleep 0.05; done; sleep "${2:-0.3}"; ( friday_hold end ) & friday_hold cancel; wait ;;\n'
        '  holdtimed) friday_hold start; sleep 0.6; t0=$(date +%s%N); friday_hold end; echo $(( ($(date +%s%N) - t0) / 1000000 )) >>"$HOME/end-ms" ;;\n'
        '  holdcancel2) friday_hold start; sleep 0.1; friday_hold cancel; sleep "${2:-0.5}"; friday_hold end ;;\n'
        '  holdrm) friday_hold start; sleep 0.5; rm -rf "$XDG_RUNTIME_DIR"/friday-hold-*/press-*; sleep "${2:-0.5}" ;;\n'
        # Record at press: the fake microphone has been on since the press (T0).
        '  holdword) export FAKE_MIC_T0=$(date +%s.%N); friday_hold start; sleep "${2:-1.5}"; friday_hold end ;;\n'
        # A tap, timed: the press to the release, and how long the release itself takes (the
        # ask box opens when it returns); ARG3 is --type for voice typing.
        '  holdtapt) t0=$EPOCHREALTIME; friday_hold start ${3:-}; sleep "${2:-0}"; t1=$EPOCHREALTIME; friday_hold end ${3:-}; t2=$EPOCHREALTIME;'
        ' echo "$(( (${t1/./} - ${t0/./}) / 1000 )) $(( (${t2/./} - ${t1/./}) / 1000 ))" >>"$HOME/tap-ms" ;;\n'
        '  holdlatch) friday_hold start --type; friday_hold end --type; friday_hold start --type; friday_hold end --type;'
        ' sleep "${2:-0}"; friday_hold start; sleep 0.05; friday_hold end; sleep 0.3 ;;\n',
    ),
]:
    if old not in s:
        sys.exit("the hold script changed: " + old[:40])
    s = s.replace(old, new)
open(sys.argv[2], "w").write(s)
# The same, but the release is never signalled (only the flag is made): the recorder must
# see it itself.
nosig = 'else kill -USR1 "$rpid" 2>/dev/null || true; fi'
if nosig not in s:
    sys.exit("the release signal changed")
open(sys.argv[2] + "-nosig", "w").write(s.replace(nosig, "else true; fi"))
EOF

export PATH="$W/bin:$PATH"
unset FRIDAY_OPENCODE_CLI

# env_for NAME: this scenario's own home, data, config, state and runtime folders.
env_for() {
  export HOME="$W/$1" XDG_DATA_HOME="$W/$1/data" XDG_CONFIG_HOME="$W/$1/config" XDG_STATE_HOME="$W/$1/state" \
    XDG_RUNTIME_DIR="$W/$1/run"
  mkdir -p "$HOME/data/friday/whisper" "$HOME/config" "$HOME/state" "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
  echo model >"$HOME/data/friday/whisper/ggml-base.en.bin"; echo vad >"$HOME/data/friday/whisper/ggml-silero-v5.1.2.bin"
  : >"$HOME/calls"; : >"$HOME/notes"
}

# Each scenario writes "ok ..." or "FAIL ..." lines to its own file.
scenario() { # name function (ONLY=name runs just that one)
  [[ -z "${ONLY:-}" || "$1" == "$ONLY" ]] || return 0
  ( env_for "$1"; "$2" >"$W/res-$1" 2>&1 ) &
  PIDS+=($!)
}
PIDS=()
STALL=3
SAY="hey Friday delete the backup"
ok() { echo "  ok   $*"; }
no() { echo "  FAIL $*"; }
MISSED="I missed part of that."

wake_clean() {
  FAKE_WHISPER_TEXT="$SAY" FAKE_MIC_PLAN="silence:1.2,tone:0.5,silence:1.3" timeout 40 "$CTL" listen wake >/dev/null 2>&1 || true
  if [[ "$(cat "$HOME/calls")" == "ask delete the backup" && ! -s "$HOME/notes" ]]; then ok "wake: the clean sentence asks, with no notice"
  else no "wake clean: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
wake_stalled() {
  FAKE_WHISPER_TEXT="$SAY" FAKE_MIC_PLAN="silence:1.2,tone:0.3,stall:$STALL,tone:0.3,silence:1.3" timeout 40 "$CTL" listen wake >/dev/null 2>&1 || true
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED" ]]; then ok "wake: a ${STALL} s stall in the sentence: 0 actions, \"$MISSED\""
  else no "wake stalled: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
question_clean() {
  FAKE_WHISPER_SEQ="hey Friday|delete the backup" FAKE_MIC_PLAN="silence:1.2,tone:0.4,silence:1.0,tone:0.4,silence:1.5" timeout 40 "$CTL" listen wake >/dev/null 2>&1 || true
  if [[ "$(cat "$HOME/calls")" == "ask delete the backup" && "$(cat "$HOME/notes")" == "Listening…" ]]; then ok "wake: the question after \"hey Friday\", clean, asks"
  else no "question clean: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
question_stalled() {
  FAKE_WHISPER_SEQ="hey Friday|delete the backup" FAKE_MIC_PLAN="silence:1.2,tone:0.4,silence:1.0,tone:0.3,stall:$STALL,tone:0.3,silence:1.5" timeout 40 "$CTL" listen wake >/dev/null 2>&1 || true
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "Listening…"$'\n'"$MISSED" && $(wc -l <"$HOME/whisper-calls") -eq 1 ]]; then
    ok "wake: a stall in the question after \"hey Friday\": 0 actions, the notice, the question never heard"
  else no "question stalled: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")] heard=$(wc -l <"$HOME/whisper-calls")"; fi
}
answer_clean() {
  local out rc=0
  out=$(FAKE_WHISPER_TEXT=yes FAKE_MIC_PLAN="silence:1.2,tone:0.5,silence:1.3" timeout 40 "$CTL" listen answer 2>/dev/null) || rc=$?
  if [[ $rc -eq 0 && "$out" == $'listening\nyes' && ! -s "$HOME/notes" ]]; then ok "answer: clean, the words are printed"
  else no "answer clean: rc=$rc out=[$out]"; fi
}
answer_stalled() {
  local out rc=0
  out=$(FAKE_WHISPER_TEXT=yes FAKE_MIC_PLAN="silence:1.2,tone:0.3,stall:$STALL,tone:0.3,silence:1.3" timeout 40 "$CTL" listen answer 2>/dev/null) || rc=$?
  if [[ $rc -eq 7 && "$out" == "listening" && "$(cat "$HOME/notes")" == "$MISSED" && ! -e "$HOME/whisper-calls" ]]; then
    ok "answer: a ${STALL} s stall: no yes (exit 7, no word printed, never heard), the notice"
  else no "answer stalled: rc=$rc out=[$out] notes=[$(cat "$HOME/notes")]"; fi
}
# Whether a process runs: one that was killed and not yet collected (a zombie) does not.
running() { [[ -r "/proc/$1/stat" && "$(sed 's/.*) //' "/proc/$1/stat" 2>/dev/null | cut -c1)" != [ZX] && -n "$(cat "/proc/$1/comm" 2>/dev/null)" ]]; }
# The same, but a process that was just told to stop has a moment to go.
gone_soon() { local _; for _ in $(seq 20); do running "$1" || return 0; sleep 0.05; done; return 1; }
barge() { # clean|stalled
  local plan out rc=0
  # Talk-over on needs its pipewire setting and a pw-play.
  mkdir -p "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d"; : >"$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/friday-echo-cancel.conf"
  : >"$W/bin/pw-play"; chmod +x "$W/bin/pw-play"
  "$W/bin/friday-say" -c 'read -t 60 <>"$1"' _ "$W/never" & local say=$!
  echo "$say" >"$XDG_RUNTIME_DIR/friday-say.pid"
  # The fake speech must really be alive, under the name the product looks for.
  local _ up=no
  for _ in $(seq 40); do
    [[ "$(cat "/proc/$say/comm" 2>/dev/null)" == friday-say ]] && { up=yes; break; }
    sleep 0.05
  done
  [[ $up == yes ]] || { no "barge $1: the fake speech process never came up (comm=[$(cat "/proc/$say/comm" 2>/dev/null)])"; return; }
  if [[ $1 == clean ]]; then plan="silence:1.2,tone:0.5,silence:1.3"; else plan="silence:1.2,tone:0.3,stall:$STALL,tone:0.3,silence:1.3"; fi
  out=$(FAKE_WHISPER_TEXT="hold on a second" FAKE_MIC_PLAN="$plan" timeout 40 "$CTL" listen barge 2>/dev/null) || rc=$?
  if [[ $1 == clean ]]; then
    if [[ $rc -eq 0 && "$out" == "hold on a second" ]] && gone_soon "$say"; then ok "talk-over: clean, heard and FRIDAY's speech stopped"
    else no "barge clean: rc=$rc out=[$out] speech-alive=$(running "$say" && echo yes || echo no)"; fi
  else
    if [[ $rc -eq 7 && -z "$out" && ! -e "$HOME/whisper-calls" && "$(cat "$HOME/notes")" == "$MISSED" ]] && running "$say"; then
      ok "talk-over: a ${STALL} s stall: exit 7, never heard, speech not stopped for it"
    else no "barge stalled: rc=$rc out=[$out] notes=[$(cat "$HOME/notes")] heard=$([[ -e "$HOME/whisper-calls" ]] && echo yes || echo no) speech-alive=$(running "$say" && echo yes || echo no)"; fi
  fi
  kill "$say" 2>/dev/null || true
}
barge_clean() { barge clean; }
barge_stalled() { barge stalled; }
captions() {
  FAKE_WHISPER_COUNT=1 FAKE_MIC_PLAN="silence:1.2,tone:0.4,silence:0.8,tone:0.3,stall:$STALL,tone:0.3,silence:3.0,tone:0.4,silence:1.0" \
    timeout 40 "$CTL" listen captions --mic >/dev/null 2>&1 || true
  local notes; notes=$(cat "$HOME"/data/friday/captions/*.txt 2>/dev/null || true)
  local marks; marks=$(grep -c "audio was lost" <<<"$notes" || true)
  if [[ $marks -eq 1 && "$(grep -B1 "words number 2" <<<"$notes" | head -1)" == "[audio was lost here]" ]] \
     && grep -q "words number 1" <<<"$notes" && grep -q "words number 3" <<<"$notes"; then
    ok "call notes: the mark is on the line before the gapped utterance and on no other, the words kept"
  else no "call notes: marks=$marks notes=[$notes]"; fi
}

# ---- hold to talk through the real friday_hold ----
hold() { # name plan seconds-held
  local f
  FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="$2" bash "$W/friday-hold-copy" hold start >/dev/null 2>&1
  sleep "$3"
  # This press's own file, in its own folder, while it records.
  f=$(ls -d "$XDG_RUNTIME_DIR"/friday-hold-*/press-* 2>/dev/null | head -1)
  echo "$f" >"$HOME/press-dir"
  [[ -d "$f" ]] && stat -c %a "$f" >"$HOME/press-mode"
  FRIDAY_HOLD_DELAY=0 timeout 60 bash "$W/friday-hold-copy" hold end >/dev/null 2>&1 || true
}
# Nothing of a scenario's recorders may still be alive, and no press folder left.
quiet_after() {
  local pid alive=0 left
  for pid in $(cat "$HOME/rec-pids" 2>/dev/null); do
    for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -0 "$pid" 2>/dev/null && alive=$((alive + 1))
  done
  left=$(ls -d "$XDG_RUNTIME_DIR"/friday-hold-*/press-* 2>/dev/null | wc -l)
  [[ $alive -eq 0 && $left -eq 0 ]] || { echo "left over: $alive recorder(s), $left press folder(s) $(ls "$XDG_RUNTIME_DIR"/friday-hold-*/ 2>/dev/null | tr '\n' ' ')"; return 1; }
}
hold_clean() {
  local t0 t1
  t0=$(date +%s%N)
  FAKE_WHISPER_TEXT="what time is it" hold clean "tone:2.0" 1.5
  t1=$(cat "$HOME/rec-started" 2>/dev/null || echo 0)
  if [[ "$(cat "$HOME/calls")" == "ask what time is it" && ! -s "$HOME/notes" ]]; then ok "hold: a clean hold asks its words, no notice"
  else no "hold clean: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
  if (( t1 - t0 < 1000000000 )) && (( t1 > t0 )); then ok "hold: the recorder was up $(( (t1 - t0) / 1000000 )) ms after the press"
  else no "hold: the recorder started $(( (t1 - t0) / 1000000 )) ms after the press"; fi
  if [[ "$(cat "$HOME/press-dir")" == */press-* && "$(cat "$HOME/press-mode")" == 700 ]] && quiet_after; then
    ok "hold: each press has its own private folder (press-<token>/) and nothing is left of it"
  else no "hold: dir=[$(cat "$HOME/press-dir")] mode=[$(cat "$HOME/press-mode" 2>/dev/null)] left=[$(ls "$XDG_RUNTIME_DIR"/friday-hold-*/ 2>/dev/null)]"; fi
}
hold_stalled() {
  FAKE_WHISPER_TEXT="delete the backup" hold stalled "tone:0.8,stall:$STALL,tone:2.5" 4.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." && ! -e "$HOME/whisper-calls" ]]; then
    ok "hold: a ${STALL} s stall in a hold: 0 actions, the notice, never heard"
  else no "hold stalled: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_short_stall() {
  # "do not delete the backup" with "do not" gone: a 0.4 s loss in a hold of about 1.6 s.
  FAKE_WHISPER_TEXT="delete the backup" hold short "tone:0.5,stall:0.4,tone:3.0" 1.6
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." && ! -e "$HOME/whisper-calls" ]]; then
    ok "hold: a 0.4 s loss in a 1.6 s hold: 0 actions, the notice"
  else no "hold short stall: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_slow_start() {
  # A recorder whose first frame comes a second late (a headset switching profile) is not a loss.
  FAKE_WHISPER_TEXT="what time is it" hold slow "stall:1.2,tone:2.0" 2.5
  if [[ "$(cat "$HOME/calls")" == "ask what time is it" && ! -s "$HOME/notes" ]]; then ok "hold: a first frame 1.2 s late is not a loss"
  else no "hold slow start: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_quiet() {
  # All that is left of the hold is quiet, because the audio was lost (the recorder goes on after
  # the stall, so only the detector can say it).
  FAKE_VAD_SILENT=1 FAKE_WHISPER_TEXT="" hold quiet "silence:0.4,stall:$STALL,silence:3.0" 4.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." ]]; then ok "hold: a hold that is quiet only because audio was lost says it was missed"
  else no "hold quiet: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_really_quiet() {
  FAKE_VAD_SILENT=1 FAKE_WHISPER_TEXT="" hold quiet2 "silence:3.0" 1.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == *"I didn't catch that"* ]]; then ok "hold: a quiet hold with nothing lost still says it did not catch anything"
  else no "hold really quiet: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_overlap() {
  # Press 2 begins while press 1 is still being heard (its engine takes 2 s): each hears its own
  # file, present when heard, and nothing is left.
  export FAKE_WHISPER_SLEEP=2 FAKE_WHISPER_SEQ="first words|second words"
  FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" bash "$W/friday-hold-copy" hold start >/dev/null 2>&1
  sleep 1.2
  FRIDAY_HOLD_DELAY=0 timeout 60 bash "$W/friday-hold-copy" hold end >/dev/null 2>&1 &
  local first=$!
  sleep 0.8
  FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" bash "$W/friday-hold-copy" hold start >/dev/null 2>&1
  sleep 1.2
  FRIDAY_HOLD_DELAY=0 timeout 60 bash "$W/friday-hold-copy" hold end >/dev/null 2>&1 || true
  wait "$first" || true
  local paths; paths=$(awk '{print $1}' "$HOME/whisper-files" | sort -u | wc -l)
  if [[ $(sort "$HOME/calls") == $'ask first words\nask second words' && $(grep -c present "$HOME/whisper-files") -eq 2 && $paths -eq 2 ]] && quiet_after; then
    ok "hold: two overlapping presses each hear their own file, and nothing is left behind"
  else no "hold overlap: calls=[$(cat "$HOME/calls")] files=[$(cat "$HOME/whisper-files")]"; fi
}

# release_at MS: twenty presses, each released MS after its start in the same process (so the
# release lands before, during or after the recorder's start-up). Each must end as exactly one of
# a tap or an ask, with no notice, no recorder left running, no folder left, and, for a tap,
# a listening card whose last call is dismiss.
release_at() {
  local ms=$1 i taps=0 asks=0 bad=0 secs
  secs=$(awk -v ms="$ms" 'BEGIN { printf "%.3f", ms / 1000 }')
  for i in $(seq 20); do
    : >"$HOME/calls"; : >"$HOME/card"
    FAKE_CARD_SLOW=0.15 FAKE_WHISPER_TEXT="what time is it" FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" \
      timeout 30 bash "$W/friday-hold-copy" holdrace "$secs" >/dev/null 2>&1 || true
    sleep 0.35   # the card's background step lands
    case "$(cat "$HOME/calls")" in
      tap) taps=$((taps + 1))
        for _ in $(seq 40); do [[ "$(tail -1 "$HOME/card")" == dismiss ]] && break; sleep 0.1; done   # (a loaded machine is slow to run the card's step)
        # (A release before the recorder was even started shows no card at all: nothing to dismiss.)
        [[ -z "$(tail -1 "$HOME/card")" || "$(tail -1 "$HOME/card")" == dismiss ]] || { bad=$((bad + 1)); echo "round $i: the card's last call was [$(tail -1 "$HOME/card")]"; } ;;
      "ask what time is it") asks=$((asks + 1)) ;;
      *) bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]" ;;
    esac
  done
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]] && quiet_after; then ok "hold: 20 releases $ms ms after the start: $taps taps, $asks asks, no notice, no recorder or folder left, the card dismissed"
  else no "hold released at $ms ms: bad=$bad notes=[$(cat "$HOME/notes")] taps=$taps asks=$asks left=[$(ls "$XDG_RUNTIME_DIR"/friday-hold-*/ 2>/dev/null)]"; fi
}
two_presses() {
  local i bad=0 delay=${1:-0}
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_WHISPER_TEXT="what time is it" FRIDAY_HOLD_DELAY=$delay FAKE_MIC_PLAN="tone:3.0" \
      timeout 40 bash "$W/friday-hold-copy" holdtwo 1.2 >/dev/null 2>&1 || true
    [[ "$(sort "$HOME/calls")" == $'ask what time is it\ntap' ]] || { bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]"; }
  done
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]] && quiet_after; then ok "hold: 20 pairs of presses 30 ms apart (delay $delay): the first a tap, the second asks, neither touches the other's files"
  else no "two presses (delay $delay): bad=$bad notes=[$(cat "$HOME/notes")]"; fi
}
two_presses_early() { two_presses 0.4; }
release_and_cancel() {
  local i bad=0
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_WHISPER_TEXT="what time is it" FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" \
      timeout 40 bash "$W/friday-hold-copy" holdcancel 0.3 >/dev/null 2>&1 || true
    # Either may win: the release (it asks) or the cancel (nothing). Anything else is wrong.
    case "$(cat "$HOME/calls")" in
      "" | "ask what time is it") ;;
      *) bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]" ;;
    esac
  done
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]] && quiet_after; then ok "hold: 20 releases together with a cancel: asked or silent, never a tap or a notice, no recorder or folder left"
  else no "release and cancel: bad=$bad notes=[$(cat "$HOME/notes")] log=[$(cat "$XDG_RUNTIME_DIR"/friday-hold-*/hold.log 2>/dev/null)]"; fi
}
# The release signal is never sent: the recorder still stops within 0.5 s of the flag, because
# it looks at its press on every frame. Twenty holds.
no_signal() {
  local i bad=0 ms worst=0
  : >"$HOME/end-ms"
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_WHISPER_TEXT="what time is it" FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" \
      timeout 30 bash "$W/friday-hold-copy-nosig" holdtimed >/dev/null 2>&1 || true
    ms=$(tail -1 "$HOME/end-ms")
    [[ ${ms:-9999} -le $worst ]] || worst=$ms
    [[ "$(cat "$HOME/calls")" == "ask what time is it" && ${ms:-9999} -lt 500 ]] || { bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")] release took ${ms:-?} ms"; }
  done
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]] && quiet_after; then ok "hold: the release signal never sent: 20 holds still answered, the release took at most ${worst} ms (recorder stop, fake whisper and all)"
  else no "no signal: bad=$bad notes=[$(cat "$HOME/notes")]"; fi
}
# The press folder is deleted under a running recorder: it ends itself (nothing kept).
folder_deleted() {
  local i bad=0
  for i in $(seq 20); do
    : >"$HOME/rec-pids"
    FAKE_WHISPER_TEXT="x" FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:5.0" \
      timeout 30 bash "$W/friday-hold-copy" holdrm 0.5 >/dev/null 2>&1 || true
    quiet_after || { bad=$((bad + 1)); echo "round $i: a recorder outlived its folder"; }
  done
  [[ $bad -eq 0 ]] && ok "hold: a press folder deleted under a running recorder: it stops within 0.5 s, 20 times" || no "folder deleted: bad=$bad"
}
# Super+Y while voice typing is latched, 0, 20 and 100 ms after the latch: the latched recording
# ends at once with nothing typed, and the new press is a plain tap.
latched_then_super_y() {
  local ms=$1 i bad=0 secs
  secs=$(awk -v ms="$ms" 'BEGIN { printf "%.3f", ms / 1000 }')
  for i in $(seq 20); do
    : >"$HOME/calls"; : >"$HOME/rec-pids"
    FAKE_WHISPER_TEXT="typed words" FRIDAY_HOLD_DELAY=0.2 FAKE_MIC_PLAN="tone:5.0" \
      timeout 30 bash "$W/friday-hold-copy" holdlatch "$secs" >/dev/null 2>&1 || true
    [[ "$(cat "$HOME/calls")" == tap ]] || { bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]"; }
    quiet_after || bad=$((bad + 1))
  done
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]]; then ok "hold: Super+Y ${ms} ms after a voice typing latch: the latched recording ends, nothing typed, the press is a tap, no recorder or folder left"
  else no "latched then Super+Y at $ms ms: bad=$bad notes=[$(cat "$HOME/notes")]"; fi
}
# Cancelled during the hold delay (and released before or after it): never opens the ask box.
cancel_in_delay() {
  local rel=$1 i bad=0
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_WHISPER_TEXT="what time is it" FAKE_MIC_PLAN="tone:5.0" \
      timeout 30 bash "$W/friday-hold-copy" holdcancel2 "$rel" >/dev/null 2>&1 || true
    [[ ! -s "$HOME/calls" ]] || { bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]"; }
  done
  # (The microphone was open from the press: most of the 20 recorders were up before the cancel.)
  [[ $(wc -l <"$HOME/rec-pids") -ge 10 ]] || { bad=$((bad + 1)); echo "recorders started: $(wc -l <"$HOME/rec-pids") of 20"; }
  if [[ $bad -eq 0 && ! -s "$HOME/notes" ]] && quiet_after; then ok "hold: cancelled 0.1 s into the delay, released ${rel} s after: the microphone was open, nothing asked or said, no recorder or folder left"
  else no "cancel in the delay (release $rel): bad=$bad notes=[$(cat "$HOME/notes")]"; fi
}
term_leaves_nothing() {
  # TERM (a cancel, `friday panic`) to the recorder: its pw-record dies with it.
  local i bad=0 pid
  for i in $(seq 20); do
    : >"$HOME/rec-pids"
    FAKE_MIC_PLAN="tone:5.0" "$CTL" listen record "$HOME/t$i.wav" --max 5 &
    pid=$!
    for _ in $(seq 50); do [[ -s "$HOME/rec-pids" ]] && break; sleep 0.02; done
    kill -TERM "$pid"; wait "$pid" 2>/dev/null || true
    quiet_after || { bad=$((bad + 1)); echo "round $i: a recorder was left"; }
    [[ ! -e "$HOME/t$i.wav" && ! -e "$HOME/t$i.wav.missed" ]] || { bad=$((bad + 1)); echo "round $i: a file was left"; }
  done
  [[ $bad -eq 0 ]] && ok "listen record: 20 TERMs leave no pw-record and no file" || no "TERM left something: $bad"
}
# An older friday-ctl, which does not know `listen record`: exits 2 after $FAKE_OLD_DELAY s.
old_ctl() {
  mkdir -p "$HOME/oldbin"
  printf '#!/bin/sh\n[ "$2" = record ] && { sleep "${FAKE_OLD_DELAY:-0}"; exit "${FAKE_OLD_EXIT:-2}"; }\nexec "%s" "$@"\n' "$CTL" >"$HOME/oldbin/friday-ctl"
  chmod +x "$HOME/oldbin/friday-ctl"
}
hold_fallback() { # early|late: released before the old friday-ctl has exited, or after
  local when=$1 i bad=0 logs taps=0 asks=0 delay secs
  old_ctl
  if [[ $when == early ]]; then delay=0.3; secs=0.05; else delay=0; secs=0.8; fi
  for i in $(seq 20); do
    : >"$HOME/calls"
    PATH="$HOME/oldbin:$PATH" FAKE_OLD_DELAY=$delay FAKE_WHISPER_TEXT="what time is it" FRIDAY_HOLD_DELAY=0 FAKE_MIC_PLAN="tone:3.0" \
      timeout 30 bash "$W/friday-hold-copy" holdrace "$secs" >/dev/null 2>&1 || true
    case "$(cat "$HOME/calls")" in
      tap) taps=$((taps + 1)) ;;
      "ask what time is it") asks=$((asks + 1)) ;;
      *) bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]" ;;
    esac
  done
  logs=$(grep -c "not checked for lost audio" "$XDG_RUNTIME_DIR"/friday-hold-*/hold.log 2>/dev/null || true)
  # Early: no recorder is started for a hold that is over, so a tap. Late: the plain recorder, asked.
  if [[ $bad -eq 0 && $logs -eq 20 && ! -s "$HOME/notes" ]] && quiet_after \
     && { [[ $when == early && $taps -eq 20 ]] || [[ $when == late && $asks -eq 20 ]]; }; then
    ok "hold: an old friday-ctl released $when: $taps taps, $asks asks, its \"not checked\" line kept 20 times, nothing left"
  else no "hold fallback ($when): bad=$bad logs=$logs taps=$taps asks=$asks notes=[$(cat "$HOME/notes")]"; fi
}
hold_fallback_early() { hold_fallback early; }
hold_fallback_late() { hold_fallback late; }
panic_stops_the_plain_recorder() {
  old_ctl
  PATH="$HOME/oldbin:$PATH" FAKE_MIC_PLAN="tone:5.0" FRIDAY_HOLD_DELAY=0 FAKE_WHISPER_TEXT="what time is it" \
    bash "$W/friday-hold-copy" hold start >/dev/null 2>&1
  sleep 1
  bash "$W/friday-hold-copy" hold cancel >/dev/null 2>&1 || true
  sleep 0.3
  PATH="$HOME/oldbin:$PATH" FRIDAY_HOLD_DELAY=0 timeout 30 bash "$W/friday-hold-copy" hold end >/dev/null 2>&1 || true
  if [[ ! -s "$HOME/calls" && ! -s "$HOME/notes" && "$(tail -1 "$HOME/card")" == dismiss ]] && quiet_after; then
    ok "hold: a cancel (friday panic) stops a plain recorder too; the release after it asks and says nothing; the card is dismissed"
  else no "panic and the plain recorder: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")] card=[$(tail -1 "$HOME/card")]"; fi
}

# ---- record at press (I3, listen-at-press) ----
# The fake sound and speaker of a scenario: a cue that logs, and a music command that logs.
cue_env() {
  mkdir -p "$HOME/cuebin" "$XDG_CONFIG_HOME/friday" "$HOME/sounds"
  printf '#!/bin/sh\necho "$*" >>"$HOME/cue"\n' >"$HOME/cuebin/pw-play"
  printf '#!/bin/sh\necho "$*" >>"$HOME/music"\n' >"$HOME/cuebin/playerctl"
  chmod +x "$HOME/cuebin"/*
  echo on >"$XDG_CONFIG_HOME/friday/sounds"; : >"$HOME/sounds/message.oga"
  export PATH="$HOME/cuebin:$PATH" FRIDAY_SOUNDS_DIR="$HOME/sounds"
}
switch_off() { mkdir -p "$XDG_CONFIG_HOME/friday"; echo listen-at-press >>"$XDG_CONFIG_HOME/friday/features-off"; }
# Anything written for a press while it runs: a poller that notes any recording file (or its
# .part or .missed) in a press folder. A tap must never make one.
watch_writes() {
  ( while [[ ! -e "$HOME/watch-stop" ]]; do
      for f in "$XDG_RUNTIME_DIR"/friday-hold-*/press-*/rec.wav*; do [[ -e $f ]] && echo "$f" >>"$HOME/written"; done
      sleep 0.004
    done ) &
  WATCH=$!
}
unwatch() { : >"$HOME/watch-stop"; wait "$WATCH" 2>/dev/null || true; }
# The last recorder started is gone, and no press folder is left, within 0.5 s of now.
gone_in_half_second() {
  local last _ left
  last=$(tail -1 "$HOME/rec-pids" 2>/dev/null)
  for _ in $(seq 25); do
    left=$(ls -d "$XDG_RUNTIME_DIR"/friday-hold-*/press-* 2>/dev/null | wc -l)
    { [[ -z "$last" ]] || ! kill -0 "$last" 2>/dev/null; } && [[ $left -eq 0 ]] && return 0
    sleep 0.02
  done
  return 1
}
# Twenty taps, each released MS after its press (a driver in one process, so the release lands
# on time; a round the machine made too slow to be a tap is done again). Never heard, never
# shown: no card, no cue, no music command, no file in the press folder, the recorder gone and
# the folder gone within 0.5 s, the ask box opened for each.
taps_at() { # MS [--type]
  local ms=$1 kind=${2:-} i=0 tries=0 taps=0 bad=0 late=0 secs el
  secs=$(awk -v ms="$ms" 'BEGIN { printf "%.3f", ms / 1000 }')
  cue_env; : >"$HOME/rec-pids"; watch_writes
  while [[ $taps -lt 20 && $tries -lt 60 ]]; do
    tries=$((tries + 1)); : >"$HOME/calls"; rm -f "$HOME/tap-ms"
    FAKE_WHISPER_TEXT="what time is it" FAKE_MIC_PLAN="tone:3.0" \
      timeout 30 bash "$W/friday-hold-copy" holdtapt "$secs" $kind >/dev/null 2>&1 || true
    el=$(awk '{print $1}' "$HOME/tap-ms" 2>/dev/null || echo 9999)
    if [[ ${el:-9999} -gt 360 ]]; then late=$((late + 1)); sleep 0.5; continue; fi   # (too slow to be a tap: a hold)
    taps=$((taps + 1))
    if [[ -z $kind ]]; then [[ "$(cat "$HOME/calls")" == tap ]] || { bad=$((bad + 1)); echo "round $tries: calls=[$(cat "$HOME/calls")]"; }
    else [[ ! -s "$HOME/calls" ]] && ls "$XDG_RUNTIME_DIR"/friday-hold-*/lasttap >/dev/null 2>&1 || { bad=$((bad + 1)); echo "round $tries: voice typing tap calls=[$(cat "$HOME/calls")]"; }; fi
    gone_in_half_second || { bad=$((bad + 1)); echo "round $tries: a recorder or folder was left for 0.5 s"; }
  done
  unwatch
  # Whatever the 0.4 s of the late rounds did (a hold's card, cue, asks) is not a tap's: the files
  # below are checked on what was started, and the late rounds were done on their own home.
  if [[ $taps -eq 20 && $bad -eq 0 && ! -e "$HOME/written" && ! -e "$HOME/whisper-calls" && ! -s "$HOME/notes" \
        && ! -s "$HOME/music" && $(wc -l <"$HOME/rec-pids") -ge $(( ms >= 300 ? 10 : 0 )) ]] \
     && { [[ $late -gt 0 ]] || { [[ ! -s "$HOME/card" && ! -s "$HOME/cue" ]]; }; } && quiet_after; then
    ok "taps: 20 released $ms ms after the press${kind:+ ($kind)}: the microphone was opened at the press (recorders that got as far as pw-record: $(wc -l <"$HOME/rec-pids")), the ask box opened every time, nothing written, nothing heard, no card, cue or music command, recorder and folder gone within 0.5 s ($late too slow, done again)"
  else no "taps at $ms ms $kind: taps=$taps bad=$bad late=$late written=[$(cat "$HOME/written" 2>/dev/null)] whisper=$([[ -e "$HOME/whisper-calls" ]] && echo yes || echo no) card=[$(cat "$HOME/card" 2>/dev/null)] cue=[$(cat "$HOME/cue" 2>/dev/null)] music=[$(cat "$HOME/music" 2>/dev/null)] recorders=$(wc -l <"$HOME/rec-pids") notes=[$(cat "$HOME/notes")]"; fi
}
tap_0() { taps_at 0; }
tap_50() { taps_at 50; }
tap_150() { taps_at 150; }
tap_300() { taps_at 300; }
# (Two taps in a row latch voice typing, which is the point of another test: not here.)
tap_typing() { mkdir -p "$XDG_CONFIG_HOME/friday"; echo dictation-latch >>"$XDG_CONFIG_HOME/friday/features-off"; taps_at 100 --type; }
# The first word of a hold: the fake microphone is on from the press (its first 0.3 s are the
# "word"). On, all three tenths are in what is transcribed and the recording starts at the press;
# off (today's order), the first 0.4 s are gone, the word with them.
first_word() {
  local on off n_on n_off w_on w_off up
  cue_env
  FAKE_WHISPER_REPORT=1 FAKE_MIC_PLAN="tone:0.3,silence:3.0" timeout 30 bash "$W/friday-hold-copy" holdword 1.5 >/dev/null 2>&1 || true
  on=$(cat "$HOME/calls")
  [[ "$on" =~ samples=([0-9]+)\ first-word-frames=([0-9]) ]] && { n_on=${BASH_REMATCH[1]}; w_on=${BASH_REMATCH[2]}; } || { n_on=0; w_on=x; }
  local card_on cue_on; card_on=$(cat "$HOME/card"); cue_on=$(wc -l <"$HOME/cue" 2>/dev/null || echo 0)
  : >"$HOME/calls"; : >"$HOME/card"; rm -f "$HOME/cue"
  switch_off
  FAKE_WHISPER_REPORT=1 FAKE_MIC_PLAN="tone:0.3,silence:3.0" timeout 30 bash "$W/friday-hold-copy" holdword 1.5 >/dev/null 2>&1 || true
  off=$(cat "$HOME/calls")
  [[ "$off" =~ samples=([0-9]+)\ first-word-frames=([0-9]) ]] && { n_off=${BASH_REMATCH[1]}; w_off=${BASH_REMATCH[2]}; } || { n_off=0; w_off=x; }
  if [[ "$w_on" == 3 && "$w_off" == 0 && $n_on -gt $((n_off + 4800)) && $n_on -ge 20000 ]]; then
    ok "hold: the first word (0.3 s from the press) is heard in full with the switch on (3 of 3 tenths, $(( n_on / 16 )) ms recorded in a 1500 ms hold) and lost with it off (0 of 3, $(( n_off / 16 )) ms recorded)"
  else no "first word: on=[$on] off=[$off]"; fi
  if [[ "$card_on" == listening && "$cue_on" -eq 1 ]]; then ok "hold: the card and the cue still come once the delay is over (0.4 s), not at the press"
  else no "hold card/cue: card=[$card_on] cues=$cue_on"; fi
  quiet_after || no "first word: left over $(ls "$XDG_RUNTIME_DIR"/friday-hold-*/ 2>/dev/null)"
}
# The switch off is today's order: a tap starts no recorder at all.
tap_switch_off() {
  local i bad=0
  switch_off; : >"$HOME/rec-pids"
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_MIC_PLAN="tone:3.0" timeout 30 bash "$W/friday-hold-copy" holdtapt 0.05 >/dev/null 2>&1 || true
    [[ "$(cat "$HOME/calls")" == tap ]] || { bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]"; }
  done
  sleep 0.6   # (today's order takes the folder of a tap when its 0.4 s are over)
  if [[ $bad -eq 0 && ! -s "$HOME/rec-pids" && ! -e "$HOME/rec-started" && ! -s "$HOME/notes" ]] && quiet_after; then
    ok "listen-at-press off: 20 taps open the ask box and start no recorder at all (today's order)"
  else no "switch off: bad=$bad recorders=[$(cat "$HOME/rec-pids" 2>/dev/null)]"; fi
}
# Never opened: voice not set up, panic on. The tap still opens the ask box.
tap_never_opened() {
  local i bad=0 why
  : >"$HOME/rec-pids"
  mkdir -p "$XDG_STATE_HOME/friday"; : >"$XDG_STATE_HOME/friday/panic"   # panic on
  for i in $(seq 10); do
    : >"$HOME/calls"
    FAKE_MIC_PLAN="tone:3.0" timeout 30 bash "$W/friday-hold-copy" holdtapt 0.05 >/dev/null 2>&1 || true
    [[ "$(cat "$HOME/calls")" == tap ]] || { bad=$((bad + 1)); why="panic: calls=[$(cat "$HOME/calls")]"; }
  done
  rm -f "$XDG_STATE_HOME/friday/panic"
  mv "$HOME/data/friday/whisper/ggml-base.en.bin" "$HOME/data/friday/whisper/model.away"   # voice not set up
  for i in $(seq 10); do
    : >"$HOME/calls"
    FAKE_MIC_PLAN="tone:3.0" timeout 30 bash "$W/friday-hold-copy" holdtapt 0.05 >/dev/null 2>&1 || true
    [[ "$(cat "$HOME/calls")" == tap ]] || { bad=$((bad + 1)); why="no voice: calls=[$(cat "$HOME/calls")]"; }
  done
  if [[ $bad -eq 0 && ! -s "$HOME/rec-pids" && ! -s "$HOME/notes" ]] && quiet_after; then
    ok "taps with panic on, and with voice not set up: the ask box opens and the microphone is never opened"
  else no "never opened: bad=$bad ${why:-} recorders=[$(cat "$HOME/rec-pids" 2>/dev/null)]"; fi
}
# What a tap costs: the release's own time (the ask box opens when it returns), the switch on and
# off, one after the other; the recorder start (friday-ctl and pw-record) happens at the press.
tap_latency() {
  local i on off
  tapms() { # median of the release's ms in 20 taps released 100 ms after their press
    : >"$HOME/tap-ms"
    for i in $(seq 20); do FAKE_MIC_PLAN="tone:3.0" timeout 30 bash "$W/friday-hold-copy" holdtapt 0.1 >/dev/null 2>&1 || true; sleep 0.15; done
    awk '{print $2}' "$HOME/tap-ms" | sort -n | awk '{a[NR]=$1} END {print a[int((NR+1)/2)] "/" a[NR]}'
  }
  on=$(tapms)
  switch_off
  off=$(tapms)
  echo "  info tap latency (release to ask box, median/worst ms of 20): switch on $on, off $off"
  local mon=${on%/*} moff=${off%/*}
  if [[ $mon -le $((moff + 20)) ]]; then ok "taps: the ask box opens no later with the microphone open from the press (median ${mon} ms against ${moff} ms with the switch off)"
  else no "tap latency: on $on, off $off"; fi
}

# The release lands around the end of the 0.4 s delay, where the timer and the release race for
# who decides: every round must end as exactly a tap or an ask (never both, never a notice),
# a tap must have been heard by nothing (whisper runs once per ask), nothing left running.
release_near_delay() { # MS
  local ms=$1 i bad=0 taps=0 asks=0 secs
  secs=$(awk -v ms="$ms" 'BEGIN { printf "%.3f", ms / 1000 }')
  for i in $(seq 20); do
    : >"$HOME/calls"
    FAKE_WHISPER_TEXT="what time is it" FAKE_MIC_PLAN="tone:3.0" \
      timeout 30 bash "$W/friday-hold-copy" holdrace "$secs" >/dev/null 2>&1 || true
    case "$(cat "$HOME/calls")" in
      tap) taps=$((taps + 1)) ;;
      "ask what time is it") asks=$((asks + 1)) ;;
      *) bad=$((bad + 1)); echo "round $i: calls=[$(cat "$HOME/calls")]" ;;
    esac
  done
  local heard=0; [[ ! -e "$HOME/whisper-calls" ]] || heard=$(wc -l <"$HOME/whisper-calls")
  sleep 0.6
  if [[ $bad -eq 0 && ! -s "$HOME/notes" && $heard -eq $asks ]] && quiet_after; then
    ok "hold: 20 releases $ms ms after the press (the delay is 400): $taps taps, $asks asks, each exactly one, only the asks heard, no notice, nothing left"
  else no "release at $ms ms: bad=$bad taps=$taps asks=$asks heard=$heard notes=[$(cat "$HOME/notes")] left=[$(ls "$XDG_RUNTIME_DIR"/friday-hold-*/ 2>/dev/null)]"; fi
}
# These three have a limit in milliseconds, so they run first and one at a time (beside the others
# they measured how busy the machine was), with friday-ctl already read from the disk (the first
# run of the big debug build took over a second on its own).
"$CTL" listen file >/dev/null 2>&1 || true
alone() { scenario "$@"; for p in "${PIDS[@]}"; do wait "$p" || true; done; }
alone hold-clean hold_clean
alone hold-no-signal no_signal
alone hold-folder-deleted folder_deleted
alone tap-latency tap_latency
alone hold-first-word first_word
scenario wake-clean wake_clean
scenario wake-stalled wake_stalled
scenario question-clean question_clean
scenario question-stalled question_stalled
scenario answer-clean answer_clean
scenario answer-stalled answer_stalled
scenario barge-clean barge_clean
scenario barge-stalled barge_stalled
scenario captions captions
scenario hold-short-stall hold_short_stall
scenario hold-slow-start hold_slow_start
scenario hold-overlap hold_overlap
scenario hold-stalled hold_stalled
scenario hold-quiet hold_quiet
scenario hold-really-quiet hold_really_quiet
scenario hold-two-presses two_presses
scenario hold-two-presses-early two_presses_early
scenario taps-0 tap_0
scenario taps-50 tap_50
scenario taps-150 tap_150
scenario taps-300 tap_300
scenario taps-typing tap_typing
scenario taps-switch-off tap_switch_off
for ms in 350 400 450; do
  eval "near_$ms() { release_near_delay $ms; }"
  scenario "hold-near-delay-$ms" "near_$ms"
done
scenario taps-never-opened tap_never_opened
scenario hold-release-and-cancel release_and_cancel
scenario hold-term term_leaves_nothing
for ms in 0 20 100; do
  eval "latched_$ms() { latched_then_super_y $ms; }"
  scenario "hold-latched-super-y-$ms" "latched_$ms"
done
cancel_early() { cancel_in_delay 0.05; }
cancel_late() { cancel_in_delay 0.5; }
scenario hold-cancel-in-delay-early cancel_early
scenario hold-cancel-in-delay-late cancel_late
scenario hold-panic-plain panic_stops_the_plain_recorder
scenario hold-fallback-early hold_fallback_early
scenario hold-fallback-late hold_fallback_late
for ms in 0 5 20 50 100; do
  eval "release_$ms() { release_at $ms; }"
  scenario "hold-release-$ms" "release_$ms"
done
# ---- 50 clean holds through `friday-ctl listen record`, each after a start-up of 0 to 1.2 s ----
(
  env_for clean
  bad=0
  for round in 1 2 3 4 5; do
    for n in $(seq 1 10); do
      (
        i=$(( (round - 1) * 10 + n ))
        delay=$(awk -v i="$i" 'BEGIN { printf "%.1f", (i % 13) * 0.1 }')
        FAKE_MIC_PLAN="stall:$delay,tone:3.0" "$CTL" listen record "$W/clean$i.wav" --max 5 &
        pid=$!
        sleep 1.8
        kill -USR1 "$pid"
        wait "$pid" && [[ -s "$W/clean$i.wav" && ! -e "$W/clean$i.wav.missed" ]] || echo "clean hold $i was called missed"
      ) &
    done
    wait
  done >"$W/clean.out" 2>&1
  bad=$(grep -c "was called missed" "$W/clean.out" || true)
  [[ $bad -eq 0 ]] && ok "50 clean holds (start-up 0 to 1.2 s): all whole, 0 false notes" || no "$bad of 50 clean holds were called missed"
  # A stall is not: the same hold with 0.4 s gone.
  FAKE_MIC_PLAN="tone:0.6,stall:0.4,tone:3.0" "$CTL" listen record "$W/lost.wav" --max 5 &
  pid=$!; sleep 1.8; kill -USR1 "$pid"; rc=0; wait "$pid" || rc=$?
  [[ $rc -eq 7 && -e "$W/lost.wav.missed" && ! -e "$W/lost.wav" ]] && ok "listen record: a 0.4 s loss is exit 7, only an empty .missed file is left" || no "listen record loss: rc=$rc"
  # A recorder that dies by itself is not a microphone: exit 4.
  rc=0; FAKE_MIC_PLAN="silence:0.0" "$CTL" listen record "$W/none.wav" --max 5 >/dev/null 2>&1 || rc=$?
  [[ $rc -eq 4 && ! -e "$W/none.wav" ]] && ok "listen record: a recorder that gives nothing is exit 4 (no microphone)" || no "no microphone: rc=$rc"
  rc=0; "$CTL" listen file 2>/dev/null || rc=$?
  [[ $rc -eq 2 ]] && ok "a missing file name is exit 2 (not the gap's 7)" || no "missing argument: rc=$rc"
) >"$W/res-clean" 2>&1 &
PIDS+=($!)

fails=0
for p in "${PIDS[@]}"; do wait "$p" || true; done
for f in "$W"/res-*; do
  cat "$f"
  fails=$((fails + $(grep -c '^  FAIL' "$f" || true)))
done
[[ $fails -eq 0 ]] && echo "audio-gap: all ok" || { echo "audio-gap: $fails FAILED"; exit 1; }
