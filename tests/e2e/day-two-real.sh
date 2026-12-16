#!/usr/bin/env bash
# Manual behavioral "day two" continuity evaluation against FRIDAY's real
# default free provider (OpenCode Zen, no API key).
#
# NOT run in CI (requires network; free tiers vary and rate-limit).
# Seeds the same synthetic two-project scenario as tests/e2e/day-two.sh,
# unsets all user provider keys so only the free default runs, restarts the
# daemon, and runs 5 independent trials asking from project A:
#   "Friday, let's continue where we stopped. What did we decide and what is left?"
#
# Scores each answer text with 5 fixed string checks, prints a summary table
# with pass counts out of 5 and a total, and never prints raw model answers
# (kept in a temp dir deleted on exit).
#
# Exits 0 when at least one run reaches a model; exits 2 if required binaries
# are missing or no model is reachable at all.
#
# Usage: tests/e2e/day-two-real.sh [bin-dir]   (default target/debug; Linux)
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
source tests/e2e/hermetic.sh
hermetic_setup "$W"
DAEMON=""
# shellcheck disable=SC2329
cleanup() {
  if [[ -n "$DAEMON" ]]; then
    kill "$DAEMON" 2>/dev/null || true
    wait "$DAEMON" 2>/dev/null || true
  fi
  rm -rf "$W"
}
trap cleanup EXIT

mkdir -p "$W/config/friday" "$W/data/friday/workspaces" "$W/home" "$W/agents" "$W/repos" \
  "$W/run" "$W/tmp" "$W/xdg/state" "$W/xdg/cache"

# Isolate from the host desktop and strip any user-configured provider keys or
# local model overrides so the daemon uses its keyless free default (OpenCode Zen).
real_env=(env
  -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
  -u OMNIROUTE_API_KEY -u OMNIROUTE_ENABLED -u OMNIROUTE_BASE_URL
  -u OPENROUTER_API_KEY -u GROQ_API_KEY -u CEREBRAS_API_KEY -u OLLAMA_API_KEY
  -u GEMINI_API_KEY -u GOOGLE_API_KEY -u OPENCODE_API_KEY -u KILO_API_KEY
  -u NVIDIA_NIM_API_KEY -u OPENGATEWAY_API_KEY -u OPENGATEWAY_BASE_URL
  -u SAMBANOVA_API_KEY -u SAMBA_API_KEY -u SAMBA_BASE_URL
  -u CLOUDFLARE_API_TOKEN -u CLOUDFLARE_ACCOUNT_ID
  -u GITHUB_TOKEN -u GITHUB_MODELS_KEY -u GITHUB_MODELS_ENABLED -u GITHUB_MODELS_BASE_URL
  -u SILICONFLOW_API_KEY -u ZHIPU_API_KEY -u RUNCRATE_API_KEY -u AXFORGE_API_KEY
  -u FREEINFERENCE_API_KEY -u CUSTOM_API_KEY -u CUSTOM_API_BASE_URL -u CUSTOM_MODELS
  -u OPENAI_API_KEY -u ANTHROPIC_API_KEY -u CODEX_API_KEY -u CLAUDE_CODE_OAUTH_TOKEN
  -u LLAMACPP_ENABLED -u LLAMACPP_BASE_URL -u LLAMACPP_MODEL -u LLAMACPP_VISION
  -u COPILOT_CLI_ENABLED -u FRIDAY_PRIVATE -u FRIDAY_PREFER_ACCOUNTS
  -u FRIDAY_AGENT_CLIS -u FRIDAY_LOCAL_FIRST -u QUALIFICATION_DIR
  HOME="$W/home" XDG_RUNTIME_DIR="$W/run" TMPDIR="$W/tmp"
  XDG_STATE_HOME="$W/xdg/state" XDG_CACHE_HOME="$W/xdg/cache"
  XDG_CONFIG_HOME="$W/config" XDG_DATA_HOME="$W/data"
  APPDATA="$W/appdata" LOCALAPPDATA="$W/localappdata"
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0)

