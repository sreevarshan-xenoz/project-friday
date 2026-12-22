#!/usr/bin/env bash
# Runs the shared golden fixtures (instant-answers.json) against the real friday_local_command of
# packaging/linux/friday, taken out of the script. It tests the parse (phrase -> action), never the
# effect, and it fails closed:
#   - the tests run in a child with an EMPTY environment: PATH is a folder holding only links to a few
#     read-only text tools (sed, tr, date, jq, head, grep), HOME and every XDG folder
#     are in a temp folder;
#   - every effect tool (wpctl, brightnessctl, playerctl, qalc, friday-ctl, bash "$0" ..., the timers)
#     is a function that only records; a command that is neither a function nor one of those text
#     tools is "command not found", which is recorded and fails the test; so does an argument a
#     stand-in does not know;
#   - the parser source may not use `command <name>`, absolute tool paths, eval or exec;
#   - the parser runs once per phrase and ALL its recorded events and its exit status are checked.
#   bash tests/fixtures/instant-answers.sh   prints "ok" or "FAIL" lines; exits 1 on any failure
set -uo pipefail

if [ -z "${IA_CLOSED:-}" ]; then
  HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  FRIDAY="${FRIDAY_CLI:-$HERE/../../packaging/linux/friday}"
  FIX="$HERE/instant-answers.json"
  # Outer: build the closed world, run the inner copy in it, clean up.
  command -v jq >/dev/null || { echo "needs jq"; exit 2; }
  T=$(mktemp -d)
  mkdir -p "$T/bin" "$T/home/config" "$T/home/state" "$T/home/data" "$T/home/run"
  for tool in sed tr date jq head grep; do
    p=$(command -v "$tool") || { echo "needs $tool"; rm -rf "$T"; exit 2; }
    ln -s "$p" "$T/bin/$tool"
  done
  loc=C; locale -a 2>/dev/null | grep -qix "c.utf-\?8" && loc=C.UTF-8
  env -i PATH="$T/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/config" XDG_STATE_HOME="$T/home/state" \
    XDG_DATA_HOME="$T/home/data" XDG_RUNTIME_DIR="$T/home/run" TMPDIR="$T" LC_ALL="$loc" \
    IA_CLOSED=1 IA_TMP="$T" FRIDAY_CLI="$FRIDAY" IA_FIX="$FIX" "$BASH" "${BASH_SOURCE[0]}"
  rc=$?
  rm -rf "$T"
  exit $rc
fi

FRIDAY="$FRIDAY_CLI"; FIX="$IA_FIX"
# The parser may only do what the stand-ins below can see.
fns="friday_decimal_mark friday_local_command friday_calc_expr friday_clock_question friday_media_verb friday_brightness_ask friday_as_typed"
for f in $fns; do
  body=$(sed -n "/^$f() {/,/^}/p" "$FRIDAY")
  [ -n "$body" ] || { echo "FAIL: $f is not in $FRIDAY"; exit 1; }
  if grep -nE '(^|[^a-z_-])command +[^-]|/usr/|/bin/|/sbin/|(^|[^a-z_])(eval|exec)( |$)' <<<"$body" | grep -v '^[0-9]*:[[:space:]]*#' >/dev/null; then
    echo "FAIL: $f uses command, an absolute path, eval or exec; the fixture runner cannot stub that"; exit 1
  fi
  # shellcheck disable=SC1090
  source <(printf '%s\n' "$body")
done

EV="$IA_TMP/events"; OUT="$IA_TMP/out"; ERR="$IA_TMP/err"
: >"$EV"
OFF="" MARK=.
ev() { printf '%s\t%s\n' "$1" "$2" >>"$EV"; }
unknown() { ev unknown "$*"; return 1; }
# Anything that is not a function or a linked text tool lands here: recorded, never run.
command_not_found_handle() { ev unknown "command not found: $*"; return 127; }
# Stand-ins: each records and answers as a working tool would.
friday_feature_on() { [[ " $OFF " != *" $1 "* ]]; }
friday_riff_up() { return 1; }
# The decimal mark of the computer for this case; the battery is not read from this machine.
# shellcheck disable=SC2034 # read by friday_calc_expr
friday_decimal_mark() { FRIDAY_MARK=$MARK; }
ls() { return 1; }
friday_sound_now() { printf '0.50 0'; }
friday_undo_add() { :; }
friday_brightness_now() { printf '53'; }
friday_config_guard_refresh() { :; }
friday_timer_start() { ev timer_start "$1|$2|$3"; }
friday_phone_send() { ev phone_send "${1:-}"; }
friday_routine_find() { return 1; }
friday_workspace() { unknown friday_workspace "$@"; }
friday_routine() { unknown friday_routine "$@"; }
friday_undo() { unknown friday_undo "$@"; }
timeout() { shift; "$@"; }
wpctl() {
  case "$1" in
    set-volume) ev volume "${3%\%}" ;;
    set-mute) ev mute "$3" ;;
    *) unknown wpctl "$@" ;;
  esac
}
qalc() { local e="${*: -1}"; if [[ "$e" == *" to "* ]]; then printf '42 %s' "${e##* to }"; else printf 42; fi; }
brightnessctl() {
  case "$1" in
    -m) printf 'dev,backlight,53,53%%,100\n' ;;
    set) ev brightness "${2%\%}" ;;
    *) unknown brightnessctl "$@" ;;
  esac
}
playerctl() {
  case "$1" in
    --list-all) echo stub ;;
    play|pause|play-pause|next|previous|stop) ev media "$1" ;;
    *) unknown playerctl "$@" ;;
  esac
}
friday-ctl() {
  case "$1 ${2:-}" in
    "brief ") ev brief "" ;;
    "answers told") ev past_answers "" ;;
    "thought add") ev thought "$3|$4" ;;
    "workspace list") echo none ;;
    *) unknown friday-ctl "$@"; return 1 ;;
  esac
}
# `bash "$0" shell ipc ...` (do not disturb, the controls) never runs a real shell; any other use fails.
bash() {
  case "$*" in
    *"shell ipc notifications isDnd") echo false ;;
    *"shell ipc notifications setDnd true") ev dnd true ;;
    *"shell ipc notifications setDnd false") ev dnd false ;;
    *"shell ipc shell open control") ev settings "" ;;
    *) unknown bash "$@" ;;
  esac
}

