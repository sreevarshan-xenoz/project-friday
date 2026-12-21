#!/usr/bin/env bash
# End-to-end ask, hermetic: the real daemon and friday-ctl, with the fake
# model (fake_model.py) as the only AI provider and no network or desktop.
# It asks the way `friday ask` does (friday-ctl goal --wait) and requires:
#   - every goal finishes (a missing desktop tool once made goals hang),
#   - the answer friday-ctl prints is the model's reply to that question
#     (the answer step, and its result reaching state.json),
#   - the answer streams: `--stream` shows it growing before the end,
#   - the daemon doesn't panic.
#
# Usage: tests/e2e/ask.sh [bin-dir]   (default target/debug)
# Works on Linux and in Git Bash on Windows, where bin-dir can be the MSI's
# install folder (the daemon is friday-daemon.exe there).
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
pick() { local f; for f in "$@"; do [[ -x "$BIN/$f" ]] && { echo "$BIN/$f"; return; }; done; }
DAEMON_BIN=$(pick friday-linux-daemon friday-linux-daemon.exe friday-daemon.exe)
CTL_BIN=$(pick friday-ctl friday-ctl.exe)
if [[ -z "$DAEMON_BIN" || -z "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
PY=$(command -v python3 || command -v python)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON="" CLOUD_FAKE=""
cleanup() { local rc=$?; ((rc == 0)) || hermetic_diag "$W" "exit status $rc" || true; stop_procs $DAEMON $FAKE $CLOUD_FAKE; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

"$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" >>"$W/fake.log" 2>&1 </dev/null &
FAKE=$!
# Up to 90 s: Python can take a long time to start on a cold Windows runner
# (it has missed 30 s twice).
for _ in $(seq 900); do [[ -s "$W/port" ]] && break; kill -0 "$FAKE" 2>/dev/null || break; sleep 0.1; done
if [[ ! -s "$W/port" ]]; then
  if kill -0 "$FAKE" 2>/dev/null; then echo "the fake model was still starting after 90 s (no port file)" >&2
  else echo "the fake model exited before it had a port" >&2; cat "$W/model.log" >&2 2>/dev/null || true; fi
  exit 1
fi
PORT=$(cat "$W/port")

# No proxies, so no real provider is reachable: the fake model is the only one.
offline=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0
  HOME="$W/home" XDG_CONFIG_HOME="$W/config"   # never the person's own settings or state
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
"${offline[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 </dev/null &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
if grep -q '"status": *"running"' "$W/state.json" 2>/dev/null; then pass "daemon running"
else fail "daemon never reported running"; tail -20 "$W/daemon.log"; exit 1; fi

echo "agent control is off by default"
# The daemon ran with a fresh home: it wrote nothing for any coding agent, and a hook an
# earlier version left behind has no opinion, logs nothing and creates nothing.
for f in .claude .gemini .config/opencode .codex; do
  [[ ! -e "$W/home/$f" ]] && pass "the daemon left no $f in the home folder" || fail "the daemon created $f"
done
risky='{"cwd":"/tmp","permission_mode":"bypassPermissions","tool_name":"Bash","tool_input":{"command":"rm -rf ~"}}'
got=$("${offline[@]}" timeout 20 "$CTL_BIN" agent-hook claude-pre <<<"$risky") && [[ -z "$got" ]] \
  && pass "a leftover hook (claude-pre) has no opinion while agent-control is off" || fail "a leftover hook answered: $got"
got=$("${offline[@]}" timeout 20 "$CTL_BIN" agent-hook agy <<<"$risky") && [[ "$got" == '{"decision":"ask"}' ]] \
  && pass "a leftover agy hook says ask (agy decides as without FRIDAY)" || fail "a leftover agy hook answered: $got"
if find "$W/home" -name hooks.jsonl 2>/dev/null | grep -q .; then fail "a leftover hook logged"; else pass "a leftover hook logged nothing"; fi

echo "pause"
# friday-ctl pause pauses the goal in flight (what the Windows tray sends when you grab the mouse
# while FRIDAY drives an app); with none running it says so and sends nothing.
if out=$("${offline[@]}" timeout 20 "$CTL_BIN" pause 2>&1); then fail "pause with no goal running succeeded: $out"
elif grep -q "no goal is running" <<<"$out"; then pass "pause with no goal running says so"
else fail "pause with no goal running: $out"; fi

echo "ask"
for q in "Summarise this text: The quick brown fox jumps over the lazy dog." \
         "What does the Rust error E0308 mean?"; do
  out=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --stream "$q" 2>&1) || true
  if grep -q '"outcome": *"completed"' <<<"$out"; then pass "completes: $q"
  else fail "did not complete: $q"; sed 's/^/       /' <<<"$out" | tail -8; continue; fi
  answer=$("$PY" -c 'import json,sys
objs=[]; d=json.JSONDecoder(); s=sys.stdin.read(); i=0
while (j := s.find("{", i)) >= 0:
    try: o, n = d.raw_decode(s[j:]); objs.append(o); i = j + n
    except ValueError: i = j + 1
done=[o for o in objs if isinstance(o, dict) and "outcome" in o]
print((done[-1].get("result") or "") if done else "")' <<<"$out")
  if [[ "$answer" == "FAKE-MODEL-ANSWER: $q"* ]]; then pass "answered by the model: ${answer:0:70}"
  else fail "answer is not the model's reply to the question (got: '${answer:0:120}')"; fi
  provider=$("$PY" -c 'import json,sys
try:
    with open(sys.argv[1]) as f: st = json.load(f)
    print(st.get("last_goal", {}).get("served_by", {}).get("provider", ""))
except Exception:
    print("")' "$W/state.json")
  if [[ -n "$provider" ]]; then pass "served_by.provider present in state.json: $provider"
  else fail "served_by.provider missing from state.json"; fi
  # The {"partial": ...} lines: at least two, growing, each a start of the answer.
  steps=$("$PY" -c 'import json,sys
answer=sys.argv[1]; parts=[]
for line in sys.stdin:
    line=line.strip()
    if line.startswith("{\"partial\""):
        try: parts.append(json.loads(line)["partial"])
        except ValueError: pass
ok = len(parts) >= 2 and all(answer.startswith(p) for p in parts) \
     and all(len(a) < len(b) for a, b in zip(parts, parts[1:]))
print(len(parts) if ok else "bad:" + json.dumps(parts)[:200])' "$answer" <<<"$out")
  if [[ "$steps" =~ ^[0-9]+$ ]]; then pass "streamed: the answer grew in $steps steps"
  else fail "the answer did not stream (partials: ${steps#bad:})"; fi

  # egress.jsonl gets an entry after the fake-model answer and does not contain the question text
  if [[ -s "$W/egress.jsonl" ]]; then pass "egress.jsonl gets an entry after the answer"
  else fail "egress.jsonl missing or empty after answer"; fi
  if grep -qF "$q" "$W/egress.jsonl"; then fail "egress.jsonl contains question text: '$q'"
  else pass "egress.jsonl does not contain the question text"; fi
done

# The usage page reads the same log: calls and how fast, per provider.
echo "usage page"
out=$("${offline[@]}" timeout 60 "$CTL_BIN" usage 2>&1)
if grep -q "llamacpp (on this computer): [0-9]* calls\? · .*first words in [0-9.]* s · answers in [0-9.]* s" <<<"$out"; then
  pass "friday usage: the local model's calls, first words and answer time"
else fail "friday usage: $out"; fi
if grep -q '"first_ms":[0-9]' "$W/egress.jsonl" && grep -q '"ms":[0-9]' "$W/egress.jsonl"; then pass "egress.jsonl keeps each call's timing"
else fail "no timings in egress.jsonl"; fi

# Each ask's stages are timed on this computer: the first word and the whole
# answer, with the provider's own first words (friday doctor shows them).
out=$("${offline[@]}" timeout 60 "$CTL_BIN" timings 2>&1)
if grep -q "the first word, from the ask: [0-9.]* s / [0-9.]* s" <<<"$out" \
    && grep -q "the whole answer: [0-9.]* s / [0-9.]* s" <<<"$out"; then pass "friday-ctl timings: the first word and the whole answer, median and p95"
else fail "friday-ctl timings: $out"; fi

# --json, the stable form for scripts (specs/ask-json.md): one JSON object on
# stdout, a fixed exit code for each kind of end.
echo "for scripts (--json)"
rc=0; out=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --json "What does the Rust error E0308 mean?" 2>/dev/null) || rc=$?
got=$("$PY" -c 'import json,sys
lines=sys.stdin.read().splitlines()
o=json.loads(lines[0]) if len(lines)==1 else {}
print(len(lines), o.get("outcome"), (o.get("result") or "")[:17])' <<<"$out" 2>/dev/null || echo "not json")
if [[ $rc == 0 && "$got" == "1 completed FAKE-MODEL-ANSWER" ]]; then pass "an answer: one JSON line, exit 0"
else fail "--json answer: rc=$rc got=$got out=${out:0:200}"; fi
rc=0; env FRIDAY_STATE_FILE="$W/none.json" "$CTL_BIN" goal --json "  " >/dev/null 2>&1 || rc=$?
[[ $rc == 2 ]] && pass "no question: exit 2" || fail "no question: rc=$rc"
rc=0; out=$("${offline[@]}" timeout 60 "$CTL_BIN" context screen --yes --json 2>/dev/null) || rc=$?
[[ $rc == 2 && -z "$out" ]] && pass "--json is for goal only: exit 2" || fail "context --json: rc=$rc out=$out"
rc=0; out=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --json --stream "Summarise this text: one two three." 2>/dev/null) || rc=$?
[[ $rc == 0 && $(wc -l <<<"$out") == 1 && "$out" != *partial* ]] && pass "--stream adds no lines to --json" || fail "--json --stream: rc=$rc out=${out:0:200}"
for how in "no state file" "nothing listening"; do
  if [[ $how == "no state file" ]]; then away=(env FRIDAY_STATE_FILE="$W/none.json")
  else away=(env FRIDAY_STATE_FILE="$W/away/state.json" FRIDAY_CTL_TOKEN=t FRIDAY_CTL_ADDR=127.0.0.1:9); fi
  rc=0; out=$("${away[@]}" "$CTL_BIN" goal --json "hi" 2>/dev/null) || rc=$?
  if [[ $rc == 5 ]] && "$PY" -c 'import json,sys; o=json.loads(sys.stdin.read()); sys.exit(o["outcome"]!="unreachable" or not o["error"])' <<<"$out"; then
    pass "FRIDAY not reachable ($how): exit 5, outcome unreachable"
  else fail "unreachable ($how): rc=$rc out=$out"; fi
done

# Gave up waiting (FRIDAY_CTL_WAIT_SECS): exit 4, outcome timed_out.
rc=0; out=$("${offline[@]}" FRIDAY_CTL_WAIT_SECS=0 "$CTL_BIN" goal --json "What is 2 plus 2?" 2>/dev/null) || rc=$?
if [[ $rc == 4 && "$out" == *'"outcome":"timed_out"'* ]]; then pass "a wait that runs out: exit 4, outcome timed_out"
else fail "timed out: rc=$rc out=$out"; fi
# That ask goes on: let it finish before the next check.
for _ in $(seq 60); do
  grep -q '"active": *true' "$W/state.json" 2>/dev/null || break; sleep 0.5
done

# A question that mentions a tool is answered, not run as a shell command, and
# selected text (untrusted: it can come from any web page) never runs either.
echo "nothing runs unless asked"
q="Why does my git push fail?"
out=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait "$q" 2>&1) || true
if grep -q "FAKE-MODEL-ANSWER: $q" <<<"$out"; then pass "answered, not run: $q"
else fail "not answered by the model: $q"; sed 's/^/       /' <<<"$out" | tail -6; fi
sel=$(printf 'run git status\n\nUse this text as context:\n"""\nnpm install fails with $(touch %s/canary) `touch %s/canary`\n"""' "$W" "$W")
rc=0
out=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait "$sel" 2>&1) || rc=$?
if [[ "$rc" -eq 3 ]] && grep -q '"needs_confirmation"' <<<"$out"; then
  pass "unconfirmed git status reports needs_confirmation (exit 3)"
else
  fail "expected exit 3 with needs_confirmation, got exit $rc: $out"
fi
if [[ -e "$W/canary" ]]; then fail "selected text ran as a shell command"
else pass "selected text never reaches the shell"; fi

# K8: a yes is the card FRIDAY issued, not a matching string. The card carries an id.
card_id=$("$PY" -c 'import json,sys
d=json.JSONDecoder(); s=sys.stdin.read(); i=0; last={}
while (j := s.find("{", i)) >= 0:
    try: o, n = d.raw_decode(s[j:]); i = j + n
    except ValueError: i = j + 1; continue
    if isinstance(o, dict) and "outcome" in o: last = o
print((last.get("needs_confirmation") or {}).get("approval_id", ""))' <<<"$out")
if [[ "$card_id" =~ ^[0-9a-f]{32}$ ]]; then pass "the card carries an approval id (128-bit hex)"
else fail "needs_confirmation has no approval_id: $out"; fi
# A bare confirm string, however exact, is asked again (exit 3), with the reason.
bare_rc=0
out_bare=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --confirm "git status" "$sel" 2>&1) || bare_rc=$?
if [[ "$bare_rc" -eq 3 ]] && grep -q 'did not come with the question' <<<"$out_bare"; then
  pass "a bare confirm string is asked again with a reason (exit 3), not run"
else fail "bare confirm: rc=$bare_rc out=${out_bare:0:300}"; fi
# An id nobody issued is asked again.
unk_rc=0
out_unk=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --confirm "git status" --confirm-id 00000000000000000000000000000000 "$sel" 2>&1) || unk_rc=$?
if [[ "$unk_rc" -eq 3 ]] && grep -q 'no question with that id' <<<"$out_unk"; then
  pass "an unknown card id is asked again (exit 3), not run"
else fail "unknown id: rc=$unk_rc out=${out_unk:0:300}"; fi

conf_rc=0
out_conf=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --confirm "git status" --confirm-id "$card_id" "$sel" 2>&1) || conf_rc=$?
if [[ "$conf_rc" -eq 0 ]] && grep -q '"outcome": *"completed"' <<<"$out_conf"; then
  pass "confirmed git status (with the card's id) completes"
