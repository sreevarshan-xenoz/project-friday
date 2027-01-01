#!/usr/bin/env bash
# aur-bump.sh <version>: point the AUR `friday` package at a new release.
#
#   bash packaging/arch/aur-bump.sh 0.21.0
#
# Run it after a release is tagged (vX.Y.Z). `friday-git` finds its own newest
# version and needs nothing; `friday` builds the tag named in its PKGBUILD, so
# without this step Arch users stay on the old release.
#
# It clones the AUR repo, makes its PKGBUILD from the tag's own
# packaging/arch/PKGBUILD (so the AUR package has every file friday-git has),
# rewrites .SRCINFO (makepkg --printsrcinfo), commits and pushes to the AUR's
# master. A package already at the version is pushed again, with the next
# pkgrel, only when its files differ.
#   bash packaging/arch/aur-bump.sh --print 0.21.0   show that PKGBUILD, push nothing
# It uses the SSH key your machine already has for your AUR account; no secret
# is stored anywhere. Needs: git, makepkg (Arch), and that the tag exists.
set -euo pipefail

# friday_aur_pkgbuild <version> <pkgrel>: friday-git's PKGBUILD on stdin, as the
# `friday` package of a tag. Fails when a line it changes is not there.
friday_aur_pkgbuild() {
  local out
  out=$(sed -e '/^# Build from a checkout of this repository:$/,/^# packaged)\. Set FRIDAY_REPO/d' \
    -e '/^pkgver() {$/,/^}$/d' -e '/^check() {$/,/^}$/d' \
    -e 's/^pkgname=friday-git$/pkgname=friday/' -e "s/^pkgver=.*/pkgver=$1/" -e "s/^pkgrel=.*/pkgrel=$2/" \
    -e "s/^provides=.*//" -e "s/^conflicts=.*/conflicts=('friday-git')/" \
    -e 's|^source=("$_name::git+.*"$|source=("$_name::git+https://github.com/sreevarshan-xenoz/project-friday.git#tag=v$pkgver"|')
  local want
  for want in 'pkgname=friday' "pkgver=$1" "pkgrel=$2" "conflicts=('friday-git')" \
      'source=("$_name::git+https://github.com/sreevarshan-xenoz/project-friday.git#tag=v$pkgver"'; do
    grep -qxF -- "$want" <<<"$out" || { echo "aur-bump: no line '$want' in the PKGBUILD it made" >&2; return 1; }
  done
  if grep -qE 'FRIDAY_REPO|^(pkgver|check)\(\)' <<<"$out"; then echo "aur-bump: a friday-git line is left in the PKGBUILD" >&2; return 1; fi
  printf '%s\n' "$out"
}

if [ "${1:-}" = --print ]; then
  friday_aur_pkgbuild "${2:?usage: aur-bump.sh --print <version>}" 1 <"$(dirname "${BASH_SOURCE[0]}")/PKGBUILD"
  exit
fi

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
rel=1
[ "$old" != "$ver" ] || rel=$(sed -n 's/^pkgrel=//p' PKGBUILD)
raw="https://raw.githubusercontent.com/sreevarshan-xenoz/project-friday/v$ver/packaging/arch"
curl -fsSL "$raw/PKGBUILD" -o "$work/PKGBUILD"
curl -fsSL "$raw/friday.install" -o friday.install
friday_aur_pkgbuild "$ver" "$rel" <"$work/PKGBUILD" >PKGBUILD
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD .SRCINFO friday.install
changed=$(git diff --cached --name-only)
[ -n "$changed" ] || { echo "aur-bump: the AUR package is already at $ver"; exit 0; }
if [ "$old" = "$ver" ]; then
  rel=$((rel + 1))
  friday_aur_pkgbuild "$ver" "$rel" <"$work/PKGBUILD" >PKGBUILD
  makepkg --printsrcinfo > .SRCINFO
  git add PKGBUILD .SRCINFO
fi
git diff --cached --stat
git commit -q -m "Update to $ver-$rel"
git push origin master
echo "aur-bump: friday $old -> $ver-$rel is on the AUR"
