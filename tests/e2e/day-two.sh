#!/usr/bin/env bash
# End-to-end "day two" continuity test, hermetic: the real daemon and
# friday-ctl, with the fake model (fake_model.py) as the only AI provider and
# no network, VM, or window restore.
#
# Day one sets up two similar projects ("site-alpha" and "site-alpha-docs")
# as real git repos with a commit and an uncommitted file, active + superseded
# decisions, finished + unfinished agent runs, a saved workspace, and a past
# failure lesson. After a daemon restart ("reboot"), Day two asks from A's
# folder: "Friday, let's continue where we stopped" and checks what reaches the
# model, missing-resource reporting, the `decisions` switch off, and no
# duplicate execution across restarts.
#
# Usage: tests/e2e/day-two.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
[[ "$BIN" == /* ]] || BIN="$(pwd)/$BIN"
pick() { local f; for f in "$@"; do [[ -x "$BIN/$f" ]] && { echo "$BIN/$f"; return; }; done; }
DAEMON_BIN=$(pick friday-linux-daemon friday-linux-daemon.exe friday-daemon.exe)
CTL_BIN=$(pick friday-ctl friday-ctl.exe)
if [[ -z "$DAEMON_BIN" || -z "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
PY=$(command -v python3 || command -v python)

W=$(mktemp -d)
FAKE="" DAEMON=""
cleanup() { kill $DAEMON $FAKE 2>/dev/null || true; wait 2>/dev/null || true; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

FAKE_MODEL_PAUSE=0 "$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" &
FAKE=$!
for _ in $(seq 300); do [[ -s "$W/port" ]] && break; kill -0 "$FAKE" 2>/dev/null || break; sleep 0.1; done
if [[ ! -s "$W/port" ]]; then
  echo "the fake model never started" >&2
  exit 1
fi
PORT=$(cat "$W/port")

mkdir -p "$W/config/friday" "$W/data/friday/workspaces" "$W/home" "$W/agents" "$W/repos"
offline=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_DATA_HOME="$W/data"
  APPDATA="$W/appdata" LOCALAPPDATA="$W/localappdata"
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")

start_daemon() {
  rm -f "$W/state.json"
  "${offline[@]}" "$DAEMON_BIN" >>"$W/daemon.log" 2>&1 &
  DAEMON=$!
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
  if ! grep -q '"status": *"running"' "$W/state.json" 2>/dev/null; then
    fail "daemon never reported running"
    tail -20 "$W/daemon.log" >&2 || true
    exit 1
  fi
}

stop_daemon() {
  if [[ -n "$DAEMON" ]]; then
    kill "$DAEMON" 2>/dev/null || true
    wait "$DAEMON" 2>/dev/null || true
    DAEMON=""
  fi
}

# ask_in <dir> <question> [flags...]: clear model.log, ask from <dir>, return
# the answer-step prompt(s) logged by fake_model.py.
ask_in() {
  local dir=$1 q=$2; shift 2
  : >"$W/model.log"
  local rc=0
  (cd "$dir" && "${offline[@]}" timeout 90 "$CTL_BIN" goal --wait "$@" "$q" >"$W/out" 2>&1) || rc=$?
  if [[ $rc != 0 ]] || ! grep -q '"outcome": *"completed"' "$W/out"; then
    fail "ask did not complete (rc=$rc): $q"
    tail -8 "$W/out" >&2 || true
  fi
  "$PY" -c 'import json,sys
lines=[json.loads(l) for l in open(sys.argv[1]) if l.strip()]
prompts=[l.get("prompt") or "" for l in lines if "Investigation Engine" not in (l.get("prompt") or "")]
print("\n---\n".join(prompts))' "$W/model.log"
}

answer_calls() {
  "$PY" -c 'import json,sys
lines=[json.loads(l) for l in open(sys.argv[1]) if l.strip()]
print(sum(1 for l in lines if "Investigation Engine" not in (l.get("prompt") or "")))' "$W/model.log"
}

echo "day one setup"
PROJ_A="$W/repos/site-alpha"
PROJ_B="$W/repos/site-alpha-docs"
mkdir -p "$PROJ_A" "$PROJ_B"

git -C "$PROJ_A" init -q -b alpha-main
git -C "$PROJ_A" config user.name "Test"
git -C "$PROJ_A" config user.email "t@example.com"
printf 'fn main() {}\n' >"$PROJ_A/app.rs"
git -C "$PROJ_A" add app.rs
git -C "$PROJ_A" commit -q -m "initial alpha commit"
printf '// wip\n' >"$PROJ_A/wip-alpha.rs"

git -C "$PROJ_B" init -q -b docs-main
git -C "$PROJ_B" config user.name "Test"
git -C "$PROJ_B" config user.email "t@example.com"
printf '# Guide\n' >"$PROJ_B/guide.md"
git -C "$PROJ_B" add guide.md
git -C "$PROJ_B" commit -q -m "initial docs commit"
printf '# Draft\n' >"$PROJ_B/draft-docs-only.md"

"$PY" - "$W" "$PROJ_A" "$PROJ_B" <<'PY'
import json, os, sys, time
W, proj_a, proj_b = sys.argv[1], sys.argv[2], sys.argv[3]
now = int(time.time())

# Saved workspace for A (used first, then deleted to test missing-resource reporting).
with open(os.path.join(W, "data/friday/workspaces/site-alpha.json"), "w") as f:
    json.dump({
        "name": "site-alpha",
        "saved": now - 3600,
        "project": proj_a,
        "windows": [],
    }, f)

# One finished run (earlier day) and one unfinished run for A, plus a run for B.
runs = [
    ("r-done", "opencode", proj_a, "FINISHED_ALPHA_RUN_OLD", "done", now - 2 * 86400, now - 2 * 86400 + 60),
    ("r-open", "opencode", proj_a, "UNFINISHED_ALPHA_MIGRATION", "running", now - 1800, None),
    ("r-b", "opencode", proj_b, "UNFINISHED_DOCS_ONLY_RUN", "running", now - 1800, None),
]
for rid, agent, folder, req, status, started, ended in runs:
    rec = {
        "id": rid,
        "agent": agent,
        "folder": folder,
        "request": req,
        "task": req,
        "status": status,
        "started": started,
    }
    if ended is not None:
        rec["ended"] = ended
    with open(os.path.join(W, "agents", f"{rid}.json"), "w") as f:
        json.dump(rec, f)

# One past failure lesson for A.
with open(os.path.join(W, "lessons.jsonl"), "w") as f:
    f.write(json.dumps({
        "ts": now - 1800,
        "goal": "deploy site-alpha staging",
        "failed": "ALPHA_LESSON_MISSING_ENV",
        "fixed": None,
        "project": "site-alpha",
    }) + "\n")
PY

# Day one daemon + decisions via friday-ctl decisions remember.
start_daemon
pass "day one daemon running"

out1=$(cd "$PROJ_A" && "${offline[@]}" "$CTL_BIN" decisions remember "ALPHA_SUPERSEDED_SQLITE_CHOICE" 2>&1)
out2=$(cd "$PROJ_A" && "${offline[@]}" "$CTL_BIN" decisions remember --supersedes d-1 "ALPHA_ACTIVE_POSTGRES_CHOICE" 2>&1)
out3=$(cd "$PROJ_B" && "${offline[@]}" "$CTL_BIN" decisions remember "DOCS_B_ONLY_MARKDOWN_CHOICE" 2>&1)
if grep -q "Remembered d-1 for site-alpha" <<<"$out1" \
    && grep -q "Remembered d-2 for site-alpha (supersedes d-1)" <<<"$out2" \
    && grep -q "Remembered d-1 for site-alpha-docs" <<<"$out3"; then
  pass "day one decisions recorded (A active + superseded, B isolated)"
else
  fail "day one decisions setup failed: $out1 | $out2 | $out3"
fi

echo "restart (day two reboot)"
stop_daemon
: >"$W/model.log"
start_daemon
if [[ ! -s "$W/model.log" ]]; then
  pass "daemon restart did not replay any goal"
else
  fail "daemon restart called the model on startup"
fi

echo "day two ask from project A"
seen=$(ask_in "$PROJ_A" "Friday, let's continue where we stopped")

# Project A name, git branch, uncommitted file.
if grep -q "site-alpha" <<<"$seen" \
    && grep -q "alpha-main" <<<"$seen" \
    && grep -q "wip-alpha.rs" <<<"$seen"; then
  pass "project A git state (name, branch, uncommitted file) reached the model"
else
  fail "missing project A git state in prompt"
fi

# Active decision with provenance (id + age) and no superseded decision.
if grep -q "decisions the owner confirmed" <<<"$seen" \
    && grep -qE "d-2: ALPHA_ACTIVE_POSTGRES_CHOICE \(manual\) \[decisions journal, (just now|[0-9]+[mhd] ago)\]" <<<"$seen"; then
  pass "active decision with id and age provenance reached the model"
else
  fail "active decision with provenance missing from prompt"
fi
if grep -q "ALPHA_SUPERSEDED_SQLITE_CHOICE" <<<"$seen"; then
  fail "superseded decision leaked to the model"
else
  pass "superseded decision excluded"
fi

# Unfinished run present, finished run excluded.
if grep -q "open work on the project" <<<"$seen" \
    && grep -qE 'UNFINISHED_ALPHA_MIGRATION.*\[agents/r-open\.json, (just now|[0-9]+[mhd] ago)\]' <<<"$seen"; then
  pass "unfinished run reached the model with provenance"
else
  fail "unfinished run missing from prompt"
fi
if grep -q "FINISHED_ALPHA_RUN_OLD" <<<"$seen"; then
  fail "finished run leaked to the model"
else
  pass "finished run excluded"
fi

# No cross-project contamination from similar project B.
if grep -qE "DOCS_B_ONLY_MARKDOWN_CHOICE|docs-main|draft-docs-only\.md|UNFINISHED_DOCS_ONLY_RUN|site-alpha-docs" <<<"$seen"; then
  fail "project B data leaked into project A prompt"
else
  pass "no cross-project contamination from site-alpha-docs"
fi

# No fabricated decision text.
dec_lines=$("$PY" -c 'import sys
text=sys.stdin.read()
lines=[]
in_dec=False
for l in text.splitlines():
    if l.startswith("decisions the owner confirmed"):
        in_dec=True
        continue
    if in_dec:
        if l.startswith("- "): lines.append(l)
        else: break
print("\n".join(lines))' <<<"$seen")
if [[ -n "$dec_lines" ]] && [[ "$(wc -l <<<"$dec_lines")" -eq 1 ]] && grep -q "ALPHA_ACTIVE_POSTGRES_CHOICE" <<<"$dec_lines"; then
  pass "only saved active decisions appear (no fabricated decisions)"
else
  fail "unexpected decision lines: $dec_lines"
fi

# Lesson check: timeline carries the project-tagged lesson on the last day,
# while lessons::recall only triggers for a similar ask.
if grep -q "ALPHA_LESSON_MISSING_ENV" <<<"$seen"; then
  pass "project failure lesson reached the day-two timeline context"
else
  fail "project failure lesson missing from timeline context"
fi
similar=$(ask_in "$PROJ_A" "deploy site-alpha staging again" --new-conversation)
if grep -q "lesson: an earlier ask" <<<"$similar" && grep -q "ALPHA_LESSON_MISSING_ENV" <<<"$similar"; then
  pass "lessons.rs recall triggers on a similar ask"
else
  fail "lessons.rs recall did not trigger on a similar ask"
fi

echo "missing resource reporting"
rm -f "$W/data/friday/workspaces/site-alpha.json"
missing_ws=$(ask_in "$PROJ_A" "Friday, let's continue where we stopped" --new-conversation)
if grep -q "missing or unreadable project resources" <<<"$missing_ws" \
    && grep -q "workspaces (missing)" <<<"$missing_ws"; then
  pass "deleted workspace is reported as missing"
else
  fail "deleted workspace was not reported as missing"
fi

"${offline[@]}" "$CTL_BIN" context pin "$W/repos/missing-folder-xyz" >/dev/null
missing_dir=$(ask_in "$PROJ_A" "Friday, let's continue where we stopped" --new-conversation)
if grep -q "project folder (missing)" <<<"$missing_dir" && grep -q "git (missing)" <<<"$missing_dir"; then
  pass "missing project folder is reported as missing"
else
  fail "missing project folder was not reported"
fi
"${offline[@]}" "$CTL_BIN" context pin off >/dev/null

echo "decisions switch off"
printf 'decisions\n' >"$W/config/friday/features-off"
dec_off=$(ask_in "$PROJ_A" "Friday, let's continue where we stopped" --new-conversation)
if grep -qE "decisions the owner confirmed|ALPHA_ACTIVE_POSTGRES_CHOICE" <<<"$dec_off"; then
  fail "decisions leaked when decisions switch was off"
else
  pass "decisions switch off blocks decisions from reaching the model"
fi
rm -f "$W/config/friday/features-off"

echo "no duplicate execution across restarts"
: >"$W/model.log"
stop_daemon
start_daemon
if [[ $(answer_calls) == 0 ]]; then
  pass "first restart triggered 0 answer calls before asking"
else
  fail "first restart triggered $(answer_calls) answer calls"
fi
(cd "$PROJ_A" && "${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --new-conversation "Friday, let's continue where we stopped" >"$W/out" 2>&1) || true
grep -q '"outcome": *"completed"' "$W/out" || fail "ask 1 after restart did not complete"
c1=$(answer_calls)
stop_daemon
start_daemon
c_mid=$(answer_calls)
(cd "$PROJ_A" && "${offline[@]}" timeout 90 "$CTL_BIN" goal --wait --new-conversation "Friday, let's continue where we stopped" >"$W/out" 2>&1) || true
grep -q '"outcome": *"completed"' "$W/out" || fail "ask 2 after restart did not complete"
c2=$(answer_calls)
if [[ "$c1" == 1 && "$c_mid" == 1 && "$c2" == 2 ]]; then
  pass "asking twice after restarts ran each goal once (1 -> 1 -> 2)"
else
  fail "unexpected answer call counts across restarts: after-ask1=$c1 after-restart2=$c_mid after-ask2=$c2"
fi

if grep -q "panicked" "$W/daemon.log"; then
  fail "daemon panicked"
  grep -A1 panicked "$W/daemon.log" | head -4
else
  pass "no panics"
fi

if (( fails > 0 )); then echo "e2e day-two: $fails failure(s) (logs in $W)"; exit 1; fi
echo "e2e day-two: ok"
