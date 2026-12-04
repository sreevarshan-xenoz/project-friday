#!/usr/bin/env bash
# Install FRIDAY from the unpacked tarball into a user prefix (default ~/.local).
# Never uses sudo or touches system folders outside the chosen prefix.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: install.sh [--prefix DIR]

Copies FRIDAY into DIR (default: ~/.local). Never runs sudo and refuses to
overwrite existing files that were not installed by FRIDAY.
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
      echo "install.sh: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

[ -n "$prefix" ] || { echo "install.sh: prefix cannot be empty" >&2; exit 1; }
prefix="${prefix%/}"
[ -n "$prefix" ] && [ "$prefix" != "/" ] || { echo "install.sh: refusing to install into /" >&2; exit 1; }
prefix=$(abs_dir "$prefix")

# Verify write access without sudo by checking the nearest existing ancestor.
check_dir="$prefix"
while [ ! -e "$check_dir" ]; do
  parent=$(dirname -- "$check_dir")
  [ "$parent" != "$check_dir" ] || break
  check_dir="$parent"
done
if [ ! -d "$check_dir" ] || [ ! -w "$check_dir" ] || [ ! -x "$check_dir" ]; then
  echo "install.sh: prefix is not writable without root/sudo: $prefix" >&2
  exit 1
fi

src=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

# Check runtime dependencies from packaging/arch/PKGBUILD without installing anything.
echo "needs: bash, curl, jq, fuzzel, notify-send (libnotify), wl-copy, wl-paste (wl-clipboard), openssl"
echo "needs (libraries/icons): glibc, gcc-libs, openssl, hicolor-icon-theme"
missing=()
for cmd in bash curl jq fuzzel notify-send wl-copy wl-paste openssl; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    missing+=("$cmd")
  fi
done
if [ "${#missing[@]}" -gt 0 ]; then
  echo "missing tools (not found on PATH): ${missing[*]}"
  echo "install them with your distro's package manager (install.sh does not install system packages)."
fi

manifest="$prefix/share/friday/.tarball-manifest"
declare -A owned=()
if [ -L "$manifest" ]; then
  echo "install.sh: refusing to use symlinked manifest: $manifest" >&2
  exit 1
fi
if [ -f "$manifest" ]; then
  while IFS= read -r line; do
    [ -n "$line" ] && owned["$line"]=1
  done <"$manifest"
fi

declare -a payload=()
for top in bin lib share; do
  [ -d "$src/$top" ] || continue
  while IFS= read -r -d '' f; do
    payload+=("${f#"$src/"}")
  done < <(find "$src/$top" -type f -print0 | sort -z)
done

# Also check systemd user unit targets under share/systemd/user so `systemd --user`
# discovers them when prefix is ~/.local.
declare -a unit_mirrors=()
if [ -d "$src/lib/systemd/user" ]; then
  while IFS= read -r -d '' f; do
    unit_mirrors+=("share/systemd/user/$(basename -- "$f")")
  done < <(find "$src/lib/systemd/user" -type f -print0 | sort -z)
fi

declare -a conflicts=()
for rel in "${payload[@]}" "${unit_mirrors[@]}"; do
  dst="$prefix/$rel"
  if [ -e "$dst" ] || [ -L "$dst" ]; then
    if [ -z "${owned[$rel]:-}" ]; then
      conflicts+=("$dst")
    fi
  fi
done

if [ "${#conflicts[@]}" -gt 0 ]; then
  for c in "${conflicts[@]}"; do
    echo "install.sh: refusing to overwrite file not installed by FRIDAY: $c" >&2
  done
  exit 1
fi

tmp_manifest=$(mktemp)
trap 'rm -f "$tmp_manifest"' EXIT

wl_paste_bin=$(command -v wl-paste 2>/dev/null || printf '/usr/bin/wl-paste')
count=0

install_text_rewritten() {
  local src_file="$1" dst_file="$2" mode="$3" content
  content=$(cat "$src_file")
  content="${content//\/usr\/bin\/friday-linux-daemon/$prefix/bin/friday-linux-daemon}"
  content="${content//\/usr\/bin\/friday-ctl/$prefix/bin/friday-ctl}"
  content="${content//\/usr\/bin\/friday/$prefix/bin/friday}"
  content="${content//\/usr\/bin\/wl-paste/$wl_paste_bin}"
  content="${content//Exec=friday /Exec=$prefix/bin/friday }"
  mkdir -p "$(dirname -- "$dst_file")"
  printf '%s\n' "$content" >"$dst_file"
  chmod "$mode" "$dst_file"
}

for rel in "${payload[@]}"; do
  src_file="$src/$rel"
  dst="$prefix/$rel"
  case "$rel" in
    lib/systemd/user/*.service)
      install_text_rewritten "$src_file" "$dst" 644
      printf '%s\n' "$rel" >>"$tmp_manifest"
      echo "installed: $dst"
      count=$((count + 1))

      mirror_rel="share/systemd/user/$(basename -- "$rel")"
      mirror_dst="$prefix/$mirror_rel"
      install_text_rewritten "$src_file" "$mirror_dst" 644
      printf '%s\n' "$mirror_rel" >>"$tmp_manifest"
      echo "installed: $mirror_dst"
      count=$((count + 1))
      ;;
    lib/systemd/user/*.timer)
      install -Dm644 "$src_file" "$dst"
      printf '%s\n' "$rel" >>"$tmp_manifest"
      echo "installed: $dst"
      count=$((count + 1))

      mirror_rel="share/systemd/user/$(basename -- "$rel")"
      mirror_dst="$prefix/$mirror_rel"
      install -Dm644 "$src_file" "$mirror_dst"
      printf '%s\n' "$mirror_rel" >>"$tmp_manifest"
      echo "installed: $mirror_dst"
      count=$((count + 1))
      ;;
    share/applications/*.desktop)
      install_text_rewritten "$src_file" "$dst" 644
      printf '%s\n' "$rel" >>"$tmp_manifest"
      echo "installed: $dst"
      count=$((count + 1))
      ;;
    *)
      if [ -x "$src_file" ]; then
        install -Dm755 "$src_file" "$dst"
      else
        install -Dm644 "$src_file" "$dst"
      fi
      printf '%s\n' "$rel" >>"$tmp_manifest"
      echo "installed: $dst"
      count=$((count + 1))
      ;;
  esac
done

mkdir -p "$(dirname -- "$manifest")"
mv -f "$tmp_manifest" "$manifest"
chmod 644 "$manifest"

echo
echo "Installed $count files into $prefix."
case ":${PATH:-}:" in
  *":$prefix/bin:"*) ;;
  *) echo "Add $prefix/bin to your PATH if it is not already there." ;;
esac
echo "Next:"
echo "  $prefix/bin/friday --version"
echo "  systemctl --user daemon-reload && systemctl --user enable --now friday-linux-daemon"
echo "  $prefix/bin/friday doctor"
echo "Hyprland binds: dofile(\"$prefix/share/friday/hyprland/friday.lua\")"
echo "niri binds:     include \"$prefix/share/friday/niri/friday.kdl\""
