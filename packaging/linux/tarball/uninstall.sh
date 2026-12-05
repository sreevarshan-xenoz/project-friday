#!/usr/bin/env bash
# Uninstall FRIDAY files placed by install.sh inside the chosen prefix (default ~/.local).
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: uninstall.sh [--prefix DIR]

Removes only the files recorded by install.sh in DIR (default: ~/.local).
EOF
}

abs_dir() {
  local p="$1"
  if [ -d "$p" ]; then
    (cd "$p" && pwd -P)
  else
    local base parent
    base=$(basename -- "$p")
    parent=$(dirname -- "$p")
    if [ "$parent" = "$p" ]; then
      printf '%s\n' "$p"
    else
      printf '%s/%s\n' "$(abs_dir "$parent")" "$base"
    fi
  fi
}

prefix="${PREFIX:-$HOME/.local}"
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      prefix="${2:?--prefix requires a directory}"
      shift 2
      ;;
    --prefix=*)
      prefix="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "uninstall.sh: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

[ -n "$prefix" ] || { echo "uninstall.sh: prefix cannot be empty" >&2; exit 1; }
prefix="${prefix%/}"
[ -n "$prefix" ] && [ "$prefix" != "/" ] || { echo "uninstall.sh: refusing to uninstall from /" >&2; exit 1; }
prefix=$(abs_dir "$prefix")

manifest="$prefix/share/friday/.tarball-manifest"
if [ ! -f "$manifest" ]; then
  echo "nothing to uninstall: no manifest at $manifest"
  exit 0
fi

count=0
while IFS= read -r rel; do
  [ -n "$rel" ] || continue
  case "$rel" in
    /*|..|../*|*/../*|*/..)
      echo "uninstall.sh: skipping unsafe manifest path: $rel" >&2
      continue
      ;;
  esac
  dst="$prefix/$rel"
  if [ -e "$dst" ] || [ -L "$dst" ]; then
    rm -f -- "$dst"
    echo "removed: $dst"
    count=$((count + 1))
  fi
done <"$manifest"

rm -f -- "$manifest"
echo "removed: $manifest"

if [ -d "$prefix" ]; then
  find "$prefix" -mindepth 1 -depth -type d -empty -delete 2>/dev/null || true
fi

echo "Removed $count files from $prefix."
