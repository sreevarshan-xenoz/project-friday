#!/usr/bin/env bash
# End-to-end exact open (switch find-launch; Linux, I1 in docs/roadmap/friday-live.md), hermetic:
# the real daemon and friday-ctl, the fake model counting every call it gets, a made-up menu of
# 20 desktop entries whose commands are a recorder that only appends a line to a file, a
# `gtk-launch` shim that runs an entry's Exec (so no real app, menu or session is touched), an empty
# XDG_DATA_DIRS apart from that menu, and a proxy that only counts the connections made to it (so
# any web lookup shows). It requires, for EACH case and not just the last:
#   - "open <name>" for each of the 18 names that exactly one entry has, and "launch <name>": 0 model
#     calls, the recorder ran once with that entry's id, the goal ended completed and dispatched, and
#     the answer is "Requested the launch of <name>." (never opened/open/checked),
#   - a polite ask ("please open the firefox app.", "can you open firefox?") is the same,
#   - "open Weather" (an app, though the word is a weather question's) makes no web connection,
#   - two entries with the same Name, a prefix, a part of a name, an unknown name, "open firefox?",
#     "open the door", "open ~/notes", "open README" and "open Firefox and then tell me a joke": the
#     recorder does NOT run and the normal path (the model, or the file route) is used,
#   - "switch to <app>" focuses the one open window of the app with 0 model calls, and never picks
#     between two windows,
#   - find-launch off: the same ask goes to the model as before (no model-free launch),
#   - ask-all: it asks first and nothing is launched,
#   - private mode: the same exact open, 0 model calls, no use counter written.
# (An ask cancelled before it goes out, and "open example.com", which would start a browser, are
# checked by unit tests: desktop_tool.rs and find_launch.rs.)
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
cleanup() { stop_procs $DAEMON $DAEMON2 $DAEMON3 $FAKE $FAKE2 $PROXY; rm -rf "$W"; }
DAEMON3="" PROXY=""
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

# A proxy that only counts: every connection made to it is a line in $W/proxy-hits. The daemons are
# pointed at it for every web request (the fake model, on 127.0.0.1, is not proxied).
cat >"$W/proxy.py" <<'PYEOF'
import socket, sys
srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(16)
open(sys.argv[1], "w").write(str(srv.getsockname()[1]))
while True:
    c, _ = srv.accept()
    open(sys.argv[2], "a").write("hit\n")
    c.close()
PYEOF
: >"$W/proxy-hits"
"$PY" "$W/proxy.py" "$W/proxy-port" "$W/proxy-hits" &
PROXY=$!
for _ in $(seq 100); do [[ -s "$W/proxy-port" ]] && break; sleep 0.1; done
DEAD="http://127.0.0.1:$(cat "$W/proxy-port")"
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
  echo env -u ALL_PROXY -u all_proxy
  echo "HTTP_PROXY=$DEAD" "HTTPS_PROXY=$DEAD" "http_proxy=$DEAD" "https_proxy=$DEAD" "NO_PROXY=127.0.0.1,localhost" "no_proxy=127.0.0.1,localhost"
  echo "PATH=$W/bin:$W/nobin:/usr/bin:/bin" "FL_W=$W" "HOME=$W/home" "XDG_CONFIG_HOME=$W/config"
  echo "XDG_DATA_HOME=$W/data" "XDG_DATA_DIRS=$W/share" "FRIDAY_TEST_APP_DIRS=$W/share/applications" "XDG_STATE_HOME=$1/xdg-state"
  echo "HYPRLAND_INSTANCE_SIGNATURE=e2e" "FRIDAY_UI_ENGINE=agent-desktop" "FRIDAY_OPENCODE_CLI=off"
  echo "FRIDAY_STATE_FILE=$1/state.json" "FRIDAY_MEMORY_DIR=$1/memory" "FRIDAY_LISTEN=127.0.0.1:0"
  echo "LLAMACPP_ENABLED=1" "LLAMACPP_BASE_URL=http://127.0.0.1:$2/v1"
}
mkdir -p "$W/s1" "$W/s2" "$W/s3"
read -r -a E1 <<<"$(base_env "$W/s1" "$PORT" | tr '\n' ' ')"
read -r -a E2 <<<"$(base_env "$W/s2" "$PORT2" | tr '\n' ' ')"
read -r -a E3 <<<"$(base_env "$W/s3" "$PORT" | tr '\n' ' ')"
"${E1[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 &
DAEMON=$!
"${E2[@]}" FRIDAY_PRIVATE=1 "$DAEMON_BIN" >"$W/daemon-priv.log" 2>&1 &
DAEMON2=$!
"${E3[@]}" FRIDAY_AUTONOMY=ask-all "$DAEMON_BIN" >"$W/daemon-askall.log" 2>&1 &
DAEMON3=$!
for s in s1 s2 s3; do
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && break; sleep 0.5; done
  grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && pass "daemon $s running" \
    || { fail "daemon $s never reported running"; tail -20 "$W/daemon.log"; exit 1; }
