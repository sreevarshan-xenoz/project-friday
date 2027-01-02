#!/usr/bin/env bash
# Load the desktop shells under headless sway and require each to load with no
# QML errors (a missing submodule and a missing Qt module once kept one from
# drawing anything):
#   - FRIDAY Shell (packaging/linux/shell), the default desktop: also opens
#     every drawer over IPC and sends a FRIDAY answer as a notification.
#   - The vendored Dots-Hyprland "ii" shell, still offered by the installer.
# Screenshots go to $WORK/shell/*.png.
source "$(dirname "$0")/lib.sh"
need sway qs grim || { skip "desktop shells (need sway, quickshell, grim)"; exit 0; }

W="$WORK/shell"; rm -rf "$W"; mkdir -p "$W/run"
export XDG_RUNTIME_DIR="$W/run" LANG=C.UTF-8
# A camera is a file here (the tour offers face unlock when one exists).
export FRIDAY_VIDEO_DEVS="$W/video0" FRIDAY_FACE_PAM="$W/no-face-pam"
# tourup: wait (up to 5 s) for the tour to show, once its checks are done.
tourup() { local i; for i in $(seq 25); do [[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 0 ]] && return 0; sleep 0.2; done; return 1; }
# ipcwait WANT ARGS...: poll an IPC call (every 0.5 s, up to 20 s) until it
# answers WANT (a file the shell reads can land before its reader has loaded);
# true when it did. The last answer is left in $IPCGOT for the failure message.
ipcwait() { local want="$1" i; shift; IPCGOT=""; for i in $(seq 40); do IPCGOT=$(timeout 10 qs -p "$FS" ipc call "$@" 2>/dev/null); [[ "$IPCGOT" == "$want" ]] && return 0; sleep 0.5; done; return 1; }
# A stand-in friday for the shell: the app-bundles switch is on while
# $W/bundles-on exists (the tour then offers app bundles).
mkdir -p "$W/bin"
printf '#!/bin/sh\n[ "$*" = "feature app-bundles status" ] && { [ -e "%s/bundles-on" ] && echo "app-bundles: on" || echo "app-bundles: off"; }\n[ "$*" = "agents held --json" ] && cat "%s/held.json"\n[ "$*" = "agents allow --list" ] && echo "1  git push origin *"\nexit 0\n' "$W" "$W" >"$W/bin/friday"
chmod +x "$W/bin/friday"; export PATH="$W/bin:$PATH"
chmod 700 "$XDG_RUNTIME_DIR"

printf 'output HEADLESS-1 resolution 1600x900\n' >"$W/sway.conf"
# Arch's sway carries a file capability (cap_sys_nice). In a container whose
# bounding set lacks it (Docker's default, e.g. CI) exec fails with "Operation
# not permitted". A plain copy drops the capability; headless sway doesn't
# need it.
cp "$(command -v sway)" "$W/sway"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 LIBSEAT_BACKEND=noop \
  "$W/sway" -c "$W/sway.conf" >"$W/sway.log" 2>&1 &
SWAY=$!
QS=""
trap 'kill $QS $SWAY 2>/dev/null; wait 2>/dev/null' EXIT
for _ in $(seq 40); do compgen -G "$XDG_RUNTIME_DIR/wayland-*" >/dev/null && break; sleep 0.25; done
sock=$(compgen -G "$XDG_RUNTIME_DIR/wayland-?" | head -n1)
if [[ -z "$sock" ]]; then fail "headless sway did not start (see $W/sway.log)"; finish; exit; fi
export WAYLAND_DISPLAY="$(basename "$sock")" QT_QPA_PLATFORM=wayland

# fresh_home <name>: an empty home with a FRIDAY state.json mid-goal.
fresh_home() {
  export HOME="$W/$1/home" XDG_STATE_HOME="$W/$1/home/.local/state"
  unset XDG_CONFIG_HOME
  mkdir -p "$HOME/.config" "$XDG_STATE_HOME/friday"
  echo '{"status":"running","current":{"active":true,"goal":"smoke test","phase":"plan","partial":"The answer is arriving word by word: E0308 means the types don'"'"'t match"},"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}' \
    >"$XDG_STATE_HOME/friday/state.json"
}

# check_log <label> <log> [strict]: the shell loaded and logged no QML
# errors. strict (our own code) also rejects binding loops.
check_log() {
  if grep -q "Failed to load configuration" "$2"; then
    fail "$1 failed to load:"
    grep -E "caused by" "$2" | tail -n 4 | sed 's/^/      /'
  else
    pass "$1 loaded"
  fi
  local errs pat="TypeError|ReferenceError|Unable to assign|is not a type|unavailable"
  [[ "${3:-}" == strict ]] && pat="$pat|Binding loop|Cannot override"
  errs=$(grep -E "$pat" "$2" \
    | sed 's/\x1b\[[0-9;]*m//g' | sort | uniq -c || true)
  if [[ -n "$errs" ]]; then fail "$1: QML errors in the log:"; sed 's/^/      /' <<<"$errs"
  else pass "$1: no QML type or binding errors"; fi
}