else
  fail "confirmed git status did not complete (rc=$conf_rc): $out_conf"
fi
if [[ -e "$W/canary" ]]; then fail "confirmed git status created canary"
else pass "confirmed git status created no canary"; fi
# The same yes again is a replay: asked again, not run.
rep_rc=0
out_rep=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --confirm "git status" --confirm-id "$card_id" "$sel" 2>&1) || rep_rc=$?
if [[ "$rep_rc" -eq 3 ]] && grep -q 'already answered once' <<<"$out_rep"; then
  pass "a replayed card id is asked again (exit 3), not run"
else fail "replay: rc=$rep_rc out=${out_rep:0:300}"; fi

echo "secret masking"
mask_key="sk-ant-api03-FAKEFAKEFAKEFAKEFAKEFAKE"
mask_sel=$(printf 'Explain this code\n\nUse this text as context:\n"""\nlet api_key = "%s";\n"""' "$mask_key")
out_mask=$("${offline[@]}" timeout 90 "$CTL_BIN" goal --wait "$mask_sel" 2>&1) || true
if grep -q '"outcome": *"completed"' <<<"$out_mask"; then
  pass "secret ask completes"
else
  fail "secret ask did not complete: $out_mask"
fi
if grep -q '"masked": *1' <<<"$out_mask"; then
  pass "result reports masked: 1"
