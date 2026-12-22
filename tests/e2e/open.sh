#!/usr/bin/env bash
# End-to-end exact open (switch find-launch; Linux, I1 in docs/roadmap/friday-live.md), hermetic:
# the real daemon and friday-ctl, the fake model counting every call it gets, a made-up menu of
# 20 desktop entries whose commands are a recorder that only appends a line to a file, and a
# `gtk-launch` shim that runs an entry's Exec (so no real app, menu or session is touched). It requires:
#   - "open <name>" for each of the 18 names that exactly one entry has: 0 model calls, the
#     recorder runs once, and the goal ends dispatched (a launch that was requested, not "open"),
#   - two entries with the same Name, a name that is only a prefix of several, a part of a
#     name and an unknown name: the recorder does NOT run and the normal path (the model) is used,
#   - "switch to <app>" focuses the one open window of the app with 0 model calls, and never
#     picks between two windows,
#   - find-launch off: the same ask goes to the model as before (no model-free launch),
#   - private mode: the same exact open, 0 model calls, no use counter written.
# Prints the wall time of the exact-open ask (ms) for LiveBench.
#
# Usage: tests/e2e/open.sh [bin-dir]   (default target/debug; Linux)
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
FAKE="" FAKE2="" DAEMON="" DAEMON2=""
cleanup() { stop_procs $DAEMON $DAEMON2 $FAKE $FAKE2; rm -rf "$W"; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

mkdir -p "$W/share/applications" "$W/bin" "$W/home" "$W/config/friday" "$W/data"
# The recorder: the only thing any entry runs. It appends its id to a file and starts nothing.
cat >"$W/bin/recorder" <<'SH'
#!/bin/sh
echo "$1" >>"$FL_W/recorded"
SH
# The gtk-launch shim: runs the Exec of the entry it is given (the recorder), and fails for an id with no entry.
cat >"$W/bin/gtk-launch" <<'SH'
#!/bin/sh
[ "$1" = "--" ] || exit 4
shift
f="$FL_W/share/applications/$1.desktop"
[ -f "$f" ] || exit 3
cmd=$(sed -n 's/^Exec=//p' "$f" | head -n 1 | sed 's/ *%[a-zA-Z]//g')
sh -c "$cmd"
SH
cat >"$W/bin/hyprctl" <<'SH'
#!/bin/sh
case "$*" in
  "-j clients") cat "$FL_W/clients.json" ;;
  *dispatch*focus*)
    addr=$(printf '%s' "$*" | sed -n 's/.*address:\(0x[0-9a-f]*\).*/\1/p')
    if [ -n "$addr" ] && grep -q "\"address\":\"$addr\"" "$FL_W/clients.json"; then echo "$*" >>"$FL_W/focused"; echo ok
    else exit 3; fi ;;
  *) echo ok ;;
esac
SH
chmod +x "$W/bin/recorder" "$W/bin/gtk-launch" "$W/bin/hyprctl"
entry() { # <id> <Name>
  printf '[Desktop Entry]\nType=Application\nName=%s\nGenericName=Test app\nExec=%s/bin/recorder %s %%U\n' "$2" "$W" "$1" >"$W/share/applications/$1.desktop"
}
UNIQUE=("Firefox" "Foot" "Brave Web Browser" "Brave Beta" "Files" "Calculator" "Text Editor" "Music Player" "Video Player"
        "Image Viewer" "Settings" "Calendar" "Mail" "Notes" "Maps" "Clock" "Weather" "Terminal")
for name in "${UNIQUE[@]}"; do entry "$(tr 'A-Z ' 'a-z-' <<<"$name")" "$name"; done
entry notepad-a "Notepad"; entry notepad-b "Notepad"   # two entries, one name: 20 in all
echo "[]" >"$W/clients.json"
cat >"$W/clients.json" <<'JSON'
[{"address":"0xaaa1","mapped":true,"class":"firefox","title":"one","workspace":{"id":1,"name":"1"}},
 {"address":"0xbbb2","mapped":true,"class":"foot","title":"zsh","workspace":{"id":2,"name":"2"}},
 {"address":"0xccc3","mapped":true,"class":"mail","title":"inbox","workspace":{"id":2,"name":"2"}},
 {"address":"0xddd4","mapped":true,"class":"mail","title":"draft","workspace":{"id":3,"name":"3"}}]
JSON

start_fake() { # <log> <portfile> <calls> -> pid in FAKE_PID
  FAKE_MODEL_CALL_LOG="$3" "$PY" tests/e2e/fake_model.py "$2" "$1" &
  FAKE_PID=$!
  for _ in $(seq 300); do [[ -s "$2" ]] && break; kill -0 "$FAKE_PID" 2>/dev/null || break; sleep 0.1; done
  [[ -s "$2" ]] || { echo "the fake model never started" >&2; exit 1; }
}
start_fake "$W/model.log" "$W/port" "$W/calls"; FAKE=$FAKE_PID; PORT=$(cat "$W/port")
start_fake "$W/model-priv.log" "$W/port2" "$W/calls-priv"; FAKE2=$FAKE_PID; PORT2=$(cat "$W/port2")
: >"$W/calls"; : >"$W/calls-priv"

