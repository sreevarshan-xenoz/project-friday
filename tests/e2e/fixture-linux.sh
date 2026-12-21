#!/usr/bin/env bash
# End-to-end "show me where", point ask and UI click through the REAL AT-SPI
# path, on the permanent test window (tests/fixtures/friday-fixture-gtk):
# the real daemon and friday-ctl, the fake model as the only AI provider, the
# real AtspiBackend, a real GTK 4 app, and a PRIVATE headless sway that this
# script starts itself.
#
# It runs ONLY in that private compositor: `env -i`, its own runtime dir,
# WLR_BACKENDS=headless, its own session D-Bus and AT-SPI bus. It never
# touches the person's session or sockets, and sends no input events (the
# click is an AT-SPI action). Every program it starts is found again by its
# private XDG_RUNTIME_DIR and killed by exact pid on exit; the run dir is
# removed and a /proc scan confirms nothing is left. Not run in CI (runners
# and AT-SPI under headless sway are fragile): a local script.
#
# The window in front: FRIDAY asks `hyprctl -j activewindow`. This script puts
# a tiny `hyprctl` first on PATH that answers that one question from the
# private sway's own window tree (class, title, pid, place): the window facts
# are real, the accessibility tree is the real AT-SPI one. No daemon code is
# changed for the test.
#
# Needs: sway, dbus-run-session, gdbus, python3 with PyGObject and GTK 4,
# at-spi-bus-launcher; a built daemon and friday-ctl:
#   cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl
# Usage: tests/e2e/fixture-linux.sh [bin-dir]   (default target/debug; Linux)
set -euo pipefail
cd "$(dirname "$0")/../.."
REPO=$PWD

# ---------------------------------------------------------------- the outer half
# Starts the private sway, runs the inner half in a private session bus, cleans up.
if [[ -z "${FIXTURE_W:-}" ]]; then
  BIN="$(cd "${1:-target/debug}" 2>/dev/null && pwd)" || { echo "no bin dir ${1:-target/debug}" >&2; exit 2; }
  [[ -x "$BIN/friday-linux-daemon" && -x "$BIN/friday-ctl" ]] || {
    echo "no daemon/friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl)" >&2; exit 2; }
  for t in sway dbus-run-session gdbus python3; do
    command -v "$t" >/dev/null || { echo "needs $t" >&2; exit 2; }
  done
  python3 -c 'import gi; gi.require_version("Gtk", "4.0")' 2>/dev/null || { echo "needs PyGObject and GTK 4" >&2; exit 2; }
  LAUNCHER=""
  REGISTRYD=""
  for d in /usr/lib /usr/libexec /usr/lib/at-spi2-core; do
    [[ -x "$d/at-spi-bus-launcher" && -z "$LAUNCHER" ]] && LAUNCHER=$d/at-spi-bus-launcher
    [[ -x "$d/at-spi2-registryd" && -z "$REGISTRYD" ]] && REGISTRYD=$d/at-spi2-registryd
  done
  [[ -n "$LAUNCHER" && -n "$REGISTRYD" ]] || { echo "needs at-spi-bus-launcher and at-spi2-registryd" >&2; exit 2; }

  W=$(mktemp -d "${TMPDIR:-/tmp}/friday-fixture.XXXXXX")
  mkdir -m 700 "$W/run" "$W/home" "$W/bin"
  SWAY=""
  # Every process of this run has our private runtime dir in its environment, except sway itself:
  # its environment is unreadable (it holds file capabilities), so its recorded pid is killed too, after
  # checking by its command line that the pid is still ours.
  private_pids() {
    grep -lzxF "XDG_RUNTIME_DIR=$W/run" /proc/[0-9]*/environ 2>/dev/null | sed -e 's|/proc/||' -e 's|/environ||' || true
    if [[ -n "$SWAY" ]] && grep -qaF "$W/sway.conf" "/proc/$SWAY/cmdline" 2>/dev/null; then echo "$SWAY"; fi
  }
  cleanup() {
    trap - EXIT INT TERM
    private_pids | xargs -r kill 2>/dev/null || true
    for _ in $(seq 50); do [[ -z "$(private_pids)" ]] && break; sleep 0.1; done
    private_pids | xargs -r kill -9 2>/dev/null || true
    left=$(private_pids | tr '\n' ' ')
    if [[ -z "${left// /}" ]]; then echo "cleanup: no process of this run is left (/proc scan of $W/run, sway pid ${SWAY:-none})"
    else echo "cleanup: STILL RUNNING: $left"; fi
    rm -rf "$W"
    [[ -e "$W" ]] && echo "cleanup: $W NOT removed" || echo "cleanup: run dir removed"
  }
  trap cleanup EXIT
  trap 'exit 130' INT TERM

  cat >"$W/sway.conf" <<CONF
xwayland disable
default_border none
default_floating_border none
output HEADLESS-1 resolution 1024x768
for_window [app_id="org.example.FridayFixture"] floating enable, move position 100 80
for_window [title="FRIDAY Fixture dialog"] floating enable
CONF
  env -i HOME="$W/home" PATH="$PATH" XDG_RUNTIME_DIR="$W/run" WLR_BACKENDS=headless \
    WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER="${WLR_RENDERER:-pixman}" \
    sway -c "$W/sway.conf" >"$W/sway.log" 2>&1 &
  SWAY=$!
  SOCK="" IPC=""
  for _ in $(seq 100); do
    SOCK=$(cd "$W/run" && ls | grep -E '^wayland-[0-9]+$' | head -1 || true)
    IPC=$(ls "$W"/run/sway-ipc.*.sock 2>/dev/null | head -1 || true)
    [[ -n "$SOCK" && -n "$IPC" ]] && break
    kill -0 "$SWAY" 2>/dev/null || { echo "private sway died:"; cat "$W/sway.log"; exit 1; }
    sleep 0.1
  done
  [[ -n "$SOCK" && -n "$IPC" ]] || { echo "private sway gave no socket"; exit 1; }
  echo "private sway pid=$SWAY socket=$SOCK (run dir under ${TMPDIR:-/tmp}, removed on exit)"

  rc=0
  env -i HOME="$W/home" PATH="$PATH" XDG_RUNTIME_DIR="$W/run" WAYLAND_DISPLAY="$SOCK" SWAYSOCK="$IPC" \
    LANG=C.UTF-8 FIXTURE_W="$W" FIXTURE_BIN="$BIN" FIXTURE_LAUNCHER="$LAUNCHER" FIXTURE_REGISTRYD="$REGISTRYD" \
    dbus-run-session -- bash "$REPO/tests/e2e/fixture-linux.sh" 2>>"$W/bus.log" || rc=$?
  # The bus and the programs it starts on demand are noisy; their words are kept for a failure.
  [[ $rc == 0 ]] || { echo "--- the session bus log (tail):"; tail -n 15 "$W/bus.log"; }
  exit "$rc"
