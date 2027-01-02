#!/usr/bin/env bash
# Build friday-linux-x86_64-<version>.tar.gz for non-Arch Linux distros.
# Reuses binaries from a built Arch package (--from-pkg) or Cargo target dir (--bin-dir).
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: build-tarball.sh [--version VER] (--from-pkg PKG.tar.zst | --bin-dir DIR) [--out DIR]
EOF
}

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd "$script_dir/../../.." && pwd)

version=""
from_pkg=""
bin_dir=""
out_dir="$PWD"

while [ $# -gt 0 ]; do
  case "$1" in
    --version)
      version="${2:?--version requires a value}"
      shift 2
      ;;
    --version=*)
      version="${1#*=}"
      shift
      ;;
    --from-pkg)
      from_pkg="${2:?--from-pkg requires a path}"
      shift 2
      ;;
    --from-pkg=*)
      from_pkg="${1#*=}"
      shift
      ;;
    --bin-dir)
      bin_dir="${2:?--bin-dir requires a directory}"
      shift 2
      ;;
    --bin-dir=*)
      bin_dir="${1#*=}"
      shift
      ;;
    --out)
      out_dir="${2:?--out requires a directory}"
      shift 2
      ;;
    --out=*)
      out_dir="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "build-tarball.sh: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ -n "$from_pkg" ] && [ -n "$bin_dir" ]; then
  echo "build-tarball.sh: pass either --from-pkg or --bin-dir, not both" >&2
  exit 2
fi
if [ -z "$from_pkg" ] && [ -z "$bin_dir" ]; then
  bin_dir="$repo_root/target/release"
fi
if [ -z "$version" ]; then
  version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$repo_root/services/mobile/Cargo.toml" | head -n1)
fi
if [ -z "$version" ]; then
  echo "build-tarball.sh: could not determine version" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
stage="$work/friday"
mkdir -p "$stage"

if [ -n "$from_pkg" ]; then
  [ -f "$from_pkg" ] || { echo "build-tarball.sh: package not found: $from_pkg" >&2; exit 1; }
  pkg_root="$work/pkg"
  mkdir -p "$pkg_root"
  if command -v zstd >/dev/null 2>&1; then
    zstd -dc "$from_pkg" | tar -xf - -C "$pkg_root"
  elif command -v bsdtar >/dev/null 2>&1; then
    bsdtar -xf "$from_pkg" -C "$pkg_root"
  else
    echo "build-tarball.sh: zstd or bsdtar is required to extract $from_pkg" >&2
    exit 1
  fi
  install -Dm755 "$pkg_root/usr/bin/friday-linux-daemon" "$stage/bin/friday-linux-daemon"
  install -Dm755 "$pkg_root/usr/bin/friday-ctl" "$stage/bin/friday-ctl"
  install -Dm755 "$pkg_root/usr/lib/friday/friday-skill-forge" "$stage/lib/friday/friday-skill-forge"
  for opt_bin in friday-os-helper agent-desktop agent-desktop-linux-clipboard-owner; do
    if [ -f "$pkg_root/usr/lib/friday/$opt_bin" ]; then
      install -Dm755 "$pkg_root/usr/lib/friday/$opt_bin" "$stage/lib/friday/$opt_bin"
    fi
  done
  if [ -f "$pkg_root/usr/share/licenses/friday-git/agent-desktop-LICENSE" ]; then
    install -Dm644 "$pkg_root/usr/share/licenses/friday-git/agent-desktop-LICENSE" \
      "$stage/share/licenses/friday/agent-desktop-LICENSE"
  fi
else
  for req in friday-linux-daemon friday-ctl friday; do
    [ -x "$bin_dir/$req" ] || { echo "build-tarball.sh: missing binary $bin_dir/$req" >&2; exit 1; }
  done
  install -Dm755 "$bin_dir/friday-linux-daemon" "$stage/bin/friday-linux-daemon"
  install -Dm755 "$bin_dir/friday-ctl" "$stage/bin/friday-ctl"
  install -Dm755 "$bin_dir/friday" "$stage/lib/friday/friday-skill-forge"
  if [ -x "$bin_dir/friday-os-helper" ]; then
    install -Dm755 "$bin_dir/friday-os-helper" "$stage/lib/friday/friday-os-helper"
  fi