notify() {
  [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && need notify-send || return 1
  timeout 5 notify-send -a FRIDAY "FRIDAY check" "notification popup test"
}

echo "FRIDAY Shell"
fresh_home friday
FS="$REPO_ROOT/packaging/linux/shell"
# The Neon sound set is on (friday sounds neon); pw-play only notes what it played.
mkdir -p "$HOME/.config/friday"; echo neon >"$HOME/.config/friday/sounds"
printf '#!/bin/sh\necho "$*" >>"%s/pwplay.log"\n' "$W" >"$W/bin/pw-play"; chmod +x "$W/bin/pw-play"
qs -p "$FS" >"$W/friday.log" 2>&1 &
QS=$!
sleep "${SHELL_WAIT:-12}"
if notify; then pass "notification accepted by FRIDAY Shell"; sleep 2
else skip "notification popup (no D-Bus session; run under dbus-run-session)"; fi
grim "$W/friday-bar.png" 2>/dev/null || true
# Workspaces off Hyprland come from the ext-workspace protocol (as on niri):
# sway has it, so its active workspace shows as a core-red blade (the default palette) in the aperture ring.
if [[ -s "$W/friday-bar.png" ]] && need python3; then
  n=$(python3 "$(dirname "$0")/png_colour.py" "$W/friday-bar.png" "#d42d51" "668,8,734,44" 2>/dev/null || echo 0)
  if (( n > 40 )); then pass "workspaces show off Hyprland (ext-workspace, as on niri)"
  else fail "no workspace pill off Hyprland ($n core-red px in the aperture ring)"; fi
fi
for d in friday control calendar launcher session; do
  if timeout 10 qs -p "$FS" ipc call shell open "$d" >/dev/null 2>&1; then
    sleep 1.5; grim "$W/friday-$d.png" 2>/dev/null || true; pass "drawer opens over IPC: $d"
  else
    fail "drawer did not open over IPC: $d"
  fi
done
timeout 10 qs -p "$FS" ipc call shell close >/dev/null 2>&1 || true
sleep 0.5
snd=$(cat "$W/pwplay.log" 2>/dev/null || true)
if [[ "$snd" == *open.oga* && "$snd" == *close.oga* && $(grep -c open.oga <<<"$snd") == 1 ]]; then
  pass "neon sounds: a drawer opening and closing (one each, none going drawer to drawer)"
else fail "neon sounds: drawer sounds were: ${snd:-none}"; fi
if [[ "$snd" == *notify.oga* ]]; then fail "neon sounds: FRIDAY's own notification played a sound"
else pass "neon sounds: FRIDAY's own notification is quiet"; fi
# Only when FRIDAY Shell is the notification server here (not another daemon
# on a desktop's own session bus).
owner=$(timeout 5 gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
  --method org.freedesktop.DBus.GetConnectionUnixProcessID org.freedesktop.Notifications 2>/dev/null | sed -n 's/.*uint32 \([0-9]*\).*/\1/p' || true)
if [[ -n "$owner" && "$owner" == "$QS" ]] && timeout 5 notify-send -a Firefox "Download done" "file.zip" 2>/dev/null; then
  sleep 1
  if grep -q notify.oga "$W/pwplay.log" 2>/dev/null; then pass "neon sounds: another app's notification plays one"
  else fail "neon sounds: no sound for another app's notification (played: $(tr '\n' ' ' <"$W/pwplay.log" 2>/dev/null))"; fi
else skip "neon sounds for notifications (another notification server owns the bus here)"; fi
# The answer pill, handed an answer the way `friday ask` does.
answer=$'Your disk is mostly **photos** (41 GB) and the package cache (12 GB).\n\n- `~/Pictures`: 41 GB\n- `/var/cache/pacman`: 12 GB\n\nClear the cache with `sudo paccache -r`.'
if timeout 10 qs -p "$FS" ipc call answer present true "What's using my disk?" "$answer" "via OpenCode Zen · 1.4 s" "" "opencode/big-pickle" >/dev/null 2>&1; then
  sleep 1.5; grim "$W/friday-answer.png" 2>/dev/null || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == answer ]] \
    && pass "answer pill shows an answer over IPC" || fail "answer pill did not take the answer"
  [[ "$(timeout 10 qs -p "$FS" ipc call answer codeCount 2>/dev/null)" == 0 ]] \
    && pass "an answer with no code has no Copy code" || fail "Copy code shown with no code"
  timeout 10 qs -p "$FS" ipc call answer present true "Clean the cache" $'Run:\n\n```bash\nsudo paccache -r\n```\n\nThen:\n\n```\nfriday doctor\n```' "" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer codeCount 2>/dev/null)" == 2 ]] \
    && pass "each code block in an answer gets its own Copy" || fail "code blocks not found: $(timeout 10 qs -p "$FS" ipc call answer codeCount 2>/dev/null)"
  timeout 10 qs -p "$FS" ipc call answer listening >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == listening ]] \
    && pass "answer pill shows Listening while Super+Y is held" || fail "answer pill has no listening state"
  timeout 10 qs -p "$FS" ipc call answer dictating >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == listening ]] \
    && pass "answer pill shows Listening while Super+Shift+Y (voice typing) is held" || fail "answer pill has no dictating state"
  timeout 10 qs -p "$FS" ipc call answer receipt "what is this?" "nautilus · a screenshot of the window" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == working ]] \
    && pass "answer pill shows what was sent while it works" || fail "the pill didn't take the capture receipt"
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
  sleep 1
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == idle ]] \
    && pass "answer pill dismisses" || fail "answer pill did not dismiss"
  # Earlier answer kept in memory on retry ("Ask again" / "Try another model").
  timeout 10 qs -p "$FS" ipc call answer present true "What is Rust?" "First answer" "via OpenCode Zen · 1.0 s" "" "opencode/m1" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "fresh answer has no earlier answer" || fail "fresh answer unexpectedly had an earlier answer"
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "What is Rust?" "Second answer" "via Kilo · 1.2 s" "" "kilo/m2" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == true ]] \
    && [[ "$(timeout 10 qs -p "$FS" ipc call answer showingEarlier 2>/dev/null)" == false ]] \
    && [[ "$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null)" == "Second answer" ]] \
    && pass "retry keeps the earlier answer and shows the newer one" \
    || fail "retry state wrong (hasEarlier=$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null) body=$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null))"
  timeout 10 qs -p "$FS" ipc call answer toggleEarlier >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer showingEarlier 2>/dev/null)" == true ]] \
    && [[ "$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null)" == "First answer" ]] \
    && pass "Earlier answer swaps card to the earlier text" || fail "toggleEarlier did not swap to earlier text"
  timeout 10 qs -p "$FS" ipc call answer toggleEarlier >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer showingEarlier 2>/dev/null)" == false ]] \
    && [[ "$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null)" == "Second answer" ]] \
    && pass "Newer answer swaps card back to the newer text" || fail "toggleEarlier did not swap back to newer text"
  # Only one earlier answer is kept (one step back), also via Try another model.
  timeout 10 qs -p "$FS" ipc call answer retryAnother >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "What is Rust?" "Third answer" "via OpenCode Zen · 1.1 s" "" "opencode/m1" >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer toggleEarlier >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null)" == "Second answer" ]] \
    && pass "second retry keeps only the immediately previous answer" || fail "second retry kept wrong answer"
  timeout 10 qs -p "$FS" ipc call answer toggleEarlier >/dev/null 2>&1 || true
  # Failed retry keeps the original answer as it was.
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present false "What is Rust?" "Timed out" "" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null)" == answer ]] \
    && [[ "$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null)" == "Third answer" ]] \
    && pass "failed retry restores the original answer as it was" \
    || fail "failed retry lost original answer (state=$(timeout 10 qs -p "$FS" ipc call answer state 2>/dev/null) body=$(timeout 10 qs -p "$FS" ipc call answer body 2>/dev/null))"
  # Different question clears the earlier answer.
  timeout 10 qs -p "$FS" ipc call answer present true "Another question" "Other answer" "" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "different question clears the earlier answer" || fail "different question kept an earlier answer"
  # Closing/dismissing the card clears the earlier answer.
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "Another question" "Other answer 2" "" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == true ]] || fail "retry before dismiss failed"
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "Another question" "Fresh answer" "" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "closing the card clears the earlier answer" || fail "dismiss did not clear the earlier answer"
  # Private/local-only answers never keep an earlier answer.
  timeout 10 qs -p "$FS" ipc call answer present true "Local secret" "Local 1" "On this computer · nothing was sent" "" "" >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "Local secret" "Local 2" "On this computer · nothing was sent" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "local-only answer never keeps an earlier answer" || fail "local-only answer kept an earlier answer"
  cp "$XDG_STATE_HOME/friday/state.json" "$W/state-before-priv.json"
  echo '{"status":"running","private":true,"current":null,"last_goal":null}' >"$XDG_STATE_HOME/friday/state.json"
  sleep 3.5
  timeout 10 qs -p "$FS" ipc call answer present true "Private q" "Private 1" "via OpenCode Zen · 1.0 s" "" "" >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "Private q" "Private 2" "via OpenCode Zen · 1.0 s" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "private mode never keeps an earlier answer" || fail "private mode kept an earlier answer"
  cp "$W/state-before-priv.json" "$XDG_STATE_HOME/friday/state.json"
  sleep 3.5
  # Feature switch keep-earlier-answer off disables it; removing turns it back on.
  printf 'keep-earlier-answer\n' >"$HOME/.config/friday/features-off"
  sleep 2.5
  timeout 10 qs -p "$FS" ipc call answer present true "Switched q" "Switched 1" "via OpenCode Zen · 1.0 s" "" "" >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer retry >/dev/null 2>&1 || true
  timeout 10 qs -p "$FS" ipc call answer present true "Switched q" "Switched 2" "via OpenCode Zen · 1.0 s" "" "" >/dev/null 2>&1 || true
  [[ "$(timeout 10 qs -p "$FS" ipc call answer hasEarlier 2>/dev/null)" == false ]] \
    && pass "keep-earlier-answer switch off keeps no earlier answer" || fail "keep-earlier-answer switch off still kept an earlier answer"
  rm -f "$HOME/.config/friday/features-off"
  sleep 2.5
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
else
  fail "nothing answers the answer pill's IPC target"