else
  fail "result missing masked count: $out_mask"
fi
masked_st=$("$PY" -c 'import json,sys
try:
    with open(sys.argv[1]) as f: st = json.load(f)
    print(st.get("last_goal", {}).get("masked", ""))
except Exception:
    print("")' "$W/state.json")
if [[ "$masked_st" == "1" ]]; then
  pass "last_goal.masked present in state.json: $masked_st"
else
  fail "last_goal.masked missing or wrong in state.json (got: '$masked_st')"
fi
if grep -q "$mask_key" "$W/model.log"; then
  fail "fake model server received the raw secret: $mask_key"
else
  pass "fake model server never received the raw secret"
fi
if grep -q "$mask_key" "$W/egress.jsonl"; then
  fail "egress.jsonl received the raw secret: $mask_key"
else
  pass "egress.jsonl never received the raw secret"
fi

answers=$(grep -vc "Investigation Engine" "$W/model.log" 2>/dev/null || echo 0)
if (( answers >= 2 )); then pass "one answer call per question ($answers)"
else fail "expected an answer call per question (got $answers)"; fi
if grep -q "panicked" "$W/daemon.log"; then fail "daemon panicked:"; grep -A1 panicked "$W/daemon.log" | head -4
else pass "no panics"; fi

echo "private mode"
"$PY" tests/e2e/fake_model.py "$W/cloud_port" "$W/cloud_model.log" >>"$W/fake.log" 2>&1 </dev/null &
CLOUD_FAKE=$!
for _ in $(seq 900); do [[ -s "$W/cloud_port" ]] && break; sleep 0.1; done
[[ -s "$W/cloud_port" ]] || { echo "fake cloud model never started" >&2; exit 1; }
CLOUD_PORT=$(cat "$W/cloud_port")

stop_procs $DAEMON
rm -f "$W/state-priv.json" "$W/cloud_model.log"
touch "$W/cloud_model.log"

priv=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  FRIDAY_STATE_FILE="$W/state-priv.json" FRIDAY_MEMORY_DIR="$W/memory-priv" FRIDAY_LISTEN=127.0.0.1:0
  FRIDAY_PRIVATE=1
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1" LLAMACPP_MODEL="gemma3:4b"
  OPENGATEWAY_API_KEY="test-cloud-key" OPENGATEWAY_BASE_URL="http://127.0.0.1:$CLOUD_PORT/v1")