fi

# ---------------------------------------------------------------- the inner half
# Runs inside the private session bus, with only the private environment.
W="$FIXTURE_W"; BIN="$FIXTURE_BIN"
source tests/e2e/hermetic.sh
hermetic_setup "$W"
PY=$(command -v python3)
FAKE="" FAKE2="" DAEMON="" FIXTURE="" FIXTURE3="" LAUNCHER_PID="" REGISTRYD_PID=""
fails=0 gaps=0
# A known failure of FRIDAY itself (not of the test) goes through gap(): shown, counted, never failing the run.
gap() { echo "  GAP  $*"; gaps=$((gaps + 1)); }
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

# The one question FRIDAY asks of the window system, answered from sway's tree.
cat >"$W/bin/hyprctl" <<'SHIM'
#!/usr/bin/env python3
import json, os, subprocess, sys
if "activewindow" not in sys.argv:
    sys.exit(1)
# One line per question FRIDAY asks, so a test can tell when it has read the window (the stale-plan
# cases); the test's own questions say FIXTURE_NO_LOG.
if not os.environ.get("FIXTURE_NO_LOG"):
    with open(os.environ["FIXTURE_W"] + "/hyprctl.calls", "a") as calls:
        calls.write("activewindow\n")
tree = json.loads(subprocess.check_output(["swaymsg", "-t", "get_tree"]))
def focused(n):
    for c in n.get("nodes", []) + n.get("floating_nodes", []):
        r = focused(c)
        if r:
            return r
    return n if n.get("focused") and n.get("pid") else None
n = focused(tree)
if not n:
    print("{}")
    sys.exit(0)
r, w = n["rect"], n["window_rect"]
print(json.dumps({"class": n.get("app_id") or "", "title": n.get("name") or "", "pid": n["pid"],
                  "at": [r["x"] + w["x"], r["y"] + w["y"]], "size": [w["width"], w["height"]]}))
SHIM
chmod +x "$W/bin/hyprctl"
export PATH="$W/bin:$PATH"

kill_mine() { for p in "$@"; do [[ -n "$p" ]] && kill "$p" 2>/dev/null || true; done; }
trap 'kill_mine $DAEMON $FAKE $FAKE2 $FIXTURE $FIXTURE3 $REGISTRYD_PID $LAUNCHER_PID' EXIT

# The AT-SPI bus and its registry, started by hand (not by D-Bus activation: the bus
# there is dbus-broker's, which asks systemd for the registry and there is none).
"$FIXTURE_LAUNCHER" --launch-immediately >"$W/atspi.log" 2>&1 &
LAUNCHER_PID=$!
for _ in $(seq 100); do
  timeout 5 gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.a11y.Bus.GetAddress >/dev/null 2>&1 && break
  sleep 0.1
done
timeout 5 gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.a11y.Bus.GetAddress >/dev/null 2>&1 \
  && pass "private AT-SPI bus up" || { fail "the AT-SPI bus never came up"; cat "$W/atspi.log"; exit 1; }
"$FIXTURE_REGISTRYD" >"$W/registryd.log" 2>&1 &
REGISTRYD_PID=$!

# The fixture window.
LOG="$W/fixture.log"; : >"$LOG"
mkdir -p "$W/xdg/state" "$W/xdg/cache" "$W/xdg/data" "$W/config/friday" "$W/home" "$W/memory"
env FIXTURE_LOG="$LOG" GDK_BACKEND=wayland GSK_RENDERER=cairo GSETTINGS_BACKEND=memory GTK_USE_PORTAL=0 \
  "$PY" tests/fixtures/friday-fixture-gtk/friday_fixture_gtk.py >"$W/fixture.out" 2>&1 &
FIXTURE=$!
win() { hyprctl -j activewindow; }
for _ in $(seq 150); do
  [[ $(win | "$PY" -c 'import json,sys;print(json.load(sys.stdin).get("title",""))') == "FRIDAY Fixture" ]] && break
  kill -0 "$FIXTURE" 2>/dev/null || { echo "the fixture died:"; cat "$W/fixture.out"; exit 1; }
  sleep 0.2
done
echo "window in front: $(win)"
[[ $(win | "$PY" -c 'import json,sys;print(json.load(sys.stdin).get("class",""))') == org.example.FridayFixture ]] \
  && pass "the fixture window is in front" || { fail "no fixture window"; cat "$W/fixture.out"; exit 1; }
# Where the fixture says each control is, inside its window (ground truth, written once mapped).
for _ in $(seq 50); do grep -q '^geometry ' "$LOG" && break; sleep 0.1; done
grep -q '^geometry ' "$LOG" && pass "the fixture reported its own layout" || fail "no layout line from the fixture"

# The daemon, with the fake model, in the private session.
: >"$W/model.log"
"$PY" tests/e2e/fake_model.py "$W/port" "$W/model.log" &
FAKE=$!
for _ in $(seq 300); do [[ -s "$W/port" ]] && break; kill -0 "$FAKE" 2>/dev/null || break; sleep 0.1; done
[[ -s "$W/port" ]] || { echo "the fake model never gave a port" >&2; exit 1; }
PORT=$(cat "$W/port")
env_=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
  HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_STATE_HOME="$W/xdg/state"
  XDG_CACHE_HOME="$W/xdg/cache" XDG_DATA_HOME="$W/xdg/data"
  FRIDAY_STATE_FILE="$W/state.json" FRIDAY_MEMORY_DIR="$W/memory" FRIDAY_LISTEN=127.0.0.1:0
  LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$PORT/v1")
"${env_[@]}" "$BIN/friday-linux-daemon" >"$W/daemon.log" 2>&1 &
DAEMON=$!
for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && break; sleep 0.5; done
grep -q '"status": *"running"' "$W/state.json" 2>/dev/null && pass "daemon running" \
  || { fail "daemon never reported running"; tail -20 "$W/daemon.log"; exit 1; }

