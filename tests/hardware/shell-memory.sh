#!/usr/bin/env bash
# Hardware measurement, Linux (finding L-7, FRIDAY Shell's memory): one table row a minute for
# the quickshell process that is ALREADY RUNNING. It only reads /proc; it never starts, stops
# or restarts anything and prints numbers only (no paths, titles or state).
#
# Usage: tests/hardware/shell-memory.sh [MINUTES]     (default 30; Ctrl-C ends it early)
# Columns, in MB: rss, pss, anon (private heap and buffers), mesa (file pages of libLLVM, libgallium
# and Mesa's memfds: Mesa's drivers, GPU ones too, live in libgallium, so this is NOT zero on a
# graphics card), files (other libraries and assets); then threads, open files and CPU seconds.
# The first line says what the shell really draws with, from the process itself:
#   backend=software  Qt's own renderer (what `friday shell` picks in a virtual machine
#                     without a graphics card; FRIDAY_SHELL_RENDER=gpu|software chooses)
#   llvmpipe threads  OpenGL drawn on the CPU by Mesa (no usable graphics card)
#   drm=<driver>      a DRM render node the shell holds open (/proc/PID/fdinfo): the graphics
#                     card's kernel driver (amdgpu, i915, xe, nouveau, nvidia-drm, virtio_gpu...)
# "draws with" sums that up; "unknown" means none of them showed: send the line.
set -euo pipefail
export LC_ALL=C
N=${1:-30}
pid=$(pgrep -x quickshell | head -n1 || true)
[ -n "$pid" ] || { echo "shell-memory: no quickshell is running (friday shell start)" >&2; exit 3; }
backend=$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | sed -n 's/^QT_QUICK_BACKEND=//p' | head -n1 || true)
llvmpipe=$(cat /proc/"$pid"/task/*/comm 2>/dev/null | grep -c '^llvmpipe' || true)
drm=$(for fd in /proc/"$pid"/fd/*; do
  case "$(readlink "$fd" 2>/dev/null || true)" in /dev/dri/*) sed -n 's/^drm-driver:[[:space:]]*//p' "/proc/$pid/fdinfo/${fd##*/}" 2>/dev/null || true ;; esac
done | sort -u | paste -sd, -)
if [ "$backend" = software ]; then draws="Qt's software renderer (no OpenGL)"
elif [ "${llvmpipe:-0}" -gt 0 ]; then draws="OpenGL on the CPU (Mesa llvmpipe)"
elif [ -n "$drm" ]; then draws="the graphics card (${drm})"
else draws="unknown"; fi
echo "quickshell pid $pid, backend=${backend:-opengl}, llvmpipe threads: ${llvmpipe:-0}, drm=${drm:-none}, draws with: $draws, $(nproc) CPUs"
echo "min rss_mb pss_mb anon_mb mesa_mb files_mb threads fds cpu_s"
for ((i = 0; i <= N; i++)); do
  [ -r "/proc/$pid/smaps_rollup" ] || { echo "shell-memory: quickshell $pid ended" >&2; exit 3; }
  awk -v i="$i" -v thr="$(ls "/proc/$pid/task" | wc -l)" -v fds="$(ls "/proc/$pid/fd" | wc -l)" \
      -v cpu="$(awk '{printf "%d", ($14 + $15) / 100}' "/proc/$pid/stat")" '
    FILENAME ~ /rollup/ { if ($1 == "Rss:") r = $2; if ($1 == "Pss:") p = $2; if ($1 == "Anonymous:") a = $2; next }
    /^[0-9a-f]+-[0-9a-f]+ / { n = $6; kind = (n ~ /libLLVM|libgallium|mesa/) ? "m" : (n != "" && n !~ /^\[/ ? "f" : "a"); next }
    $1 == "Rss:" { if (kind == "m") m += $2; else if (kind == "f") f += $2 }
    END { printf "%d %d %d %d %d %d %d %d %d\n", i, r / 1024, p / 1024, a / 1024, m / 1024, f / 1024, thr, fds, cpu }
  ' "/proc/$pid/smaps_rollup" "/proc/$pid/smaps"
  if ((i < N)); then sleep 60; fi
done
