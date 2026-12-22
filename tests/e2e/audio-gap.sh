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
trap 'rm -rf "$W"' EXIT
mkdir -p "$W/bin"
ln -s "$CTL" "$W/bin/friday-ctl"
cp "$(command -v sleep)" "$W/bin/friday-say"   # a process whose name starts with friday: "speaking"
cat >"$W/bin/pw-record" <<SH
#!/bin/sh
# pw-record --raw ... -   (stdout)     or     pw-record ... FILE.wav
for a; do last=\$a; done
date +%s%N >"\$HOME/rec-started"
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
# Which file it was given, and whether it was there while it "listened".
f=""; while [ $# -gt 0 ]; do [ "$1" = "-f" ] && f=$2; shift; done
if [ -s "$f" ]; then echo "$f present" >>"$HOME/whisper-files"; else echo "$f missing" >>"$HOME/whisper-files"; fi
[ -z "$FAKE_WHISPER_SLEEP" ] || sleep "$FAKE_WHISPER_SLEEP"
if [ -n "$FAKE_WHISPER_SEQ" ]; then
  n=$(wc -l <"$HOME/whisper-calls")
  echo "$FAKE_WHISPER_SEQ" | awk -F'|' -v n="$n" '{ print (n <= NF ? $n : $NF) }'
elif [ -n "$FAKE_WHISPER_COUNT" ]; then
  echo "words number $(wc -l <"$HOME/whisper-calls")"
else
  echo "$FAKE_WHISPER_TEXT"
fi
SH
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
chmod +x "$W/bin"/*
# The real hold script, except that what it finally asks is recorded instead of started.
sed 's|FRIDAY_SPOKEN=1 exec bash "\$0" ask "\$text"|echo "ask $text" >>"$HOME/calls"; return 0|' "$FRIDAY_SCRIPT" >"$W/friday-hold-copy"
[[ $(diff "$FRIDAY_SCRIPT" "$W/friday-hold-copy" | grep -c '^>') -eq 1 ]] || { echo "the hold script's last step was not found" >&2; exit 2; }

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
scenario() { # name function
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
barge() { # clean|stalled
  local plan out rc=0
  # Talk-over on needs its pipewire setting and a pw-play.
  mkdir -p "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d"; : >"$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/friday-echo-cancel.conf"
  : >"$W/bin/pw-play"; chmod +x "$W/bin/pw-play"
  "$W/bin/friday-say" 60 & local say=$!
  echo "$say" >"$XDG_RUNTIME_DIR/friday-say.pid"
  if [[ $1 == clean ]]; then plan="silence:1.2,tone:0.5,silence:1.3"; else plan="silence:1.2,tone:0.3,stall:$STALL,tone:0.3,silence:1.3"; fi
  out=$(FAKE_WHISPER_TEXT="hold on a second" FAKE_MIC_PLAN="$plan" timeout 40 "$CTL" listen barge 2>/dev/null) || rc=$?
  if [[ $1 == clean ]]; then
    if [[ $rc -eq 0 && "$out" == "hold on a second" ]] && ! kill -0 "$say" 2>/dev/null; then ok "talk-over: clean, heard and FRIDAY's speech stopped"
    else no "barge clean: rc=$rc out=[$out]"; fi
  else
    if [[ $rc -eq 7 && -z "$out" && ! -e "$HOME/whisper-calls" && "$(cat "$HOME/notes")" == "$MISSED" ]] && kill -0 "$say" 2>/dev/null; then
      ok "talk-over: a ${STALL} s stall: exit 7, never heard, speech not stopped for it"
    else no "barge stalled: rc=$rc out=[$out] notes=[$(cat "$HOME/notes")]"; fi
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
  # This press's own file (its name has the press in it), while it records.
  f=$(find "$XDG_RUNTIME_DIR" -name recfile -exec cat {} \; 2>/dev/null || true)
  echo "$f" >"$HOME/rec-file"
  FRIDAY_HOLD_DELAY=0 timeout 60 bash "$W/friday-hold-copy" hold end >/dev/null 2>&1 || true
}
hold_clean() {
  local t0 t1
  t0=$(date +%s%N)
  FAKE_WHISPER_TEXT="what time is it" hold clean "tone:2.0" 1.5
  t1=$(cat "$HOME/rec-started" 2>/dev/null || echo 0)
  if [[ "$(cat "$HOME/calls")" == "ask what time is it" && ! -s "$HOME/notes" ]]; then ok "hold: a clean hold asks its words, no notice"
  else no "hold clean: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
  if (( t1 - t0 < 1500000000 )) && (( t1 > t0 )); then ok "hold: the recorder was up $(( (t1 - t0) / 1000000 )) ms after the press"
  else no "hold: the recorder started $(( (t1 - t0) / 1000000 )) ms after the press"; fi
  if [[ "$(cat "$HOME/rec-file")" == */rec-*.wav && -z "$(find "$XDG_RUNTIME_DIR" -name 'rec-*')" ]]; then
    ok "hold: each press records into its own file (rec-<press>.wav) and nothing is left afterwards"
  else no "hold: file=[$(cat "$HOME/rec-file")] left=[$(find "$XDG_RUNTIME_DIR" -name 'rec-*')]"; fi
}
hold_stalled() {
  FAKE_WHISPER_TEXT="delete the backup" hold stalled "tone:0.8,stall:$STALL,tone:0.8" 4.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." && ! -e "$HOME/whisper-calls" ]]; then
    ok "hold: a ${STALL} s stall in a hold: 0 actions, the notice, never heard"
  else no "hold stalled: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_short_stall() {
  # "do not delete the backup" with "do not" gone: a 0.4 s loss in a hold of 1.5 s in all.
  FAKE_WHISPER_TEXT="delete the backup" hold short "tone:0.5,stall:0.4,tone:0.6" 1.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." && ! -e "$HOME/whisper-calls" ]]; then
    ok "hold: a 0.4 s loss in a 1.5 s hold: 0 actions, the notice"
  else no "hold short stall: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_slow_start() {
  # A recorder whose first frame comes a second late (a headset switching profile) is not a loss.
  FAKE_WHISPER_TEXT="what time is it" hold slow "stall:1.2,tone:2.0" 2.5
  if [[ "$(cat "$HOME/calls")" == "ask what time is it" && ! -s "$HOME/notes" ]]; then ok "hold: a first frame 1.2 s late is not a loss"
  else no "hold slow start: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_quiet() {
  # All that is left of the hold is quiet, because the audio was lost: not "I didn't catch that".
  FAKE_VAD_SILENT=1 FAKE_WHISPER_TEXT="" hold quiet "silence:0.4,stall:$STALL,silence:0.4" 4.5
  if [[ ! -s "$HOME/calls" && "$(cat "$HOME/notes")" == "$MISSED Hold Super+Y and speak again." ]]; then ok "hold: a hold that is quiet only because audio was lost says it was missed"
  else no "hold quiet: calls=[$(cat "$HOME/calls")] notes=[$(cat "$HOME/notes")]"; fi
}
hold_really_quiet() {
  FAKE_VAD_SILENT=1 FAKE_WHISPER_TEXT="" hold quiet2 "silence:2.0" 1.5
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
  if [[ $(sort "$HOME/calls") == $'ask first words\nask second words' && $(grep -c present "$HOME/whisper-files") -eq 2 && $paths -eq 2 \
        && -z "$(find "$XDG_RUNTIME_DIR" -name 'rec-*')" ]]; then
    ok "hold: two overlapping presses each hear their own file, and nothing is left behind"
  else no "hold overlap: calls=[$(cat "$HOME/calls")] files=[$(cat "$HOME/whisper-files")] left=[$(find "$XDG_RUNTIME_DIR" -name 'rec-*')]"; fi
}
hold_fallback() {
  # friday-ctl cannot record (too old): the plain recorder, unchecked, and the log says so.
  mkdir -p "$HOME/oldbin"
  printf '#!/bin/sh\n[ "$2" = record ] && exit 2\nexec "%s" "$@"\n' "$CTL" >"$HOME/oldbin/friday-ctl"
  chmod +x "$HOME/oldbin/friday-ctl"
  PATH="$HOME/oldbin:$PATH" FAKE_WHISPER_TEXT="what time is it" hold plain "tone:2.0" 1.5
  if [[ "$(cat "$HOME/calls")" == "ask what time is it" ]] && grep -q "not checked for lost audio" "$XDG_RUNTIME_DIR"/friday-hold-*/hold.log 2>/dev/null; then
    ok "hold: without a recording friday-ctl it falls back to the plain recorder and logs that it was not checked"
  else no "hold fallback: calls=[$(cat "$HOME/calls")] log=[$(cat "$XDG_RUNTIME_DIR"/friday-hold-*/hold.log 2>/dev/null)]"; fi
}

scenario wake-clean wake_clean
scenario wake-stalled wake_stalled
scenario question-clean question_clean
scenario question-stalled question_stalled
scenario answer-clean answer_clean
scenario answer-stalled answer_stalled
scenario barge-clean barge_clean
scenario barge-stalled barge_stalled
scenario captions captions
scenario hold-clean hold_clean
scenario hold-short-stall hold_short_stall
scenario hold-slow-start hold_slow_start
scenario hold-overlap hold_overlap
scenario hold-fallback hold_fallback
scenario hold-stalled hold_stalled
scenario hold-quiet hold_quiet
scenario hold-really-quiet hold_really_quiet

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