jget() { "$PY" -I -c 'import json,sys
o = json.loads(sys.stdin.read())
for k in sys.argv[1].split("."):
    o = o.get(k) if isinstance(o, dict) else None
print("" if o is None else (json.dumps(o, sort_keys=True) if isinstance(o, (dict, list)) else o))' "$1" 2>/dev/null || echo "not json"; }
asked() { wc -l <"$W/model.log" 2>/dev/null || echo 0; }
where_() { rc=0; out=$("${env_[@]}" timeout 60 "$BIN/friday-ctl" where --json "$1" 2>/dev/null) || rc=$?; }
point() { rc=0; out=$("${env_[@]}" timeout 60 "$BIN/friday-ctl" context screen --yes --region "$1" --ask "what is this?" 2>/dev/null) || rc=$?; }
clicks() { grep -c '^click ' "$LOG" || true; }
# A UI click, the way a routine step does it (friday-ctl runs the real UiAdapter).
RT="$W/xdg/data/friday/routines"; mkdir -p "$RT"
ui_click() {   # <app> <label>
  printf '{"name":"fx","goal":"fixture","steps":[{"verb":"ui_click","params":{"app":"%s","label":"%s"}}]}' "$1" "$2" >"$RT/fx.json"
  rc=0; out=$("${env_[@]}" timeout 60 "$BIN/friday-ctl" routine run fx 2>&1) || rc=$?
}
# Where the fixture put a control inside its window ("x y w h"), and the window's own place.
geom() { sed -n 's/^geometry //p' "$LOG" | head -1 | "$PY" -I -c 'import json,sys;g=json.load(sys.stdin)[sys.argv[1]];print(*[round(v) for v in g])' "$1"; }
read -r wx wy ww wh < <(win | "$PY" -I -c 'import json,sys;w=json.load(sys.stdin);print(*w["at"],*w["size"])')

echo "friday where: a name settles it, no model, real bounds"
before=$(asked)
where_ "export as pdf"
if [[ $rc == 0 && $(jget found <<<"$out") == True && $(jget name <<<"$out") == "Export as PDF" && -n $(jget reason <<<"$out") ]]; then
  pass "found Export as PDF: $(jget reason <<<"$out")"
else fail "where export as pdf: rc=$rc out=$out"; fi
bx=$(jget bounds.x <<<"$out"); by=$(jget bounds.y <<<"$out"); bw=$(jget bounds.width <<<"$out"); bh=$(jget bounds.height <<<"$out")
if [[ "$bx" =~ ^-?[0-9]+$ && "$bw" =~ ^[0-9]+$ ]] && (( bw > 0 && bh > 0 && bx >= wx && by >= wy && bx + bw <= wx + ww && by + bh <= wy + wh )); then
  pass "bounds ($bx,$by ${bw}x${bh}) lie inside the window ($wx,$wy ${ww}x${wh})"
else fail "bounds not inside the window: $(jget bounds <<<"$out") window $wx,$wy ${ww}x${wh}"; fi
read -r gx gy gw gh < <(geom export)
if (( bx - wx - gx > -4 && bx - wx - gx < 4 && by - wy - gy > -4 && by - wy - gy < 4 && bw - gw > -4 && bw - gw < 4 && bh - gh > -4 && bh - gh < 4 )); then
  pass "and agree with where GTK says the button is (within 3 px)"
else fail "bounds ($bx,$by ${bw}x${bh}) differ from GTK's own ($((wx + gx)),$((wy + gy)) ${gw}x${gh})"; fi
[[ $(asked) == "$before" ]] && pass "no model was asked" || fail "a model was asked about a plain name"
where_ "save"
[[ $rc == 0 && $(jget name <<<"$out") == Save ]] && pass "found Save" || fail "where save: rc=$rc out=$out"
SAVE_X=$(jget bounds.x <<<"$out"); SAVE_Y=$(jget bounds.y <<<"$out")
SAVE_W=$(jget bounds.width <<<"$out"); SAVE_H=$(jget bounds.height <<<"$out")

echo "the same label twice is not guessed"
before=$(asked)
where_ "where's apply"
if [[ $rc == 1 && $(jget found <<<"$out") == False ]]; then pass "no guess: found:false ($(jget reason <<<"$out"))"
else fail "ambiguous apply: rc=$rc out=$out"; fi
prompt=$(tail -n +"$((before + 1))" "$W/model.log")
# (the fake model's log holds the prompt as JSON, so its quotes are \")
if [[ "$prompt" == *'Button: \"Apply\" (in \"Left panel\")'* && "$prompt" == *'Button: \"Apply\" (in \"Right panel\")'* ]]; then
  pass "the model was shown both Apply buttons, each with the panel it sits in"
else fail "the model's prompt did not hold both Apply buttons: $(grep -o 'Controls:.*' <<<"$prompt" | head -c 700)"; fi

echo "what is not offered"
where_ "where's the disabled action"
if [[ $(jget name <<<"$out") == "Disabled action" ]]; then fail "a disabled button is offered by where (found, bounds $(jget bounds <<<"$out"))"
else pass "the disabled button is not offered ($(jget reason <<<"$out"))"; fi
where_ "where's the master passphrase"
# The adapter drops a password field before it is listed, so there is nothing to name: not found.
if [[ $rc == 1 && $(jget found <<<"$out") == False ]]; then pass "the password entry is not found (it is never listed): $(jget reason <<<"$out")"
else fail "password: rc=$rc out=$out"; fi
all_prompts=$(cat "$W/model.log")
if [[ "$all_prompts" == *"Master passphrase"* ]]; then fail "the password entry's name went to the model"
else pass "the password entry's name never went to the model"; fi
if [[ "$all_prompts" == *'\"Search\"'* ]]; then fail "a text entry was listed to the model"
else pass "no text entry was listed to the model"; fi
if [[ "$all_prompts" == *'Button: \"\"'* ]]; then fail "a nameless button was listed"
else pass "the nameless button was not listed"; fi

echo "a point ask"
before=$(asked)
point "$((SAVE_X + SAVE_W / 2)),$((SAVE_Y + SAVE_H / 2)) 1x1"
if [[ $rc == 0 && $(jget response <<<"$out") == FAKE-MODEL-ANSWER* ]]; then pass "answered"; else fail "point at Save: rc=$rc out=$out"; fi
prompt=$(tail -n +"$((before + 1))" "$W/model.log")
if [[ "$prompt" == *"Pointed at: Button: Save"* && "$prompt" != *"Master"* ]]; then pass "the pointed control went to the model as text: Button: Save"
else fail "point prompt: ${prompt:0:300}"; fi
read -r px py pw ph < <(jget anchor <<<"$out" | "$PY" -I -c 'import json,sys;a=json.loads(sys.stdin.read() or "{}");print(a.get("x",""),a.get("y",""),a.get("width",""),a.get("height",""))')
[[ "$px $py $pw $ph" == "$SAVE_X $SAVE_Y $SAVE_W $SAVE_H" ]] && pass "the anchor is the Save button's place" || fail "anchor: $px $py $pw $ph vs $SAVE_X $SAVE_Y $SAVE_W $SAVE_H"
read -r sx sy sw sh < <(geom master-passphrase)
before=$(asked)
point "$((wx + sx + sw / 2)),$((wy + sy + sh / 2)) 1x1"
if [[ $rc == 1 && "$out" == *"key or password"* ]]; then pass "pointing at the password entry is refused in words"
else fail "point at the password entry: rc=$rc out=$out"; fi
[[ $(asked) == "$before" ]] && pass "and nothing was sent" || fail "the password entry's point reached the model"

echo "a real click (AT-SPI action)"
# A GTK 4 button has a "click" action (GTK 4.2x; older GTK 4 had none, and then FRIDAY says so in words).
n=$(clicks)
ui_click friday-fixture "Save"
for _ in $(seq 30); do [[ $(clicks) == "$n" ]] || break; sleep 0.1; done   # GTK 4 runs the action from an idle callback
if [[ $rc == 0 && $(clicks) == $((n + 1)) && "$(grep '^click ' "$LOG" | tail -n 1)" == "click save" ]]; then pass "a click on a GTK 4 button arrived in the fixture's log (a real AT-SPI action)"
else fail "ui_click on the GTK 4 fixture: rc=$rc out=${out:0:200}"; fi
# A label is on screen but has nothing to press: said in words, nothing clicked.
n=$(clicks)
ui_click friday-fixture "last:"
if [[ $rc != 0 && "$out" == *"no way to press"* && $(clicks) == "$n" ]]; then pass "a label is refused in words and not clicked: ${out:0:110}"
else fail "ui_click on a GTK 4 label: rc=$rc out=${out:0:200}"; fi
ui_click friday-fixture "Disabled action"
sleep 0.5
[[ $(clicks) == "$n" ]] && pass "a click on the GTK 4 disabled button did not arrive" || fail "the GTK 4 disabled button's click arrived"
# The GTK 3 twin of the fixture, where a button has an AT-SPI action.
env FIXTURE_LOG="$LOG" GDK_BACKEND=wayland GSETTINGS_BACKEND=memory GTK_USE_PORTAL=0 \
  "$PY" tests/fixtures/friday-fixture-gtk/friday_fixture_gtk3.py >"$W/fixture3.out" 2>&1 &
FIXTURE3=$!
for _ in $(seq 100); do
  [[ $(win | "$PY" -I -c 'import json,sys;print(json.load(sys.stdin).get("class",""))') == org.example.FridayFixture3 ]] && break
  kill -0 "$FIXTURE3" 2>/dev/null || { echo "the GTK 3 fixture died:"; cat "$W/fixture3.out"; exit 1; }
  sleep 0.2
done
n=$(clicks)
ui_click friday-fixture-3 "Save"
if [[ $rc == 0 && $(clicks) == $((n + 1)) && "$(grep '^click ' "$LOG" | tail -n 1)" == "click save" ]]; then pass "a click on Save arrived in the fixture's log (a real AT-SPI action)"
else fail "ui_click on a GTK 3 button does not arrive (rc=$rc): ${out:0:160}"; fi
n=$(clicks)
ui_click friday-fixture-3 "Apply"
[[ $(clicks) == "$n" ]] && pass "Apply (twice in the window) is not clicked: ${out:0:110}" || fail "Apply was clicked though it is in the window twice"
ui_click friday-fixture-3 "Disabled action"
[[ $(clicks) == "$n" ]] && pass "a click on the disabled button did not arrive" || fail "the disabled button's click arrived"
ui_click friday-fixture-3 "Dark mode"
if [[ $rc == 0 && "$(grep '^click ' "$LOG" | tail -n 1)" == "click dark-mode" ]]; then pass "the check box toggles through AT-SPI"
else fail "ui_click on the GTK 3 check box does not arrive (rc=$rc)"; fi
ui_click friday-fixture-3 "Show dialog"
for _ in $(seq 30); do [[ $(win | "$PY" -I -c 'import json,sys;print(json.load(sys.stdin).get("title",""))') == "FRIDAY Fixture dialog" ]] && break; sleep 0.1; done
if [[ $(win | "$PY" -I -c 'import json,sys;print(json.load(sys.stdin).get("title",""))') == "FRIDAY Fixture dialog" ]]; then
  pass "the modal dialog opened and is the window in front"
  ui_click friday-fixture-3 "Cancel"
  [[ $rc == 0 && "$(grep '^click ' "$LOG" | tail -n 1)" == "click cancel" ]] && pass "Cancel arrived and closed the dialog" || fail "Cancel did not arrive (rc=$rc)"
else fail "the dialog did not open (no click arrived)"; fi

# ---------------------------------------------------------------- the stale-plan guard
# The model chooses a click on Save; while it "thinks" (the fake model holds its answer until this script
# lets it go) the screen changes for real: the fixture's own button opens a dialog, renames the window or
# changes a label, pressed through AT-SPI. The guard (#1017) read the window when the model was asked and
# reads it again just before the click. The daemon is the real one, on the real AT-SPI engine; each ask
# gets a fresh fixture window and a daemon with the level and mode the case needs.
echo "the stale-plan guard (#1017): the screen changes while the model is choosing the click"
kill_mine $FIXTURE3; FIXTURE3=""
HOLD="$W/hold"; SLOG="$W/stale-model.log"; CALLS="$W/hyprctl.calls"; AUDIT="$W/actions.jsonl"; : >"$SLOG"
FAKE_MODEL_HOLD="$HOLD" "$PY" tests/e2e/fake_model.py "$W/stale-port" "$SLOG" &
FAKE2=$!
for _ in $(seq 300); do [[ -s "$W/stale-port" ]] && break; kill -0 "$FAKE2" 2>/dev/null || break; sleep 0.1; done
[[ -s "$W/stale-port" ]] || { echo "the stale-plan fake model never gave a port" >&2; exit 1; }
SPORT=$(cat "$W/stale-port")
GOAL="click the save button in friday-fixture (stale-e2e)"
TASK="desktop task $GOAL"   # what one yes covers when every step asks (ask-all)
quiet_title() { FIXTURE_NO_LOG=1 hyprctl -j activewindow | "$PY" -I -c 'import json,sys;print(json.load(sys.stdin).get("title",""))'; }

# A fresh daemon on this section's fake model: stale_daemon <name> [VAR=value ...] (the level and mode are
# the daemon's own environment). Its asks and the fixture's clicks go through senv.
stale_daemon() {
  local name=$1; shift
  kill_mine $DAEMON; wait $DAEMON 2>/dev/null || true
  rm -f "$W/state-$name.json"
  senv=(env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy
    HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_STATE_HOME="$W/xdg/state"
    XDG_CACHE_HOME="$W/xdg/cache" XDG_DATA_HOME="$W/xdg/data"
    FRIDAY_STATE_FILE="$W/state-$name.json" FRIDAY_MEMORY_DIR="$W/memory-$name" FRIDAY_LISTEN=127.0.0.1:0
    LLAMACPP_ENABLED=1 LLAMACPP_BASE_URL="http://127.0.0.1:$SPORT/v1"
    HYPRLAND_INSTANCE_SIGNATURE=fixture FRIDAY_UI_ENGINE=atspi FRIDAY_OPENCODE_CLI=off "$@")
  "${senv[@]}" "$BIN/friday-linux-daemon" >"$W/daemon-$name.log" 2>&1 &
  DAEMON=$!
  for _ in $(seq 120); do grep -q '"status": *"running"' "$W/state-$name.json" 2>/dev/null && break; sleep 0.5; done
  grep -q '"status": *"running"' "$W/state-$name.json" 2>/dev/null || { fail "the $name daemon never reported running"; tail -20 "$W/daemon-$name.log"; exit 1; }
}

# A new fixture window (and an empty log), so a case starts from the same screen.
fresh_fixture() {
  kill_mine $FIXTURE; wait $FIXTURE 2>/dev/null || true
  : >"$LOG"
  env FIXTURE_LOG="$LOG" GDK_BACKEND=wayland GSK_RENDERER=cairo GSETTINGS_BACKEND=memory GTK_USE_PORTAL=0 \
    "$PY" tests/fixtures/friday-fixture-gtk/friday_fixture_gtk.py >"$W/fixture.out" 2>&1 &
  FIXTURE=$!
  for _ in $(seq 150); do
    [[ $(quiet_title) == "FRIDAY Fixture" ]] && grep -q '^geometry ' "$LOG" && return 0
    kill -0 "$FIXTURE" 2>/dev/null || { echo "the fixture died:"; cat "$W/fixture.out"; exit 1; }
    sleep 0.2
  done
  fail "no fresh fixture window"; exit 1
}

# Presses one of the fixture's own controls through AT-SPI (the same real path the model's click takes).
fixture_click() { # <label>
  printf '{"name":"fx","goal":"fixture","steps":[{"verb":"ui_click","params":{"app":"friday-fixture","label":"%s"}}]}' "$1" >"$RT/fx.json"
  "${senv[@]}" timeout 60 "$BIN/friday-ctl" routine run fx >/dev/null 2>&1 || true
}

# One ask of the daemon: stale_case <none|dialog|title|harmless> [confirm]. The model is asked to click
# Save; once the guard has read the window as it is then, the screen changes as <change> says, and only
# then the model's answer is let go. Sets rc, out (the last JSON line), prompts (what the model was asked
# during this ask), saves (clicks on Save that reached the fixture) and stops (stale_stop lines added).
stale_case() {
  local change=$1 confirm=${2:-} lines asks stops_before opts=(--wait --json)
  fresh_fixture
  rm -f "$HOLD"; : >"$CALLS"
  lines=$(wc -l <"$SLOG"); asks=$(grep -c "You control the person" "$SLOG" || true)
  stops_before=$(grep -c stale_stop "$AUDIT" 2>/dev/null || true)
  # A yes counts only with the id of the card the daemon issued (the last ask's).
  [[ -n "$confirm" ]] && opts+=(--confirm "$confirm" --confirm-id "${LAST_CARD_ID:-}")
  "${senv[@]}" timeout 90 "$BIN/friday-ctl" goal "${opts[@]}" "$GOAL" >"$W/ask.out" 2>&1 &
  local ask=$!
  for _ in $(seq 200); do [[ $(grep -c "You control the person" "$SLOG" || true) -gt $asks ]] && break; sleep 0.1; done
  # The window is read as the model is asked (the fingerprint to compare with): wait for that read.
  for _ in $(seq 100); do [[ $(wc -l <"$CALLS") -ge 2 ]] && break; sleep 0.1; done
  case $change in
    dialog) fixture_click "Show dialog"
      for _ in $(seq 50); do [[ $(quiet_title) == "FRIDAY Fixture dialog" ]] && break; sleep 0.1; done ;;
    title) fixture_click "Change title"
      for _ in $(seq 50); do [[ $(quiet_title) == "FRIDAY Fixture (renamed)" ]] && break; sleep 0.1; done ;;
    harmless) fixture_click "Open"
      for _ in $(seq 50); do grep -q "^click open" "$LOG" && break; sleep 0.1; done ;;
  esac
  : >"$HOLD"
  rc=0; wait "$ask" || rc=$?
  out=$(tail -n 1 "$W/ask.out")
  LAST_CARD_ID=$(jget needs_confirmation.approval_id <<<"$out")
  prompts=$(tail -n +"$((lines + 1))" "$SLOG")
  sleep 0.3   # a click is an idle callback in GTK: let it land before counting
  saves=$(grep -c '^click save' "$LOG" || true)
  stops=$(( $(grep -c stale_stop "$AUDIT" 2>/dev/null || true) - stops_before ))
  # the shown answer: the result, or the card's text
  said="$(jget result <<<"$out") $(jget error <<<"$out") $(jget needs_confirmation <<<"$out")"
}
asked_n() { grep -c "You control the person" <<<"$prompts" || true; }