# The action the parser took: one JSON object. Echoes the number of recorded events in $NEV.
NEV=0
actual() { # <phrase>
  local res rc k v
  : >"$EV"
  friday_local_command "$1" >"$OUT" 2>"$ERR"; rc=$?
  res=$(<"$OUT")
  NEV=$(grep -c . "$EV")
  if grep -q '^unknown' "$EV"; then
    printf '{"action":"unknown","events":%s}\n' "$(jq -Rsc . <"$EV")"; return
  fi
  if (( rc != 0 )); then
    (( NEV == 0 )) || { printf '{"action":"failed-after-effect","events":%s}\n' "$(jq -Rsc . <"$EV")"; return; }
    echo '{"action":"none"}'; return
  fi
  (( NEV <= 1 )) || { printf '{"action":"several-effects","events":%s}\n' "$(jq -Rsc . <"$EV")"; return; }
  k=$(head -n1 "$EV"); v=${k#*$'\t'}; k=${k%%$'\t'*}
  case "$k" in
    volume) jq -cn --argjson p "$v" '{action:"volume",percent:$p}' ;;
    mute) jq -cn --argjson o "$([ "$v" = 1 ] && echo true || echo false)" '{action:"mute",on:$o}' ;;
    dnd) jq -cn --argjson o "$v" '{action:"dnd",on:$o}' ;;
    settings|brief|past_answers) jq -cn --arg a "$k" '{action:$a}' ;;
    phone_send) jq -cn --argjson t "$([ "$v" = thread ] && echo true || echo false)" '{action:"phone_send",thread:$t}' ;;
    media) jq -cn --arg v "$v" '{action:"media",verb:$v}' ;;
    thought) jq -cn --arg k "${v%%|*}" --arg t "${v#*|}" '{action:"thought",kind:$k,text:$t}' ;;
    brightness) case "$v" in 63) jq -cn '{action:"brightness",step:"up"}' ;; 43) jq -cn '{action:"brightness",step:"down"}' ;;
                  *) jq -cn --argjson n "$v" '{action:"brightness",set:$n}' ;; esac ;;
    timer_start)
      local secs title msg
      IFS='|' read -r secs title msg <<<"$v"
      if [[ "$res" == "Timer set for "* ]]; then
        local label=${res#Timer set for }; label=${label%.}
        jq -cn --argjson s "$secs" --arg l "$label" '{action:"timer",seconds:$s,label:$l}'
      else
        local what=$title; [ "$msg" != "$title is up." ] || what=""
        jq -cn --argjson s "$secs" --arg w "$what" '{action:"remind",seconds:$s,what:$w}'
      fi ;;
    "")
      # No effect recorded: an answer the parser gave itself, in exactly the shapes it prints.
      if [[ "$res" == "This computer has no battery." || "$res" =~ ^Battery:\ [0-9]+%\ \([a-z\ ]+\)\.$ ]]; then echo '{"action":"battery"}'; return; fi
      if [[ "$res" =~ ^Today\ is\ [A-Z][a-z]+day,\ [0-9]{1,2}\ [A-Z][a-z]+\ [0-9]{4}\.$ ]]; then echo '{"action":"date"}'; return; fi
      if [[ "$res" =~ ^It\'s\ (([01][0-9]|2[0-3]):[0-5][0-9]|([1-9]|1[0-2]):[0-5][0-9]\ (AM|PM))\.$ ]]; then echo '{"action":"time"}'; return; fi
      case "$res" in
        *" = 42"|*" = 42 "*) jq -cn --arg e "${res%% = 42*}" '{action:"calc",expr:$e}' ;;
        *) printf '{"action":"unexplained-answer","text":%s}\n' "$(jq -Rc . <<<"$res")" ;;
      esac ;;
    *) printf '{"action":"unmapped-event","event":"%s"}\n' "$k" ;;
  esac
}

