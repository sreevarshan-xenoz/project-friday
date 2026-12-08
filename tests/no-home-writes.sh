#!/usr/bin/env bash
# A test run must never write to the person's own folders. Runs the Rust tests
# of the given crates (default: friday-mobile friday-intelligence) with a
# temporary HOME and no XDG_* variables, then fails if anything was created in
# it (~/.local/state/friday, ~/.config/friday, ~/.claude ...).
# Usage: tests/no-home-writes.sh [crate...]
set -euo pipefail
cd "$(dirname "$0")/.."
crates=("$@")
[[ ${#crates[@]} -gt 0 ]] || crates=(friday-mobile friday-intelligence)
H=$(mktemp -d)
trap 'rm -rf "$H"' EXIT
args=()
for c in "${crates[@]}"; do args+=(-p "$c"); done
# cargo and rustup keep their own homes, so the temporary HOME doesn't hide them.
env -u XDG_STATE_HOME -u XDG_CONFIG_HOME -u XDG_RUNTIME_DIR -u XDG_DATA_HOME -u XDG_CACHE_HOME \
  CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" HOME="$H" \
  cargo test "${args[@]}" --no-fail-fast
leaked=$(find "$H" -type f)
if [[ -n "$leaked" ]]; then
  echo "FAIL: the tests wrote to the home folder:" >&2
  sed "s|^$H|~|" <<<"$leaked" >&2
  exit 1
fi
echo "ok: the tests of ${crates[*]} left the home folder untouched"