done

OUT=""; MS=0; RC=0
ask() { # <env-array-name> <goal>  -> OUT, MS, RC
  local -n e=$1
  local t0=$EPOCHREALTIME
  RC=0; OUT=$("${e[@]}" timeout 90 "$CTL_BIN" goal --wait "$2" 2>&1) || RC=$?
  MS=$(( (${EPOCHREALTIME/./} - ${t0/./}) / 1000 ))
}
recorded() { [[ -f "$W/recorded" ]] && wc -l <"$W/recorded" | tr -d ' ' || echo 0; }
calls() { wc -l <"$1" | tr -d ' '; }
hits() { wc -l <"$W/proxy-hits" | tr -d ' '; }
result_of() { "$PY" -I -c 'import json,re,sys
t=sys.stdin.read(); m=list(re.finditer(r"^\{.*?^\}", t, re.S|re.M))
d=json.loads(m[-1].group(0)) if m else {}
print(d.get("result") or "")' <<<"$OUT"; }
dispatched() { grep -q '"effect": *"dispatched"' <<<"$OUT"; }
completed() { grep -q '"outcome": *"completed"' <<<"$OUT"; }

# check_open <env> <calls file> <goal> <Name> <id>: one exact open, every claim asserted.
check_open() {
  local env=$1 cf=$2 goal=$3 name=$4 id=$5 r0 c0 r1 c1 said bad=""
  r0=$(recorded); c0=$(calls "$cf")
  ask "$env" "$goal"
  r1=$(recorded); c1=$(calls "$cf"); said=$(result_of)
  [[ $((c1 - c0)) -eq 0 ]] || bad+=" model calls $((c1 - c0));"
  [[ $((r1 - r0)) -eq 1 ]] || bad+=" recorder runs $((r1 - r0));"
  [[ "$(tail -n 1 "$W/recorded" 2>/dev/null)" == "$id" ]] || bad+=" recorded '$(tail -n 1 "$W/recorded" 2>/dev/null)' not $id;"
  completed || bad+=" not completed;"
  dispatched || bad+=" effect is not dispatched;"
  [[ "$said" == "Requested the launch of $name." ]] || bad+=" said '$said';"
  if grep -qiE '(^|[^a-z])(opened|is open|checked|verified)([^a-z]|$)' <<<"$said"; then bad+=" the answer claims it is open;"; fi
  if [[ -z "$bad" ]]; then pass "$goal: 0 model calls, recorder ran once ($id), dispatched, \"$said\" (${MS} ms)"
  else fail "$goal:$bad"; sed 's/^/       /' <<<"$OUT" | tail -8; fi
}

echo "one exact name: no model, one launch, dispatched"
ALL_MS=0; N=0
for name in "${UNIQUE[@]}"; do
  id=$(tr 'A-Z ' 'a-z-' <<<"$name")
  check_open E1 "$W/calls" "open $name" "$name" "$id"
  ALL_MS=$((ALL_MS + MS)); N=$((N + 1))
done
echo "  exact-open ask, friday-ctl start to answer: mean $((ALL_MS / N)) ms over $N asks (LiveBench)"
check_open E1 "$W/calls" "launch Calculator" "Calculator" "calculator"
check_open E1 "$W/calls" "please open the firefox app." "Firefox" "firefox"
check_open E1 "$W/calls" "can you open firefox?" "Firefox" "firefox"
check_open E1 "$W/calls" "Hey Friday, could you launch Text Editor, please" "Text Editor" "text-editor"

echo "an app named like a question about the weather: still no web lookup"
h0=$(hits)
check_open E1 "$W/calls" "open Weather" "Weather" "weather"
[[ $(hits) -eq $h0 ]] && pass "open Weather: no connection was made to the proxy (no web search)" || fail "open Weather made $(( $(hits) - h0 )) web connection(s)"
# The counter itself works: a real question about the weather does reach for the web.
h0=$(hits); ask E1 "what is the weather in Paris today"
[[ $(hits) -gt $h0 ]] && pass "(control) a question about the weather does make web connections, so the counter sees them" \
  || fail "(control) the weather question made no connection: the proxy counter would not see a search"

echo "not exactly one: nothing is launched, the model path (or the file route) is used"
for goal in "open notepad" "open brave" "open fire" "open zzz-no-such-app" "open file" "open firefox?" "open the door" \
            "open ~/notes" "open README" "open Firefox and then tell me a joke"; do
  r0=$(recorded); c0=$(calls "$W/calls")
  ask E1 "$goal"
  [[ $(recorded) -eq $r0 ]] && pass "$goal: the recorder did not run" || fail "$goal: an app was launched"
  [[ $(( $(calls "$W/calls") - c0 )) -gt 0 ]] && pass "$goal: the model was asked (the normal path)" || fail "$goal: no model call, so it took a shortcut"
done

echo "switch to an open window"
r0=$(recorded); c0=$(calls "$W/calls"); : >"$W/focused"
ask E1 "switch to firefox"
[[ $(( $(calls "$W/calls") - c0 )) -eq 0 ]] && pass "switch to firefox: 0 model calls" || fail "switch to firefox: the model was asked"
[[ "$(cat "$W/focused")" == *address:0xaaa1* && $(wc -l <"$W/focused" | tr -d ' ') -eq 1 ]] && pass "exactly one focus, of the one firefox window" || fail "firefox window not focused once: $(cat "$W/focused")"
completed && dispatched && pass "and the goal ended completed, dispatched" || fail "switch to firefox: not completed/dispatched"
[[ "$(result_of)" == "Requested a switch to firefox: one." ]] && pass "and says it requested the switch" || fail "switch said: $(result_of)"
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

echo "ask-all: it asks first, nothing is launched"
r0=$(recorded)
ask E3 "open calculator"
[[ $(recorded) -eq $r0 ]] && pass "ask-all: the recorder did not run" || fail "ask-all: an app was launched without a yes"
[[ $RC -ne 0 ]] && pass "ask-all: the ask did not end as done (exit $RC)" || fail "ask-all: the ask ended as done: $OUT"

echo "private mode: the same exact open, no use counter"
check_open E2 "$W/calls-priv" "open Weather" "Weather" "weather"
[[ ! -e "$W/s2/find-launch.json" ]] && pass "private: no use counter written" || fail "private mode wrote a use counter"
[[ -s "$W/s1/find-launch.json" ]] && pass "(control) outside private mode the use counter is written" || fail "(control) no use counter outside private mode"

hermetic_check || fails=$((fails + 1))
echo
[[ $fails -eq 0 ]] && echo "open.sh: all passed" || { echo "open.sh: $fails failed"; hermetic_diag "$W" "open.sh"; exit 1; }
