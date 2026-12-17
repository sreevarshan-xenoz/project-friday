#!/usr/bin/env bash
# End-to-end private mode and window titles, hermetic: the real daemon and
# friday-ctl, the fake model scripted to list the windows (`windows`), ask for the
# one in front (`active_window`), try to focus a window by a part of its title and
# then by its app, and a `hyprctl` shim listing one window titled "My Bank -
# Statement". It requires:
#   - outside private mode the model sees that title (the window list, the window in
#     front, and the "[window in front when asked]" note) and a part of it focuses
#     the window, as before,
#   - with FRIDAY_PRIVATE=1 no desktop loop request holds the title (the loop is the
#     only one told which window "this window" is); the window list is apps,
#     workspaces and ids; a
#     part of the title focuses nothing; the app does; and actions.jsonl does not
#     name the window the model asked for.
# (The ask text here carries the title as an old client would write it; `friday ask` and the
# tray leave it out in private mode, which iso/friday/test/checks/cli.sh and the tray tests prove.
# The daemon leaves it out of the copy it sends to models and keeps the ask as it was, so
# `friday-ctl goal --wait` still finds its goal.)
# The stale-plan sentence needs a window FRIDAY can read the controls of: its
# private-mode test is a Rust unit test (desktop_tool.rs), not here.
# No real app is started and no real compositor is read.
#
# Usage: tests/e2e/private-titles.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon"; CTL_BIN="$BIN/friday-ctl"
[[ -x "$DAEMON_BIN" && -x "$CTL_BIN" ]] || {
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2; exit 2; }
PY=$(command -v python3)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
# This test also starts its first daemon with private mode off, whatever the caller exported.
unset FRIDAY_PRIVATE
FAKE="" FAKE2="" DAEMON="" DAEMON2=""
cleanup() { kill $DAEMON $DAEMON2 $FAKE $FAKE2 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

mkdir -p "$W/bin" "$W/home" "$W/config" "$W/data" "$W/share/applications"
cat >"$W/clients.json" <<'JSON'
[{"address":"0xaaa1","mapped":true,"class":"firefox","title":"My Bank - Statement","workspace":{"id":1,"name":"1"}},
 {"address":"0xbbb2","mapped":true,"class":"foot","title":"zsh","workspace":{"id":2,"name":"2"}}]
JSON
echo '{"address":"0xaaa1","class":"firefox","title":"My Bank - Statement"}' >"$W/active.json"
# A compositor that lists the windows, says which is in front, accepts a focus only of an
# address in the list and records every dispatch.
cat >"$W/bin/hyprctl" <<'SHIM'
#!/bin/sh
case "$*" in
  "-j clients") cat "$PT_W/clients.json" ;;
  "-j activewindow") cat "$PT_W/active.json" ;;
  *dispatch*focus*)
    addr=$(printf '%s' "$*" | sed -n 's/.*address:\(0x[0-9a-f]*\).*/\1/p')
    if [ -n "$addr" ] && grep -q "\"address\":\"$addr\"" "$PT_W/clients.json"; then
      echo "$*" >>"$PT_W/hyprctl.calls"; echo ok
    else
      echo "hyprctl: no such window" >&2; exit 3
    fi ;;
  *dispatch*) echo "$*" >>"$PT_W/hyprctl.calls"; echo ok ;;
  *) echo ok ;;
esac
SHIM
chmod +x "$W/bin/hyprctl"
: >"$W/hyprctl.calls"

start_fake() { # <log> <portfile> -> pid in FAKE_PID
  "$PY" tests/e2e/fake_model.py "$2" "$1" &
  FAKE_PID=$!
  for _ in $(seq 300); do [[ -s "$2" ]] && break; kill -0 "$FAKE_PID" 2>/dev/null || break; sleep 0.1; done
  [[ -s "$2" ]] || { echo "the fake model never started" >&2; exit 1; }
}
start_fake "$W/model.log" "$W/port"; FAKE=$FAKE_PID; PORT=$(cat "$W/port")
start_fake "$W/model-priv.log" "$W/port2"; FAKE2=$FAKE_PID; PORT2=$(cat "$W/port2")

# The environment of everything FRIDAY runs here: no proxy, temp home, the shim only;
# no real UI engine (agent-desktop is not on this PATH).
base_env() { # <state-dir> <port>
  echo env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  echo "PATH=$W/bin:$W/nobin:/usr/bin:/bin" "PT_W=$W" "HOME=$W/home" "XDG_CONFIG_HOME=$W/config"
  echo "XDG_DATA_HOME=$W/data" "XDG_DATA_DIRS=$W/share" "XDG_STATE_HOME=$1/xdg-state"
  echo "HYPRLAND_INSTANCE_SIGNATURE=e2e" "FRIDAY_UI_ENGINE=agent-desktop" "FRIDAY_OPENCODE_CLI=off"
  echo "FRIDAY_STATE_FILE=$1/state.json" "FRIDAY_MEMORY_DIR=$1/memory" "FRIDAY_LISTEN=127.0.0.1:0"
  echo "LLAMACPP_ENABLED=1" "LLAMACPP_BASE_URL=http://127.0.0.1:$2/v1"
}
mkdir -p "$W/s1" "$W/s2"
read -r -a E1 <<<"$(base_env "$W/s1" "$PORT" | tr '\n' ' ')"
read -r -a E2 <<<"$(base_env "$W/s2" "$PORT2" | tr '\n' ' ')"

