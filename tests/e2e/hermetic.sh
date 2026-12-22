#!/usr/bin/env bash
# Sourced by every e2e script that starts a daemon (static.sh checks that). Nothing may
# leave the machine from a test, and no real agent config may be read: the daemon's AI
# route through a coding-agent CLI is off, and every such CLI on PATH is a shim that
# records the call and fails. Only the agent CLIs are shadowed: the rest of PATH stays.
#   hermetic_setup "$W"    after the work dir exists, before any daemon starts
#   hermetic_check         before the script's verdict: fails if a shim was called
# The daemon's own HOME and XDG_*_HOME are the script's job (the inherited XDG_* are dropped
# here, so a missing one falls back to the temp HOME).
hermetic_setup() {
  HERMETIC_W=$1
  mkdir -p "$HERMETIC_W/nobin"
  local agent
  for agent in opencode agy codex kiro-cli kilo cline claude gemini; do
    printf '#!/bin/sh\necho "%s $*" >>"%s/agent-calls"\nexit 1\n' "$agent" "$HERMETIC_W" >"$HERMETIC_W/nobin/$agent"
    chmod +x "$HERMETIC_W/nobin/$agent"
  done
  # A real app launcher is shadowed too, and the daemon sees an EMPTY application menu (not this
  # machine's): an "open X" ask can never start a program of the person running the test.
  printf '#!/bin/sh\necho "gtk-launch $*" >>"%s/launcher-calls"\nexit 1\n' "$HERMETIC_W" >"$HERMETIC_W/nobin/gtk-launch"
  chmod +x "$HERMETIC_W/nobin/gtk-launch"
  mkdir -p "$HERMETIC_W/empty-menu"
  export XDG_DATA_DIRS="$HERMETIC_W/empty-menu" FRIDAY_TEST_APP_DIRS="$HERMETIC_W/empty-menu"
  export PATH="$HERMETIC_W/nobin:$PATH" FRIDAY_OPENCODE_CLI=off
  # What would pick another agent-CLI route (providers.rs: FRIDAY_AGENT_CLIS, COPILOT_CLI_ENABLED, FRIDAY_PREFER_ACCOUNTS).
  unset FRIDAY_AGENT_CLIS COPILOT_CLI_ENABLED FRIDAY_PREFER_ACCOUNTS
  unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME
  # ...and no provider key from the caller's environment (a script that needs one sets it inline for its own daemon).
  # shellcheck disable=SC2046
  unset $(compgen -e | grep -E '_API_KEY$') 2>/dev/null || true
}
# Stop background processes by the PID bash holds for them, and never wait without a deadline:
# a bare `wait` (or `wait $pid`) blocks for good if the process ignored the kill, which on a
# Windows runner (Git Bash PIDs are not Windows PIDs) hung a CI step for an hour. Gives each
# process 5 s to go, then kills it hard (and, on Windows, its whole tree by Windows PID).
#   stop_procs $DAEMON $FAKE
stop_procs() {
  local p w
  for p in "$@"; do
    [[ -n "$p" ]] || continue
    kill "$p" 2>/dev/null || true
    for _ in $(seq 50); do kill -0 "$p" 2>/dev/null || break; sleep 0.1; done
    if kill -0 "$p" 2>/dev/null; then
      # the Windows PID first: the file goes away with the process
      w=$(cat "/proc/$p/winpid" 2>/dev/null || true)
      kill -9 "$p" 2>/dev/null || true
      if [[ -n "$w" ]] && command -v taskkill >/dev/null 2>&1; then
        taskkill //F //T //PID "$w" >/dev/null 2>&1 || true
      fi
    fi
  done
  return 0
}
# What a hung or failed run leaves to look at: sizes and the last lines of each log in the work
# folder (fake-model and daemon logs hold no personal data in a test).
#   hermetic_diag "$W" "why"
hermetic_diag() {
  local f
  echo "---- diagnostics: $2" >&2
  for f in "$1"/*.log; do
    [[ -f "$f" ]] || continue
    echo "-- $(basename "$f") ($(wc -l <"$f" 2>/dev/null || echo ?) lines)" >&2
    tail -15 "$f" >&2 || true
  done
  return 0
}
hermetic_check() {
  if [[ -s "$HERMETIC_W/launcher-calls" ]]; then
    echo "  FAIL the application launcher was called: $(head -3 "$HERMETIC_W/launcher-calls")"; return 1
  fi
  if [[ ! -s "$HERMETIC_W/agent-calls" ]]; then echo "  ok   no coding-agent CLI (opencode, agy, codex...) was started"
  else echo "  FAIL a coding-agent CLI was started: $(head -3 "$HERMETIC_W/agent-calls")"; return 1; fi
}
