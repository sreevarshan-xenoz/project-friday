#!/usr/bin/env bash
# Hardware measurement, Linux (FRIDAY Live roadmap H1, section 21: wake-standby states).
# Samples the FRIDAY process tree that is ALREADY RUNNING for one named state and prints one
# JSON line (also appended to the results file) plus a one-row table. It only reads /proc,
# /sys and (every 5 s) `pactl`; it never starts, stops or restarts FRIDAY, never records
# audio or the screen, and prints numbers and role names only (no tokens, no state.json, no
# window titles, no paths). Running it on the owner's real laptop is the point; CI runs
# `--selftest` against a stand-in process.
#
# Usage: tests/hardware/measure.sh <state> [--secs N] [--delay N] [--interval N] [--room R]
#                                  [--out FILE] [--ctl PATH] [--pid PID]
#        tests/hardware/measure.sh --selftest
#   state     idle-wake-off | detector-alone | prefilter | complete-standby | active-listening |
#             speech-recognition | conversation | recovery-60s | recovery-5min
#   --secs    how long to sample (default 60; recovery-5min 60 too: see --delay)
#   --delay   wait this long before sampling (recovery-60s: 60, recovery-5min: 300; else 0).
#             Start the script the moment the activity ends.
#   --interval  seconds between samples (default 1, never below 1)
#   --room    free label for the table (quiet, talk-tv, ...): letters, digits, dash only
#   --out     results file, appended (default: a new file in the temp folder, printed)
#   --ctl     path to friday-ctl (default: friday-ctl on PATH, else target/release, target/debug)
#   --pid     measure this process (and its children) instead of FRIDAY: for tests
# Needs bash 4.4+. The processes measured, by role: daemon (friday-linux-daemon), wake-listener
# (friday-ctl listen wake), detector (friday-ctl listen spotter), voice-helper (friday-ctl
# listen hold/captions/...), recognizer (whisper-*, sherpa-onnx*), speaker (ptts, piper,
# pw-play), recorder (pw-record, parec, arecord), shell (quickshell), riff.
# Exit: 0 measured (a state whose feature is not present is a result, not an error),
#       2 bad usage, 3 no FRIDAY daemon is running.
set -euo pipefail
# English pactl output and "." decimals whatever the desktop language is. Needs bash 4.4 (mapfile -d).
export LC_ALL=C
((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))) || { echo "measure.sh needs bash 4.4 or newer" >&2; exit 2; }
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$0")/../.."

STATES="idle-wake-off detector-alone prefilter complete-standby active-listening speech-recognition conversation recovery-60s recovery-5min"
# Every key of a result line, in order: the self-test (and the doc) check this list.
KEYS="schema tool platform state room status reason preconditions friday_version unix_start delay_s secs samples cores roles procs_seen cpu_pct_avg cpu_pct_interval_max wakeups_per_s wakeups_voluntary_per_s daemon_cpu_pct_avg daemon_wakeups_voluntary_per_s daemon_rss_mb_max rss_mb_avg rss_mb_max pss_mb_avg pss_mb_max mic mic_held_checks mic_checks mic_other_clients_max battery_status battery_discharge_mwh battery_power_w rapl_pkg_w notes"

STATE="" SECS="" DELAY="" INTERVAL=1 ROOM="" OUT="" CTL="" PID_ARG="" SELFTEST=0
die() { echo "measure.sh: $*" >&2; exit 2; }
need() { [[ -n "${2-}" ]] || { echo "measure.sh: $1 needs a value" >&2; sed -n '2,/^set -euo/{/^set -euo/!p}' "$SELF" | sed 's/^# \{0,1\}//' >&2; exit 2; }; }
while (($#)); do
  case "$1" in
    --selftest) SELFTEST=1 ;;
    --secs) SECS="${2:-}"; need "$1" "${2-}"; shift ;;
    --delay) DELAY="${2:-}"; need "$1" "${2-}"; shift ;;
    --interval) INTERVAL="${2:-}"; need "$1" "${2-}"; shift ;;
    --room) ROOM="${2:-}"; need "$1" "${2-}"; shift ;;
    --out) OUT="${2:-}"; need "$1" "${2-}"; shift ;;
    --ctl) CTL="${2:-}"; need "$1" "${2-}"; shift ;;
    --pid) PID_ARG="${2:-}"; need "$1" "${2-}"; shift ;;
    -h|--help) sed -n '2,/^set -euo/{/^set -euo/!p}' "$SELF" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) die "unknown option $1" ;;
    *) [[ -z "$STATE" ]] || die "one state per run"; STATE="$1" ;;
  esac
  shift