fi
# The Settings AI page must never delete saved keys by itself: saving keeps the
# others, and the one --only (back to the free models) sits behind a confirm.
AI_PAGE="$FS/settings/AIPage.qml"
if grep -q -- '--keep-others' "$AI_PAGE" && [[ "$(grep -c -- '--only' "$AI_PAGE")" == 1 ]] && grep -q 'confirmingFree' "$AI_PAGE"; then
  pass "Settings AI page keeps saved keys unless the free-models confirm is accepted"
else fail "Settings AI page may delete saved keys without asking"; fi
# FRIDAY Settings: opens on a page, shows it, closes.
timeout 10 qs -p "$FS" ipc call settings open Voice >/dev/null 2>&1 || true
sleep 1.5; grim "$W/friday-settings.png" 2>/dev/null || true
[[ "$(timeout 10 qs -p "$FS" ipc call settings page 2>/dev/null)" == Voice ]] && pass "FRIDAY Settings opens on the Voice page" || fail "FRIDAY Settings did not open"
timeout 10 qs -p "$FS" ipc call settings open AI >/dev/null 2>&1 || true
sleep 1; grim "$W/friday-settings-ai.png" 2>/dev/null || true
timeout 10 qs -p "$FS" ipc call settings open Privacy >/dev/null 2>&1 || true
sleep 1; grim "$W/friday-settings-privacy.png" 2>/dev/null || true
timeout 10 qs -p "$FS" ipc call settings open Permissions >/dev/null 2>&1 || true
sleep 2; grim "$W/friday-settings-permissions.png" 2>/dev/null || true
# The Agents page, with one held step and one rule (the stand-in friday answers both).
printf '%s\n' '[{"ts":1700000000,"agent":"Claude Code","folder":"/w/site","command":"sudo apt install jq","why":"runs a command as another user","keys":false,"never":false}]' >"$W/held.json"
timeout 10 qs -p "$FS" ipc call settings open Agents >/dev/null 2>&1 || true
sleep 3; grim "$W/friday-settings-agents.png" 2>/dev/null || true
for p in Home AI Permissions Privacy Agents Reflexes Appearance Memory Activity Health; do
  timeout 10 qs -p "$FS" ipc call settings open "$p" >/dev/null 2>&1 || true
  sleep 0.5
  [[ "$(timeout 10 qs -p "$FS" ipc call settings page 2>/dev/null)" == "$p" ]] || fail "FRIDAY Settings page $p did not open"
done
# The pages can be switched from the keyboard: Tab to the second entry, Enter.
if need wtype; then
  timeout 10 qs -p "$FS" ipc call settings open Home >/dev/null 2>&1 || true
  sleep 1
  wtype -s 400 -k Tab -s 400 -k Tab -s 400 -k Return 2>/dev/null || true
  sleep 0.7
  [[ "$(timeout 10 qs -p "$FS" ipc call settings page 2>/dev/null)" == AI ]] \
    && pass "FRIDAY Settings pages switch from the keyboard (Tab, Enter)" || fail "FRIDAY Settings ignored Tab and Enter"