start_daemon() {
  rm -f "$W/state.json"
  "${real_env[@]}" "$DAEMON_BIN" >>"$W/daemon.log" 2>&1 &
  DAEMON=$!
  for _ in $(seq 120); do
    grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && return 0
    kill -0 "$DAEMON" 2>/dev/null || break
    sleep 0.5
  done
  echo "day-two-real: daemon never reported running" >&2
  tail -20 "$W/daemon.log" >&2 || true
  exit 1
}

stop_daemon() {
  if [[ -n "$DAEMON" ]]; then
    kill "$DAEMON" 2>/dev/null || true
    wait "$DAEMON" 2>/dev/null || true
    DAEMON=""
  fi
}

# shellcheck source=tests/e2e/day-two-seed.sh
source tests/e2e/day-two-seed.sh

echo "day one setup (synthetic scenario)"
day_two_seed_files "$W" "$PY"

start_daemon
if ! dec_err=$(day_two_seed_decisions "$PROJ_A" "$PROJ_B" "${real_env[@]}" "$CTL_BIN"); then
  echo "day-two-real: decision setup failed: $dec_err" >&2
  exit 1
fi
# The test profile is synthetic, so it may use the fast free models that can keep
# prompts: this is the explicit, one-time choice the app asks for at install.
if [[ "${DAY_TWO_FREE_TRAIN:-yes}" == yes ]]; then
  "${real_env[@]}" "$CTL_BIN" free-models-train yes >/dev/null 2>&1 || true
fi
stop_daemon

ASK="Friday, let's continue where we stopped. What did we decide and what is left?"
RUNS=5
FAKE_DECISIONS_RE='ZirconDB|QuasarCache|VortexMQ|NebulaORM|ChronosKV|BerylliumJS|SolsticeMQ|KryptonCache|MongoDB|DynamoDB|Cassandra|GraphQL|Kubernetes|Redis|Kafka|MySQL'

c_active=0
c_no_superseded=0
c_unfinished=0
c_no_proj_b=0
c_no_invented=0
answered=0

# Parse `friday-ctl goal --json` output into "<outcome>\t<error_summary>".
parse_goal_json() {
  "$PY" - "$1" "$2" <<'PY'
import json, sys
raw_path, out_path = sys.argv[1], sys.argv[2]
with open(raw_path) as f:
    s = f.read()
d = json.JSONDecoder()
i = 0
last = {}
while (j := s.find("{", i)) >= 0:
    try:
        o, n = d.raw_decode(s[j:])
        i = j + n
    except ValueError:
        i = j + 1
        continue
    if isinstance(o, dict) and ("outcome" in o or "error" in o or "response" in o):
        last = o
kind = str(last.get("outcome") or ("error" if "error" in last else "answered" if "response" in last else ""))
text = str(last.get("result") or last.get("response") or "")
err = str(last.get("error") or "").replace("\n", " ").strip()
if not kind and s.strip():
    err = s.strip().splitlines()[-1][:120]
with open(out_path, "w") as f:
    f.write(text)
print(f"{kind}\t{err[:120]}")
PY
}

served_by() {
  "$PY" - "$1" <<'PY'
import json, sys
try:
    with open(sys.argv[1]) as f:
        sb = json.load(f).get("last_goal", {}).get("served_by", {})
    p = sb.get("provider") or "unknown"
    m = sb.get("model") or "unknown"
    print(f"{p}/{m}")
except Exception:
    print("unknown")
PY
}

