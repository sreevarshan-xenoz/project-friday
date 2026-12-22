#!/usr/bin/env bash
# Runs the shared golden fixtures (instant-answers.json) against the real
# friday_local_command of packaging/linux/friday, taken out of the script and run
# with EVERY effect replaced by a function that only records what it was asked to
# do: no volume, brightness, player, timer, shell or friday-ctl call ever reaches
# the machine. It tests the parse (phrase -> action), never the effect.
#   bash tests/fixtures/instant-answers.sh   prints "ok" or "FAIL" lines; exits 1 on any failure
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FRIDAY="${FRIDAY_CLI:-$HERE/../../packaging/linux/friday}"
FIX="$HERE/instant-answers.json"
command -v jq >/dev/null || { echo "needs jq"; exit 2; }

# The functions under test, and only those.
for f in friday_local_command friday_calc_expr friday_clock_question friday_media_verb \
         friday_brightness_ask friday_as_typed; do
  # shellcheck disable=SC1090
  source <(sed -n "/^$f() {/,/^}/p" "$FRIDAY")
done

EV=$(mktemp); trap 'rm -f "$EV"' EXIT
OFF=""
ev() { printf '%s\t%s\n' "$1" "$2" >>"$EV"; }
# Stand-ins: each records and answers as a working tool would.
friday_feature_on() { [[ " $OFF " != *" $1 "* ]]; }
friday_riff_up() { return 1; }
friday_sound_now() { printf '0.50 0'; }
friday_undo_add() { :; }
friday_brightness_now() { printf '53'; }
friday_config_guard_refresh() { :; }
friday_timer_start() { ev timer_start "$1|$2|$3"; }
friday_phone_send() { ev phone_send "${1:-}"; }
timeout() { shift; "$@"; }
wpctl() { case "$1" in set-volume) ev volume "${3%\%}" ;; set-mute) ev mute "$3" ;; esac; }
qalc() { local e="${*: -1}"; if [[ "$e" == *" to "* ]]; then printf '42 %s' "${e##* to }"; else printf 42; fi; }
brightnessctl() { if [ "$1" = -m ]; then printf 'dev,backlight,53,53%%,100\n'; else ev brightness "${2%\%}"; fi; }
playerctl() { if [ "$1" = --list-all ]; then echo stub; else ev media "$1"; fi; }
friday-ctl() {
  case "$1 ${2:-}" in
    "brief ") ev brief "" ;;
    "answers told") ev past_answers "" ;;
    "thought add") ev thought "$3|$4" ;;
    "workspace list") echo none ;;
    *) return 1 ;;
  esac
}
# `bash "$0" shell ipc ...` (do not disturb, the controls) never runs a real shell.
bash() { case "$*" in *isDnd*) echo false ;; *setDnd*) ev dnd "$4 $5 $6" ;; *"shell open control"*) ev settings "" ;; esac; return 0; }

actual() { # <phrase>: one JSON object, the action it would take
  local res rc line k v
  : >"$EV"
  res=$(friday_local_command "$1" 2>/dev/null); rc=$?
  # (friday_local_command assigns the globals out and expr: never use those names here.)
  # Effects recorded in this shell (command substitution ran in a subshell): rerun for the record.
  : >"$EV"; friday_local_command "$1" >/dev/null 2>&1
  line=$(head -n1 "$EV"); k=${line%%$'\t'*}; v=${line#*$'\t'}
  if (( rc != 0 )); then echo '{"action":"none"}'; return; fi
  case "$k" in
    volume) jq -cn --argjson p "$v" '{action:"volume",percent:$p}' ;;
    mute) jq -cn --argjson o "$([ "$v" = 1 ] && echo true || echo false)" '{action:"mute",on:$o}' ;;
    dnd) jq -cn --argjson o "$([[ "$v" == *true* ]] && echo true || echo false)" '{action:"dnd",on:$o}' ;;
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
    *)
      case "$res" in
        "Battery: "*|"This computer has no battery.") echo '{"action":"battery"}' ;;
        "Today is "*) echo '{"action":"date"}' ;;
        "It's "[0-9]*) echo '{"action":"time"}' ;;
        *" = 42"*) jq -cn --arg e "${res%% = 42*}" '{action:"calc",expr:$e}' ;;
        *) echo '{"action":"none"}' ;;
      esac ;;
  esac
}

fails=0 n=0 skipped=0
total=$(jq '.cases | length' "$FIX")
for ((i = 0; i < total; i++)); do
  phrase=$(jq -r ".cases[$i].phrase" "$FIX")
  want=$(jq -c ".cases[$i].expect" "$FIX")
  sw=$(jq -r ".cases[$i].switch // empty" "$FIX")
  if jq -e ".cases[$i].except.linux" "$FIX" >/dev/null; then
    [ -n "$(jq -r ".cases[$i].except.linux.reason // empty" "$FIX")" ] || { echo "FAIL: '$phrase' has a Linux exception with no reason"; fails=$((fails + 1)); }
    want=$(jq -c ".cases[$i].except.linux.expect" "$FIX"); skipped=$((skipped + 1))
  fi
  OFF=""; got=$(actual "$phrase")
  if [ "$(jq -S -c . <<<"$got")" != "$(jq -S -c . <<<"$want")" ]; then
    echo "FAIL: '$phrase': got $got, wanted $want"; fails=$((fails + 1))
  fi
  # With its switch off the phrase goes to the model.
  if [ -n "$sw" ] && [ "$(jq -r .action <<<"$want")" != none ]; then
    OFF="$sw"; got=$(actual "$phrase")
    [ "$got" = '{"action":"none"}' ] || { echo "FAIL: '$phrase' with $sw off: got $got, wanted none"; fails=$((fails + 1)); }
  fi
  n=$((n + 1))
done
if (( fails )); then echo "instant-answer fixtures: $fails failure(s) in $n cases"; exit 1; fi
echo "ok: $n instant-answer fixtures (Linux; $skipped declared exceptions)"