# The plain default level: a stopped step plans once more from the new state.
stale_daemon default
echo "(a) nothing changes: the click goes through"
stale_case none
if [[ $rc == 0 && $saves == 1 && $stops == 0 && $(asked_n) == 2 ]]; then
  pass "the click on Save arrived in the fixture's log (baseline equals fresh), nothing was stopped"
else fail "no change: rc=$rc saves=$saves stops=$stops asks=$(asked_n) out=${out:0:200}"; fi

echo "(d) a harmless change (a label's text) does not stop the click"
stale_case harmless
if [[ $rc == 0 && $saves == 1 && $stops == 0 && "$(grep '^click ' "$LOG" | head -n 1)" == "click open" ]]; then
  pass "a label changed to 'last: open' while the model chose; the click on Save still arrived"
else fail "harmless change: rc=$rc saves=$saves stops=$stops log=$(grep '^click ' "$LOG" | tr '\n' ',') out=${out:0:200}"; fi

# A change that matters, at the default level: not clicked, the model is told "not done, look again" (no
# title in it), and plans once more; the answer says the step was stopped.
stale_changed() { # <dialog|title> <what the person sees>
  stale_case "$1"
  if [[ $rc == 0 && $saves == 0 && $stops == 1 && $(asked_n) == 2 ]]; then
    pass "$2: the click on Save did not arrive, one stop was logged, the model was asked a second time"
  else fail "$2: rc=$rc saves=$saves stops=$stops asks=$(asked_n) out=${out:0:200}"; fi
  # The fake model's answer only echoes the request: what the answer is written from is the last prompt.
  last=$(tail -n 1 <<<"$prompts")
  if [[ "$last" == *"ui_click: stopped, the screen changed"* && "$last" != *"ran ok"* ]]; then
    pass "$2: the answer is written from 'stopped, the screen changed', not from a step that 'ran ok'"
  else fail "$2: what the answer was written from: $(grep -o 'What FRIDAY did.*' <<<"$last" | head -c 300)"; fi
  second=$(grep "You control the person" <<<"$prompts" | tail -n 1)
  if [[ "$second" == *"not done: The window changed since I planned this, so I stopped before clicking. Nothing was changed. Look at the window again"* ]]; then
    pass "$2: the second model call got one plain sentence: not done, look again"
  else fail "$2: the second prompt: $(grep -o '1\. ui_click[^"]*' <<<"$second" | head -c 300)"; fi
  if [[ "$prompts" == *"Fixture dialog"* || "$prompts" == *"renamed"* ]]; then fail "$2: a window title went to the model"
  else pass "$2: no window title went to the model"; fi
}
echo "(b) a dialog opens while the model chooses"
stale_changed dialog "a dialog opened"
echo "(c) the window's title changes while the model chooses"
stale_changed title "the title changed"