"${E1[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 &
DAEMON=$!
"${E2[@]}" FRIDAY_PRIVATE=1 "$DAEMON_BIN" >"$W/daemon-priv.log" 2>&1 &
DAEMON2=$!
for s in s1 s2; do
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && break; sleep 0.5; done
  grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && pass "daemon $s running" \
    || { fail "daemon $s never reported running"; tail -20 "$W/daemon.log"; exit 1; }
done

ask() { # <env-array-name> <goal>   (prints friday-ctl's output)
  local -n e=$1
  "${e[@]}" timeout 90 "$CTL_BIN" goal --wait "$2" 2>&1 || true
}
completed() { grep -q '"outcome": *"completed"' <<<"$1"; }
# The prompts the model was sent (each a line of the log), as plain text.
prompts() { "$PY" -I -c 'import json,sys
for l in open(sys.argv[1], encoding="utf-8"):
    print(json.loads(l).get("prompt", ""))' "$1"; }
# What `friday ask` adds for "this window" (its app and title, as written at the keypress).
GOAL=$'close this window (privtitles-e2e)\n\n[window in front when asked]\n"this window" is firefox (title: "My Bank - Statement"), even if another is in front now.'

echo "outside private mode the model sees the title and can match by it"
out=$(ask E1 "$GOAL")
completed "$out" && pass "the goal completes" || { fail "the goal did not complete"; sed 's/^/       /' <<<"$out" | tail -8; }
prompts "$W/model.log" >"$W/prompts.txt"
grep -q '"title":"My Bank - Statement","workspace":"1"' "$W/prompts.txt" && pass "windows lists the title" || fail "windows did not list the title"
grep -q '{"app":"firefox","title":"My Bank - Statement"}' "$W/prompts.txt" && pass "active_window gives the title" || fail "active_window did not give the title"
grep -q 'app firefox, title "My Bank - Statement"' "$W/prompts.txt" && pass "the front-window note has the title" || fail "the front-window note lost the title"
[[ "$(grep -c 'focus.*0xaaa1' "$W/hyprctl.calls")" == 2 ]] && pass "a part of the title and the app both focused the window" \
  || { fail "expected two focuses of 0xaaa1"; cat "$W/hyprctl.calls"; }
: >"$W/hyprctl.calls"

echo "private mode: no model request holds the title"
out=$(ask E2 "$GOAL")
completed "$out" && pass "the private goal completes" || { fail "the private goal did not complete"; sed 's/^/       /' <<<"$out" | tail -6; }
# The desktop loop's requests: the ones that name windows to the model.
"$PY" -I -c 'import json,sys
for l in open(sys.argv[1], encoding="utf-8"):
    p = json.loads(l).get("prompt", "")
    if "Steps so far:" in p:
        print(p)' "$W/model-priv.log" >"$W/prompts-priv.txt"
grep -q "Steps so far:" "$W/prompts-priv.txt" && pass "the desktop loop was asked" || fail "the desktop loop was never asked"
if grep -q "My Bank" "$W/prompts-priv.txt"; then fail "a window title reached the desktop loop in private mode"; else pass "no window title reached a desktop loop request"; fi
# The ask text carries the title as an old client would write it: the copy every model gets
# (the investigation, the planner, the answer) has none, though the ask itself is as it was sent.
if grep -q "My Bank" "$W/model-priv.log"; then fail "a window title reached some model request in private mode"; else pass "no window title reached any model request"; fi
grep -q "My Bank" "$W/model.log" && pass "(outside private mode the ask's own title does go along)" || fail "the non-private ask lost its title"
grep -q '{"app":"firefox","id":"0xaaa1","workspace":"1"}' "$W/prompts-priv.txt" && pass "windows lists apps, workspaces and ids" || fail "windows did not list apps and ids"
grep -q '{"app":"firefox"}' "$W/prompts-priv.txt" && pass "active_window gives the app" || fail "active_window did not give the app"
grep -q 'app firefox\.' "$W/prompts-priv.txt" && pass "the front-window note is the app only" || fail "the front-window note is not the app only"
grep -q 'no open window matches "Statement"' "$W/prompts-priv.txt" && pass "a part of the title names no window" || fail "a part of the title matched a window"
[[ "$(grep -c 'focus.*0xaaa1' "$W/hyprctl.calls")" == 1 ]] && pass "only the focus by the app reached the compositor" \
  || { fail "expected one focus of 0xaaa1"; cat "$W/hyprctl.calls"; }
if grep -rq "My Bank\|Statement" "$W/s2/actions.jsonl" 2>/dev/null; then fail "a title or what named it is in the action log"; else pass "the action log does not name the window"; fi
grep -q '"target": *"(private)"' "$W/s2/actions.jsonl" && pass "the action log says the window was private" || fail "no private mark in the action log"

hermetic_check || fails=$((fails + 1))
if grep -qi "panicked" "$W/daemon.log" "$W/daemon-priv.log"; then fail "a daemon panicked"; else pass "no daemon panicked"; fi
echo
(( fails == 0 )) && echo "private titles ok" || { echo "$fails problem(s)"; exit 1; }