base_env() { # <state-dir> <port>
  echo env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  echo "PATH=$W/bin:$W/nobin:/usr/bin:/bin" "FL_W=$W" "HOME=$W/home" "XDG_CONFIG_HOME=$W/config"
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

OUT=""; MS=0
ask() { # <env-array-name> <goal>  -> OUT, MS
  local -n e=$1
  local t0=$EPOCHREALTIME
  OUT=$("${e[@]}" timeout 90 "$CTL_BIN" goal --wait "$2" 2>&1 || true)
  MS=$(( (${EPOCHREALTIME/./} - ${t0/./}) / 1000 ))
}
recorded() { [[ -f "$W/recorded" ]] && wc -l <"$W/recorded" | tr -d ' ' || echo 0; }
calls() { wc -l <"$1" | tr -d ' '; }
dispatched() { grep -q '"effect": *"dispatched"' <<<"$OUT"; }
completed() { grep -q '"outcome": *"completed"' <<<"$OUT"; }

echo "one exact name: no model, one launch, dispatched"
ALL_MS=0; N=0
for name in "${UNIQUE[@]}"; do
  id=$(tr 'A-Z ' 'a-z-' <<<"$name")
  r0=$(recorded); c0=$(calls "$W/calls")
  ask E1 "open $name"
  ALL_MS=$((ALL_MS + MS)); N=$((N + 1))
  r1=$(recorded); c1=$(calls "$W/calls")
  if [[ $((c1 - c0)) -eq 0 && $((r1 - r0)) -eq 1 && "$(tail -n 1 "$W/recorded")" == "$id" ]] && completed && dispatched; then
    pass "open $name: 0 model calls, recorder ran once, dispatched (${MS} ms)"
  else
    fail "open $name: calls $((c1 - c0)), recorder runs $((r1 - r0)), last '$(tail -n 1 "$W/recorded" 2>/dev/null)'"
    sed 's/^/       /' <<<"$OUT" | tail -8
  fi
done
echo "  exact-open ask, friday-ctl start to answer: mean $((ALL_MS / N)) ms over $N asks (LiveBench)"
grep -iE '"result"' <<<"$OUT" | grep -qiE '(^|[^a-z])(opened|is open|checked)([^a-z]|$)' && fail "the answer claims it was opened/checked: $OUT" || pass "the answer does not claim it is open or checked"
ask E1 "please open the firefox app."
[[ $(recorded) -eq $((${#UNIQUE[@]} + 1)) ]] && pass "a polite ask, with the and app, is the same exact open" || fail "polite open did not launch once"

echo "not exactly one: nothing is launched, the model path is used"
for goal in "open notepad" "open brave" "open fire" "open zzz-no-such-app" "open file"; do
  r0=$(recorded); c0=$(calls "$W/calls")
  ask E1 "$goal"
  [[ $(recorded) -eq $r0 ]] && pass "$goal: the recorder did not run" || fail "$goal: an app was launched"
  [[ $(( $(calls "$W/calls") - c0 )) -gt 0 ]] && pass "$goal: the model was asked (the normal path)" || fail "$goal: no model call, so it took a shortcut"
done

echo "switch to an open window"
r0=$(recorded); c0=$(calls "$W/calls"); : >"$W/focused"
ask E1 "switch to firefox"
[[ $(( $(calls "$W/calls") - c0 )) -eq 0 ]] && pass "switch to firefox: 0 model calls" || fail "switch to firefox: the model was asked"
grep -q 'address:0xaaa1' "$W/focused" && pass "the one firefox window was focused" || fail "firefox window not focused: $(cat "$W/focused")"
[[ $(recorded) -eq $r0 ]] && pass "and nothing was launched" || fail "a switch launched an app"
: >"$W/focused"; c0=$(calls "$W/calls")
ask E1 "switch to mail"
[[ ! -s "$W/focused" ]] && pass "two mail windows: none was picked" || fail "picked one of two windows: $(cat "$W/focused")"
[[ $(( $(calls "$W/calls") - c0 )) -gt 0 ]] && pass "and the model path was used" || fail "no model call for an ambiguous switch"

echo "find-launch off: as before"
echo find-launch >"$W/config/friday/features-off"
r0=$(recorded); c0=$(calls "$W/calls")
ask E1 "open calculator"
[[ $(( $(calls "$W/calls") - c0 )) -gt 0 ]] && pass "switch off: the model is asked" || fail "switch off: still model-free"
[[ $(recorded) -eq $r0 ]] && pass "switch off: no model-free launch (the fake model only lists windows)" || fail "switch off: a launch happened"
rm -f "$W/config/friday/features-off"

echo "private mode: the same exact open, no use counter"
c0=$(calls "$W/calls-priv"); r0=$(recorded)
ask E2 "open weather"
[[ $(( $(calls "$W/calls-priv") - c0 )) -eq 0 ]] && pass "private: 0 model calls" || fail "private: the model was asked"
[[ $(( $(recorded) - r0 )) -eq 1 ]] && completed && dispatched && pass "private: launched once, dispatched" || fail "private: not launched once"
[[ ! -e "$W/s2/find-launch.json" ]] && pass "private: no use counter written" || fail "private mode wrote a use counter"

hermetic_check || fails=$((fails + 1))
echo
[[ $fails -eq 0 ]] && echo "open.sh: all passed" || { echo "open.sh: $fails failed"; hermetic_diag "$W" "open.sh"; exit 1; }
