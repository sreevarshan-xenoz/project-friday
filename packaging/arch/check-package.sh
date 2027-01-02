#!/usr/bin/env bash
# Smoke-test a built friday-git package: contents, namcap, install, and the
# installed daemon starting and answering friday-ctl. Run as root on Arch
# (it installs the package):  bash packaging/arch/check-package.sh friday-git-*.pkg.tar.zst
set -euo pipefail
pkg=${1:?usage: check-package.sh <package file>}
fails=0
ok()  { printf '  ✓ %s\n' "$1"; }
bad() { printf '  ✗ %s\n' "$1"; fails=$((fails + 1)); }

echo "contents"
files=$(bsdtar -tf "$pkg")
for f in usr/bin/friday usr/bin/friday-linux-daemon usr/bin/friday-ctl \
  usr/lib/friday/friday-skill-forge usr/lib/systemd/user/friday-linux-daemon.service \
  usr/lib/systemd/user/friday-local-ai.service usr/lib/systemd/user/friday-llama.service \
  usr/lib/systemd/user/friday-recall.service \
  usr/lib/systemd/user/friday-wake.service \
  usr/lib/systemd/user/friday-session-save.service \
  usr/lib/systemd/user/friday-session-save.timer \
  usr/share/zsh/site-functions/_friday usr/share/applications/friday.desktop \
  usr/share/applications/friday-settings.desktop usr/share/icons/hicolor/scalable/apps/friday.svg usr/share/fonts/friday/Michroma-Regular.ttf usr/share/friday/shell/settings/SettingsWindow.qml \
  usr/share/friday/fuzzel.ini usr/share/friday/hyprland/bootstrap.lua usr/share/friday/hyprland/defaults.lua usr/share/friday/hyprland/friday.lua usr/share/friday/niri/friday.kdl \
  usr/share/licenses/friday-git/LICENSE usr/share/licenses/friday-git/NOTICE usr/share/licenses/friday-git/agent-desktop-LICENSE \
  usr/lib/friday/agent-desktop usr/lib/friday/agent-desktop-linux-clipboard-owner \
  usr/share/friday/shell/shell.qml usr/share/friday/shell/link/Friday.qml usr/share/friday/material/quickshell/modules/friday/link/Friday.qml \
  usr/share/friday/helper/friday-os-helper.service \
  usr/share/friday/helper/org.friday.Helper1.service \
  usr/share/friday/helper/org.friday.Helper1.conf \
  usr/share/friday/helper/org.friday.helper.policy usr/share/doc/friday/USING.md; do
  grep -qx "$f" <<<"$files" && ok "$f" || bad "missing $f"
done
if bsdtar -tvf "$pkg" | grep -E '^-[rwx-]*x[rwx-]* .*usr/lib/friday/friday-os-helper$' >/dev/null; then
  ok "usr/lib/friday/friday-os-helper (executable)"
else
  bad "usr/lib/friday/friday-os-helper missing or not executable"
fi
if grep -E '^(etc/dbus-1|usr/share/dbus-1|usr/share/polkit-1|etc/systemd|usr/lib/systemd/system)/.*(helper|Helper)' <<<"$files"; then
  bad "package contains active helper files (must stay inert)"
else
  ok "helper is inert (no files in active system directories)"
fi
# Every FRIDAY Shell file in the tree is in the package.
src=$(cd "$(dirname "$0")/../linux/shell" && find . -name '*.qml' | wc -l)
pkgd=$(grep -c '^usr/share/friday/shell/.*\.qml$' <<<"$files")
[[ "$src" -eq "$pkgd" ]] && ok "FRIDAY Shell: $pkgd QML files" || bad "FRIDAY Shell: $pkgd of $src QML files packaged"
# The desktop pets' sprite sheets too.
src=$(cd "$(dirname "$0")/../linux/shell" && find . -name '*.png' | wc -l)
pkgd=$(grep -c '^usr/share/friday/shell/.*\.png$' <<<"$files")
[[ "$src" -eq "$pkgd" ]] && ok "FRIDAY Shell: $pkgd pet sheets" || bad "FRIDAY Shell: $pkgd of $src pet sheets packaged"
# Every Hyprland Lua file in the tree is in the package.
src=$(cd "$(dirname "$0")/../linux/hyprland" && find . -maxdepth 1 -name '*.lua' | wc -l)
pkgd=$(grep -c '^usr/share/friday/hyprland/.*\.lua$' <<<"$files")
[[ "$src" -eq "$pkgd" ]] && ok "Hyprland Lua: $pkgd files" || bad "Hyprland Lua: $pkgd of $src files packaged"

