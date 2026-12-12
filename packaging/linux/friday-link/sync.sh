#!/usr/bin/env bash
# The FRIDAY link (this folder) is the one definition of what FRIDAY expects of a
# Quickshell desktop. Each desktop needs its own copy inside its tree (Qt resolves
# a module's files beside the shell, and a link does not survive a copied folder):
#   bash packaging/linux/friday-link/sync.sh          write the copies
#   bash packaging/linux/friday-link/sync.sh --check  fail if a copy differs (static checks)
# Edit the files here, never in a copy.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
lin="$(dirname "$here")"
copies=("$lin/shell/link" "$lin/material/quickshell/modules/friday/link" "$lin/pop/quickshell/modules/friday/link")

if [[ "${1:-}" == "--check" ]]; then
  bad=0
  for c in "${copies[@]}"; do
    if ! diff -r -x sync.sh "$here" "$c" >/dev/null 2>&1; then
      echo "friday-link: ${c#"$lin"/} differs from friday-link/ (run: bash packaging/linux/friday-link/sync.sh)"
      bad=1
    fi
  done
  exit "$bad"
fi

for c in "${copies[@]}"; do
  rm -rf "$c"; mkdir -p "$c"
  cp "$here"/*.qml "$c"/
done
echo "friday-link: copied to ${copies[*]#"$lin"/}"
