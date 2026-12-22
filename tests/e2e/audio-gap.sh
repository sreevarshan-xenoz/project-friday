#!/usr/bin/env bash
# End-to-end audio-gap safety (Linux, I6 / gate G9 in docs/roadmap/friday-live.md), hermetic: the
# real friday-ctl listen paths, a fake pw-record that makes its own tones and quiet in real time
# (tests/e2e/fake_mic.py: nothing real is opened, nothing recorded), a fake whisper.cpp that
# "hears" fixed words, and recorders for friday and notify-send. It requires:
#   - hands-free wake: "hey Friday, delete the backup" heard clean asks (the control); the same
#     sentence with a 3 s stall in the middle asks NOTHING and shows "I missed part of that.",
#   - a spoken answer (Run/Cancel by voice, a follow-up): the same stall prints no word (never a
#     yes) and exits 2 with the notice; the clean one prints the words,
#   - call notes (captions): 50 clean utterances note 0 gaps; the same with one stall notes exactly
#     one, and keeps the words,
#   - hold to talk (the recording file): 50 clean generated WAVs, each as long as it ran less a
#     late start, are all heard; one that ran 3 s longer than it holds is not asked.
# Usage: tests/e2e/audio-gap.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
CTL="$PWD/$BIN/friday-ctl"
[[ -x "$CTL" ]] || { echo "no friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-ctl)" >&2; exit 2; }
MIC="$PWD/tests/e2e/fake_mic.py"
PY=$(command -v python3)

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