# FRIDAY Material: every QML file of the vendored tree is in the package, with its
# colour config, window rules and licence.
src=$(cd "$(dirname "$0")/../linux/material/quickshell" && find . -name '*.qml' | wc -l)
pkgd=$(grep -c '^usr/share/friday/material/quickshell/.*\.qml$' <<<"$files")
[[ "$src" -eq "$pkgd" ]] && ok "FRIDAY Material: $pkgd QML files" || bad "FRIDAY Material: $pkgd of $src QML files packaged"
for f in usr/share/friday/material/quickshell/shell.qml usr/share/friday/material/hypr/rules.lua \
  usr/share/friday/material/matugen/friday.toml usr/share/licenses/friday-git/material-GPL-3.0; do
  grep -qx "$f" <<<"$files" && ok "$f" || bad "missing $f"
done

# The suzuha look ships FRIDAY's pin and niri config, never any of suzuha itself.
for f in usr/share/friday/suzuha/suzuha.pin usr/share/friday/suzuha/niri.kdl; do
  grep -qx "$f" <<<"$files" && ok "$f" || bad "missing $f"
done
if [[ "$(grep -cE '^usr/share/friday/suzuha/[^/]+$' <<<"$files")" -eq 2 && "$(grep -c '^usr/share/friday/suzuha/.' <<<"$files")" -eq 2 ]]; then ok "the package holds only the suzuha pin and config"; else bad "the package holds something else under usr/share/friday/suzuha"; fi

# FRIDAY Pop: every QML file of the vendored tree is in the package, with its window rules,
# licence and the wallpaper-pack manifests (names and checksums only: no picture).
src=$(cd "$(dirname "$0")/../linux/pop/quickshell" && find . -name '*.qml' | wc -l)
pkgd=$(grep -c '^usr/share/friday/pop/quickshell/.*\.qml$' <<<"$files")
[[ "$src" -eq "$pkgd" ]] && ok "FRIDAY Pop: $pkgd QML files" || bad "FRIDAY Pop: $pkgd of $src QML files packaged"
for f in usr/share/friday/pop/quickshell/shell.qml usr/share/friday/pop/quickshell/modules/friday/FridayHost.qml \
  usr/share/friday/pop/quickshell/modules/friday/link/Friday.qml usr/share/friday/pop/hypr/rules.lua \
  usr/share/friday/pop/wallpaper-packs/anime.manifest usr/share/friday/pop/wallpaper-packs/pop-default.pin \
  usr/share/licenses/friday-git/pop-GPL-3.0; do
  grep -qx "$f" <<<"$files" && ok "$f" || bad "missing $f"
done
if grep -qE '^usr/share/friday/pop/.*\.(png|jpe?g|webp)$' <<<"$files" && grep -E '^usr/share/friday/pop/.*\.(png|jpe?g|webp)$' <<<"$files" | grep -qvE 'assets/images/(lcd-mesh|lock-dots|phone-shadow)\.png'; then
  bad "FRIDAY Pop packages a picture it should not"
else ok "FRIDAY Pop packages no picture (three small patterns only)"; fi

# The install hooks: a removal only stops the daemon and the shell (it deletes nothing and leaves the
# enable link, because a package that replaces this one runs the same hooks) and says what the FRIDAY OS
# installer wrote that stays; an install or upgrade clears a failed daemon and starts the shell again when the removal hook stopped it. (They run inside pacman; here
# the script in the package is only read.)
hooks=$(bsdtar -xOf "$pkg" .INSTALL 2>/dev/null || true)
for want in '^pre_remove\(\)' '^post_remove\(\)' '^post_upgrade\(\)' 'systemctl --user stop' 'friday shell stop' \
  'reset-failed friday-linux-daemon' '_friday_revive keep' '_friday_revive restart' 'timeout -k 5 30' '\[ -S "/run/user/\$uid/bus" \]' \
  '_friday_restart_shell' 'friday-shell-restart' 'setsid -f friday shell start' \
  '/etc/sysctl\.d/99-friday-sysctl\.conf' '/etc/ssh/sshd_config\.d/10-friday\.conf' '/usr/share/plymouth/themes/friday' '/usr/share/friday/dots-hyprland'; do
  grep -qE -- "$want" <<<"$hooks" && ok "install hook: $want" || bad "the install script lacks $want"