done

[[ -r /proc/self/stat ]] || { echo "measure.sh needs /proc (Linux); on Windows use measure.ps1"; exit 0; }
CLK=$(getconf CLK_TCK)
CORES=$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)

TMP=$(mktemp -d)
STANDIN=""
cleanup() {
  [[ -z "$STANDIN" ]] || kill "$STANDIN" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

# ---------------------------------------------------------------- self-test ------------------
if ((SELFTEST)); then
  sleep 30 &
  STANDIN=$!
  res="$TMP/selftest.jsonl"
  bash "$SELF" idle-wake-off --pid "$STANDIN" --secs 3 --delay 0 --room selftest --out "$res" >"$TMP/out.txt" 2>&1 \
    || { echo "selftest FAIL: the sampler exited with an error"; cat "$TMP/out.txt"; exit 1; }
  [[ "$(wc -l <"$res")" -eq 1 ]] || { echo "selftest FAIL: expected exactly one result line"; exit 1; }
  line=$(cat "$res")
  if command -v jq >/dev/null; then
    jq -e . >/dev/null <<<"$line" || { echo "selftest FAIL: the result line is not valid JSON"; exit 1; }
  elif command -v python3 >/dev/null; then
    python3 -c 'import json,sys; json.loads(sys.stdin.read())' <<<"$line" || { echo "selftest FAIL: not valid JSON"; exit 1; }
  fi
  for k in $KEYS; do
    grep -q "\"$k\":" <<<"$line" || { echo "selftest FAIL: key $k is missing"; echo "$line"; exit 1; }
  done
  grep -q '"status":"ok"' <<<"$line" || { echo "selftest FAIL: status is not ok"; echo "$line"; exit 1; }
  grep -q '"samples":[1-9]' <<<"$line" || { echo "selftest FAIL: no samples taken"; echo "$line"; exit 1; }
  # a bad state is a usage error, and writes nothing
  rc=0; bash "$SELF" no-such-state --pid "$STANDIN" --out "$TMP/bad.jsonl" >/dev/null 2>&1 || rc=$?
  [[ $rc -eq 2 && ! -s "$TMP/bad.jsonl" ]] || { echo "selftest FAIL: a bad state did not exit 2 (got $rc)"; exit 1; }
  echo "measure.sh selftest ok: one well-formed result line with all $(wc -w <<<"$KEYS") keys"
  exit 0
fi

# ---------------------------------------------------------------- arguments -----------------
[[ -n "$STATE" ]] || die "name a state: $STATES (or --selftest)"
case " $STATES " in *" $STATE "*) ;; *) die "unknown state '$STATE' (one of: $STATES)" ;; esac
num() { [[ "$2" =~ ^[0-9]+$ ]] || die "$1 must be a whole number of seconds"; }
if [[ -z "$DELAY" ]]; then
  case "$STATE" in recovery-60s) DELAY=60 ;; recovery-5min) DELAY=300 ;; *) DELAY=0 ;; esac
fi
[[ -n "$SECS" ]] || SECS=60
num --secs "$SECS"; num --delay "$DELAY"; num --interval "$INTERVAL"
((INTERVAL >= 1)) || die "--interval is at least 1 second"
((SECS >= 1 && SECS <= 7200)) || die "--secs is 1 to 7200"
((DELAY <= 3600)) || die "--delay is at most 3600"
[[ -z "$ROOM" || "$ROOM" =~ ^[A-Za-z0-9-]+$ ]] || die "--room takes letters, digits and dashes only"
[[ -z "$PID_ARG" ]] || { num --pid "$PID_ARG"; [[ -d "/proc/$PID_ARG" ]] || die "no process $PID_ARG"; }
if [[ -z "$OUT" ]]; then
  OUT=$(umask 077; mktemp "${TMPDIR:-/tmp}/friday-measure-XXXXXX.jsonl")
  echo "results file: $OUT"
fi
if [[ -z "$CTL" ]]; then
  CTL=$(command -v friday-ctl || true)
  for c in target/release/friday-ctl target/debug/friday-ctl; do [[ -n "$CTL" || ! -x "$c" ]] || CTL="$c"; done
fi

