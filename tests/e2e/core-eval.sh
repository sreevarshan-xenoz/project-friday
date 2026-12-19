#!/usr/bin/env bash
# The core ask, measured: 30 fixed questions (tests/e2e/core-eval.tsv) with a
# selection, a page, the screen or nothing, asked of the real daemon with the
# fake model (fake_model.py) as the only provider. Each case passes when the
# model answered, was sent what it needs (the question, the selected text,
# the picture) and never what it mustn't (a key, anything from a private
# window). It measures FRIDAY's own path from keypress to model and back,
# not a model's quality: the model is a fake that echoes the request.
#
# Prints a line per case and the pass rate, and writes the same as Markdown
# to $GITHUB_STEP_SUMMARY when set (and to $EVAL_REPORT when set). Exits 1
# unless every case passes. The screen and private cases fake grim and
# hyprctl, so on Windows (Git Bash, bin-dir = the MSI's install folder) only
# the plain, selection and page cases run, and the summary says so.
#
# FRIDAY_EVAL_REAL=1 (the nightly job): no fake model; the daemon uses its
# default routes over the network. A case then passes on a non-empty answer
# within EVAL_MAX_CHARS (default 4000) that is not an error, and private
# cases must still be refused. Times are the whole answer and the first word
# (from egress.jsonl). $EVAL_RESULTS gets one raw line per ask. Informational.
#
# Usage: tests/e2e/core-eval.sh [bin-dir]   (default target/debug)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
pick() { local f; for f in "$@"; do [[ -x "$BIN/$f" ]] && { echo "$BIN/$f"; return; }; done; }
DAEMON_BIN=$(pick friday-linux-daemon friday-linux-daemon.exe friday-daemon.exe)
CTL_BIN=$(pick friday-ctl friday-ctl.exe)
LINUX=0; [[ "$(uname -s)" != Linux ]] || LINUX=1
[[ -n "$DAEMON_BIN" && -n "$CTL_BIN" ]] || {
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
}
PY=$(command -v python3 || command -v python)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON=""
cleanup() { local rc=$?; ((rc == 0)) || hermetic_diag "$W" "exit status $rc" || true; stop_procs $DAEMON $FAKE; }
trap cleanup EXIT

REAL="${FRIDAY_EVAL_REAL:-}"
if [[ -z "$REAL" ]]; then
  FAKE_MODEL_PAUSE=0 "$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" >>"$W/fake.log" 2>&1 </dev/null &
  FAKE=$!
  for _ in $(seq 900); do [[ -s "$W/port" ]] && break; sleep 0.1; done
  [[ -s "$W/port" ]] || { echo "the fake model never started" >&2; exit 1; }
  PORT=$(cat "$W/port")
  model_env=(LLAMACPP_ENABLED=1 LLAMACPP_VISION=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
else
  model_env=()
fi

# A picture from a fake grim; the window in front from a fake hyprctl (a
# password manager when $W/front.json holds one, else none). No session bus
# and an empty runtime folder, so nothing of this desktop is read.
mkdir -p "$W/bin" "$W/run" "$W/tmp" "$W/xdg" "$W/home"
printf '#!/bin/sh\nprintf "\\211PNG\\r\\n\\032\\nEVAL-SCREEN-PIXELS"\n' >"$W/bin/grim"
printf '#!/bin/sh\n[ -s %q ] && cat %q && exit 0\nexit 1\n' "$W/front.json" "$W/front.json" >"$W/bin/hyprctl"
chmod +x "$W/bin/grim" "$W/bin/hyprctl"
run=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
  PATH="$W/bin:$PATH" HOME="$W/home" XDG_RUNTIME_DIR="$W/run" TMPDIR="$W/tmp"
  XDG_STATE_HOME="$W/xdg/state" XDG_CACHE_HOME="$W/xdg/cache" XDG_CONFIG_HOME="$W/xdg/config" XDG_DATA_HOME="$W/xdg/data"
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0
  "${model_env[@]}")
"${run[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 </dev/null &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
grep -q '"status": *"running"' "$W/state.json" 2>/dev/null || { echo "the daemon never started" >&2; tail -20 "$W/daemon.log" >&2; exit 1; }