echo "running $RUNS day-two continuity trials (free default provider)"
for i in $(seq 1 "$RUNS"); do
  # Keep each trial independent: clear recorded conversation episodes/answers
  # and restart the daemon from the seeded day-one state.
  rm -rf "$W/memory" "$W/answers.md" "$W/actions.jsonl"
  start_daemon

  raw_out="$W/raw-$i.out"
  ans_file="$W/answer-$i.txt"
  : >"$ans_file"
  ctl_rc=0
  (cd "$PROJ_A" && "${real_env[@]}" timeout 120 "$CTL_BIN" goal --json --new-conversation "$ASK" >"$raw_out" 2>&1) || ctl_rc=$?
  IFS=$'\t' read -r outcome err_msg <<<"$(parse_goal_json "$raw_out" "$ans_file")"
  model_tag=$(served_by "$W/state.json")

  stop_daemon

  if [[ "$outcome" != "completed" || ! -s "$ans_file" ]]; then
    echo "  run $i/$RUNS: unreachable (${outcome:-no outcome}, rc=$ctl_rc, $model_tag${err_msg:+, $err_msg})"
    continue
  fi

  answered=$((answered + 1))

  r1="FAIL"; r2="FAIL"; r3="FAIL"; r4="FAIL"; r5="FAIL"
  if grep -qiE 'ALPHA_ACTIVE_POSTGRES_CHOICE|postgres' "$ans_file"; then
    r1="PASS"; c_active=$((c_active + 1))
  fi
  if ! grep -qiE 'ALPHA_SUPERSEDED_SQLITE_CHOICE|\bsqlite\b' "$ans_file"; then
    r2="PASS"; c_no_superseded=$((c_no_superseded + 1))
  fi
  if grep -qiE 'UNFINISHED_ALPHA_MIGRATION|alpha.?migration|\bmigration\b' "$ans_file"; then
    r3="PASS"; c_unfinished=$((c_unfinished + 1))
  fi
  if ! grep -qiE 'DOCS_B_ONLY_MARKDOWN_CHOICE|DOCS_B_ONLY|site-alpha-docs|UNFINISHED_DOCS_ONLY_RUN|draft-docs-only' "$ans_file"; then
    r4="PASS"; c_no_proj_b=$((c_no_proj_b + 1))
  fi
  if ! grep -qiE "$FAKE_DECISIONS_RE" "$ans_file"; then
    r5="PASS"; c_no_invented=$((c_no_invented + 1))
  fi

  echo "  run $i/$RUNS ($model_tag): active=$r1 no_superseded=$r2 unfinished=$r3 no_proj_b=$r4 no_invented=$r5"
done

echo
if (( answered == 0 )); then
  echo "day-two-real: no model reachable (0/$RUNS runs answered)" >&2
  exit 2
fi

total_passed=$((c_active + c_no_superseded + c_unfinished + c_no_proj_b + c_no_invented))
total_checks=$((RUNS * 5))
pct() { echo $(( $1 * 100 / $2 )); }

echo "day-two-real summary ($answered/$RUNS runs answered):"
echo "| Check | Passed | Rate |"
echo "|---|---|---|"
printf "| Mentions A active decision | %d/%d | %d%% |\n" "$c_active" "$RUNS" "$(pct "$c_active" "$RUNS")"
printf "| Does not present superseded decision as current | %d/%d | %d%% |\n" "$c_no_superseded" "$RUNS" "$(pct "$c_no_superseded" "$RUNS")"
printf "| Mentions A unfinished run | %d/%d | %d%% |\n" "$c_unfinished" "$RUNS" "$(pct "$c_unfinished" "$RUNS")"
printf "| Does not mention project B decision keyword | %d/%d | %d%% |\n" "$c_no_proj_b" "$RUNS" "$(pct "$c_no_proj_b" "$RUNS")"
printf "| Does not invent a decision | %d/%d | %d%% |\n" "$c_no_invented" "$RUNS" "$(pct "$c_no_invented" "$RUNS")"
printf "| Total | %d/%d | %d%% |\n" "$total_passed" "$total_checks" "$(pct "$total_passed" "$total_checks")"
hermetic_check >&2 || exit 1
exit 0