echo "(e) the switch off (friday feature stale-plan-guard off): the click runs after a dialog opened"
FRIDAY_CLI=("$REPO/packaging/linux/friday")
featenv=(env HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_STATE_HOME="$W/xdg/state" XDG_DATA_HOME="$W/xdg/data")
"${featenv[@]}" bash "${FRIDAY_CLI[@]}" feature stale-plan-guard off >/dev/null 2>&1 || true
grep -qx stale-plan-guard "$W/config/friday/features-off" 2>/dev/null && pass "the CLI wrote the switch off" || fail "friday feature stale-plan-guard off did not write features-off"
stale_case dialog
if [[ $rc == 0 && $saves == 1 && $stops == 0 && $(asked_n) == 2 ]]; then
  pass "with the guard off, the click on Save arrived though a dialog was in front (today's behaviour without the guard)"
else fail "switch off: rc=$rc saves=$saves stops=$stops asks=$(asked_n) out=${out:0:200}"; fi
"${featenv[@]}" bash "${FRIDAY_CLI[@]}" feature stale-plan-guard on >/dev/null 2>&1 || true
grep -qx stale-plan-guard "$W/config/friday/features-off" 2>/dev/null && fail "the switch did not come back on" || pass "the CLI switched it on again"

# Where every step asks (ask-all), a stopped step asks through the card and never runs: one yes covers the
# task (round 1), then the change happens while the model chooses again (round 2).
stale_asks() { # <dialog|title> <title now> <expected sentence> [private]
  stale_case none
  if [[ $rc == 3 && "$said" == *"$TASK"* && $saves == 0 ]]; then pass "ask-all: the task asks first (exit 3), nothing clicked"
  else fail "ask-all round 1: rc=$rc saves=$saves out=${out:0:240}"; fi
  stale_case "$1" "$TASK"
  if [[ $rc == 3 && $saves == 0 && $stops == 1 && $(asked_n) == 1 && "$said" == *"$3 Do it anyway?"* ]]; then
    pass "ask-all, $1: the click did not arrive; the card asks: $3 Do it anyway?"
  else fail "ask-all, $1: rc=$rc saves=$saves stops=$stops asks=$(asked_n) said=${said:0:360}"; fi
  [[ "$prompts" == *"not done"* ]] && fail "ask-all: the model was told to plan again instead of the person being asked" \
    || pass "ask-all: the model was not asked to plan again"
  if [[ -n "${4:-}" ]]; then
    [[ "$said" != *"it was '"* && "$prompts$said" != *"Fixture dialog"* && "$prompts$said" != *"renamed"* ]] \
      && pass "private: no window title in the sentence or in anything sent to the model" \
      || fail "private: a title leaked: ${said:0:300}"
  fi
}
stale_daemon askall FRIDAY_AUTONOMY=ask-all
echo "(b) at ask-all: a dialog opens"
stale_asks dialog "" "The window changed since I planned this (it was 'FRIDAY Fixture', now 'FRIDAY Fixture dialog'), so I stopped before clicking."
echo "(c) at ask-all: the title changes"
stale_asks title "" "The window changed since I planned this (it was 'FRIDAY Fixture', now 'FRIDAY Fixture (renamed)'), so I stopped before clicking."

