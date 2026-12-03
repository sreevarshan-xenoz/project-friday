#!/usr/bin/env bash
# aur-bump.sh <version>: point the AUR `friday` package at a new release.
#
#   bash packaging/arch/aur-bump.sh 0.21.0
#
# Run it after a release is tagged (vX.Y.Z). `friday-git` finds its own newest
# version and needs nothing; `friday` builds the tag named in its PKGBUILD, so
# without this step Arch users stay on the old release.
#
# It clones the AUR repo, sets pkgver to the version and pkgrel to 1, rewrites
# .SRCINFO (makepkg --printsrcinfo), commits and pushes to the AUR's master.
# It uses the SSH key your machine already has for your AUR account; no secret
# is stored anywhere. Needs: git, makepkg (Arch), and that the tag exists.
set -euo pipefail

ver=${1:?usage: aur-bump.sh <version, e.g. 0.21.0>}
[[ $ver =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "aur-bump: '$ver' is not X.Y.Z" >&2; exit 2; }
repo=https://github.com/sreevarshan-xenoz/project-friday.git
git ls-remote --exit-code --tags "$repo" "refs/tags/v$ver" >/dev/null \
  || { echo "aur-bump: the tag v$ver is not on GitHub yet" >&2; exit 1; }

# The AUR history is public: commit only as a GitHub no-reply address.
name=$(git config user.name || true)
email=$(git config user.email || true)
case $email in
  *@users.noreply.github.com) ;;
  *) echo "aur-bump: set git user.email to your GitHub no-reply address first (the AUR history is public)" >&2; exit 2 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone -q ssh://aur@aur.archlinux.org/friday.git "$work/friday"
cd "$work/friday"
git checkout -q -B master
git config user.name "$name"
git config user.email "$email"

old=$(sed -n 's/^pkgver=//p' PKGBUILD)
[ "$old" != "$ver" ] || { echo "aur-bump: the AUR package is already at $ver"; exit 0; }
sed -i "s/^pkgver=.*/pkgver=$ver/; s/^pkgrel=.*/pkgrel=1/" PKGBUILD
makepkg --printsrcinfo > .SRCINFO

git add PKGBUILD .SRCINFO
git diff --cached --stat
git commit -q -m "Update to $ver"
git push origin master
echo "aur-bump: friday $old -> $ver is on the AUR"