# ---------------------------------------------------------------- process scan --------------
# scan: fills the arrays for this moment, from /proc with bash builtins only (no forks).
declare -A ROLE TICKS
scan() {
  ROLE=() TICKS=()
  local d pid stat rest comm f role
  local -a args_a
  for d in /proc/[0-9]*; do
    pid=${d##*/}
    read -r stat <"$d/stat" 2>/dev/null || continue
    comm=${stat#*(}; comm=${comm%)*}
    role=""
    case "$comm" in
      friday-linux-da*) role=daemon ;;
      whisper-*|sherpa-onnx*|moonshine*) role=recognizer ;;
      ptts|piper*|pw-play|paplay) role=speaker ;;
      pw-record|parec|arecord) role=recorder ;;
      quickshell) role=shell ;;
      riff|riff-*) role=riff ;;
      friday-ctl)
        args_a=(); mapfile -d '' -t args_a <"$d/cmdline" 2>/dev/null || true
        if [[ "${args_a[1]:-}" == listen ]]; then
          case "${args_a[2]:-}" in
            wake) role=wake-listener ;;
            spotter) role=detector ;;
            *) role=voice-helper ;;
          esac
        fi ;;
    esac
    if [[ -n "$PID_ARG" ]]; then
      role=""
      read -ra f <<<"${stat##*) }"
      if [[ "$pid" == "$PID_ARG" || "${f[1]}" == "$PID_ARG" ]]; then role=standin; fi
    fi
    [[ -n "$role" ]] || continue
    rest=${stat##*) }
    read -ra f <<<"$rest"
    ROLE["$pid:${f[19]}"]=$role
    TICKS["$pid:${f[19]}"]=$((f[11] + f[12]))
  done
}

# ---------------------------------------------------------------- readers -------------------
uptime_cs() { local up _; read -r up _ </proc/uptime; echo "$((10#${up/./}))"; }   # monotonic, 1/100 s

# sw_and_mem: one grep over the matched processes' thread status and smaps_rollup. Sets
# SW_VOL/SW_NONVOL by key ("pid:start" via the pid map) and RSS_KB/PSS_KB totals.
declare -A VOL NONVOL PIDKEY SEEN_MEM
RSS_KB=0 PSS_KB=0 UNREADABLE=0
declare -A RSS_OF
read_counters() {
  local -a files=()
  local k pid path key val p
  VOL=() NONVOL=() PIDKEY=() SEEN_MEM=() RSS_OF=()
  RSS_KB=0 PSS_KB=0 UNREADABLE=0
  for k in "${!ROLE[@]}"; do
    pid=${k%%:*}; PIDKEY[$pid]=$k
    files+=("/proc/$pid/task/"*"/status" "/proc/$pid/smaps_rollup")
  done
  ((${#files[@]})) || return 0
  while IFS=: read -r path key val; do
    p=${path#/proc/}; p=${p%%/*}
    val=${val//[^0-9]/}
    [[ -n "$val" ]] || continue
    case "$key" in
      voluntary_ctxt_switches) VOL[$p]=$(( ${VOL[$p]:-0} + val )) ;;
      nonvoluntary_ctxt_switches) NONVOL[$p]=$(( ${NONVOL[$p]:-0} + val )) ;;
      Rss) RSS_KB=$((RSS_KB + val)); RSS_OF[$p]=$val; SEEN_MEM[$p]=1 ;;
      Pss) PSS_KB=$((PSS_KB + val)) ;;
    esac
  done < <(grep -E '^(voluntary_ctxt_switches|nonvoluntary_ctxt_switches|Rss|Pss):' "${files[@]}" 2>/dev/null || true)
  for k in "${!ROLE[@]}"; do [[ -n "${SEEN_MEM[${k%%:*}]:-}" ]] || UNREADABLE=$((UNREADABLE + 1)); done
}

# mic_check: prints "<friday-held 0|1|-> <other clients>" ; "- -" when no tool can tell.
mic_check() {
  local held=0 others=0 line pid=""
  if command -v pactl >/dev/null 2>&1; then
    local out
    out=$(timeout 3 pactl list source-outputs 2>/dev/null) || { echo "- -"; return; }
    local cur=""
    while IFS= read -r line; do
      case "$line" in
        "Source Output #"*) [[ -z "$cur" ]] || { if [[ -n "${PIDKEY[$cur]:-}" ]]; then held=1; else others=$((others + 1)); fi; }; cur="-"; ;;
        *application.process.id\ =*) pid=${line#*= }; pid=${pid//\"/}; cur=$pid ;;
      esac
    done <<<"$out"
    [[ -z "$cur" ]] || { if [[ -n "${PIDKEY[$cur]:-}" ]]; then held=1; else others=$((others + 1)); fi; }
    echo "$held $others"
    return
  fi
  if compgen -G '/proc/asound/card*/pcm*c/sub*/status' >/dev/null; then
    local f
    for f in /proc/asound/card*/pcm*c/sub*/status; do
      if grep -q 'state: RUNNING' "$f" 2>/dev/null; then
        pid=$(sed -n 's/^owner_pid *: *//p' "$f" 2>/dev/null | head -1)
        if [[ -n "$pid" && -n "${PIDKEY[$pid]:-}" ]]; then held=1; else others=$((others + 1)); fi
      fi
    done
    echo "$held $others"
    return
  fi
  echo "- -"
}

