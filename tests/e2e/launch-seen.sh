#!/usr/bin/env bash
# End-to-end launch evidence (Linux, I7 in docs/roadmap/friday-live.md section 9), hermetic: the
# real daemon and friday-ctl, a fake model, a made-up menu whose commands only append to a file
# (a recorder, never a real app), and a FAKE Hyprland event socket (tests/e2e/fake_hypr.py) in a
# temp XDG_RUNTIME_DIR: the test releases each window event through a fifo, so nothing is proved
# by a sleep and the real session is never touched. It requires, for each case:
#   - verified: "open Foot" answers at once "Requested the launch of Foot." (dispatched); when the
#     fake socket then shows a new window of foot, the same request says "Foot opened." (verified,
#     with evidence, and an I0 verification line); a window whose title looks like a splash or
#     "Unsplash" decides nothing (no title is read), and one that closes at once still opened,
#   - nothing seen within the bound, a window of ANOTHER app (also one with a similar class, and
#     one that is only the entry's id when it names another class), an app that only raised its
#     old window (an activewindow event, no new window): the answer stays dispatched,
#   - a window that comes after the bound changes nothing, and at rest nobody is connected to the
#     socket (every accept has its close),
#   - a cancel during the wait ends it (the log says so) and the later window changes nothing,
#   - private mode beginning DURING the wait (the marker file, no cancel): the window that comes
#     after says nothing, and the socket is closed when the bound runs out,
#   - a newer launch replaces the older request's watch: the older window is ignored,
#   - evidence-labels off, private mode, and no socket at all: no connection is ever made and the
#     answer is exactly as before (dispatched).
# (A window arriving as the bound runs out, a flood on the socket, the baseline, and a stale
# generation's cancel are unit tests: they need a clock or a table the shell cannot hold.)
# Usage: tests/e2e/launch-seen.sh [bin-dir]   (default target/debug; Linux)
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
HYPR="" FAKE="" D1="" D2="" D3=""
cleanup() { stop_procs $D1 $D2 $D3 $FAKE $HYPR; rm -rf "$W"; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

mkdir -p "$W/share/applications" "$W/bin" "$W/home" "$W/config/friday" "$W/data" "$W/hypr-real"
cat >"$W/bin/recorder" <<'SH'
#!/bin/sh
echo "$1" >>"$FL_W/recorded"
SH
cat >"$W/bin/gtk-launch" <<'SH'
#!/bin/sh
[ "$1" = "--" ] || exit 4
shift
f="$FL_W/share/applications/$1.desktop"
[ -f "$f" ] || exit 3
cmd=$(sed -n 's/^Exec=//p' "$f" | head -n 1 | sed 's/ *%[a-zA-Z]//g')
sh -c "$cmd"
SH
printf '#!/bin/sh\ncase "$*" in "-j clients") echo "[]" ;; *) echo ok ;; esac\n' >"$W/bin/hyprctl"
chmod +x "$W/bin/recorder" "$W/bin/gtk-launch" "$W/bin/hyprctl"
entry() { # <id> <Name> [StartupWMClass]
  printf '[Desktop Entry]\nType=Application\nName=%s\nGenericName=Test app\nExec=%s/bin/recorder %s %%U\n' "$2" "$W" "$1" >"$W/share/applications/$1.desktop"
  [[ -z "${3:-}" ]] || echo "StartupWMClass=$3" >>"$W/share/applications/$1.desktop"
}
entry foot Foot; entry firefox Firefox; entry calculator Calculator; entry files Files org.example.Files
entry notes Notes

# The fake Hyprland socket, shared by the daemons through a directory link in each runtime folder.
mkfifo "$W/ctl"
"$PY" tests/e2e/fake_hypr.py "$W/hypr-real/.socket2.sock" "$W/ctl" "$W/hypr.log" &
HYPR=$!
for _ in $(seq 100); do grep -q ready "$W/hypr.log" 2>/dev/null && break; sleep 0.1; done
grep -q ready "$W/hypr.log" || { echo "the fake event socket never started" >&2; exit 1; }
for r in run1 run2; do mkdir -p "$W/$r/hypr"; chmod 700 "$W/$r"; ln -s "$W/hypr-real" "$W/$r/hypr/e2e"; done
mkdir -p "$W/run3"; chmod 700 "$W/run3"   # no socket at all
release() { printf '%s\n' "$1" >"$W/ctl"; }
accepts() { grep -c '^accept$' "$W/hypr.log" || true; }
closes() { grep -c '^closed$' "$W/hypr.log" || true; }

: >"$W/proxy-none"
DEAD="http://127.0.0.1:9"
FAKE_MODEL_CALL_LOG="$W/calls" "$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" &
FAKE=$!
for _ in $(seq 300); do [[ -s "$W/port" ]] && break; kill -0 "$FAKE" 2>/dev/null || break; sleep 0.1; done
[[ -s "$W/port" ]] || { echo "the fake model never started" >&2; exit 1; }
PORT=$(cat "$W/port")

base_env() { # <state-dir> <runtime-dir>
  echo env -u ALL_PROXY -u all_proxy
  echo "HTTP_PROXY=$DEAD" "HTTPS_PROXY=$DEAD" "http_proxy=$DEAD" "https_proxy=$DEAD" "NO_PROXY=127.0.0.1,localhost" "no_proxy=127.0.0.1,localhost"
  echo "PATH=$W/bin:$W/nobin:/usr/bin:/bin" "FL_W=$W" "HOME=$W/home" "XDG_CONFIG_HOME=$W/config"
  echo "XDG_DATA_HOME=$W/data" "XDG_DATA_DIRS=$W/share" "FRIDAY_TEST_APP_DIRS=$W/share/applications" "XDG_STATE_HOME=$1/xdg-state"
  echo "XDG_RUNTIME_DIR=$2" "HYPRLAND_INSTANCE_SIGNATURE=e2e" "FRIDAY_UI_ENGINE=agent-desktop" "FRIDAY_OPENCODE_CLI=off"
  echo "FRIDAY_STATE_FILE=$1/state.json" "FRIDAY_MEMORY_DIR=$1/memory" "FRIDAY_LISTEN=127.0.0.1:0"
  echo "LLAMACPP_ENABLED=1" "LLAMACPP_BASE_URL=http://127.0.0.1:$PORT/v1" "FRIDAY_LAUNCH_SEEN_SECS=4"
}
mkdir -p "$W/s1" "$W/s2" "$W/s3"
read -r -a E1 <<<"$(base_env "$W/s1" "$W/run1" | tr '\n' ' ')"
read -r -a E2 <<<"$(base_env "$W/s2" "$W/run2" | tr '\n' ' ')"
read -r -a E3 <<<"$(base_env "$W/s3" "$W/run3" | tr '\n' ' ')"
"${E1[@]}" "$DAEMON_BIN" >"$W/daemon1.log" 2>&1 &
D1=$!
"${E2[@]}" FRIDAY_PRIVATE=1 "$DAEMON_BIN" >"$W/daemon2.log" 2>&1 &
D2=$!
"${E3[@]}" "$DAEMON_BIN" >"$W/daemon3.log" 2>&1 &
D3=$!
for s in s1 s2 s3; do
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && break; sleep 0.5; done
  grep -q '"status": *"running"' "$W/$s/state.json" 2>/dev/null && pass "daemon $s running" \
    || { fail "daemon $s never reported running"; tail -20 "$W/daemon1.log"; exit 1; }
done

OUT=""; RC=0; ID=""
ask() { # <env-array-name> <goal>  -> OUT (the one-line json), ID, RC
  local -n e=$1
  RC=0; OUT=$("${e[@]}" timeout 90 "$CTL_BIN" goal --wait --json "$2" 2>&1 | tail -n 1) || RC=$?
  ID=$("$PY" -I -c 'import json,sys; print(json.loads(sys.stdin.read()).get("request_id",""))' <<<"$OUT" 2>/dev/null || true)
}
# field <state-dir> <id> <field>: that request's field in last_goal or recent
field() { "$PY" -I -c 'import json,sys
d=json.load(open(sys.argv[1])); i=sys.argv[2]
for g in [d.get("last_goal") or {}]+d.get("recent",[]):
    if g.get("id")==i:
        print(g.get(sys.argv[3]) or ""); break' "$W/$1/state.json" "$2" "$3"; }
wait_for() { # <seconds> <command...>: until it succeeds, no longer than the deadline
  local n=$(( $1 * 10 )); shift
  for _ in $(seq "$n"); do "$@" && return 0; sleep 0.1; done
  return 1
}
logs() { wc -l <"$W/$1" | tr -d ' '; }
saw() { tail -n +"$(( $2 + 1 ))" "$W/$1" | grep -q "$3"; } # <log> <from-line> <text>
effect_is() { [[ "$(field "$1" "$2" effect)" == "$3" ]]; }

# answered <label> <state-dir> <name>: the ask ended completed, dispatched, at once, as before.
answered() {
  local why=""
  grep -q '"outcome": *"completed"' <<<"$OUT" || why+=" not completed;"
  [[ "$(field "$2" "$ID" effect)" == dispatched ]] || [[ "$(field "$2" "$ID" effect)" =~ ^(started|verified)$ ]] || why+=" no effect;"
  grep -q "Requested the launch of $3\." <<<"$OUT" || [[ "$(field "$2" "$ID" result)" == *"$3"* ]] || why+=" no answer;"
  [[ -z "$why" ]] && pass "$1: completed, \"Requested the launch of $3.\" came from the ask" || { fail "$1:$why"; echo "       $OUT"; }
}
requested() { grep -q "Requested the launch of $1\." <<<"$OUT"; }

echo "a new window of the app: verified, later, for that request"
a0=$(accepts); l0=$(logs daemon1.log)
ask E1 "open Foot"
requested Foot && pass "the ask is answered at once: Requested the launch of Foot." || { fail "answer: $OUT"; }
[[ $(accepts) -eq $((a0 + 1)) ]] && pass "subscribed to the event socket for this launch" || fail "no subscription ($(accepts) accepts)"
release "openwindow>>0xa1,1,foot,zsh"
wait_for 20 effect_is s1 "$ID" verified && pass "then the same request is verified" || fail "never verified: effect=$(field s1 "$ID" effect)"
[[ "$(field s1 "$ID" result)" == "Foot opened." ]] && pass "and says: Foot opened." || fail "said: $(field s1 "$ID" result)"
[[ "$(field s1 "$ID" evidence)" == checked:* ]] && pass "with evidence: $(field s1 "$ID" evidence)" || fail "evidence: $(field s1 "$ID" evidence)"
wait_for 5 saw daemon1.log "$l0" "launch watch: verified" && pass "(the log names no window, only the effect)" || fail "no log line"
wait_for 10 grep -q '"verification"' "$W/s1/timings.jsonl" \
  && pass "the I0 verification stage was written from the window seen" || fail "no verification line in timings.jsonl"
if grep -q 'zsh\|0xa1' "$W/daemon1.log" "$W/s1/state.json"; then fail "a window title or address reached the log or state"; else pass "no window title or address in the log or state.json"; fi
wait_for 5 test "$(closes)" -ge "$(accepts)" && pass "at rest: every connection was closed (nothing listens)" || fail "still connected: $(accepts) accepts, $(closes) closes"

echo "a title decides nothing; a window that closes at once still opened"
ask E1 "open Firefox"
release "openwindow>>0xb1,1,firefox,Unsplash - Starting Splash"
release "closewindow>>0xb1"
wait_for 20 effect_is s1 "$ID" verified && pass "a splash-looking title and an immediate close: verified, opened" || fail "effect=$(field s1 "$ID" effect)"
[[ "$(field s1 "$ID" result)" == "Firefox opened." ]] && pass "and says: Firefox opened." || fail "said: $(field s1 "$ID" result)"

echo "nothing, another app, a similar class, an app that only raised its window: dispatched"
l0=$(logs daemon1.log); ask E1 "open Calculator"
wait_for 20 saw daemon1.log "$l0" "nothing seen" && pass "no window within the bound: nothing seen" || fail "the watch never ended"
effect_is s1 "$ID" dispatched && pass "the answer stays dispatched" || fail "effect=$(field s1 "$ID" effect)"
CALC=$ID
wait_for 5 test "$(closes)" -ge "$(accepts)" && pass "at rest again: nobody is connected" || fail "still connected"
release "openwindow>>0xc1,1,calculator,late"
l0=$(logs daemon1.log); ask E1 "open Files"
release "openwindow>>0xd1,1,foot,zsh"
release "openwindow>>0xd2,1,org.example.Files-extra,x"
release "openwindow>>0xd3,1,files,x"
wait_for 20 saw daemon1.log "$l0" "nothing seen" && effect_is s1 "$ID" dispatched \
  && pass "another app's window, a similar class and a class that is only the id: still dispatched" \
  || fail "effect=$(field s1 "$ID" effect)"
effect_is s1 "$CALC" dispatched && pass "a window after the bound changed nothing for the earlier request" || fail "late window changed $CALC"
l0=$(logs daemon1.log); ask E1 "open Notes"
release "activewindowv2>>0xe1"
wait_for 20 saw daemon1.log "$l0" "nothing seen" && effect_is s1 "$ID" dispatched \
  && pass "an app that only raised its old window (no new window): dispatched" || fail "effect=$(field s1 "$ID" effect)"

echo "a cancel ends the wait at once"
l0=$(logs daemon1.log); ask E1 "open Foot"
"${E1[@]}" "$CTL_BIN" cancel --id "$ID" >/dev/null 2>&1 || true
wait_for 5 saw daemon1.log "$l0" "ended by a cancel" && pass "the cancel ended the watch (no wait for the bound)" || fail "no end after the cancel"
release "openwindow>>0xf1,1,foot,zsh"
l1=$(logs daemon1.log)
wait_for 5 test "$(closes)" -ge "$(accepts)" && effect_is s1 "$ID" dispatched \
  && pass "the window after the cancel changed nothing" || fail "effect=$(field s1 "$ID" effect)"

echo "private mode begins during the wait (the marker only, no cancel)"
l0=$(logs daemon1.log); ask E1 "open Foot"; PRIV=$ID
echo "FRIDAY_PRIVATE=1" >"$W/config/friday/friday.env"
release "openwindow>>0xf0,1,foot,zsh"
wait_for 20 saw daemon1.log "$l0" "nothing seen" && effect_is s1 "$PRIV" dispatched \
  && pass "the window after the marker said nothing (dispatched)" || fail "private flip: effect=$(field s1 "$PRIV" effect)"
rm -f "$W/config/friday/friday.env"
wait_for 5 test "$(closes)" -ge "$(accepts)" && pass "and the socket was closed" || fail "still connected after private"

echo "a newer launch replaces the older watch"
ask E1 "open Foot"; FOOT=$ID
ask E1 "open Files"; FILES=$ID
release "openwindow>>0xf2,1,foot,zsh"
release "openwindow>>0xf3,1,org.example.Files,docs"
wait_for 20 effect_is s1 "$FILES" verified && pass "the newer request is verified by its own window" || fail "files effect=$(field s1 "$FILES" effect)"
effect_is s1 "$FOOT" dispatched && pass "the older request's window was ignored" || fail "older effect=$(field s1 "$FOOT" effect)"

echo "evidence-labels off: exactly as before"
echo evidence-labels >"$W/config/friday/features-off"
a0=$(accepts); ask E1 "open Foot"
release "openwindow>>0x101,1,foot,zsh"
[[ $(accepts) -eq $a0 ]] && requested Foot && pass "switch off: no connection, Requested the launch of Foot." || fail "switch off: $(accepts) vs $a0: $OUT"
rm -f "$W/config/friday/features-off"

echo "private mode: nothing about windows is watched"
a0=$(accepts); ask E2 "open Foot"
release "openwindow>>0x102,1,foot,zsh"
[[ $(accepts) -eq $a0 ]] && requested Foot && effect_is s2 "$ID" dispatched \
  && pass "private: no connection, dispatched" || fail "private: $(accepts) vs $a0, effect=$(field s2 "$ID" effect)"

echo "no Hyprland: silently as before"
a0=$(accepts); ask E3 "open Foot"
[[ $(accepts) -eq $a0 ]] && requested Foot && effect_is s3 "$ID" dispatched \
  && pass "no socket: dispatched, no connection" || fail "no socket: effect=$(field s3 "$ID" effect)"
grep -q "launch watch" "$W/daemon3.log" && fail "no socket: the watch logged" || pass "and no watch line in its log"

[[ "$(wc -l <"$W/recorded" | tr -d ' ')" -gt 0 ]] && pass "(control) the recorder ran for every launch: no real app was started" || fail "(control) recorder never ran"
hermetic_check || fails=$((fails + 1))
echo
[[ $fails -eq 0 ]] && echo "launch-seen.sh: all passed" || { echo "launch-seen.sh: $fails failed"; hermetic_diag "$W" "launch-seen.sh"; exit 1; }