fi

lin="$repo_root/packaging/linux"
install -Dm755 "$lin/friday" "$stage/bin/friday"
install -Dm755 "$repo_root/packaging/browser/friday-browser-host" "$stage/lib/friday/friday-browser-host"

install -Dm644 "$repo_root/docs/USING.md" "$stage/share/doc/friday/USING.md"
install -Dm644 \
  "$repo_root/packaging/browser/extension/manifest.json" \
  "$repo_root/packaging/browser/extension/background.js" \
  -t "$stage/share/friday/browser-extension"
install -Dm644 "$repo_root/packaging/browser/extension/icons/"*.png \
  -t "$stage/share/friday/browser-extension/icons"

install -Dm644 \
  "$lin/friday-linux-daemon.service" "$lin/friday-local-ai.service" \
  "$lin/friday-llama.service" "$lin/friday-recall.service" "$lin/friday-clips.service" "$lin/friday-wake.service" \
  "$lin/friday-session-save.service" "$lin/friday-session-save.timer" \
  -t "$stage/lib/systemd/user"
install -Dm644 "$lin/_friday" -t "$stage/share/zsh/site-functions"

install -Dm644 "$lin/friday.desktop" "$lin/friday-settings.desktop" -t "$stage/share/applications"
install -Dm644 "$lin/brand/friday.svg" "$stage/share/icons/hicolor/scalable/apps/friday.svg"
install -Dm644 "$lin/fonts/"*.ttf -t "$stage/share/fonts/friday"
install -Dm644 "$lin/fonts/"OFL-*.txt -t "$stage/share/licenses/friday"
install -Dm644 "$lin"/hyprland/*.lua -t "$stage/share/friday/hyprland"
install -Dm644 "$lin/fuzzel.ini" -t "$stage/share/friday"
install -Dm644 "$lin/hypr/hypridle.conf" "$lin/hypr/hyprlock.conf" -t "$stage/share/friday/hypr"
install -Dm755 "$lin/hypr/lock-info" -t "$stage/share/friday/hypr"
install -Dm644 "$lin/niri/friday.kdl" -t "$stage/share/friday/niri"
install -Dm644 "$lin/suzuha/suzuha.pin" "$lin/suzuha/niri.kdl" -t "$stage/share/friday/suzuha"
install -Dm644 "$lin/sounds/neon/"*.oga -t "$stage/share/friday/sounds/neon"
install -Dm644 "$lin/bundles/"* -t "$stage/share/friday/bundles"
install -Dm644 "$repo_root/packaging/tools/tools.json" -t "$stage/share/friday"
install -Dm644 \
  "$lin/helper/friday-os-helper.service" \
  "$lin/helper/org.friday.Helper1.service" \
  "$lin/helper/org.friday.Helper1.conf" \
  "$lin/helper/org.friday.helper.policy" \
  -t "$stage/share/friday/helper"

while IFS= read -r -d '' f; do
  install -Dm644 "$f" "$stage/share/friday/shell/${f#"$lin/shell/"}"
done < <(find "$lin/shell" -type f \( -name '*.qml' -o -name '*.png' \) -print0)

install -Dm644 "$lin/whats-new" -t "$stage/share/friday"
printf '%s\n' "$version" >"$stage/share/friday/version"
chmod 644 "$stage/share/friday/version"
install -Dm644 "$repo_root/LICENSE" "$repo_root/NOTICE" -t "$stage/share/licenses/friday"

install -Dm755 "$script_dir/install.sh" "$stage/install.sh"
install -Dm755 "$script_dir/uninstall.sh" "$stage/uninstall.sh"

mkdir -p "$out_dir"
tarball="$out_dir/friday-linux-x86_64-${version}.tar.gz"
tar -czf "$tarball" -C "$work" friday
echo "built: $tarball"