"${priv[@]}" "$DAEMON_BIN" >"$W/daemon-priv.log" 2>&1 </dev/null &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state-priv.json" 2>/dev/null && break; sleep 0.5; done
if grep -q '"status": *"running"' "$W/state-priv.json" 2>/dev/null; then pass "private daemon running"
else fail "private daemon never reported running"; tail -20 "$W/daemon-priv.log"; exit 1; fi

# state.json gets "private": true
is_priv=$("$PY" -c 'import json,sys
try:
    with open(sys.argv[1]) as f: st = json.load(f)
    print(st.get("private", False))
except Exception:
    print(False)' "$W/state-priv.json")
if [[ "$is_priv" == "True" ]]; then pass "state.json reports private: true"
else fail "state.json missing private: true (got $is_priv)"; fi

priv_q="What is the speed of light in vacuum?"
out_priv=$("${priv[@]}" timeout 90 "$CTL_BIN" goal --wait "$priv_q" 2>&1) || true
if grep -q '"outcome": *"completed"' <<<"$out_priv"; then pass "private ask completes"
else fail "private ask did not complete: $out_priv"; fi

priv_answer=$("$PY" -c 'import json,sys
objs=[]; d=json.JSONDecoder(); s=sys.stdin.read(); i=0
while (j := s.find("{", i)) >= 0:
    try: o, n = d.raw_decode(s[j:]); objs.append(o); i = j + n
    except ValueError: i = j + 1
done=[o for o in objs if isinstance(o, dict) and "outcome" in o]
print((done[-1].get("result") or "") if done else "")' <<<"$out_priv")
if [[ "$priv_answer" == "FAKE-MODEL-ANSWER: $priv_q"* ]]; then pass "answered by fake local model: ${priv_answer:0:60}"
else fail "answer not from fake local model: '$priv_answer'"; fi

priv_provider=$("$PY" -c 'import json,sys
try:
    with open(sys.argv[1]) as f: st = json.load(f)
    print(st.get("last_goal", {}).get("served_by", {}).get("provider", ""))
except Exception:
    print("")' "$W/state-priv.json")
if [[ "$priv_provider" == "llamacpp" ]]; then pass "served_by.provider is llamacpp"
else fail "served_by.provider is '$priv_provider', expected llamacpp"; fi

if [[ -s "$W/cloud_model.log" ]]; then
  fail "cloud provider was contacted in private mode: $(cat "$W/cloud_model.log")"
else
  pass "cloud provider was never contacted"
fi

stop_procs $CLOUD_FAKE
CLOUD_FAKE=""

# Askers that leave before their answer (Ctrl+C, a cancelled --wait): the
# daemon used to stop answering anyone once a result found no client.
echo "an asker that leaves"
# Three askers that don't wait: each leaves once its goal is accepted, so the
# goals overlap the one asked next and finish after it started.
for _ in 1 2 3; do
  "${priv[@]}" timeout 20 "$CTL_BIN" goal "What is 2 plus 2?" >/dev/null 2>&1 || true
done
q="What does the Rust error E0599 mean?"
out=$("${priv[@]}" timeout 180 "$CTL_BIN" goal --wait "$q" 2>&1) || true
if grep -qF "\"result\": \"FAKE-MODEL-ANSWER: $q" <<<"$out"; then pass "still answers after askers left, with its own answer"
else fail "no answer of its own after askers left"; sed 's/^/       /' <<<"$out" | tail -8; fi

# A screen ask's capture is used once and never written anywhere: a fake
# grim returns a picture carrying a canary, and after the answer no file
# FRIDAY could have written (its state, memory, temp, cache, config) holds it.
# Linux only: Windows captures through its own host. No session bus and an
# empty runtime folder, so nothing of this desktop is read.
if [[ "$(uname -s)" == Linux ]]; then
  echo "screen capture is used once"
  mkdir -p "$W/shot-bin" "$W/run" "$W/tmp" "$W/xdg" "$W/home"
  printf '#!/bin/sh\nprintf "\\211PNG\\r\\n\\032\\n"\nprintf "FRIDAY-CAPTURE-CANARY%%.0s" 1 2 3 4 5 6 7 8\n' >"$W/shot-bin/grim"
  chmod +x "$W/shot-bin/grim"
  stop_procs $DAEMON
  rm -f "$W/state.json"
  shot=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
    PATH="$W/shot-bin:$PATH" HOME="$W/home" XDG_RUNTIME_DIR="$W/run" TMPDIR="$W/tmp"
    XDG_STATE_HOME="$W/xdg/state" XDG_CACHE_HOME="$W/xdg/cache" XDG_CONFIG_HOME="$W/xdg/config" XDG_DATA_HOME="$W/xdg/data"
    FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory-shot" FRIDAY_LISTEN=127.0.0.1:0
    LLAMACPP_ENABLED=1 LLAMACPP_VISION=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
  "${shot[@]}" "$DAEMON_BIN" >"$W/daemon-shot.log" 2>&1 </dev/null &
  DAEMON=$!
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
  : >"$W/model.log"
  out=$("${shot[@]}" timeout 120 "$CTL_BIN" context screen --yes --ask "what is this" 2>&1) || true
  # The canary as text and in base64 at each of the three byte offsets.
  forms=("FRIDAY-CAPTURE-CANARY")
  for pad in "" x xx; do forms+=("$(printf '%sFRIDAY-CAPTURE-CANARYFRIDAY-CAPTURE-CANARY' "$pad" | base64 -w0 | cut -c5-28)"); done
  pats=(); for f in "${forms[@]}"; do pats+=(-e "$f"); done
  # The fake model logs only a picture's size: 8 header bytes + 8 canaries.
  if grep -qF '"176-byte' "$W/model.log"; then
    pass "the capture reached the model"
  else fail "the capture never reached the model"; sed 's/^/       /' <<<"$out" | tail -6; tail -5 "$W/daemon-shot.log"; fi
  kept=$(grep -rlaF "${pats[@]}" "$W" 2>/dev/null | grep -v "/shot-bin/" || true)
  if [[ -z "$kept" ]]; then pass "no file keeps the capture"
  else fail "the capture was written to: $kept"; fi

  # A private window never leaves: a password manager in front whose title
  # and pixels carry a canary. The screen ask is refused, nothing reaches
  # the model, and no file (logs, state, memory, egress log) holds the canary.
  echo "a private window never leaves"
  printf '#!/bin/sh\nprintf "\\211PNG\\r\\n\\032\\nFRIDAY-PRIVATE-CANARY"\n' >"$W/shot-bin/grim"
  printf '#!/bin/sh\nprintf %%s %s\n' "'{\"class\":\"org.keepassxc.KeePassXC\",\"title\":\"FRIDAY-PRIVATE-CANARY.kdbx\",\"at\":[0,0],\"size\":[800,600]}'" >"$W/shot-bin/hyprctl"
  chmod +x "$W/shot-bin/grim" "$W/shot-bin/hyprctl"
  : >"$W/model.log"
  out=$("${shot[@]}" timeout 120 "$CTL_BIN" context screen --yes --ask "what is this" 2>&1) || true
  if grep -qi "private window" <<<"$out"; then pass "the screen ask is refused as private"
  else fail "a private window's screen ask wasn't refused"; sed 's/^/       /' <<<"$out" | tail -6; fi
  if [[ -s "$W/model.log" ]]; then fail "the model was asked about a private window"; else pass "nothing reached the model"; fi
  kept=$(grep -rlaF "FRIDAY-PRIVATE-CANARY" "$W" 2>/dev/null | grep -v "/shot-bin/" || true)
  if [[ -z "$kept" ]]; then pass "no file keeps the private window's name or pixels"
  else fail "the private window reached: $kept"; fi
fi

# The first request to a new provider host is shown first (first-send-preview,
# off until turned on). The "cloud" fake listens on this computer's own network
# address, so it is a host FRIDAY has not sent to (loopback never counts); no
# packet leaves the computer, and the real providers sit behind a dead proxy.
# Skipped where no such address exists or off Linux (the switch lives in a
# different folder on Windows).
echo "first request to a new provider host"
FS_IP=$("$PY" -c 'import socket
try:
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.connect(("192.0.2.1", 9)); print(s.getsockname()[0])
except OSError:
    print("")' 2>/dev/null || true)
if [[ "$(uname -s)" != Linux || -z "$FS_IP" || "$FS_IP" == 127.* ]]; then
  echo "  skip first-send preview (needs Linux and a non-loopback address here)"
else
  stop_procs $DAEMON
  rm -f "$W/state-fs.json" "$W/cloud_model.log" "$W/first-send-hosts.json"
  touch "$W/cloud_model.log"
  rm -f "$W/cloud_port"
  FAKE_MODEL_BIND="$FS_IP" "$PY" tests/e2e/fake_model.py "$W/cloud_port" "$W/cloud_model.log" >>"$W/fake.log" 2>&1 </dev/null &
  CLOUD_FAKE=$!
  for _ in $(seq 900); do [[ -s "$W/cloud_port" ]] && break; sleep 0.1; done
  [[ -s "$W/cloud_port" ]] || { echo "fake cloud model never started" >&2; exit 1; }
  FS_PORT=$(cat "$W/cloud_port")
  mkdir -p "$W/config/friday"; : >"$W/config/friday/first-send-preview"
  FS_KEY="test-first-send-key-0123456789WXYZ"
  fs=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    HTTPS_PROXY=http://127.0.0.1:9 HTTP_PROXY=http://127.0.0.1:9 NO_PROXY="$FS_IP,127.0.0.1,localhost"
    FRIDAY_STATE_FILE="$W/state-fs.json" FRIDAY_MEMORY_DIR="$W/memory-fs" FRIDAY_LISTEN=127.0.0.1:0
    HOME="$W/home" XDG_CONFIG_HOME="$W/config"
    FRIDAY_OPENCODE_CLI=off OPENGATEWAY_API_KEY="$FS_KEY" OPENGATEWAY_BASE_URL="http://$FS_IP:$FS_PORT/v1")
  "${fs[@]}" "$DAEMON_BIN" >"$W/daemon-fs.log" 2>&1 </dev/null &
  DAEMON=$!
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state-fs.json" 2>/dev/null && break; sleep 0.5; done
  if grep -q '"status": *"running"' "$W/state-fs.json" 2>/dev/null; then pass "daemon running with first-send-preview on"
  else fail "first-send daemon never reported running"; tail -20 "$W/daemon-fs.log"; exit 1; fi
  fs_field() { "$PY" -c 'import json,sys
d=json.JSONDecoder(); s=sys.stdin.read(); i=0; last={}
while (j := s.find("{", i)) >= 0:
    try: o, n = d.raw_decode(s[j:]); i = j + n
    except ValueError: i = j + 1; continue
    if isinstance(o, dict) and "outcome" in o: last = o
nc = last.get("needs_confirmation") or {}
print({"outcome": last.get("outcome", ""), "tool": nc.get("tool", ""), "action": nc.get("action", ""),
       "preview": nc.get("preview", ""), "approval_id": nc.get("approval_id", ""), "result": last.get("result") or "", "error": last.get("error") or ""}[sys.argv[1]])' "$1"; }
  fs_q="What does the Rust error E0308 mean?"
  rc=0; out=$("${fs[@]}" timeout 90 "$CTL_BIN" goal --wait "$fs_q" 2>&1) || rc=$?
  fs_action=$(fs_field action <<<"$out"); fs_preview=$(fs_field preview <<<"$out"); fs_id=$(fs_field approval_id <<<"$out")
  if [[ $rc == 3 && $(fs_field tool <<<"$out") == first-send && "$fs_action" == "first request to $FS_IP (opengateway)" ]]; then
    pass "the first ask is held with a card: $fs_action"
  else fail "first ask: rc=$rc tool=$(fs_field tool <<<"$out") action=$fs_action out=${out:0:300}"; fi
  [[ "$fs_preview" == *"POST http://$FS_IP:$FS_PORT/v1/chat/completions"* && "$fs_preview" == *"$fs_q"* ]] \
    && pass "the card shows the request: method, address and the question" || fail "card: ${fs_preview:0:300}"
  [[ "$fs_preview" == *"Bearer ****WXYZ"* && "$fs_preview" != *"$FS_KEY"* && "$fs_preview" != *0123456789* ]] \
    && pass "the card shows the key by its last four only" || fail "card key: ${fs_preview:0:300}"
  [[ ! -s "$W/cloud_model.log" ]] && pass "nothing was sent while it was held" || fail "the held request was sent: $(cat "$W/cloud_model.log")"
  [[ ! -e "$W/first-send-hosts.json" ]] && pass "nothing is remembered yet" || fail "a host was remembered before the yes"
  rc=0; out=$("${fs[@]}" timeout 90 "$CTL_BIN" goal --wait --confirm "$fs_action" --confirm-id "$fs_id" "$fs_q" 2>&1) || rc=$?
  if [[ $rc == 0 && "$(fs_field result <<<"$out")" == "FAKE-MODEL-ANSWER: $fs_q"* ]]; then pass "Run sends it: the model's answer comes back"
  else fail "after Run: rc=$rc out=${out:0:300}"; fi
  fs_sent=$(wc -l <"$W/cloud_model.log")
  [[ $fs_sent -ge 1 ]] && pass "after Run the requests went out ($fs_sent: planning and the answer)" || fail "nothing was sent after Run"
  if grep -q "\"host\": *\"$FS_IP\"" "$W/first-send-hosts.json" 2>/dev/null && grep -q first_seen "$W/first-send-hosts.json"; then pass "the host is remembered (host and first-seen time)"
  else fail "host not remembered: $(cat "$W/first-send-hosts.json" 2>/dev/null)"; fi
  if grep -rqlF -e "$FS_KEY" -e "E0308" "$W/first-send-hosts.json" "$W/egress.jsonl" 2>/dev/null; then fail "the key or the question is in the hosts file or the egress log"
  else pass "neither the key nor the question is in the hosts file or the egress log"; fi
  rc=0; out=$("${fs[@]}" timeout 90 "$CTL_BIN" goal --wait "$fs_q" 2>&1) || rc=$?
  [[ $rc == 0 && $(wc -l <"$W/cloud_model.log") -gt $fs_sent ]] && pass "a second ask is not previewed" || fail "second ask: rc=$rc requests=$(wc -l <"$W/cloud_model.log") out=${out:0:200}"
  fs_sent=$(wc -l <"$W/cloud_model.log")
  out=$("${fs[@]}" "$CTL_BIN" privacy providers 2>&1)
  [[ "$out" == *"first-send-preview: on"* && "$out" == *"$FS_IP  opengateway"* ]] && pass "friday-ctl privacy providers lists it" || fail "privacy providers: $out"
  rc=0; "${fs[@]}" "$CTL_BIN" privacy providers forget "$FS_IP" </dev/null >/dev/null 2>&1 || rc=$?
  [[ $rc != 0 ]] && grep -q "$FS_IP" "$W/first-send-hosts.json" && pass "forgetting needs a person at a terminal" || fail "forget without a terminal: rc=$rc"
  # Forgotten (by hand, there is no terminal here): a script, a standing task or an agent is not asked, and nothing is sent.
  rm -f "$W/first-send-hosts.json"
  for how in "--json" "agent" "mission" "scheduled"; do
    case "$how" in
      --json) rc=0; out=$("${fs[@]}" timeout 90 "$CTL_BIN" goal --json "$fs_q" 2>/dev/null) || rc=$? ;;
      agent) rc=0; out=$("${fs[@]}" FRIDAY_AGENT=1 timeout 90 "$CTL_BIN" goal --wait "$fs_q" 2>&1) || rc=$? ;;
      mission) rc=0; out=$("${fs[@]}" FRIDAY_MISSION=1 timeout 90 "$CTL_BIN" goal --wait "$fs_q" 2>&1) || rc=$? ;;
      scheduled) rc=0; out=$("${fs[@]}" timeout 90 "$CTL_BIN" goal --wait --scheduled "$fs_q" 2>&1) || rc=$? ;;
    esac
    if [[ $rc != 0 && "$(fs_field error <<<"$out")" == "Not sent: FRIDAY has not sent anything to $FS_IP before"* && $(wc -l <"$W/cloud_model.log") == $fs_sent ]]; then
      pass "$how: never asked, the request is not sent"
    else fail "$how: rc=$rc requests=$(wc -l <"$W/cloud_model.log") out=${out:0:300}"; fi
  done
  [[ ! -e "$W/first-send-hosts.json" ]] && pass "and nothing was remembered" || fail "a host was remembered for an unasked request"
  stop_procs $CLOUD_FAKE
  CLOUD_FAKE=""
  rm -f "$W/config/friday/first-send-preview"