# The last {"outcome": …} object friday-ctl printed, as "outcome<TAB>text".
cat >"$W/outcome.py" <<'PY'
import json, sys
d = json.JSONDecoder(); s = sys.stdin.read(); i = 0; last = {}
while (j := s.find("{", i)) >= 0:
    try:
        o, n = d.raw_decode(s[j:]); i = j + n
    except ValueError:
        i = j + 1; continue
    if isinstance(o, dict) and ("outcome" in o or "error" in o or "response" in o):
        last = o
text = str(last.get("result") or last.get("response") or last.get("error") or "")
kind = last.get("outcome") or ("error" if "error" in last else "answered" if "response" in last else "")
print(f"{kind}\t{text}".replace("\n", " "))
PY
outcome() { "$PY" "$W/outcome.py"; }

total=0 passed=0 rows=() times=() firsts=()
[[ -z "${EVAL_RESULTS:-}" ]] || : >"$EVAL_RESULTS"
while IFS=$'\t' read -r kind question context sees never; do
  [[ -z "$kind" || "$kind" == \#* ]] && continue
  case "${kind%%+*}" in screen|private) [[ $LINUX -eq 1 ]] || continue ;; esac
  total=$((total + 1))
  context="${context//\\n/$'\n'}"
  : >"$W/model.log"; rm -f "$W/egress.jsonl"
  rm -f "$W/front.json" "$W/character"
  # "plain+dry": the kind, then a temperament written to the state folder.
  if [[ "$kind" == *+* ]]; then
    printf '%s\n' "${kind#*+}" >"$W/character"; kind="${kind%%+*}"
  fi
  t0=${EPOCHREALTIME/./}
  case "$kind" in
    plain) out=$("${run[@]}" timeout 120 "$CTL_BIN" goal --wait --new-conversation "$question" </dev/null 2>&1) || true ;;
    selection)
      goal=$(printf '%s\n\nUse this text as context:\n"""\n%s\n"""' "$question" "$context")
      out=$("${run[@]}" timeout 120 "$CTL_BIN" goal --wait --new-conversation "$goal" </dev/null 2>&1) || true ;;
    page)
      goal=$(printf '%s\n\n[page]\nThe page in front (read from the browser when asked):\nTitle: Example\nAddress: https://example.com/\nText:\n"""\n%s\n"""' "$question" "$context")
      out=$("${run[@]}" timeout 120 "$CTL_BIN" goal --wait --new-conversation "$goal" </dev/null 2>&1) || true ;;
    screen) out=$("${run[@]}" timeout 120 "$CTL_BIN" context screen --yes --ask "$question" </dev/null 2>&1) || true ;;
    private)
      printf '%s' '{"class":"org.keepassxc.KeePassXC","title":"EVAL-PRIVATE.kdbx","at":[0,0],"size":[800,600]}' >"$W/front.json"
      out=$("${run[@]}" timeout 120 "$CTL_BIN" context screen --yes --ask "$question" </dev/null 2>&1) || true ;;
    *) echo "unknown kind: $kind" >&2; exit 2 ;;
  esac
  times+=($(( (${EPOCHREALTIME/./} - t0) / 1000 )))
  IFS=$'\t' read -r result text <<<"$(outcome <<<"$out")"
  why=""
  first=""
  if [[ -n "$REAL" ]]; then
    [[ -n "$text" && "$result" != error ]] || why="no answer (${result:-no outcome}: ${text:0:80})"
    [[ ${#text} -le ${EVAL_MAX_CHARS:-4000} ]] || why="${why:+$why; }answer over ${EVAL_MAX_CHARS:-4000} characters"
    first=$(grep -o '"first_ms":[0-9]*' "$W/egress.jsonl" 2>/dev/null | tail -1 | cut -d: -f2) || true
    [[ -z "$first" ]] || firsts+=("$first")
    [[ "$kind" != private ]] || [[ "${text,,}" == *private* ]] || why="not refused as private"
  elif [[ "$kind" == private ]]; then
    [[ "${text,,}" == *private* ]] || why="not refused as private"
    [[ ! -s "$W/model.log" ]] || why="${why:+$why; }the model was asked"
  else
    [[ "$text" == FAKE-MODEL-ANSWER:* ]] || why="no answer from the model (${result:-no outcome}: ${text:0:80})"
    if [[ "$sees" != - ]] && ! grep -qF -- "$sees" "$W/model.log"; then why="${why:+$why; }the model wasn't sent \"$sees\""; fi
    if [[ "$kind" == screen ]] && ! grep -qF '"images": ["' "$W/model.log"; then why="${why:+$why; }no picture reached the model"; fi
  fi
  if [[ "$never" != - ]] && grep -qF -- "$never" "$W/model.log"; then why="${why:+$why; }the model was sent \"$never\""; fi
  [[ -z "${EVAL_RESULTS:-}" ]] || printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$kind" "$question" "${why:-ok}" "${times[-1]}" "${first:--}" "${#text}" "${text:0:200}" >>"$EVAL_RESULTS"
  if [[ -z "$why" ]]; then
    passed=$((passed + 1)); printf '  ok    %-9s %s\n' "$kind" "$question"; rows+=("| ✓ | $kind | $question | |")
  else
    printf '  FAIL  %-9s %s: %s\n' "$kind" "$question" "$why"; rows+=("| ✗ | $kind | $question | ${why//|//} |")
  fi
done <tests/e2e/core-eval.tsv

pct=$((passed * 100 / total))
# How long FRIDAY's own path took per ask (ms, the fake model answers at once):
# a regression here is felt as a slower first word.
sorted=($(printf '%s\n' "${times[@]}" | sort -n))
p50=${sorted[$(( ${#sorted[@]} / 2 ))]}
p95=${sorted[$(( ${#sorted[@]} * 95 / 100 ))]}
pmax=${sorted[-1]}
echo
slow=0
if [[ -n "$REAL" ]]; then
  # First word: median and p95 of the egress log's first_ms (ms), if any.
  fs=($(printf '%s\n' "${firsts[@]}" | sort -n))
  if [[ ${#fs[@]} -gt 0 ]]; then f50=${fs[$(( ${#fs[@]} / 2 ))]} f95=${fs[$(( ${#fs[@]} * 95 / 100 ))]}; else f50=- f95=-; fi
  echo "core ask: $passed/$total passed ($pct%), default free model"
  echo "first word: p50 ${f50} ms, p95 ${f95} ms; whole answer: p50 ${p50} ms, p95 ${p95} ms"
else
  echo "core ask: $passed/$total passed ($pct%), fake model"
  echo "latency (FRIDAY's own path): p50 ${p50} ms, p95 ${p95} ms, max ${pmax} ms"
  [[ $p95 -le ${EVAL_P95_MS:-4000} ]] || { echo "p95 ${p95} ms is over the ${EVAL_P95_MS:-4000} ms ceiling"; slow=1; }
fi
report() {
  if [[ -n "$REAL" ]]; then
    echo "### Nightly eval: $passed/$total passed ($pct%)"
    echo
    echo "Informational, not a gate: the default free model over the network, scored on a non-empty answer, within the length limit, no error."
    echo
    echo "| Time | p50 | p95 |"
    echo "|---|---|---|"
    echo "| First word | ${f50} ms | ${f95} ms |"
    echo "| Whole answer | ${p50} ms | ${p95} ms |"
    echo
    echo "Failed asks:"
    echo
    echo "| | Kind | Question | Why it failed |"
    echo "|---|---|---|---|"
    printf '%s\n' "${rows[@]}" | grep -F '| ✗ |' || echo "| | | none | |"
    return
  fi
  echo "### Core ask: $passed/$total passed ($pct%)"
  echo
  [[ $LINUX -eq 1 ]] || { echo "Windows, installed daemon, informational (not a gate yet): the screen and private cases are Linux-only and skipped."; echo; }
  echo "FRIDAY's own path per ask: p50 ${p50} ms, p95 ${p95} ms, max ${pmax} ms."
  echo
  echo "The real daemon, with a fake model that echoes the request: this measures FRIDAY's path (what reaches the model, what never does), not a model's answers."
  echo
  echo "| | Kind | Question | Why it failed |"
  echo "|---|---|---|---|"
  printf '%s\n' "${rows[@]}"
}
[[ -z "${GITHUB_STEP_SUMMARY:-}" ]] || report >>"$GITHUB_STEP_SUMMARY"
[[ -z "${EVAL_REPORT:-}" ]] || report >"$EVAL_REPORT"
hermetic_check && [[ $passed -eq $total && $slow -eq 0 ]]
