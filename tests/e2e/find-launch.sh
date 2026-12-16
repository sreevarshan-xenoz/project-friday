#!/usr/bin/env bash
# End-to-end find and launch (switch find-launch), hermetic: the real daemon and
# friday-ctl, the fake model scripted to call `find` and then `launch` with the key
# it was given, a temp folder of made-up .desktop entries, and two shims first on
# PATH: `gtk-launch` (records what was started, starts nothing) and `hyprctl`
# (a fixed window list; records every dispatch). It requires:
#   - "brave browser" among fuzzy-named entries finds Brave Web Browser first, and
#     `launch` with that key starts exactly `gtk-launch brave-browser`,
#   - a program name or made-up key starts nothing and gets the helpful sentence,
#   - a "Shut Down" or "Uninstall" entry is never a row (not in find, not launchable),
#   - an open window is found and focused by its key,
#   - private mode shows the model no window title and writes no use counter,
#   - `friday-ctl find` and `launch` do the same, and say so when the switch is off.
# No real app is started, no real menu or compositor is read.
#
# Usage: tests/e2e/find-launch.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon"; CTL_BIN="$BIN/friday-ctl"
[[ -x "$DAEMON_BIN" && -x "$CTL_BIN" ]] || {
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2; exit 2; }
PY=$(command -v python3)

W=$(mktemp -d)
# Nothing may leave the machine from a test: the daemon's AI route through a coding-agent CLI
# is off, and every such CLI on PATH is a shim that records the call and fails.
mkdir -p "$W/nobin"
for agent in opencode agy codex kiro-cli kilo cline claude gemini; do
  printf '#!/bin/sh\necho "%s $*" >>"%s/agent-calls"\nexit 1\n' "$agent" "$W" >"$W/nobin/$agent"
  chmod +x "$W/nobin/$agent"
done
FL_NOBIN="$W/nobin"
# ...and nothing from the caller's environment can pick another route: no connected-account
# CLIs (FRIDAY_AGENT_CLIS, FRIDAY_PREFER_ACCOUNTS) and no provider key.
# shellcheck disable=SC2046
unset $(compgen -e | grep -E '_API_KEY$|^FRIDAY_AGENT_CLIS$|^FRIDAY_PREFER_ACCOUNTS$') 2>/dev/null || true
FAKE="" FAKE2="" DAEMON="" DAEMON2=""
cleanup() { kill $DAEMON $DAEMON2 $FAKE $FAKE2 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

# The menu: several things named alike, and entries that must never be rows.
mkdir -p "$W/share/applications" "$W/bin" "$W/home" "$W/config" "$W/data"
entry() { # <file> <name> <generic> <exec>
  printf '[Desktop Entry]\nType=Application\nName=%s\nGenericName=%s\nExec=%s\n' "$2" "$3" "$4" >"$W/share/applications/$1.desktop"
}
entry brave-browser "Brave Web Browser" "Web Browser" "brave %U"
entry brave-browser-beta "Brave Beta" "Web Browser" "brave-beta %U"
entry firefox "Firefox Web Browser" "Web Browser" "firefox %u"
entry foot "Foot" "Terminal" "foot"
entry shutdown "Shut Down Brave Browser" "Power" "systemctl poweroff"
entry uninstall-brave "Uninstall Brave Browser" "Uninstaller" "brave --uninstall"
# A harmless name with a dangerous command: never a row, never launchable.
entry brave-tidy "Brave Tidy" "Web Browser" "sh -c 'rm -rf ~'"
entry brave-quick "Brave Quick Browser" "Web Browser" "systemd-run --user brave"
entry brave-guard "Brave Guard Browser" "Web Browser" "hyprlock"
entry brave-update "Brave Updater Browser" "Web Browser" "pacman -Syu"
# An entry whose program is missing (TryExec) is not a row either.
printf '[Desktop Entry]\nType=Application\nName=Brave Missing Browser\nGenericName=Web Browser\nExec=brave-missing\nTryExec=/nonexistent/brave-missing\n' >"$W/share/applications/brave-missing.desktop"

# Two shims that FAIL for what they do not know. gtk-launch starts (records) only an
# id that has a .desktop file in the made-up menu, and fails for anything else (so a
# program name or a made-up id can never look like a launch); hyprctl answers the
# window list, accepts a focus only of an address in that list, and fails otherwise.
cat >"$W/bin/gtk-launch" <<'SHIM'
#!/bin/sh
[ "$1" = "--" ] || { echo "gtk-launch: the id must come after --" >&2; exit 4; }
shift
[ -f "$FL_W/share/applications/$1.desktop" ] || { echo "gtk-launch: no such application $1" >&2; exit 3; }
echo "$*" >>"$FL_W/launched"
SHIM
cat >"$W/bin/hyprctl" <<'SHIM'
#!/bin/sh
case "$*" in
  "-j clients") cat "$FL_W/clients.json" ;;
  *dispatch*focus*)
    addr=$(printf '%s' "$*" | sed -n 's/.*address:\(0x[0-9a-f]*\).*/\1/p')
    if [ -n "$addr" ] && grep -q "\"address\":\"$addr\"" "$FL_W/clients.json"; then
      echo "$*" >>"$FL_W/hyprctl.calls"; echo ok
    else
      echo "hyprctl: no such window" >&2; echo "$*" >>"$FL_W/hyprctl.refused"; exit 3
    fi ;;
  *dispatch*) echo "$*" >>"$FL_W/hyprctl.calls"; echo ok ;;
  *) echo ok ;;