done
# Nothing is deleted or disabled by the hooks.
if grep -qE '(^|[^_a-z])(rm|rmdir|unlink)( |$)|systemctl --global|(^|[ ;])systemctl (--user )?disable' <<<"$hooks"; then
  bad "the install script deletes or disables something (it must not: package replacement runs it too)"
else ok "the install script deletes nothing and disables nothing"; fi
bash -n <(printf '%s\n' "$hooks") && ok "the install script parses" || bad "the install script does not parse"

if command -v namcap >/dev/null; then
  echo "namcap"
  # Errors only; warnings (e.g. dependency hints) are informational.
  out=$(namcap "$pkg" 2>&1 || true); echo "$out" | sed 's/^/    /'
  grep -q ' E: ' <<<"$out" && bad "namcap reported errors" || ok "no namcap errors"
fi

echo "install"
pacman -U --noconfirm "$pkg" >/dev/null && ok "pacman -U" || bad "pacman -U failed"
friday --help | grep -q "friday ask" && ok "friday --help" || bad "friday --help"
# The pinned agent-desktop starts and is a version FRIDAY accepts (1.x, >= 1.3).
ad=$(/usr/lib/friday/agent-desktop version 2>/dev/null || true)
grep -q '"ok":true' <<<"$ad" && grep -qE '"version":"1\.([3-9]|[1-9][0-9])\.' <<<"$ad" \
  && ok "agent-desktop runs: $(sed -n 's/.*"data":{[^}]*"version":"\([^"]*\)".*/\1/p' <<<"$ad")" \
  || bad "agent-desktop did not start, or is a version FRIDAY does not accept"
command -v desktop-file-validate >/dev/null \
  && { desktop-file-validate /usr/share/applications/friday.desktop /usr/share/applications/friday-settings.desktop && ok "launcher entries are valid" || bad "launcher entry invalid"; }
# Only a missing user manager (a container, CI) is a skip; a unit that
# doesn't verify is a failure.
if verify=$(systemd-analyze verify --user /usr/lib/systemd/user/friday-{linux-daemon,local-ai,recall,wake}.service 2>&1); then
  ok "user services verify"
elif grep -qiE "bus|XDG_RUNTIME_DIR|user manager|Failed to (connect|initialize|allocate)|No such file or directory.*/run/user" <<<"$verify"; then
  echo "  - systemd-analyze verify unavailable here (no user manager)"
else
  bad "a user service doesn't verify: $(head -n 3 <<<"$verify" | tr '\n' ' ')"
fi

echo "daemon"
# --version prints and exits: it must not start a daemon.
[[ "$(timeout 5 friday-linux-daemon --version 2>&1)" == "friday-linux-daemon "* ]] && ok "friday-linux-daemon --version prints" || bad "friday-linux-daemon --version did not print and exit"
# The daemon writes its state as it stops: wait for it before removing that.
tmp=$(mktemp -d); trap 'kill "$dpid" 2>/dev/null && wait "$dpid" 2>/dev/null; rm -rf "$tmp"' EXIT
export XDG_STATE_HOME="$tmp/state" HOME="$tmp" FRIDAY_LISTEN=127.0.0.1:0
friday-linux-daemon >"$tmp/daemon.log" 2>&1 & dpid=$!
state="$XDG_STATE_HOME/friday/state.json"
for _ in $(seq 50); do [[ "$(jq -r .status "$state" 2>/dev/null)" == running ]] && break; sleep 0.2; done
if [[ "$(jq -r .status "$state" 2>/dev/null)" == running ]]; then ok "daemon starts and publishes state.json"
else bad "daemon did not reach running"; sed 's/^/    /' "$tmp/daemon.log" | tail -20; fi
friday-ctl system-info >/dev/null 2>&1 && ok "friday-ctl talks to it" || bad "friday-ctl system-info failed"

echo
(( fails == 0 )) && echo "package ok" || { echo "$fails problem(s)"; exit 1; }