fails=0 n=0 skipped=0
total=$(jq '.cases | length' "$FIX")
(( total > 0 )) || { echo "FAIL: no cases in $FIX"; exit 1; }
for ((i = 0; i < total; i++)); do
  phrase=$(jq -r ".cases[$i].phrase" "$FIX")
  want=$(jq -c ".cases[$i].expect" "$FIX")
  sw=$(jq -r ".cases[$i].switch // empty" "$FIX")
  if jq -e ".cases[$i].except.linux" "$FIX" >/dev/null; then
    [ -n "$(jq -r ".cases[$i].except.linux.reason // empty" "$FIX")" ] || { echo "FAIL: '$phrase' has a Linux exception with no reason"; fails=$((fails + 1)); }
    want=$(jq -c ".cases[$i].except.linux.expect" "$FIX"); skipped=$((skipped + 1))
  fi
  MARK=.; [ "$(jq -r ".cases[$i].locale // \"dot\"" "$FIX")" != comma ] || MARK=,
  OFF=""; got=$(actual "$phrase")
  # (actual runs in a subshell here: the checks below read what it returned.)
  if [ "$(jq -S -c 'del(.events)' <<<"$got")" != "$(jq -S -c . <<<"$want")" ]; then
    echo "FAIL: '$phrase': got $got, wanted $want"; fails=$((fails + 1))
  fi
  # With its switch off the phrase goes to the model.
  if [ -n "$sw" ] && [ "$(jq -r .action <<<"$want")" != none ]; then
    OFF="$sw"; got=$(actual "$phrase")
    [ "$got" = '{"action":"none"}' ] || { echo "FAIL: '$phrase' with $sw off: got $got, wanted none"; fails=$((fails + 1)); }
  fi
  n=$((n + 1))
done
# The REAL friday_decimal_mark (the cases above stub it): the mark of the person's own locale, and a
# language that is not installed (printf falls back to C and says ".") is not trusted.
real_mark=$(sed -n '/^friday_decimal_mark() {/,/^}/p' "$FRIDAY")
# (setlocale warns on stderr for a locale that is not installed: that is the case under test.)
# shellcheck disable=SC1090
mark_in() { ( source <(printf '%s\n' "$real_mark"); unset LC_ALL LC_NUMERIC LANG; export "${1?}"; friday_decimal_mark; printf '%s' "$FRIDAY_MARK" ) 2>/dev/null; }
# shellcheck disable=SC1090
calc_in() { ( source <(printf '%s\n' "$real_mark"); unset LC_ALL LC_NUMERIC LANG; export LC_ALL="$1"; friday_calc_expr "$2" ) 2>/dev/null; }
want_mark() { # <want-is-dot: yes|no> <env assignment>
  local m; m=$(mark_in "$2")
  if [ "$1" = yes ] && [ "$m" != . ]; then echo "FAIL: real friday_decimal_mark with $2: got '$m', wanted '.'"; fails=$((fails + 1)); fi
  if [ "$1" = no ] && [ "$m" = . ]; then echo "FAIL: real friday_decimal_mark with $2 must not be '.', got '$m'"; fails=$((fails + 1)); fi
  n=$((n + 1))
}
want_mark yes LC_ALL=C
want_mark yes LC_ALL=POSIX
want_mark yes LC_ALL=en_US.UTF-8
want_mark yes LANG=en_GB.UTF-8
want_mark no LC_ALL=xx_YY.UTF-8   # not installed anywhere: printf says ".", FRIDAY does not trust it
want_mark no LC_ALL=de_DE.UTF-8   # a comma if installed, unknown if not
want_mark no LANG=fr_FR.UTF-8
# Under such a locale numbers with a dot or a comma go to the model; plain whole numbers still work.
for loc in xx_YY.UTF-8 de_DE.UTF-8; do
  for q in "1.5 + 1" "1,500 + 1" "0.125 * 8"; do
    if calc_in "$loc" "$q" >/dev/null; then echo "FAIL: '$q' under $loc was answered locally"; fails=$((fails + 1)); fi
    n=$((n + 1))
  done
  [ "$(calc_in "$loc" "2 + 2")" = "2 + 2" ] || { echo "FAIL: '2 + 2' under $loc was not answered locally"; fails=$((fails + 1)); }
  n=$((n + 1))
done
if (( fails )); then echo "instant-answer fixtures: $fails failure(s) in $n cases"; exit 1; fi
echo "ok: $n instant-answer fixtures (Linux; $skipped declared exceptions)"