else skip "keyboard use of FRIDAY Settings (needs wtype)"; fi
if grep -q "settings/.*File not found" "$W/friday.log"; then fail "a FRIDAY Settings page file is missing: $(grep -h 'settings/.*File not found' "$W/friday.log" | head -1)"
else pass "every FRIDAY Settings page file loads"; fi
timeout 10 qs -p "$FS" ipc call settings close >/dev/null 2>&1 || true
[[ -z "$(timeout 10 qs -p "$FS" ipc call settings page 2>/dev/null)" ]] && pass "FRIDAY Settings closes" || fail "FRIDAY Settings did not close"
# The first-login tour: begins, moves on when FRIDAY answers, can be skipped.
timeout 10 qs -p "$FS" ipc call tour begin "Alex" true false >/dev/null 2>&1 || true
sleep 1.5; grim "$W/friday-tour.png" 2>/dev/null || true
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 0 ]] && pass "tour begins at its first step" || fail "tour did not begin"
timeout 10 qs -p "$FS" ipc call answer present true "q" "a" "" "" "" >/dev/null 2>&1 || true
sleep 0.5
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 1 ]] && pass "tour moves on when FRIDAY answers" || fail "tour did not move on after an answer"
timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
# A failed answer doesn't count: the step stays, so the first question that went wrong isn't skipped past.
timeout 10 qs -p "$FS" ipc call answer present false "q" "it failed" "" "" "" >/dev/null 2>&1 || true
sleep 0.5
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 1 ]] && pass "tour stays on a step when the answer failed" || fail "tour moved on after a failed answer"
timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
timeout 10 qs -p "$FS" ipc call tour finish >/dev/null 2>&1 || true
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == -1 ]] && pass "tour can be skipped" || fail "tour did not finish"
# With Pocketdesk installed the tour has a last step about the phone.
timeout 10 qs -p "$FS" ipc call tour begin "Alex" true true >/dev/null 2>&1 || true
tourup || true
for _ in 1 2 3 4 5; do timeout 10 qs -p "$FS" ipc call tour next >/dev/null 2>&1 || true; done
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 5 ]] && pass "tour has a phone step when Pocketdesk is installed" || fail "tour has no phone step"
sleep 1; grim "$W/friday-tour-phone.png" 2>/dev/null || true
timeout 10 qs -p "$FS" ipc call tour back >/dev/null 2>&1 || true
[[ "$(timeout 10 qs -p "$FS" ipc call tour step 2>/dev/null)" == 4 ]] && pass "tour can go back a step" || fail "tour did not go back"
timeout 10 qs -p "$FS" ipc call tour finish >/dev/null 2>&1 || true
# With a camera the tour offers face unlock, one step more.
: >"$W/video0"
timeout 10 qs -p "$FS" ipc call tour begin "Alex" true false >/dev/null 2>&1 || true
tourup || fail "the tour didn't show with a camera"
[[ "$(timeout 10 qs -p "$FS" ipc call tour count 2>/dev/null)" == 6 ]] && pass "with a camera the tour offers face unlock" || fail "no face unlock step with a camera"
for _ in 1 2 3 4; do timeout 10 qs -p "$FS" ipc call tour next >/dev/null 2>&1 || true; done
sleep 1; grim "$W/friday-tour-face.png" 2>/dev/null || true
timeout 10 qs -p "$FS" ipc call tour finish >/dev/null 2>&1 || true
rm -f "$W/video0"
timeout 10 qs -p "$FS" ipc call tour begin "Alex" true false >/dev/null 2>&1 || true
tourup || fail "the tour didn't show without a camera"
[[ "$(timeout 10 qs -p "$FS" ipc call tour count 2>/dev/null)" == 5 ]] && pass "without one it doesn't" || fail "a face unlock step without a camera"
timeout 10 qs -p "$FS" ipc call tour finish >/dev/null 2>&1 || true
# The app bundles step, unless switched off.
: >"$W/bundles-on"
timeout 10 qs -p "$FS" ipc call tour begin "Alex" true false >/dev/null 2>&1 || true
tourup || fail "the tour didn't show with app bundles on"
[[ "$(timeout 10 qs -p "$FS" ipc call tour count 2>/dev/null)" == 6 ]] && pass "the tour offers app bundles" || fail "no app bundles step"
for _ in 1 2 3 4; do timeout 10 qs -p "$FS" ipc call tour next >/dev/null 2>&1 || true; done
sleep 1; grim "$W/friday-tour-bundles.png" 2>/dev/null || true
timeout 10 qs -p "$FS" ipc call tour finish >/dev/null 2>&1 || true
rm -f "$W/bundles-on"
# Past answers, as friday ask writes them, are searchable.
printf '# what is using my disk\n\n_2026-11-14 21:10_\n\nMostly photos.\n\n---\n\n# explain rust error E0308\n\n_2026-11-14 22:30_\n\n> fn main\n\nMismatched types.\n\n---\n\n' \
  >"$XDG_STATE_HOME/friday/answers.md"
sleep 1
[[ "$(timeout 10 qs -p "$FS" ipc call history count 2>/dev/null)" == 2 ]] \
  && pass "answer history reads past answers" || fail "answer history did not read answers.md"
[[ "$(timeout 10 qs -p "$FS" ipc call history find "mismatched rust" 2>/dev/null)" == "explain rust error E0308" ]] \
  && pass "answer history finds an answer by its words" || fail "answer history search found nothing"
# New entries carry a marker, so an answer with a "---" rule stays one entry.
printf '<!-- friday answer -->\n# compare tabs and spaces\n\n_2026-11-15 01:00_\n\nTabs first.\n\n---\n\nThen spaces.\n\n---\n\n' \
  >>"$XDG_STATE_HOME/friday/answers.md"
sleep 1
[[ "$(timeout 10 qs -p "$FS" ipc call history count 2>/dev/null)" == 3 ]] \
  && pass "an answer containing --- stays one history entry" || fail "a --- inside an answer split it ($(timeout 10 qs -p "$FS" ipc call history count 2>/dev/null) entries)"
[[ "$(timeout 10 qs -p "$FS" ipc call history find "then spaces" 2>/dev/null)" == "compare tabs and spaces" ]] \
  && pass "the text after a --- is still found" || fail "the text after a --- was lost"
# Standing tasks, as the daemon keeps them, listed in the FRIDAY drawer.
printf '%s' '{"tasks":[{"id":"t1","goal":"tell me the weather","trigger":{"kind":"daily","hour":8,"minute":0,"weekdays_only":true},"paused":true,"created":1},{"id":"t2","goal":"say when the battery is low","trigger":{"kind":"battery_below","percent":20},"created":2}]}' \
  >"$XDG_STATE_HOME/friday/standing.json"
sleep 1
[[ "$(timeout 10 qs -p "$FS" ipc call tasks count 2>/dev/null)" == 2 ]] \
  && pass "standing tasks are read from standing.json" || fail "standing tasks were not read"
[[ "$(timeout 10 qs -p "$FS" ipc call tasks first 2>/dev/null)" == "every weekday at 08:00 | tell me the weather | paused" ]] \
  && pass "a standing task shows its schedule, goal and paused state" || fail "standing task text wrong: $(timeout 10 qs -p "$FS" ipc call tasks first 2>/dev/null)"
printf '%s' 'not json' >"$XDG_STATE_HOME/friday/standing.json"
sleep 1
[[ "$(timeout 10 qs -p "$FS" ipc call tasks count 2>/dev/null)" == 0 ]] \
  && pass "an unreadable standing.json lists nothing" || fail "an unreadable standing.json broke the list"
rm -f "$XDG_STATE_HOME/friday/standing.json"
# The launcher's quick commands: found by what a person types, nothing for a stray letter.
[[ "$(timeout 10 qs -p "$FS" ipc call commands match mut 2>/dev/null)" == "Mute|Unmute" ]] \
  && pass "launcher finds Mute and Unmute for 'mut'" || fail "launcher commands for 'mut': $(timeout 10 qs -p "$FS" ipc call commands match mut 2>/dev/null)"
[[ "$(timeout 10 qs -p "$FS" ipc call commands match dnd 2>/dev/null)" == "Do not disturb: on|Do not disturb: off" ]] \
  && pass "launcher finds do not disturb by 'dnd'" || fail "launcher commands for 'dnd' wrong"
[[ -z "$(timeout 10 qs -p "$FS" ipc call commands match a 2>/dev/null)" && -z "$(timeout 10 qs -p "$FS" ipc call commands match zzzzq 2>/dev/null)" ]] \
  && pass "launcher lists no command for one letter or nonsense" || fail "launcher listed commands for one letter or nonsense"
# What FRIDAY did on the desktop, as the daemon logs it (actions.jsonl), shown in the drawer.
printf '%s\n' \
  '{"ts":"2026-11-18T10:00:00Z","verb":"focus_window","params":{"target":"firefox"},"risk":"reversible","ok":true,"goal":"x"}' \
  '{"ts":"2026-11-18T10:01:00Z","verb":"close_window","params":{"target":"gedit"},"risk":"destructive","ok":false,"goal":"(confirmed)"}' \
  '{"ts":"2026-11-18T10:02:0' >"$XDG_STATE_HOME/friday/actions.jsonl"
