#!/usr/bin/env bash
# End-to-end "show me where" and point ask, hermetic: the real daemon and
# friday-ctl, the fake model (fake_model.py) as the only AI provider, a fake
# `hyprctl` for the window in front and a fixed control list in a file (the
# daemon's debug-build test source, FRIDAY_TEST_CONTROLS; a release build has
# none). No network, no desktop, no accessibility bus. It requires:
#   - `friday-ctl where "<label>"` finds a control by its name, with its
#     bounds and a reason, and asks no model;
#   - a question the names don't settle asks the model, which is shown the
#     control names (never a password field's) and answers with an id;
#   - a label nothing has, and a password field the question names, come back
#     as found:false with a plain sentence (this test's source hands over a
#     password-role control, so it says "looks like a password"; the real AT-SPI
#     and UI Automation sources drop password fields before listing, so there
#     the question finds nothing and says "Couldn't find": fixture-linux.sh);
#   - a point ask answers and carries the `anchor` (where the control is);
#     pointing at a password field sends nothing;
#   - a private window, `friday panic`, private mode (no local model) and the
#     switch refuse before anything reaches the model, in plain words, and no
#     file holds a canary planted in a private window's control name.
#
# Usage: tests/e2e/show-me.sh [bin-dir]   (default target/debug; Linux only)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
DAEMON_BIN="$BIN/friday-linux-daemon"
CTL_BIN="$BIN/friday-ctl"
if [[ ! -x "$DAEMON_BIN" || ! -x "$CTL_BIN" ]]; then
  echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2
  exit 2
fi
PY=$(command -v python3 || command -v python)

W=$(mktemp -d)
source tests/e2e/hermetic.sh
hermetic_setup "$W"
FAKE="" DAEMON=""
cleanup() { kill $DAEMON $FAKE 2>/dev/null || true; wait 2>/dev/null || true; }
trap cleanup EXIT
fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

: >"$W/model.log"
"$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" &
FAKE=$!
for _ in $(seq 900); do [[ -s "$W/port" ]] && break; kill -0 "$FAKE" 2>/dev/null || break; sleep 0.1; done
[[ -s "$W/port" ]] || { echo "the fake model never gave a port" >&2; exit 1; }
PORT=$(cat "$W/port")

CANARY="zqshowmecanary"
# The window's controls (the daemon's test source reads this file each time).
cat >"$W/controls.json" <<EOF
{"controls": [
  {"path": "0/1", "role": "Button", "name": "Open", "parent": "Toolbar", "bounds": {"x": 10, "y": 50, "width": 80, "height": 24}},
  {"path": "0/2", "role": "Button", "name": "Save", "parent": "Toolbar", "bounds": {"x": 100, "y": 50, "width": 80, "height": 24}},
  {"path": "0/3", "role": "ToggleButton", "name": "Dark style", "parent": "Appearance", "bounds": {"x": 200, "y": 50, "width": 120, "height": 24}},
  {"path": "0/4", "role": "Button", "name": "Share $CANARY", "parent": "Toolbar", "bounds": {"x": 330, "y": 50, "width": 80, "height": 24}},
  {"path": "0/5", "role": "PasswordText", "name": "Master passphrase", "parent": "Login", "bounds": {"x": 420, "y": 50, "width": 160, "height": 24}}
 ],
 "points": [
  {"text": "Pointed at: Button: Save\nInside: ToolBar: Main", "bounds": {"x": 100, "y": 50, "width": 80, "height": 24}},
  {"text": "never read", "secret": true, "bounds": {"x": 420, "y": 50, "width": 160, "height": 24}}
 ]}
EOF
# The window in front, as `hyprctl -j activewindow` says it (rewritten per scenario).
mkdir -p "$W/bin" "$W/xdg" "$W/config/friday"
window() { printf '{"class":"%s","title":"%s","at":[0,0],"size":[800,600]}' "$1" "$2" >"$W/window.json"; }
window gedit notes.txt
printf '#!/bin/sh\ncat "%s/window.json"\n' "$W" >"$W/bin/hyprctl"
chmod +x "$W/bin/hyprctl"