echo "(f) private mode: no title in the sentence, nothing sent beyond 'not done, look again'"
stale_daemon private FRIDAY_PRIVATE=1
stale_changed dialog "private, a dialog opened"
stale_daemon privateask FRIDAY_PRIVATE=1 FRIDAY_AUTONOMY=ask-all
stale_asks dialog "" "The window changed since I planned this, so I stopped before clicking." private

# ---------------------------------------------------------------- the exact-label fast path
# "click Export as PDF" names one enabled control of the window in front: FRIDAY presses it itself, with
# no model asked at all (not the investigation, not the loop, not the answer). The real daemon, the real
# AT-SPI engine, the same fake model as above, whose log counts every request.
echo "the exact-label fast path: a short click command with no model"
FAST_MS=""
fast_ask() { # <ask> [friday-ctl goal options...]: sets rc, out, said, reqs (model requests), prompts, ms
  local ask=$1 before t0 t1; shift
  [[ -n "${KEEP_WINDOW:-}" ]] || fresh_fixture
  before=$(wc -l <"$SLOG")
  rc=0; t0=$(date +%s%N)
  # A yes (--confirm) counts only with the id of the card the daemon issued (the last ask's).
  [[ " $* " == *" --confirm "* ]] && set -- "$@" --confirm-id "${LAST_CARD_ID:-}"
  "${senv[@]}" timeout 90 "$BIN/friday-ctl" goal --wait --json "$@" "$ask" >"$W/ask.out" 2>&1 || rc=$?
  t1=$(date +%s%N); ms=$(( (t1 - t0) / 1000000 ))
  out=$(tail -n 1 "$W/ask.out")
  LAST_CARD_ID=$(jget needs_confirmation.approval_id <<<"$out")
  reqs=$(( $(wc -l <"$SLOG") - before ))
  prompts=$(tail -n +"$((before + 1))" "$SLOG")
  sleep 0.3   # a click is an idle callback in GTK: let it land before counting
  said="$(jget result <<<"$out") $(jget error <<<"$out") $(jget needs_confirmation <<<"$out")"
}
quiet_class() { FIXTURE_NO_LOG=1 hyprctl -j activewindow | "$PY" -I -c 'import json,sys;print(json.load(sys.stdin).get("class",""))'; }
clicked() { grep -c "^click $1\$" "$LOG" || true; }
no_clicks() { [[ -z "$(grep '^click ' "$LOG" || true)" ]]; }