# battery and RAPL: read-only, "n/a" when unreadable. Prints "<status> <energy_uWh>" / "<uJ> <max_uJ>".
battery_read() {
  local b st e c v
  for b in /sys/class/power_supply/BAT*; do
    [[ -r "$b/status" ]] || continue
    st=$(<"$b/status")
    e=""; [[ -r "$b/energy_now" ]] && e=$(<"$b/energy_now")
    if [[ -z "$e" && -r "$b/charge_now" && -r "$b/voltage_now" ]]; then
      c=$(<"$b/charge_now"); v=$(<"$b/voltage_now"); e=$((c * v / 1000000))
    fi
    [[ "$e" =~ ^[0-9]+$ ]] && { echo "${st// /_} $e"; return; }
  done
  echo "n/a n/a"
}
rapl_read() {
  local p=/sys/class/powercap/intel-rapl:0 e m
  [[ -r $p/energy_uj ]] || { echo "n/a n/a"; return; }
  e=$(<$p/energy_uj) m=$(cat $p/max_energy_range_uj 2>/dev/null || echo 0)
  [[ "$e" =~ ^[0-9]+$ ]] || { echo "n/a n/a"; return; }
  echo "$e $m"
}

# ---------------------------------------------------------------- states --------------------
# what each state expects to see (roles seen in at least one sample / never seen)
declare -A REQ=(
  [idle-wake-off]="daemon" [detector-alone]="daemon wake-listener detector"
  [prefilter]="daemon wake-listener detector" [complete-standby]="daemon wake-listener"
  [active-listening]="daemon wake-listener recorder" [speech-recognition]="daemon recognizer"
  [conversation]="daemon wake-listener" [recovery-60s]="daemon" [recovery-5min]="daemon"
)
declare -A FORBID=(
  [idle-wake-off]="wake-listener detector recognizer" [detector-alone]="recognizer"
  [recovery-60s]="recognizer voice-helper" [recovery-5min]="recognizer voice-helper"
)