env_=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u NIRI_SOCKET
  PATH="$W/bin:$PATH" HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_STATE_HOME="$W/xdg/state"
  XDG_CACHE_HOME="$W/xdg/cache" XDG_DATA_HOME="$W/xdg/data" XDG_RUNTIME_DIR="$W/run"
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0
  FRIDAY_TEST_CONTROLS="$W/controls.json"
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
mkdir -p "$W/home" "$W/run"
"${env_[@]}" "$DAEMON_BIN" >"$W/daemon.log" 2>&1 &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
if grep -q '"status": *"running"' "$W/state.json" 2>/dev/null; then pass "daemon running"
else fail "daemon never reported running"; tail -20 "$W/daemon.log"; exit 1; fi

jget() { "$PY" -c 'import json,sys
o = json.loads(sys.stdin.read())
for k in sys.argv[1].split("."):
    o = o.get(k) if isinstance(o, dict) else None
print("" if o is None else (json.dumps(o, sort_keys=True) if isinstance(o, (dict, list)) else o))' "$1" 2>/dev/null || echo "not json"; }
# Lines the fake model has logged: a scenario that must not reach it leaves this unchanged.
asked() { wc -l <"$W/model.log" 2>/dev/null || echo 0; }
where_() { rc=0; out=$("${env_[@]}" timeout 60 "$CTL_BIN" where --json "$1" 2>/dev/null) || rc=$?; }
point() { rc=0; out=$("${env_[@]}" timeout 60 "$CTL_BIN" context screen --yes --region "$1" --ask "what is this?" 2>/dev/null) || rc=$?; }
PANIC="$W/panic"   # the state folder is the state file's: $W
SAVE='{"height": 24, "width": 80, "x": 100, "y": 50}'

echo "friday where: a name settles it, no model"
before=$(asked)
where_ "save"
if [[ $rc == 0 && $(jget found <<<"$out") == True && $(jget name <<<"$out") == Save \
      && $(jget bounds <<<"$out") == "$SAVE" && -n $(jget reason <<<"$out") ]]; then
  pass "found Save with its bounds and a reason: $(jget reason <<<"$out")"
else fail "where save: rc=$rc out=$out"; fi
[[ $(asked) == "$before" ]] && pass "no model was asked" || fail "a model was asked about a plain name"

echo "friday where: the names don't settle it, the model picks an id"
where_ "where's the night theme"
if [[ $rc == 0 && $(jget name <<<"$out") == "Dark style" && $(jget reason <<<"$out") == "the switch for the dark theme" ]]; then
  pass "found Dark style: $(jget reason <<<"$out")"
else fail "where night theme: rc=$rc out=$out"; fi
prompt=$(tail -n +"$((before + 1))" "$W/model.log")
if [[ "$prompt" == *"Dark style"* && "$prompt" == *"Open"* ]]; then pass "the model was shown the control names"
else fail "the model's prompt held no control names: ${prompt:0:200}"; fi
if [[ "$prompt" == *"Master passphrase"* ]]; then fail "a password field's name went to the model"
else pass "a password field's name never went to the model"; fi
if grep -qF "Dark style" "$W/egress.jsonl" 2>/dev/null; then fail "the egress log holds a control name"
elif [[ -s "$W/egress.jsonl" ]]; then pass "the call is in the egress log (friday sent), without any name"
else fail "no egress log line for the model call"; fi

echo "nothing found, a password field named"
before=$(asked)
where_ "where's the quantum flux"
if [[ $rc == 1 && $(jget found <<<"$out") == False && $(jget reason <<<"$out") == "Couldn't find \"where's the quantum flux\" in gedit." ]]; then
  pass "found:false with a plain sentence"
else fail "missing label: rc=$rc out=$out"; fi
before=$(asked)
where_ "where's the master passphrase"
if [[ $rc == 1 && $(jget reason <<<"$out") == "That field looks like a password or key, so FRIDAY didn't read or send it." ]]; then
  pass "a named password field is said, not read"
else fail "password: rc=$rc out=$out"; fi
[[ $(asked) == "$before" ]] && pass "the model was not asked about it" || fail "the model was asked about a password field"

echo "a point ask"
before=$(asked)
point "110,55 1x1"
if [[ $rc == 0 && $(jget anchor <<<"$out") == "$SAVE" && $(jget response <<<"$out") == FAKE-MODEL-ANSWER* ]]; then
  pass "answered, with the anchor: the control's place"
else fail "point ask: rc=$rc out=$out"; fi
prompt=$(tail -n +"$((before + 1))" "$W/model.log")
if [[ "$prompt" == *"Pointed at: Button: Save"* && "$prompt" != *"Master"* && "$prompt" != *"$CANARY"* ]]; then pass "only the pointed control went to the model, as text"
else fail "point prompt: ${prompt:0:300}"; fi
before=$(asked)
point "430,55 1x1"
if [[ $rc == 1 && "$out" == *"password or key"* ]] || [[ $rc == 1 && "$out" == *"key or password"* ]]; then pass "pointing at a password field is refused in words"
else fail "point at a password field: rc=$rc out=$out"; fi
[[ $(asked) == "$before" ]] && pass "and nothing was sent" || fail "a password field's point reached the model"

echo "a private window"
# A password manager in front, its title and one control name carrying a canary
# that nothing else has seen.
PCANARY="zqprivatecanary"
sed "s/Share $CANARY/Vault $PCANARY/" "$W/controls.json" >"$W/controls.tmp" && mv "$W/controls.tmp" "$W/controls.json"
window org.keepassxc.KeePassXC "$PCANARY.kdbx"
before=$(asked)
where_ "where's the night theme"
if [[ $rc == 1 && $(jget reason <<<"$out") == "This window looks private, so FRIDAY didn't read it and nothing was sent." ]]; then pass "where is refused as private"
else fail "private window, where: rc=$rc out=$out"; fi
point "110,55 1x1"
if [[ $rc == 1 && "$out" == *"private window"* ]]; then pass "a point ask is refused as private"
else fail "private window, point: rc=$rc out=$out"; fi
[[ $(asked) == "$before" ]] && pass "nothing reached the model" || fail "the model was asked about a private window"
kept=$(grep -rlaF "$PCANARY" "$W" 2>/dev/null | grep -v -e "/controls.json" -e "/window.json" || true)
if [[ -z "$kept" ]]; then pass "no file, log or state keeps the private window's canary"
else fail "the private window's canary reached: $kept"; fi
window gedit notes.txt

echo "friday panic"
: >"$PANIC"
before=$(asked)
where_ "save"
[[ $rc == 1 && $(jget reason <<<"$out") == "FRIDAY is stopped by the panic switch (friday panic off to turn it back on)." ]] \
  && pass "where is refused after panic, even for a plain name" || fail "panic, where: rc=$rc out=$out"
point "110,55 1x1"
[[ $rc == 1 && "$out" == *"panic switch"* ]] && pass "a point ask is refused after panic" || fail "panic, point: rc=$rc out=$out"
[[ $(asked) == "$before" ]] && pass "nothing reached the model" || fail "the model was asked after panic"
rm -f "$PANIC"

echo "private mode, no local model"
printf 'FRIDAY_PRIVATE=1\n' >"$W/config/friday/friday.env"
before=$(asked)
where_ "save"
[[ $rc == 0 && $(jget name <<<"$out") == Save ]] && pass "a name that matches still works (nothing is sent)" || fail "private mode, plain name: rc=$rc out=$out"
where_ "where's the night theme"
[[ $rc == 1 && $(jget reason <<<"$out") == "Private mode is on and no local model is set up, so nothing left this computer." ]] \
  && pass "a question that needs a model is refused" || fail "private mode, model: rc=$rc out=$out"
point "110,55 1x1"
[[ $rc == 1 && "$out" == *"no local model"* ]] && pass "a point ask is refused" || fail "private mode, point: rc=$rc out=$out"
[[ $(asked) == "$before" ]] && pass "nothing reached the model" || fail "the model was asked in private mode"
rm -f "$W/config/friday/friday.env"

echo "the switch"
printf 'show-me\n' >"$W/config/friday/features-off"
before=$(asked)
where_ "save"
[[ $rc == 1 && $(jget reason <<<"$out") == "Show me where is turned off (friday feature show-me on)." ]] \
  && pass "switched off: said, nothing read" || fail "switch off: rc=$rc out=$out"
[[ $(asked) == "$before" ]] && pass "nothing reached the model" || fail "the model was asked with the switch off"
rm -f "$W/config/friday/features-off"

if grep -q "panicked" "$W/daemon.log"; then fail "daemon panicked:"; grep -A1 panicked "$W/daemon.log" | head -4
else pass "no panics"; fi

hermetic_check || fails=$((fails + 1))
if (( fails > 0 )); then echo "e2e show-me: $fails failure(s) (logs in $W)"; exit 1; fi
echo "e2e show-me: ok"
