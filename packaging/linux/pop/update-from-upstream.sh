#!/usr/bin/env bash
# Show what changed upstream: copy SekaiPop at a commit into a temp folder the same
# way it was vendored, and diff it against this folder. It changes nothing here
# and is never run in CI (it needs the network).
#
#   bash packaging/linux/pop/update-from-upstream.sh <commit>
#
# The diff includes FRIDAY's own changes (listed in FRIDAY-CHANGES.txt) and the
# files left out on purpose (VENDORED.txt), so read it against those lists. To take
# an update: copy the new files over by hand, redo the listed changes, and bump the
# commit in VENDORED.txt, in its own commit. Needs git and rsync.
set -euo pipefail

url=https://github.com/Blapples/SekaiPop
here=$(cd "$(dirname "$0")" && pwd)
commit=${1:-}
[[ "$commit" =~ ^[0-9a-f]{7,40}$ ]] || { echo "usage: $0 <commit>" >&2; exit 2; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/friday-pop-update.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Only the files are fetched; nothing in them is run.
git init -q "$tmp/src"
git -C "$tmp/src" remote add origin "$url"
git -C "$tmp/src" fetch -q --depth 1 origin "$commit"
git -C "$tmp/src" checkout -q FETCH_HEAD

mkdir -p "$tmp/new/quickshell" "$tmp/new/hypr"
# What was left out: the tests and the wallpaper that is fan art (assets/images/default-wallpaper.png).
rsync -a --exclude='/tests/' --exclude='/assets/images/default-wallpaper.png' "$tmp/src/sekaipop/" "$tmp/new/quickshell/"
cp "$tmp/src/hypr/hyprland/rules.lua" "$tmp/new/hypr/rules.lua"
cp "$tmp/src/LICENSE" "$tmp/new/LICENSE"

echo "== upstream $commit; diff, this folder (-) against upstream (+)."
echo "== hypr/look.lua is cut from upstream hypr/hyprland/general.lua by hand: compare that file yourself."
diff -ru --no-dereference -x look.lua -x VENDORED.txt -x FRIDAY-CHANGES.txt \
  -x update-from-upstream.sh -x wallpaper-packs "$here" "$tmp/new" || true