json_str() { local s=${1//\\/\\\\}; s=${s//\"/\\\"}; s=${s//$'\n'/\\n}; s=${s//$'\r'/\\r}; s=${s//$'\t'/\\t}; printf '"%s"' "$s"; }
emit() {   # emit <status> <reason> : a result line with the numbers in the globals
  local line
  line=$(printf '{"schema":1,"tool":"measure.sh","platform":"linux","state":%s,"room":%s,"status":%s,"reason":%s,"preconditions":%s,"friday_version":%s,"unix_start":%s,"delay_s":%s,"secs":%s,"samples":%s,"cores":%s,"roles":%s,"procs_seen":%s,"cpu_pct_avg":%s,"cpu_pct_interval_max":%s,"wakeups_per_s":%s,"wakeups_voluntary_per_s":%s,"daemon_cpu_pct_avg":%s,"daemon_wakeups_voluntary_per_s":%s,"daemon_rss_mb_max":%s,"rss_mb_avg":%s,"rss_mb_max":%s,"pss_mb_avg":%s,"pss_mb_max":%s,"mic":%s,"mic_held_checks":%s,"mic_checks":%s,"mic_other_clients_max":%s,"battery_status":%s,"battery_discharge_mwh":%s,"battery_power_w":%s,"rapl_pkg_w":%s,"notes":%s}' \
    "$(json_str "$STATE")" "$(json_str "${ROOM:-unlabelled}")" "$(json_str "$1")" "$(json_str "$2")" \
    "$(json_str "${PRECOND:-n/a}")" "$(json_str "${VERSION:-unknown}")" "${T_UNIX:-0}" "$DELAY" "$SECS" "${NSAMP:-0}" "$CORES" \
    "$(json_str "${ROLES_SEEN:-none}")" "${NPROCS:-0}" \
    "${R_CPU_AVG:-\"n/a\"}" "${R_CPU_MAX:-\"n/a\"}" "${R_WAKE:-\"n/a\"}" "${R_WAKE_VOL:-\"n/a\"}" "${R_D_CPU:-\"n/a\"}" "${R_D_WAKE:-\"n/a\"}" "${R_D_RSS:-\"n/a\"}" \
    "${R_RSS_AVG:-\"n/a\"}" "${R_RSS_MAX:-\"n/a\"}" "${R_PSS_AVG:-\"n/a\"}" "${R_PSS_MAX:-\"n/a\"}" \
    "$(json_str "${R_MIC:-unknown}")" "${R_MIC_HELD:-0}" "${R_MIC_N:-0}" "${R_MIC_OTHER:-0}" \
    "$(json_str "${R_BAT_STATUS:-n/a}")" "${R_BAT_MWH:-\"n/a\"}" "${R_BAT_W:-\"n/a\"}" "${R_RAPL_W:-\"n/a\"}" \
    "$(json_str "${NOTES:-}")")
  (umask 077; echo "$line" >>"$OUT")
  table
}
plain() { echo "${1//\"/}"; }
table() {
  printf '%-19s %-10s %-11s %7s %8s %8s %8s %8s %s\n' STATE ROOM STATUS CPU% WAKE/s RSS_MB PSS_MB MIC PRECONDITIONS
  printf '%-19s %-10s %-11s %7s %8s %8s %8s %8s %s\n' "$STATE" "${ROOM:-unlabelled}" "$(cut -c1-11 <<<"${REASON_SHORT:-ok}")" \
    "$(plain "${R_CPU_AVG:-n/a}")" "$(plain "${R_WAKE:-n/a}")" "$(plain "${R_RSS_AVG:-n/a}")" "$(plain "${R_PSS_AVG:-n/a}")" "${R_MIC:-unknown}" "${PRECOND:-n/a}"
  [[ -z "${NOTES:-}" ]] || echo "note: $NOTES"
  echo "result appended to $OUT"
}

# ---------------------------------------------------------------- run -----------------------
VERSION=""
if [[ -n "$CTL" && -x "$CTL" ]]; then VERSION=$(timeout 5 "$CTL" --version 2>/dev/null | head -1 | tr -cd 'A-Za-z0-9. _-' | cut -c1-40 || true); fi

# A daemon must be running (we measure it, we never start it).
scan
if [[ -z "$PID_ARG" ]]; then
  have_daemon=0
  for k in "${!ROLE[@]}"; do [[ "${ROLE[$k]}" == daemon ]] && have_daemon=1; done
  if ((! have_daemon)); then
    REASON_SHORT="no-daemon"
    NOTES="no friday-linux-daemon process is running; start FRIDAY and run this again (this script never starts it)"
    emit "no-daemon" "no FRIDAY daemon is running"
    exit 3
  fi
fi

# A state whose feature is not present is a result, so a later run needs no script change.
if [[ -z "$PID_ARG" ]]; then
  case "$STATE" in
    detector-alone|prefilter)
      st=""
      if [[ -n "$CTL" && -x "$CTL" ]]; then st=$(timeout 5 "$CTL" listen prefilter status 2>&1 || true); fi
      if [[ -z "$st" ]] || grep -q 'Installed: no' <<<"$st" || ! grep -q 'Installed: yes' <<<"$st"; then
        REASON_SHORT="unsupported"
        NOTES="the wake pre-filter is not installed (friday voice wake setup sherpa); rerun after it is"
        emit "unsupported" "feature not present"
        exit 0
      fi ;;
  esac
fi

if ((DELAY > 0)); then echo "waiting ${DELAY}s before sampling ($STATE)"; sleep "$DELAY"; fi
echo "sampling $STATE for ${SECS}s every ${INTERVAL}s"

T_UNIX=$(date +%s)
declare -A BASE_T BASE_SW BASE_VOL LAST_T LAST_SW LAST_VOL SEEN_ROLE KEY_ROLE
UNREAD_MAX=0 ANY_MEM=0
SAMPLES="$TMP/samples"; : >"$SAMPLES"
read -r B0 R0 <<<"$(battery_read)"
read -r P0 PM <<<"$(rapl_read)"
mic_n=0 mic_held=0 mic_other_max=0
t0=$(uptime_cs)
N=$((SECS / INTERVAL)); ((N >= 1)) || N=1
for ((i = 0; i <= N; i++)); do
  if ((i > 0)); then
    now=$(uptime_cs); target=$((t0 + i * INTERVAL * 100)); wait_cs=$((target - now))
    if ((wait_cs > 0)); then sleep "$(printf '%d.%02d' $((wait_cs / 100)) $((wait_cs % 100)))"; fi
  fi
  scan
  read_counters
  t=$(uptime_cs)
  ((i > 0)) || T_FIRST=$t
  tot_t=0 tot_sw=0 tot_vol=0 d_t=0 d_vol=0 d_rss=0
  for k in "${!ROLE[@]}"; do
    pid=${k%%:*}
    SEEN_ROLE[${ROLE[$k]}]=1; KEY_ROLE[$k]=${ROLE[$k]}
    if [[ -z "${BASE_T[$k]+x}" ]]; then
      if ((i == 0)); then BASE_T[$k]=${TICKS[$k]}; BASE_SW[$k]=$(( ${VOL[$pid]:-0} + ${NONVOL[$pid]:-0} )); BASE_VOL[$k]=${VOL[$pid]:-0}
      else BASE_T[$k]=0; BASE_SW[$k]=0; BASE_VOL[$k]=0; fi
    fi
    LAST_T[$k]=${TICKS[$k]}
    LAST_SW[$k]=$(( ${VOL[$pid]:-0} + ${NONVOL[$pid]:-0} ))
    LAST_VOL[$k]=${VOL[$pid]:-0}
  done
  # Totals include processes that have since exited (their last seen counters stay in).
  for k in "${!BASE_T[@]}"; do
    tot_t=$((tot_t + LAST_T[$k] - BASE_T[$k]))
    tot_sw=$((tot_sw + LAST_SW[$k] - BASE_SW[$k]))
    tot_vol=$((tot_vol + LAST_VOL[$k] - BASE_VOL[$k]))
    # the daemon alone, which is what the idle budget is about (idle.sh watches only it)
    if [[ "${KEY_ROLE[$k]}" == daemon || "${KEY_ROLE[$k]}" == standin ]]; then
      d_t=$((d_t + LAST_T[$k] - BASE_T[$k])); d_vol=$((d_vol + LAST_VOL[$k] - BASE_VOL[$k]))
    fi
  done
  for k in "${!ROLE[@]}"; do
    if [[ "${ROLE[$k]}" == daemon || "${ROLE[$k]}" == standin ]]; then d_rss=$((d_rss + ${RSS_OF[${k%%:*}]:-0})); fi
  done
  ((UNREADABLE <= UNREAD_MAX)) || UNREAD_MAX=$UNREADABLE
  ((RSS_KB == 0)) || ANY_MEM=1
  echo "$t $tot_t $tot_sw $tot_vol $RSS_KB $PSS_KB ${#ROLE[@]} $d_t $d_vol $d_rss" >>"$SAMPLES"
  if ((i == 0 || i == N || i % 5 == 0)); then
    read -r h o <<<"$(mic_check)"
    if [[ "$h" != "-" ]]; then
      mic_n=$((mic_n + 1)); ((h == 1)) && mic_held=$((mic_held + 1)); ((o > mic_other_max)) && mic_other_max=$o
    fi
  fi
done
read -r B1 R1 <<<"$(battery_read)"
read -r P1 _ <<<"$(rapl_read)"

# ---------------------------------------------------------------- results -------------------
read -r R_CPU_AVG R_CPU_MAX R_WAKE R_WAKE_VOL R_RSS_AVG R_RSS_MAX R_PSS_AVG R_PSS_MAX NSAMP NPROCS R_D_CPU R_D_WAKE R_D_RSS < <(
  awk -v tick="$CLK" '
    { n++; t[n]=$1; c[n]=$2; s[n]=$3; v[n]=$4; rss=$5/1024; pss=$6/1024; rs+=rss; ps+=pss
      if (rss>rm) rm=rss; if (pss>pm) pm=pss; if ($7>np) np=$7; dt_[n]=$8; dv[n]=$9; dr=$10/1024; if (dr>drm) drm=dr }
    END {
      dt = (t[n]-t[1])/100; if (dt <= 0) dt = 1
      cpu = (c[n]-c[1])/tick/dt*100
      mx = 0
      for (i=2;i<=n;i++) { d=(t[i]-t[i-1])/100; if (d>0) { x=(c[i]-c[i-1])/tick/d*100; if (x>mx) mx=x } }
      w = (s[n]-s[1])/dt; wv = (v[n]-v[1])/dt; if (w<0) w=0; if (wv<0) wv=0
      dcpu = (dt_[n]-dt_[1])/tick/dt*100; dwv = (dv[n]-dv[1])/dt; if (dwv<0) dwv=0
      printf "%.2f %.2f %.1f %.1f %.1f %.1f %.1f %.1f %d %d %.2f %.1f %.1f\n", cpu, mx, w, wv, rs/n, rm, ps/n, pm, n, np, dcpu, dwv, drm
    }' "$SAMPLES")
if ((UNREAD_MAX > 0 && ANY_MEM == 0)); then R_RSS_AVG='"n/a"' R_RSS_MAX='"n/a"' R_PSS_AVG='"n/a"' R_PSS_MAX='"n/a"' R_D_RSS='"n/a"'; fi
NOTES=""
((UNREAD_MAX == 0)) || NOTES="memory of up to $UNREAD_MAX process(es) not readable (smaps_rollup); sums cover the rest"
# no daemon in the tree (a stand-in aside): the daemon-only numbers are not known
if [[ -z "${SEEN_ROLE[daemon]:-}" && -z "${SEEN_ROLE[standin]:-}" ]]; then R_D_CPU='"n/a"' R_D_WAKE='"n/a"' R_D_RSS='"n/a"'; fi
ROLES_SEEN=$({ ((${#SEEN_ROLE[@]})) && printf '%s\n' "${!SEEN_ROLE[@]}" | sort | paste -sd, -; } || true)
NPROCS=${#BASE_T[@]}

# memory is the last sample's alive set; wake/CPU sums include exited children
R_MIC=unknown R_MIC_HELD=$mic_held R_MIC_N=$mic_n R_MIC_OTHER=$mic_other_max
if ((mic_n > 0)); then
  if ((mic_held == mic_n)); then
    R_MIC="held-throughout"
  elif ((mic_held > 0)); then
    R_MIC="held-sometimes"
  else
    R_MIC="not-held"
  fi
fi

# the real elapsed time of the sampled window, not the nominal one
DT=$(awk -v a="$T_FIRST" -v b="$t" 'BEGIN {d = (b - a) / 100; if (d <= 0) d = 1; printf "%.2f", d}')
R_BAT_STATUS="n/a" R_BAT_MWH='"n/a"' R_BAT_W='"n/a"'
if [[ "$B0" != "n/a" && "$B1" != "n/a" ]]; then
  R_BAT_STATUS="$B0/$B1"
  R_BAT_MWH=$(awk -v a="$R0" -v b="$R1" 'BEGIN {printf "%.1f", (a - b) / 1000}')   # positive = discharged
  if [[ "$B0" == Discharging && "$B1" == Discharging ]]; then
    R_BAT_W=$(awk -v a="$R0" -v b="$R1" -v s="$DT" 'BEGIN {printf "%.2f", (a - b) / 1e6 * 3600 / s}')
  else
    NOTES="${NOTES:+$NOTES; }battery was not discharging the whole time: power not computed"
  fi
fi
R_RAPL_W='"n/a"'
if [[ "$P0" != "n/a" && "$P1" != "n/a" ]]; then
  R_RAPL_W=$(awk -v a="$P0" -v b="$P1" -v m="$PM" -v s="$DT" 'BEGIN {d = b - a; if (d < 0) d += m; printf "%.2f", d / 1e6 / s}')
fi

PRECOND=met miss="" extra=""
for r in ${REQ[$STATE]:-}; do [[ -n "${SEEN_ROLE[$r]:-}" ]] || miss="$miss $r"; done
for r in ${FORBID[$STATE]:-}; do [[ -z "${SEEN_ROLE[$r]:-}" ]] || extra="$extra $r"; done
if [[ -n "$PID_ARG" ]]; then PRECOND="skipped (stand-in process)"
elif [[ -n "$miss$extra" ]]; then
  PRECOND="MISMATCH:${miss:+ missing$miss}${extra:+ unexpected$extra}"
fi
REASON_SHORT=ok
emit ok "measured"