stale_daemon fast
echo "(1) click Export as PDF: pressed, no model, one plain sentence"
fast_ask "click Export as PDF"
if [[ $rc == 0 && $reqs == 0 && $(clicked export) == 1 && "$(jget result <<<"$out")" == "Clicked Export as PDF." ]]; then
  pass "the click on Export as PDF arrived in the fixture's log; the fake model saw $reqs requests; the answer is 'Clicked Export as PDF.' (${ms} ms end to end, with the process start)"
  FAST_MS=$ms
  echo "  daemon log: $(grep 'exact-label fast path' "$W/daemon-fast.log" | tail -n 1 | sed 's/^.*exact-label fast path: //')"
else fail "click Export as PDF: rc=$rc reqs=$reqs clicks=$(clicked export) out=${out:0:240} first request: ${prompts:0:300}"; fi
fast_ask "press the Save button please"
if [[ $rc == 0 && $reqs == 0 && $(clicked save) == 1 ]]; then pass "'press the Save button please' pressed Save with no model request"
else fail "press Save: rc=$rc reqs=$reqs clicks=$(clicked save) out=${out:0:240}"; fi
# A GTK 4 check box has no press action on the accessibility bus (the adapter says so in words and the
# model is asked); the GTK 3 twin's does, so the toggle is run there.
fast_ask "toggle Dark mode"
last=$(grep '"verb":"ui_click"' "$AUDIT" 2>/dev/null | tail -n 1 | head -c 200)
if [[ $(clicked dark-mode) == 0 && $rc == 0 && $reqs -gt 0 && "$prompts" == *"You control the person"* ]]; then
  gap "toggle Dark mode on the GTK 4 check box is not pressed by the adapter (the model was asked, $reqs requests); last ui_click log line: $last"
  # No safe way to press it exists, so the failure must say so plainly (the model sees it and passes it on).
  [[ "$prompts" == *"I can't press this kind of box from here; click it yourself"* ]] \
    && pass "the failed click says so in words: click it yourself" \
    || fail "the GTK 4 check box failure does not say 'click it yourself': ${prompts:0:300}"
elif [[ $(clicked dark-mode) != 0 ]]; then pass "the GTK 4 check box was toggled after all"
else fail "toggle Dark mode (GTK 4): rc=$rc reqs=$reqs out=${out:0:160}"; fi
kill_mine $FIXTURE; wait $FIXTURE 2>/dev/null || true
: >"$LOG"
env FIXTURE_LOG="$LOG" GDK_BACKEND=wayland GSETTINGS_BACKEND=memory GTK_USE_PORTAL=0 \
  "$PY" tests/fixtures/friday-fixture-gtk/friday_fixture_gtk3.py >"$W/fixture3.out" 2>&1 &
FIXTURE3=$!
for _ in $(seq 100); do
  [[ $(quiet_class) == org.example.FridayFixture3 ]] && break
  kill -0 "$FIXTURE3" 2>/dev/null || { echo "the GTK 3 fixture died:"; cat "$W/fixture3.out"; exit 1; }
  sleep 0.2
done
KEEP_WINDOW=1
fast_ask "toggle Dark mode"
KEEP_WINDOW=""
if [[ $rc == 0 && $reqs == 0 && $(clicked dark-mode) == 1 && "$(jget result <<<"$out")" == "Toggled Dark mode." ]]; then pass "'toggle Dark mode' toggled the GTK 3 check box through AT-SPI, no model request"
else fail "toggle Dark mode (GTK 3): rc=$rc reqs=$reqs clicks=$(clicked dark-mode) out=${out:0:240}"; fi
kill_mine $FIXTURE3; FIXTURE3=""

echo "(2) a label that is not there, twice there, greyed out or a secret goes to the model, and nothing is guessed"
fast_ask "click Apply"
if [[ $rc == 0 && $reqs -gt 0 && "$prompts" == *"You control the person"* ]] && no_clicks; then
  pass "Apply is in the window twice: the model was asked ($reqs requests) and nothing was clicked"
else fail "ambiguous Apply: rc=$rc reqs=$reqs clicks=$(grep -c '^click ' "$LOG" || true) out=${out:0:200}"; fi
# Every "went to the model" case: the daemon succeeded (exit 0), the fake model was asked (more than 0
# requests) and one of them was the desktop loop's, and nothing was clicked.
to_model() { [[ $rc == 0 && $reqs -gt 0 && "$prompts" == *"You control the person"* ]] && no_clicks; }
fast_ask "click Print"
to_model && pass "a label that is not there (Print): the model was asked, nothing clicked" || fail "click Print: rc=$rc reqs=$reqs out=${out:0:160}"
fast_ask "click Disabled action"
to_model && pass "the disabled button is never matched: the model was asked, nothing clicked" || fail "click Disabled action: rc=$rc reqs=$reqs clicks=$(grep -c '^click ' "$LOG" || true)"
# The password entry is dropped by the AT-SPI source itself, so this does not reach the fast path's own
# secret filter; the next case does (a plain button named like a card field, which the source does list).
fast_ask "click Master passphrase"
to_model && pass "the password entry is never matched: the model was asked, nothing clicked" || fail "click Master passphrase: rc=$rc reqs=$reqs"
fast_ask "click Credit card number"
to_model && pass "a listed button with a card field's name is never matched (the fast path's own secret filter): the model was asked, nothing clicked" \
  || fail "click Credit card number: rc=$rc reqs=$reqs clicks=$(clicked card) out=${out:0:160}"
fast_ask "click Save and then close the window"
to_model && pass "a compound ask goes to the model ($reqs requests); Save was not clicked by itself" || fail "compound ask: rc=$rc reqs=$reqs clicks=$(grep -c '^click ' "$LOG" || true)"
fast_ask "what does the Save button do"
[[ $rc == 0 && $reqs -gt 0 && "$prompts" != *"You control the person"* ]] && no_clicks \
  && pass "a question is not a command: the model answered it ($reqs requests), no desktop step, nothing clicked" || fail "question: rc=$rc reqs=$reqs"

echo "(3) the window in front is the one that counts"
fresh_fixture
fixture_click "Show dialog"
for _ in $(seq 50); do [[ $(quiet_title) == "FRIDAY Fixture dialog" ]] && break; sleep 0.1; done
before=$(wc -l <"$SLOG"); n_before=$(clicked save)
rc=0; "${senv[@]}" timeout 90 "$BIN/friday-ctl" goal --wait --json "click Save" >"$W/ask.out" 2>&1 || rc=$?
reqs=$(( $(wc -l <"$SLOG") - before )); sleep 0.3
prompts=$(tail -n +"$((before + 1))" "$SLOG")
[[ $rc == 0 && $reqs -gt 0 && "$prompts" == *"You control the person"* && $(clicked save) == "$n_before" ]] \
  && pass "with the dialog in front, Save (in the window behind) is not matched: the model was asked, Save was not clicked" \
  || fail "dialog in front: rc=$rc reqs=$reqs save clicks $n_before -> $(clicked save)"