fi

# No model reachable at all (the local one down, and every remote one behind
# a dead proxy): the ask fails and says why in plain words, instead of
# "completing" with an empty memory lookup.
echo "no model reachable"
stop_procs $DAEMON
rm -f "$W/state.json"
down=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  HTTPS_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1,localhost
  HOME="$W/home" XDG_CONFIG_HOME="$W/config"   # never the person's own settings or state
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory2" FRIDAY_LISTEN=127.0.0.1:0
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:9/v1")
"${down[@]}" "$DAEMON_BIN" >"$W/daemon-down.log" 2>&1 </dev/null &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
out=$("${down[@]}" timeout 120 "$CTL_BIN" goal --wait "What does the Rust error E0308 mean?" 2>&1) || true
error=$("$PY" -c 'import json,sys
d=json.JSONDecoder(); s=sys.stdin.read(); i=0; last={}
while (j := s.find("{", i)) >= 0:
    try: o, n = d.raw_decode(s[j:]); i = j + n
    except ValueError: i = j + 1; continue
    if isinstance(o, dict) and "outcome" in o: last = o
print(last.get("outcome", ""), "|", last.get("error") or "")' <<<"$out")
if [[ "$error" == "failed | "*"reach"* && "$error" != *"HTTP request failed"* ]]; then pass "fails plainly: ${error#failed | }"
else fail "expected a plain failure about reaching the AI provider, got: $error"; fi

hermetic_check || fails=$((fails + 1))
if (( fails > 0 )); then echo "e2e ask: $fails failure(s) (logs in $W)"; exit 1; fi
echo "e2e ask: ok"