ipcwait 2 actions count \
  && pass "the action log is read (a torn last line is skipped)" || fail "action log count wrong: $IPCGOT"
ipcwait "close window · gedit | failed" actions first \
  && pass "the newest action shows what it did and that it failed" || fail "action text wrong: $IPCGOT"
rm -f "$XDG_STATE_HOME/friday/actions.jsonl"
sleep 1
[[ "$(timeout 10 qs -p "$FS" ipc call actions count 2>/dev/null)" == 0 ]] \
  && pass "no action log lists nothing" || fail "a missing action log still listed actions"
# The bar's media chip keeps a paused player so it can be resumed (a stand-in
# MPRIS player on the session bus; needs the check to run under dbus-run-session).
if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && python3 -c 'import dbus, gi' 2>/dev/null; then
  python3 "$(dirname "$0")/fake-mpris.py" Paused & MPRIS=$!
  sleep 2
  [[ "$(timeout 10 qs -p "$FS" ipc call media state 2>/dev/null)" == paused ]] \
    && pass "the media chip keeps a paused player" || fail "a paused player vanished from the media chip: $(timeout 10 qs -p "$FS" ipc call media state 2>/dev/null)"
  kill -USR1 "$MPRIS"; sleep 1
  [[ "$(timeout 10 qs -p "$FS" ipc call media state 2>/dev/null)" == playing ]] \
    && pass "the media chip shows a playing player" || fail "the media chip missed playback resuming"
  kill "$MPRIS" 2>/dev/null; wait "$MPRIS" 2>/dev/null; sleep 1.5
  [[ "$(timeout 10 qs -p "$FS" ipc call media state 2>/dev/null)" == none ]] \
    && pass "the media chip goes away with the player" || fail "the media chip stayed after the player quit"