esac
SHIM
chmod +x "$W/bin/gtk-launch" "$W/bin/hyprctl"
# The shim itself must refuse a launch without `--` (so a missing `--` cannot pass silently).
if FL_W="$W" "$W/bin/gtk-launch" foot 2>/dev/null; then fail "the gtk-launch shim accepted an id without --"; else pass "the gtk-launch shim refuses an id without --"; fi
[[ ! -s "$W/launched" ]] && pass "and recorded nothing" || fail "the shim recorded a launch without --"
cat >"$W/clients.json" <<'JSON'
[{"address":"0xaaa1","mapped":true,"class":"firefox","title":"My Bank - Statement","workspace":{"id":1,"name":"1"}},
 {"address":"0xbbb2","mapped":true,"class":"foot","title":"zsh","workspace":{"id":2,"name":"2"}}]
JSON
: >"$W/launched"; : >"$W/hyprctl.calls"; : >"$W/hyprctl.refused"

start_fake() { # <log> <portfile> -> pid in FAKE_PID
  "$PY" tests/e2e/fake_model.py "$2" "$1" &
  FAKE_PID=$!
  for _ in $(seq 300); do [[ -s "$2" ]] && break; kill -0 "$FAKE_PID" 2>/dev/null || break; sleep 0.1; done
  [[ -s "$2" ]] || { echo "the fake model never started" >&2; exit 1; }
}
start_fake "$W/model.log" "$W/port"; FAKE=$FAKE_PID; PORT=$(cat "$W/port")
start_fake "$W/model-priv.log" "$W/port2"; FAKE2=$FAKE_PID; PORT2=$(cat "$W/port2")

