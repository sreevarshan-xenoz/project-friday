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
  export PATH="$HERMETIC_W/nobin:$PATH" FRIDAY_OPENCODE_CLI=off
  # What would pick another agent-CLI route (providers.rs: FRIDAY_AGENT_CLIS, COPILOT_CLI_ENABLED, FRIDAY_PREFER_ACCOUNTS).
  unset FRIDAY_AGENT_CLIS COPILOT_CLI_ENABLED FRIDAY_PREFER_ACCOUNTS
  unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME
  # ...and no provider key from the caller's environment (a script that needs one sets it inline for its own daemon).
  # shellcheck disable=SC2046
  unset $(compgen -e | grep -E '_API_KEY$') 2>/dev/null || true
}
hermetic_check() {
  if [[ ! -s "$HERMETIC_W/agent-calls" ]]; then echo "  ok   no coding-agent CLI (opencode, agy, codex...) was started"
  else echo "  FAIL a coding-agent CLI was started: $(head -3 "$HERMETIC_W/agent-calls")"; return 1; fi
}
