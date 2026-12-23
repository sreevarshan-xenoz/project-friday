#!/usr/bin/env bash
# Zero-poll check: the daemon at rest must not wake on a timer. Lists every
# sleep or interval with a literal duration under 5 seconds in the Rust sources
# (code before the file's `#[cfg(test)]` only; test files such as tests.rs and *_tests.rs are skipped) and fails when one is not in
# tests/zero-poll-allow.txt. Allow-list lines: `path|exact trimmed source line|reason`.
# `tests/zero-poll.sh --list` prints the current findings in that format.
# Only Rust is scanned. The short waits in packaging/linux/friday (friday_hold_word: up to 0.5 s for a
# claim that lands a moment after its flag, only after a key release) are not a poll of anything.
set -euo pipefail
cd "$(dirname "$0")/.."
ALLOW=tests/zero-poll-allow.txt

findings() {
  find services core planner -name '*.rs' -not -path '*/tests/*' -not -name tests.rs -not -name '*_tests.rs' -not -path '*/target/*' 2>/dev/null | sort |
    while read -r f; do
      awk -v f="$f" '
        /#\[cfg\(test\)\]/ { exit }
        /thread::sleep|time::sleep|interval\(|interval_at\(|sleep\(/ {
          line = $0; sub(/^[ \t]+/, "", line); sub(/[ \t]+$/, "", line)
          if (line ~ /^\/\//) next
          short = 0
          if (match(line, /from_millis\([0-9_]+\)/)) {
            n = substr(line, RSTART + 12, RLENGTH - 13); gsub(/_/, "", n); if (n + 0 < 5000) short = 1
          } else if (match(line, /from_secs\([0-9_]+\)/)) {
            n = substr(line, RSTART + 10, RLENGTH - 11); gsub(/_/, "", n); if (n + 0 < 5) short = 1
          } else if (match(line, /from_micros\(|from_nanos\(|from_secs_f(32|64)\(/)) short = 1
          if (short) print f "|" line
        }' "$f"
    done
}

if [[ "${1:-}" == "--list" ]]; then findings | sed 's/$/|existing when the check was added/'; exit 0; fi

allowed=$(cut -d'|' -f1,2 "$ALLOW")
new=$(findings | grep -vxF -f <(printf '%s\n' "$allowed") || true)
total=$(findings | wc -l)
if [[ -n "$new" ]]; then
  echo "zero-poll: new short-interval sleep or timer (under 5 s) not in $ALLOW:" >&2
  echo "$new" | sed 's/^/  /' >&2
  echo "Wake on an event instead, or add the line to the allow-list with a reason." >&2
  exit 1
fi
echo "zero-poll ok: $total short timers, all allow-listed"
