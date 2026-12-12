#!/usr/bin/env bash
# Show what changed upstream: copy ii-p3drovfx's desktop at a commit into a
# temp folder the same way it was vendored, and diff it against this folder.
# It changes nothing here and is never run in CI (it needs the network).
#
#   bash packaging/linux/material/update-from-upstream.sh <commit>
#
# The diff includes FRIDAY's own changes (listed in FRIDAY-CHANGES.txt), so
# read it against that list. To take an update: copy the new files over by
# hand, redo the listed changes, and bump the commit in VENDORED.txt, in its
# own commit. Needs git and rsync.
set -euo pipefail

url=https://github.com/P3DROVFX/ii-p3drovfx
here=$(cd "$(dirname "$0")" && pwd)
commit=${1:-}
[[ "$commit" =~ ^[0-9a-f]{7,40}$ ]] || { echo "usage: $0 <commit>" >&2; exit 2; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/friday-material-update.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Only the files are fetched; nothing in them is run.
git init -q "$tmp/src"
git -C "$tmp/src" remote add origin "$url"
git -C "$tmp/src" fetch -q --depth 1 origin "$commit"
git -C "$tmp/src" checkout -q FETCH_HEAD
up="$tmp/src/dots/.config"

mkdir -p "$tmp/new/quickshell" "$tmp/new/matugen" "$tmp/new/hypr"
# What was left out: tests and docs, the git files and the env example.
rsync -a --exclude='/docs/' --exclude='tests/' --exclude='testdata/' --exclude='/.github/' \
  --exclude='.gitignore' --exclude='/.env.example' "$up/quickshell/ii/" "$tmp/new/quickshell/"
rsync -a "$up/matugen/" "$tmp/new/matugen/"
cp "$up/hypr/hyprland/rules.lua" "$up/hypr/hyprland/colors.lua" "$tmp/new/hypr/"
cp "$tmp/src/LICENSE" "$tmp/new/LICENSE"

echo "== upstream $commit; the submodule pin there (compare with VENDORED.txt):"
git -C "$tmp/src" ls-tree FETCH_HEAD dots/.config/quickshell/ii/modules/common/widgets/shapes || true
echo
echo "== diff, this folder (-) against upstream (+). hypr/look.lua is cut from"
echo "== upstream hypr/hyprland/general.lua by hand: compare that file yourself."
# The shapes library comes from FRIDAY's other copy, not from this upstream.
diff -ru --no-dereference -x shapes -x look.lua -x VENDORED.txt -x FRIDAY-CHANGES.txt \
  -x update-from-upstream.sh -x licenses "$here" "$tmp/new" || true
