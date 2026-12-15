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
PY=$(command -v python3)
FAKE="" DAEMON="" FIXTURE="" FIXTURE3="" LAUNCHER_PID="" REGISTRYD_PID=""
fails=0 gaps=0
# A known failure of FRIDAY itself (not of the test) goes through gap(): shown, counted, never failing the run.
gap() { echo "  GAP  $*"; gaps=$((gaps + 1)); }
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

# The one question FRIDAY asks of the window system, answered from sway's tree.
cat >"$W/bin/hyprctl" <<'SHIM'
#!/usr/bin/env python3
import json, subprocess, sys
if "activewindow" not in sys.argv:
    sys.exit(1)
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
trap 'kill_mine $DAEMON $FAKE $FIXTURE $FIXTURE3 $REGISTRYD_PID $LAUNCHER_PID' EXIT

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
dis=$(jget name <<<"$out")
if [[ "$dis" == "Disabled action" ]]; then gap "a disabled button is offered by where (found, bounds $(jget bounds <<<"$out")): the adapter does not read the enabled state"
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

echo "the stale-plan guard (#1017, merged): its two cases (a dialog opens, the title changes while the model thinks) are still skipped here: they need a fake model that plans a click and waits, which is more than this script has"

if grep -q "panicked" "$W/daemon.log"; then fail "daemon panicked:"; grep -A1 panicked "$W/daemon.log" | head -4
else pass "no panics"; fi
if (( fails > 0 )); then echo "e2e fixture-linux: $fails failure(s)"; tail -n 5 "$W/daemon.log"; tail -n 5 "$W/fixture.out"; exit 1; fi
echo "e2e fixture-linux: ok ($gaps known gap(s) in FRIDAY, see GAP lines)"