mkdir -p "$W/bin" "$W/home" "$W/data/friday/whisper" "$W/config" "$W/state" "$W/run"
: >"$W/data/friday/whisper/ggml-base.en.bin"
cat >"$W/bin/pw-record" <<SH
#!/bin/sh
exec "$PY" "$MIC" "\$FAKE_MIC_PLAN" \${FAKE_MIC_REPEAT:+--repeat \$FAKE_MIC_REPEAT}
SH
cat >"$W/bin/whisper-cli" <<'SH'
#!/bin/sh
# Words by a counter (captions) or fixed.
if [ -n "$FAKE_WHISPER_COUNT" ]; then
  n=$(cat "$FAKE_WHISPER_COUNT" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" >"$FAKE_WHISPER_COUNT"
  echo "words number $n"
else
  echo "$FAKE_WHISPER_TEXT"
fi
SH
cat >"$W/bin/friday" <<'SH'
#!/bin/sh
echo "$*" >>"$FAKE_CALLS"
SH
cat >"$W/bin/notify-send" <<'SH'
#!/bin/sh
for a; do last=$a; done
echo "$last" >>"$FAKE_NOTES"
SH
chmod +x "$W/bin/pw-record" "$W/bin/whisper-cli" "$W/bin/friday" "$W/bin/notify-send"

export HOME="$W/home" XDG_DATA_HOME="$W/data" XDG_CONFIG_HOME="$W/config" XDG_STATE_HOME="$W/state" \
  XDG_RUNTIME_DIR="$W/run" PATH="$W/bin:$PATH" FAKE_CALLS="$W/calls" FAKE_NOTES="$W/notes"
unset FRIDAY_OPENCODE_CLI

fresh() { : >"$W/calls"; : >"$W/notes"; rm -f "$W/count"; rm -rf "$W/data/friday/captions"; }
SAY="hey Friday delete the backup"

# ---- wake ----
fresh
FAKE_WHISPER_TEXT="$SAY" FAKE_MIC_PLAN="silence:1.5,tone:0.6,silence:1.5" \
  timeout 60 "$CTL" listen wake >/dev/null 2>&1 || true
if grep -q "^ask delete the backup" "$W/calls" && [[ ! -s "$W/notes" ]]; then
  pass "wake: the clean sentence asks, with no notice"
else fail "wake: the clean sentence: calls=[$(cat "$W/calls")] notes=[$(cat "$W/notes")]"; fi

fresh
FAKE_WHISPER_TEXT="$SAY" FAKE_MIC_PLAN="silence:1.5,tone:0.6,stall:3,tone:0.6,silence:1.5" \
  timeout 60 "$CTL" listen wake >/dev/null 2>&1 || true
if [[ ! -s "$W/calls" ]] && grep -qx "I missed part of that." "$W/notes"; then
  pass "wake: a 3 s stall in the sentence: 0 actions, \"I missed part of that.\""
else fail "wake: stalled: calls=[$(cat "$W/calls")] notes=[$(cat "$W/notes")]"; fi

# ---- a spoken answer ----
fresh
out=$(FAKE_WHISPER_TEXT="yes" FAKE_MIC_PLAN="silence:1.2,tone:0.6,silence:1.5" timeout 60 "$CTL" listen answer 2>/dev/null) && rc=0 || rc=$?
if [[ $rc -eq 0 && "$out" == *yes* ]]; then pass "answer: clean, the words are printed"
else fail "answer: clean: rc=$rc out=[$out]"; fi
fresh
out=$(FAKE_WHISPER_TEXT="yes" FAKE_MIC_PLAN="silence:1.2,tone:0.3,stall:3,tone:0.3,silence:1.5" timeout 60 "$CTL" listen answer 2>/dev/null) && rc=0 || rc=$?
if [[ $rc -eq 2 && "$out" == "listening" ]] && grep -qx "I missed part of that." "$W/notes"; then
  pass "answer: a 3 s stall: no yes (exit 2, no words), the notice shown"
else fail "answer: stalled: rc=$rc out=[$out] notes=[$(cat "$W/notes")]"; fi

# ---- call notes: 50 clean utterances, then one stall ----
fresh
FAKE_WHISPER_COUNT="$W/count" FAKE_MIC_PLAN="silence:1.2,tone:0.4,silence:0.6" FAKE_MIC_REPEAT=50 \
  timeout 120 "$CTL" listen captions --mic >/dev/null 2>&1 || true
notes=$(cat "$W"/data/friday/captions/*.txt 2>/dev/null || true)
lines=$(grep -c "words number" <<<"$notes" || true); marks=$(grep -c "audio was lost" <<<"$notes" || true)
if [[ $lines -ge 48 && $marks -eq 0 ]]; then pass "call notes: 50 clean utterances ($lines noted), 0 gap marks"
else fail "call notes: clean: $lines lines, $marks marks"; fi
fresh
FAKE_WHISPER_COUNT="$W/count" FAKE_MIC_PLAN="silence:1.2,tone:0.4,silence:0.6,tone:0.3,stall:3,tone:0.3,silence:2.5,tone:0.4,silence:1.2" \
  timeout 60 "$CTL" listen captions --mic >/dev/null 2>&1 || true
notes=$(cat "$W"/data/friday/captions/*.txt 2>/dev/null || true)
lines=$(grep -c "words number" <<<"$notes" || true); marks=$(grep -c "audio was lost" <<<"$notes" || true)
if [[ $marks -eq 1 && $lines -ge 3 ]]; then pass "call notes: one stall, exactly one mark, the words kept"
else fail "call notes: stalled: $lines lines, $marks marks"; fi

# ---- hold to talk: the recording file against the time the recorder ran ----
"$PY" - "$W" <<'PY'
import math, struct, sys, wave
for n in range(50):
    with wave.open(f"{sys.argv[1]}/clean{n}.wav", "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
        secs = 1.0 + (n % 7) * 0.5
        w.writeframes(b"".join(struct.pack("<h", int(3000 * math.sin(i / 20))) for i in range(int(16000 * secs))))
PY
FAKE_WHISPER_TEXT="what time is it" ; export FAKE_WHISPER_TEXT
missed=0
for n in $(seq 0 49); do
  secs=$(python3 -c "print(1.0 + ($n % 7) * 0.5)")
  # The recorder ran 0.1 to 0.4 s longer than the file holds (late start, early stop).
  wall=$(python3 -c "print(int(($secs + 0.1 + ($n % 4) * 0.1) * 1000))")
  rc=0; "$CTL" listen file "$W/clean$n.wav" --wall-ms "$wall" >/dev/null 2>&1 || rc=$?
  [[ $rc -ne 2 ]] || missed=$((missed + 1))
done
[[ $missed -eq 0 ]] && pass "hold: 50 clean WAVs, 0 false notes" || fail "hold: $missed of 50 clean WAVs were called missed"
rc=0; out=$("$CTL" listen file "$W/clean2.wav" --wall-ms 5000 2>/dev/null) || rc=$?
[[ $rc -eq 2 && -z "$out" ]] && pass "hold: a recording 3 s shorter than it ran: exit 2, nothing heard" \
  || fail "hold: short recording: rc=$rc out=[$out]"

[[ $fails -eq 0 ]] && echo "audio-gap: all ok" || { echo "audio-gap: $fails FAILED"; exit 1; }