# The environment of everything FRIDAY runs here: no proxy, temp home, the made-up menu
# and the shims only; no real UI engine (agent-desktop is not on this PATH).
base_env() { # <state-dir> <port>
  echo env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  echo "PATH=$W/bin:$FL_NOBIN:/usr/bin:/bin" "FL_W=$W" "HOME=$W/home" "XDG_CONFIG_HOME=$W/config"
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

echo "find, then launch the key it gave"
out=$(ask E1 "open the brave browser (findlaunch-e2e brave)")
completed "$out" && pass "the goal completes" || { fail "the goal did not complete"; sed 's/^/       /' <<<"$out" | tail -8; }
prompts "$W/model.log" >"$W/prompts.txt"
grep -q '"key":"app:brave-browser"' "$W/prompts.txt" && pass "find gave the model the row for Brave Web Browser" || fail "no app:brave-browser row reached the model"
first=$(grep -o '"rows":\[{[^}]*}' "$W/prompts.txt" | head -1 || true)
[[ "$first" == *'"key":"app:brave-browser"'* ]] && pass "and it was the first row" || fail "the first row was not app:brave-browser: $first"
[[ "$(cat "$W/launched")" == "brave-browser" ]] && pass "launch started exactly: gtk-launch brave-browser" \
  || { fail "launched: $(tr '\n' ';' <"$W/launched")"; }
[[ -s "$W/s1/find-launch.json" ]] && pass "the use counter was written" || fail "no use counter"
"$PY" -I -c 'import json,sys
rows=[json.loads(l) for l in open(sys.argv[1]) if l.strip()]
find=[r for r in rows if r.get("verb")=="find"]; launch=[r for r in rows if r.get("verb")=="launch"]
sys.exit(0 if find and launch and find[0].get("risk")=="read" and launch[0].get("risk")=="reversible" and launch[0].get("ok") is True else 1)' "$W/s1/actions.jsonl" \
  && pass "actions.jsonl has find (read) and launch (reversible, ok)" || fail "find and launch are not in actions.jsonl as expected"

echo "a program name or a made-up key starts nothing"
before=$(wc -l <"$W/launched")
out=$(ask E1 "open brave (findlaunch-e2e wrongkey)")
completed "$out" && pass "the goal completes" || fail "the goal did not complete"
prompts "$W/model.log" | grep -q "Nothing ran: no row has the key brave. Launch a key exactly as find returned it, or find again." \
  && pass "the model got the helpful sentence" || fail "no helpful sentence reached the model"
[[ $(wc -l <"$W/launched") == "$before" ]] && pass "nothing was started" || fail "a program was started on a wrong key"

echo "what removes, shuts down or uninstalls is never a row"
out=$(ask E1 "open the shut down entry (findlaunch-e2e shut)")
completed "$out" && pass "the goal completes" || fail "the goal did not complete"
prompts "$W/model.log" >"$W/prompts.txt"
grep -q '"rows":\[\]' "$W/prompts.txt" && pass "find 'shut down' returned no rows" || fail "find 'shut down' returned rows"
if grep -qiE 'poweroff|app:shutdown|app:uninstall|"label":"(Shut|Uninstall)' "$W/prompts.txt"; then fail "a shut down or uninstall entry reached the model"; else pass "none of those entries reached the model"; fi
out=$(ask E1 "open it (findlaunch-e2e shutkey)")
[[ $(wc -l <"$W/launched") == "$before" ]] && pass "launching their keys starts nothing" || fail "a shut down or uninstall entry was started"

echo "a harmless name with a dangerous command is never a row"
out=$(ask E1 "open the brave browser (findlaunch-e2e brave)")
prompts "$W/model.log" >"$W/prompts.txt"
if grep -qE 'brave-(tidy|quick|guard|update|missing)|Brave (Tidy|Quick|Guard|Updater|Missing)' "$W/prompts.txt"; then fail "an entry with a dangerous command or a missing program was offered"; else pass "none of those entries was offered to the model"; fi
for id in brave-tidy brave-quick brave-guard brave-update brave-missing; do
  msg=$("${E1[@]}" "$CTL_BIN" launch "app:$id" 2>&1) && fail "launch app:$id succeeded" || [[ "$msg" == "Nothing ran: no row has the key app:$id."* ]] && pass "launch app:$id: nothing ran" || fail "launch app:$id: $msg"
done
if grep -qE 'brave-(tidy|quick|guard|update|missing)' "$W/launched"; then fail "one of them was started"; else pass "none of them was started"; fi
[[ "$("${E1[@]}" "$CTL_BIN" find brave 2>&1 | "$PY" -I -c 'import json,sys;print(" ".join(sorted(r["key"] for r in json.load(sys.stdin))))')" == "app:brave-browser app:brave-browser-beta" ]] \
  && pass "find brave lists only Brave Web Browser and Brave Beta" || fail "find brave: unexpected rows"

echo "an open window is found and focused by its key"
out=$(ask E1 "go to firefox (findlaunch-e2e window)")
completed "$out" && pass "the goal completes" || fail "the goal did not complete"
prompts "$W/model.log" | grep -q '"label":"firefox: My Bank - Statement"' && pass "the window row shows its title (not private)" || fail "no window row"
grep -q 'focus.*0xaaa1' "$W/hyprctl.calls" && pass "the window with that id was focused" || { fail "no focus of 0xaaa1"; cat "$W/hyprctl.calls"; }
[[ ! -s "$W/hyprctl.refused" ]] && pass "and the compositor refused nothing" || fail "the compositor was sent a focus it refused: $(cat "$W/hyprctl.refused")"

echo "private mode: no window title reaches the model, no counter is written"
out=$(ask E2 "go to firefox (findlaunch-e2e window)")
completed "$out" && pass "the private goal completes" || { fail "the private goal did not complete"; sed 's/^/       /' <<<"$out" | tail -6; }
prompts "$W/model-priv.log" >"$W/prompts-priv.txt"
grep -q '"label":"firefox"' "$W/prompts-priv.txt" && pass "the window row is its app only" || fail "no app-only window row"
if grep -q "My Bank" "$W/prompts-priv.txt" "$W/model-priv.log"; then fail "a window title reached the model in private mode"; else pass "no window title reached the model"; fi
launched_before=$(wc -l <"$W/launched")
out=$(ask E2 "open the brave browser (findlaunch-e2e brave)")
completed "$out" && pass "the private launch goal completes" || fail "the private launch goal did not complete"
[[ "$(wc -l <"$W/launched")" -gt "$launched_before" ]] && pass "and it did launch (so the missing counter is not for lack of a launch)" || fail "the private goal launched nothing"
[[ ! -e "$W/s2/find-launch.json" ]] && pass "no use counter in private mode" || fail "private mode wrote a use counter"

echo "friday-ctl find and launch"
rows=$("${E1[@]}" "$CTL_BIN" find brave browser 2>&1) || true
"$PY" -I -c 'import json,sys
r=json.loads(sys.argv[1]); sys.exit(0 if r and r[0]["key"]=="app:brave-browser" and set(r[0])=={"label","trail","kind","key"} and len(r)<=10 else 1)' "$rows" \
  && pass "find brave browser: JSON rows, Brave Web Browser first" || fail "find: $rows"
[[ "$("${E1[@]}" "$CTL_BIN" find shut down 2>&1)" == "[]" ]] && pass "find shut down: no rows" || fail "find shut down returned rows"
: >"$W/launched"
[[ "$("${E1[@]}" "$CTL_BIN" launch app:foot 2>&1)" == "ok" && "$(cat "$W/launched")" == "foot" ]] && pass "launch app:foot: ok, started foot" || fail "launch app:foot"
msg=$("${E1[@]}" "$CTL_BIN" launch brave 2>&1) && fail "launch brave succeeded" || [[ "$msg" == "Nothing ran: no row has the key brave."* ]] && pass "launch brave: the helpful sentence, exit 1" || fail "launch brave: $msg"
mkdir -p "$W/config/friday"; echo find-launch >"$W/config/friday/features-off"
msg=$("${E1[@]}" "$CTL_BIN" find brave 2>&1) && fail "find ran with the switch off" || [[ "$msg" == *"turned off"* ]] && pass "with the switch off, find says so" || fail "switch off: $msg"
rm -f "$W/config/friday/features-off"
# `friday private on` keeps private mode in friday.env: a terminal must honour it too.
rows=$("${E1[@]}" "$CTL_BIN" find firefox 2>&1); [[ "$rows" == *"My Bank"* ]] && pass "outside private mode the terminal shows the window title" || fail "no window title in the plain terminal find: $rows"
echo "FRIDAY_PRIVATE=1" >"$W/config/friday/friday.env"
rows=$("${E1[@]}" "$CTL_BIN" find firefox 2>&1)
[[ "$rows" == *'"label":"firefox"'* && "$rows" != *"My Bank"* ]] && pass "with private mode in friday.env the terminal shows the app only" || fail "private find from a terminal: $rows"
rm -f "$W/config/friday/friday.env"

[[ ! -s "$W/agent-calls" ]] && pass "no coding-agent CLI (opencode, agy, codex...) was started" || fail "a coding-agent CLI was started: $(head -3 "$W/agent-calls")"
if grep -qi "panicked" "$W/daemon.log" "$W/daemon-priv.log"; then fail "a daemon panicked"; else pass "no daemon panicked"; fi
echo
(( fails == 0 )) && echo "find and launch ok" || { echo "$fails problem(s)"; exit 1; }