# (A main window of 150 or more controls with a dialog hidden past the source's cap is covered by the unit tests in
# desktop_tool.rs and label_fast_path.rs: the GTK fixture has a few dozen controls.)

echo "(4) a label that means send asks first, with the exact click; a yes runs that click"
fast_ask "click Send"
KEEP_WINDOW=1   # the yes is for this window: the click names it
card=$(jget needs_confirmation.action <<<"$out")
if [[ $rc == 3 && "$card" == "desktop ui_click "*'"label":"Send"'* && $reqs == 0 && $(clicked send) == 0 ]]; then
  pass "Send asked first (exit 3): $card; no model request, not clicked"
else fail "click Send: rc=$rc reqs=$reqs clicks=$(clicked send) out=${out:0:300}"; fi
if [[ -n "$card" ]]; then
  fast_ask "click Send" --confirm "$card"
  [[ $rc == 0 && $(clicked send) == 1 ]] && pass "after the yes, exactly that click ran" || fail "confirmed Send: rc=$rc clicks=$(clicked send) out=${out:0:240}"
fi
KEEP_WINDOW=""

echo "(5) the switch off (friday feature exact-label-fast-path off): today's behaviour, the model is asked"
"${featenv[@]}" bash "${FRIDAY_CLI[@]}" feature exact-label-fast-path off >/dev/null 2>&1 || true
grep -qx exact-label-fast-path "$W/config/friday/features-off" 2>/dev/null && pass "the CLI wrote the switch off" || fail "friday feature exact-label-fast-path off did not write features-off"
fast_ask "click Export as PDF"
[[ $rc == 0 && $reqs -gt 0 && "$prompts" == *"You control the person"* && $(clicked export) == 0 ]] \
  && pass "with the switch off the model was asked ($reqs requests) and nothing was clicked by a shortcut" \
  || fail "switch off: reqs=$reqs clicks=$(clicked export) out=${out:0:200}"
"${featenv[@]}" bash "${FRIDAY_CLI[@]}" feature exact-label-fast-path on >/dev/null 2>&1 || true
grep -qx exact-label-fast-path "$W/config/friday/features-off" 2>/dev/null && fail "the switch did not come back on" || pass "the CLI switched it on again"

echo "(6) ask-all: the task asks once, then the hit runs with no model"
stale_daemon fastaskall FRIDAY_AUTONOMY=ask-all
FTASK="desktop task click Export as PDF"
fast_ask "click Export as PDF"
if [[ $rc == 3 && "$said" == *"$FTASK"* && $reqs == 0 && $(clicked export) == 0 ]]; then pass "ask-all asked first (exit 3), no model request, not clicked"
else fail "ask-all round 1: rc=$rc reqs=$reqs clicks=$(clicked export) said=${said:0:240}"; fi
fast_ask "click Export as PDF" --confirm "$FTASK"
if [[ $rc == 0 && $reqs == 0 && $(clicked export) == 1 ]]; then pass "after the yes the click arrived, still no model request"
else fail "ask-all round 2: rc=$rc reqs=$reqs clicks=$(clicked export) out=${out:0:240}"; fi

echo "(7) private mode with no model reachable at all: it still works"
stale_daemon fastoffline FRIDAY_PRIVATE=1 LLAMACPP_BASE_URL=http://127.0.0.1:9/v1
fast_ask "click Export as PDF"
if [[ $rc == 0 && $(clicked export) == 1 && "$(jget result <<<"$out")" == "Clicked Export as PDF." ]]; then
  pass "private mode, the model's address closed: the click arrived and the answer is 'Clicked Export as PDF.' (${ms} ms)"
else fail "private offline: rc=$rc clicks=$(clicked export) out=${out:0:240}"; fi
echo "(8) the default engine (agent-desktop lists this app as its program, python, not as the toolkit's friday-fixture)"
AD=""; [[ -x /usr/lib/friday/agent-desktop ]] && AD=/usr/lib/friday/agent-desktop || AD=$(command -v agent-desktop || true)
if [[ -z "$AD" ]]; then echo "  (skipped: no agent-desktop binary here)"
else
  # FRIDAY_UI_ENGINE empty: no choice made, so the default engine (agent-desktop, as installed) is used.
  stale_daemon fastad FRIDAY_UI_ENGINE= FRIDAY_AGENT_DESKTOP="$AD"
  grep -q "engine: AgentDesktop" "$W/daemon-fastad.log" && pass "the daemon runs on agent-desktop" || fail "the default engine is not agent-desktop: $(grep 'inside-app control engine' "$W/daemon-fastad.log" | tail -n 1)"
  fast_ask "click Export as PDF"
  if [[ $rc == 0 && $reqs == 0 && $(clicked export) == 1 && "$(jget result <<<"$out")" == "Clicked Export as PDF." ]]; then
    pass "agent-desktop pressed Export as PDF with no model request (the app is named as that engine lists it)"
  else fail "default engine: click Export as PDF: rc=$rc reqs=$reqs clicks=$(clicked export) out=${out:0:240}"; fi
  if grep -q "APP_NOT_FOUND" "$W/daemon-fastad.log" "$W/ask.out" 2>/dev/null; then fail "the engine did not know the app's name (APP_NOT_FOUND)"; fi
fi
[[ -n "$FAST_MS" ]] && echo "  fast path latency: the whole ask, friday-ctl start to answer, ${FAST_MS} ms (the match itself is measured by cargo test -p friday-mobile label_fast_path)"
for d in fast fastaskall fastoffline fastad; do
  if grep -q "panicked" "$W/daemon-$d.log" 2>/dev/null; then fail "the $d daemon panicked:"; grep -A1 panicked "$W/daemon-$d.log" | head -4; fi
done

if grep -q "panicked" "$W/daemon.log"; then fail "daemon panicked:"; grep -A1 panicked "$W/daemon.log" | head -4
else pass "no panics"; fi
hermetic_check || fails=$((fails + 1))
if (( fails > 0 )); then echo "e2e fixture-linux: $fails failure(s)"; tail -n 5 "$W/daemon.log"; tail -n 5 "$W/fixture.out"; exit 1; fi
echo "e2e fixture-linux: ok ($gaps known gap(s) in FRIDAY, see GAP lines)"