else skip "media chip (needs dbus-python, PyGObject and dbus-run-session)"; fi
cp "$XDG_STATE_HOME/friday/state.json" "$W/state-start.json"
# The living aperture: the ring's edge shows what FRIDAY is doing (idle shows
# none), read from the same state.json the shell always reads. Each state is
# one screenshot of the ring in $W/living-<state>.png, and a count of the
# state's colour in the ring's box (the capsule's left end).
ap_state() { # name, state.json, [ipc args...]
  local name=$1 json=$2; shift 2
  echo "$json" >"$XDG_STATE_HOME/friday/state.json"
  [[ $# -gt 0 ]] && { timeout 10 qs -p "$FS" ipc call "$@" >/dev/null 2>&1 || true; }
  sleep 3.5; grim "$W/living-$name.png" 2>/dev/null || true
}
# ap_px <state> <#colour> [tolerance]: pixels of the colour in the ring's box (the edge is thin and anti-aliased, so a tolerance).
ap_px() { python3 "$(dirname "$0")/png_colour.py" "$W/living-$1.png" "$2" ring "${3:-3}" 2>/dev/null || echo 0; }
printf '{ "style": "aperture", "palette": "core" }\n' >"$HOME/.config/friday/shell.json"
sleep 3
LAST='"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}'
ap_state idle "{\"status\":\"running\",\"current\":null,$LAST}"
ap_state working '{"status":"running","current":{"active":true,"goal":"smoke test","phase":"plan"},"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
ap_state acting '{"status":"running","current":{"active":true,"goal":"smoke test","phase":"execute"},"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
ap_state waiting '{"status":"running","current":null,"last_goal":{"goal":"delete it","outcome":"failed","error":"needs your OK","needs_confirmation":{"tool":"files","action":"delete"}}}'
ap_state error '{"status":"error","current":null,"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
ap_state private '{"status":"running","private":true,"current":null,"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
ap_state listening "{\"status\":\"running\",\"current\":null,$LAST}" answer listening
timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
if need python3 && [[ -s "$W/living-idle.png" ]]; then
  acc=$(ap_px idle "#d42d51" 40); wrn=$(ap_px idle "#e8b04f" 30); err=$(ap_px idle "#ff5d6c" 25)
  (( acc > 40 )) && pass "aperture ring, idle: the active blade is core red (${acc} px)" || fail "aperture ring, idle: no active blade (${acc} px)"
  (( wrn < 5 && err < 5 )) && pass "aperture ring, idle: no state edge (warn ${wrn}, error ${err} px)" || fail "aperture ring, idle: an edge shows at rest (warn ${wrn}, error ${err} px)"
  n=$(ap_px working "#d42d51" 40); (( n > acc + 25 )) && pass "aperture ring, working: an accent arc on the edge (${n} px vs ${acc} idle)" || fail "aperture ring, working: no arc (${n} px vs ${acc})"
  n=$(ap_px acting "#d42d51" 40); (( n > acc + 80 )) && pass "aperture ring, acting: a longer accent arc (${n} px)" || fail "aperture ring, acting: no arc (${n} px)"
  n=$(ap_px listening "#d42d51" 40); (( n > acc + 100 )) && pass "aperture ring, listening: a full accent ring (${n} px)" || fail "aperture ring, listening: no ring (${n} px)"
  n=$(ap_px waiting "#e8b04f" 30); (( n > 40 )) && pass "aperture ring, waiting for your OK: a warn-coloured edge (${n} px)" || fail "aperture ring, waiting: no warn edge (${n} px)"
  n=$(ap_px error "#ff5d6c" 25); (( n > 80 )) && pass "aperture ring, error: an error-coloured ring (${n} px)" || fail "aperture ring, error: no error ring (${n} px)"
  a=$(ap_px idle "#dde0e6" 30); b=$(ap_px private "#dde0e6" 30)
  (( b >= a + 3 )) && pass "aperture ring, private mode: a steady marker (${b} px vs ${a} idle)" || fail "aperture ring, private mode: no marker (${b} px vs ${a})"
  # Off: the switch living-aperture off keeps the ring plain whatever FRIDAY does.
  printf 'living-aperture\n' >"$HOME/.config/friday/features-off"
  sleep 6
  ap_state off-working '{"status":"running","current":{"active":true,"goal":"smoke test","phase":"plan"},"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
  n=$(ap_px off-working "#d42d51" 40)
  (( n < acc + 30 && n > 40 )) && pass "aperture ring, switch off: working shows no arc, the ring stays readable (${n} px vs ${acc} idle)" || fail "aperture ring, switch off: ${n} px vs ${acc} idle"
  rm -f "$HOME/.config/friday/features-off"
fi
# The answer card unfolds from the ring (switch card-unfold). Only end states
# are checked, never the middle of the motion: fully drawn after the open,
# drawn at once with motion off, fully drawn with the switch off, and nothing
# left over after a quick open-close-open or close.
if need python3; then
  uf_glass() { python3 "$(dirname "$0")/png_colour.py" "$1" "#0c0e11" "$2" 2>/dev/null || echo 0; }
  uf_card() { # label png: the card's glass and its accent corner are drawn
    local g a; g=$(uf_glass "$W/$2" "500,200,1100,340"); a=$(python3 "$(dirname "$0")/png_colour.py" "$W/$2" "#d42d51" "1085,60,1125,92" 2>/dev/null || echo 0)
    (( g > 8000 && a > 15 )) && pass "card unfold, $1: the card is fully drawn (${g} px of glass, ${a} accent px)" || fail "card unfold, $1: the card is not fully drawn (${g} px of glass, ${a} accent px)"
  }
  uf_gone() { # label png: nothing of the card is left
    local g; g=$(uf_glass "$W/$2" "500,60,1100,340")
    (( g < 200 )) && pass "card unfold, $1: nothing is left drawn (${g} px of glass)" || fail "card unfold, $1: a half-open card is left (${g} px of glass)"
  }
  uf_present() { timeout 10 qs -p "$FS" ipc call answer present true "What's using my disk?" "$answer" "via OpenCode Zen · 1.4 s" "" "opencode/big-pickle" >/dev/null 2>&1 || true; }
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
  uf_present; sleep 1.5; grim "$W/unfold-open.png" 2>/dev/null || true
  uf_card "after opening" unfold-open.png
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1.5; grim "$W/unfold-closed.png" 2>/dev/null || true
  uf_gone "after closing" unfold-closed.png
  uf_present; timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; uf_present; sleep 1.5; grim "$W/unfold-reopen.png" 2>/dev/null || true
  uf_card "closed then opened again at once" unfold-reopen.png
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
  uf_present; timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1.5; grim "$W/unfold-quick-close.png" 2>/dev/null || true
  uf_gone "opened and closed at once" unfold-quick-close.png
  for _ in 1 2 3; do timeout 10 qs -p "$FS" ipc call shell open friday >/dev/null 2>&1 || true; timeout 10 qs -p "$FS" ipc call shell close >/dev/null 2>&1 || true; done
  sleep 1.5; grim "$W/unfold-drawer-quick.png" 2>/dev/null || true
  uf_gone "drawer opened and closed three times at once" unfold-drawer-quick.png
  # Motion off: the card is there at once, not after a transition.
  printf 'motion\n' >"$HOME/.config/friday/features-off"; sleep 6
  uf_present; sleep 0.4; grim "$W/unfold-nomotion.png" 2>/dev/null || true
  uf_card "motion off" unfold-nomotion.png
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 0.4; grim "$W/unfold-nomotion-closed.png" 2>/dev/null || true
  uf_gone "motion off, closed" unfold-nomotion-closed.png
  # Switch off: the card keeps its plain motion and still ends fully drawn.
  printf 'card-unfold\n' >"$HOME/.config/friday/features-off"; sleep 6
  uf_present; sleep 1.5; grim "$W/unfold-switch-off.png" 2>/dev/null || true
  uf_card "switch off" unfold-switch-off.png
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1.5; grim "$W/unfold-switch-off-closed.png" 2>/dev/null || true
  uf_gone "switch off, closed" unfold-switch-off-closed.png
  rm -f "$HOME/.config/friday/features-off"; sleep 6
fi
# The reply line: an answer's first sentence is typed into the top capsule once
# and fades (switch reply-line). Text-coloured pixels in the capsule's box
# ($W/reply-<name>.png) say whether a line is there: the idle clock sets the
# baseline. An answer is sent over IPC the way `friday ask` hands it over.
RL_BOX="300,4,1300,56"
RL_IDLE='{"status":"running","current":null,"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}'
rl_shot() { # name, state.json, features-off line ("" for none), answer meta
  local name=$1 json=$2
  echo "$json" >"$XDG_STATE_HOME/friday/state.json"
  if [[ -n "$3" ]]; then printf '%s\n' "$3" >"$HOME/.config/friday/features-off"; else rm -f "$HOME/.config/friday/features-off"; fi
  sleep 6
  timeout 10 qs -p "$FS" ipc call answer present true "why is the sky blue" \
    "The sky is blue because air scatters short wavelengths of sunlight more than long ones, which is called Rayleigh scattering. More follows." "$4" "" "" >/dev/null 2>&1 || true
  sleep 2.2; grim "$W/reply-$name.png" 2>/dev/null || true
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
  sleep 8
}
rl_px() { python3 "$(dirname "$0")/png_colour.py" "$W/reply-$1.png" "#dde0e6" "$RL_BOX" 40 2>/dev/null || echo 0; }
if need python3; then
  echo "$RL_IDLE" >"$XDG_STATE_HOME/friday/state.json"; rm -f "$HOME/.config/friday/features-off"; sleep 6
  # The goal that just ended gets its own reply line and pill: let both go first.
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 10
  # Twice: a single picture once had half the usual pixels, and a plain bar then looked like a line.
  grim "$W/reply-idle.png" 2>/dev/null || true; sleep 3; grim "$W/reply-idle2.png" 2>/dev/null || true
  rl_shot on "$RL_IDLE" "" ""
  rl_shot private '{"status":"running","private":true,"current":null,"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}' "" ""
  rl_shot local "$RL_IDLE" "" "Private · nothing was sent"
  rl_shot off "$RL_IDLE" "reply-line" ""
  rm -f "$HOME/.config/friday/features-off"
  base=$(rl_px idle); base2=$(rl_px idle2); (( base2 > base )) && base=$base2
  on=$(rl_px on); prv=$(rl_px private); loc=$(rl_px local); off=$(rl_px off)
  (( on > base + 150 )) && pass "reply line: the answer's first sentence shows in the capsule (${on} text px vs ${base} idle)" || fail "reply line: nothing shows (${on} px vs ${base} idle)"
  (( prv < base + 60 )) && pass "reply line: private mode shows no line (${prv} px vs ${base} idle)" || fail "reply line: a line shows in private mode (${prv} px vs ${base} idle)"
  (( loc < base + 60 )) && pass "reply line: a private answer shows no line (${loc} px vs ${base} idle)" || fail "reply line: a line shows for a private answer (${loc} px vs ${base} idle)"
  (( off < base + 60 )) && pass "reply line: switch off shows no line (${off} px vs ${base} idle)" || fail "reply line: a line shows with the switch off (${off} px vs ${base} idle)"
fi
# Blade move (switch blade-move): Shift+click a ring blade moves the focused
# window, Ctrl+Shift+click moves it and follows. Headless sway has no Hyprland,
# so this drives the same call the ring makes (BladeMove.run) over IPC with the
# compositor and window answers given, and a stand-in hyprctl on PATH records
# its arguments. Real Hyprland behaviour is not exercised here.
printf '#!/bin/sh\nprintf "%%s|" "$@" >>"%s/hyprctl.log"; echo >>"%s/hyprctl.log"\n' "$W" "$W" >"$W/bin/hyprctl"; chmod +x "$W/bin/hyprctl"
bm() { timeout 10 qs -p "$FS" ipc call blademove "$@" 2>/dev/null; }
bmlog() { sleep 1; cat "$W/hyprctl.log" 2>/dev/null; }
: >"$W/hyprctl.log"
if ipcwait 'hyprctl dispatch hl.dsp.window.move({ workspace = "3", follow = false })' blademove command 3 false true true; then
  pass "blade move: Shift+click is a silent move (stay here)"
else fail "blade move: Shift+click command is '$IPCGOT'"; fi
got=$(bm command 4 true true true)
[[ "$got" == 'hyprctl dispatch hl.dsp.window.move({ workspace = "4" })' ]] && pass "blade move: Ctrl+Shift+click moves and follows" || fail "blade move: follow command is '$got'"
[[ -z "$(bm command 3 false false true)" && -z "$(bm command 3 false true false)" ]] \
  && pass "blade move: nothing off Hyprland or without a focused window" || fail "blade move: a command was built off Hyprland or with no window"
bm run 5 false true true >/dev/null; bm run 2 true true true >/dev/null; bm run 6 false true false >/dev/null; bm run 6 false false true >/dev/null
got=$(bmlog)
[[ "$got" == $'dispatch|hl.dsp.window.move({ workspace = "5", follow = false })|\ndispatch|hl.dsp.window.move({ workspace = "2" })|' ]] \
  && pass "blade move: hyprctl got the two moves and none for the blocked calls" || fail "blade move: hyprctl log was: $got"
printf 'blade-move\n' >"$HOME/.config/friday/features-off"
sleep 6
: >"$W/hyprctl.log"
[[ -z "$(bm command 3 false true true)" ]] && bm run 3 false true true >/dev/null; sleep 1
[[ -z "$(bm command 3 false true true)" && ! -s "$W/hyprctl.log" ]] && pass "blade move: the switch off does nothing" || fail "blade move: switch off still moved ($(cat "$W/hyprctl.log"))"
rm -f "$HOME/.config/friday/features-off"
sleep 6
# Back to the mid-goal state the other checks expect.
cp "$W/state-start.json" "$XDG_STATE_HOME/friday/state.json"
# Restoring the mid-goal state brings the answer panel back over the top of the screen: dismiss it so the look loop screenshots are not covered.
sleep 2
timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true
sleep 2
# Aperture Glass: in the default (aperture) style the cards under the bar share
# its chamfered shape. Each shows a run of the accent on its cut top-right
# corner (ChamferShape's accentCorner) and its glass body (Theme.glass over the
# headless output's black), measured in the screenshots taken above (1600x900).
# The rings widget (CPU and memory) is off unless turned on, so its spot is bare.
if need python3; then
  pc() { python3 "$(dirname "$0")/png_colour.py" "$@" 2>/dev/null || echo 0; }
  card_check() {  # label png accent-box glass-box
    [[ -s "$W/$2" ]] || { fail "$1: no screenshot $2"; return; }
    local a g; a=$(pc "$W/$2" "#d42d51" "$3"); g=$(pc "$W/$2" "#0c0e11" "$4")
    if (( a > 15 && g > 8000 )); then pass "aperture: the $1 is a chamfered glass card (${a} accent px at its cut corner, ${g} px of glass)"
    else fail "aperture: the $1 does not render as a chamfered glass card (${a} accent px at its cut corner, ${g} px of glass)"; fi
  }
  card_check "answer card" friday-answer.png "1085,60,1125,92" "500,200,1100,340"
  card_check "tour card" friday-tour.png "1030,686,1062,716" "545,740,1055,860"
  if [[ -s "$W/friday-tour.png" ]]; then
    k=$(pc "$W/friday-tour.png" "#000000" "1200,480,1580,700")
    if (( k >= 82000 )); then pass "the CPU and memory rings are off the desktop unless turned on (${k} of 83600 px bare)"
    else fail "something is drawn where the CPU and memory rings were (${k} of 83600 px bare)"; fi
  fi
fi
# Blade gauges: with the desktop CPU and memory rings turned on, the aperture
# style draws them as iris blades (the switch blade-gauges), tinted with the
# accent (CPU) and the signal colour (memory); off, they are the plain rings,
# a track in the overlay colour. A third shot in the lean style keeps the plain
# rings. Boxes cover the widget's place at the right of the 1600x900 screen.
if need python3; then
  printf '{ "style": "aperture", "palette": "core", "systemWidget": true }\n' >"$HOME/.config/friday/shell.json"
  sleep 8
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1
  grim "$W/blades-on.png" 2>/dev/null || true
  printf 'blade-gauges\n' >"$HOME/.config/friday/features-off"
  sleep 6
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1
  grim "$W/blades-off.png" 2>/dev/null || true
  rm -f "$HOME/.config/friday/features-off"
  printf '{ "style": "lean", "palette": "core", "systemWidget": true }\n' >"$HOME/.config/friday/shell.json"
  sleep 6
  timeout 10 qs -p "$FS" ipc call answer dismiss >/dev/null 2>&1 || true; sleep 1
  grim "$W/blades-lean.png" 2>/dev/null || true
  if [[ -s "$W/blades-on.png" && -s "$W/blades-off.png" && -s "$W/blades-lean.png" ]]; then
    box="1330,490,1565,620"
    a_on=$(pc "$W/blades-on.png" "#d42d51" "$box" 95); a_off=$(pc "$W/blades-off.png" "#d42d51" "$box" 95)
    a_lean=$(pc "$W/blades-lean.png" "#d42d51" "$box" 95)
    (( a_on > 600 )) && pass "blade gauges: the CPU iris is drawn in the accent (${a_on} px)" || fail "blade gauges: no accent blades (${a_on} px)"
    (( a_off < a_on / 2 )) && pass "blade gauges: switched off, the plain rings replace them (${a_off} px of accent)" || fail "blade gauges: switch off still shows blades (${a_off} px vs ${a_on})"
    (( a_lean < a_on / 3 )) && pass "blade gauges: other styles keep the plain rings (${a_lean} px of accent)" || fail "blade gauges: the lean style shows blades (${a_lean} px vs ${a_on})"
  else fail "blade gauges: no screenshots (see $W/friday.log)"; fi
fi
# Every style with a palette, switched live through shell.json as the Look
# picker does: the bar, the FRIDAY drawer and the control drawer each time.
mkdir -p "$HOME/.config/friday"
# The bar must really show the look: enough of the palette's background in
# the half of the screen the style puts the bar in (png_colour.py). The bar
# is frosted glass (Theme.glass: the background at 72%, 80% for the light
# dawn) over the headless output's black, with no blur here.
declare -A look_bg=([core]=0c0e11 [ember]=090b0e [polar]=21252e [frost]=0a0e13 [moss]=0b0d0a [dawn]=c6c3be [walnut]=c2bdb1 [nocturne]=0f1021 [neon]=08090c [eclipse]=0b0c0e)
declare -A line_bg=([core]=181b21)
for look in aperture:core aperture:dawn lean:core island:polar dock:frost lean:moss ember:dawn island:dawn dock:ember rail:core rail:dawn keystone:core keystone:dawn orbit:polar statusline:core glaze:frost blade:moss lean:walnut island:nocturne taskbar:core neon:neon neon:core monolith:core eclipse:eclipse; do
  style=${look%%:*} palette=${look##*:}
  # The dock and the shelf are on for these, so they load under every style.
  printf '{ "style": "%s", "palette": "%s", "dock": true, "dockApps": ["foot"], "shelf": true }\n' "$style" "$palette" >"$HOME/.config/friday/shell.json"
  sleep 3; grim "$W/look-${look/:/-}-bar.png" 2>/dev/null || true
  half=top; [[ $style == dock || $style == eclipse || $style == statusline || $style == taskbar ]] && half=bottom; [[ $style == rail ]] && half="0,0,46,900"
  # The statusline is solid: the palette's surface, not glass.
  want=${look_bg[$palette]}; [[ $style == statusline || $style == monolith ]] && want=${line_bg[$palette]}
  if [[ -s "$W/look-${look/:/-}-bar.png" ]] && need python3; then
    n=$(python3 "$(dirname "$0")/png_colour.py" "$W/look-${look/:/-}-bar.png" "#$want" "$half" 2>/dev/null || echo 0)
    if (( n > 3000 )); then pass "$style/$palette: the bar shows it (${n} px of #$want at the $half)"
    else fail "$style/$palette: the bar doesn't show it (${n} px of #$want at the $half)"; fi
  fi
  for d in friday control; do
    timeout 10 qs -p "$FS" ipc call shell open "$d" >/dev/null 2>&1 && sleep 1.5 \
      && grim "$W/look-${look/:/-}-$d.png" 2>/dev/null || true
  done
  timeout 10 qs -p "$FS" ipc call shell close >/dev/null 2>&1 || true
  # Aperture Glass: this style's drawer and a notification card share the bar's
  # chamfered shape (the answer and tour cards are checked above).
  if [[ $look == aperture:core ]] && need python3; then
    card_check "FRIDAY drawer" look-aperture-core-friday.png "1015,60,1052,92" "560,400,1040,590"
    if [[ -n "$owner" && "$owner" == "$QS" ]] && notify; then
      sleep 2; grim "$W/look-aperture-core-notify.png" 2>/dev/null || true
      g=$(pc "$W/look-aperture-core-notify.png" "#0c0e11" "1215,70,1580,145"); k=$(pc "$W/look-aperture-core-notify.png" "#000000" "1208,62,1214,68")
      if (( g > 8000 && k >= 25 )); then pass "aperture: the notification card renders with its corner cut (${g} px of glass, ${k} bare corner px)"
      else fail "aperture: the notification card does not render (${g} px of glass, ${k} bare corner px)"; fi
      timeout 10 qs -p "$FS" ipc call notifications dismissAll >/dev/null 2>&1 || true
    else skip "aperture notification card (FRIDAY Shell is not the notification server here)"; fi
  fi
  kill -0 "$QS" 2>/dev/null || { fail "FRIDAY Shell exited switching to ${look} (see $W/friday.log)"; break; }
done
# Auto-hide: with FRIDAY idle and no pointer at the edge the bar slides away,
# so the band along the top (where the bar sits; the desktop cards are below
# it) holds next to none of its background; while FRIDAY works it
# comes back. (This home's state.json is mid-goal: set idle, then restore.)
cp "$XDG_STATE_HOME/friday/state.json" "$W/state-busy.json"
echo '{"status":"running","current":null,"last_goal":{"goal":"earlier","outcome":"completed","result":"ok"}}' >"$XDG_STATE_HOME/friday/state.json"
printf '{ "style": "lean", "palette": "core", "barAutoHide": true }\n' >"$HOME/.config/friday/shell.json"
sleep 3; grim "$W/look-autohide.png" 2>/dev/null || true
cp "$W/state-busy.json" "$XDG_STATE_HOME/friday/state.json"
sleep 3; grim "$W/look-autohide-busy.png" 2>/dev/null || true
if [[ -s "$W/look-autohide.png" ]] && need python3; then
  n=$(python3 "$(dirname "$0")/png_colour.py" "$W/look-autohide.png" "#${look_bg[core]}" "0,0,1600,48" 2>/dev/null || echo 99999)
  if (( n < 1000 )); then pass "auto-hide: the bar is away (${n} px of its colour at the top)"
  else fail "auto-hide: the bar is still showing (${n} px of its colour at the top)"; fi
  n=$(python3 "$(dirname "$0")/png_colour.py" "$W/look-autohide-busy.png" "#${look_bg[core]}" "0,0,1600,48" 2>/dev/null || echo 0)
  if (( n > 3000 )); then pass "auto-hide: the bar comes back while FRIDAY works (${n} px)"
  else fail "auto-hide: the bar stayed away while FRIDAY works (${n} px)"; fi
fi
kill -0 "$QS" 2>/dev/null || fail "FRIDAY Shell exited with auto-hide on (see $W/friday.log)"
timeout 10 qs -p "$FS" ipc call notifications dismissAll >/dev/null 2>&1 \
  && pass "notifications IPC answers" || fail "notifications IPC did not answer"
# A malformed settings file must not break the shell.
mkdir -p "$HOME/.config/friday"; echo '{ not json' >"$HOME/.config/friday/shell.json"; sleep 2
check_log "FRIDAY Shell" "$W/friday.log" strict
if kill -0 "$QS" 2>/dev/null; then pass "FRIDAY Shell still running"; else fail "FRIDAY Shell exited (see $W/friday.log)"; fi
kill "$QS" 2>/dev/null; wait "$QS" 2>/dev/null; QS=""
[[ -s "$W/friday-bar.png" ]] && pass "screenshots: $W/friday-*.png, $W/look-*.png"

echo "Dots-Hyprland ii shell (installer option)"
fresh_home ii
cp -a "$AIROOTFS/usr/share/friday/dots-hyprland/.config/quickshell" "$HOME/.config/"
qs -p "$HOME/.config/quickshell/ii" >"$W/ii.log" 2>&1 &
QS=$!
sleep "${SHELL_WAIT:-20}"
# FRIDAY answers arrive as notifications; ii is the notification server here.
if notify; then pass "notification sent to the ii shell"; sleep 4
else skip "notification popup (no D-Bus session; run under dbus-run-session)"; fi
grim "$W/ii-bar.png" 2>/dev/null || true
check_log "ii shell" "$W/ii.log"
if kill -0 "$QS" 2>/dev/null; then pass "ii shell still running after ${SHELL_WAIT:-20}s"; else fail "ii shell exited (see $W/ii.log)"; fi

finish
