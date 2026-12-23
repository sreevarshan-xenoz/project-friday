#!/usr/bin/env bash
# Hardware measurement, Linux (finding L-7, FRIDAY Shell's memory): one table row a minute for
# the quickshell process that is ALREADY RUNNING. It only reads /proc; it never starts, stops
# or restarts anything and prints numbers only (no paths, titles or state).
#
# Usage: tests/hardware/shell-memory.sh [MINUTES]     (default 30; Ctrl-C ends it early)
# Columns, in MB: rss, pss, anon (private heap and buffers), mesa (the software OpenGL stack:
# libLLVM, libgallium, mesa memfds; 0 on a GPU machine), files (other libraries and assets);
# then threads, open files and CPU seconds used so far.
# The first line says which way the shell draws: "software GL mapped: yes" means Mesa's llvmpipe
# (OpenGL on the CPU, the VM case), "no" means the graphics card, backend=software is Qt's own
# renderer (friday shell uses it on a virtual display; FRIDAY_SHELL_RENDER=gpu|software picks).
set -euo pipefail
export LC_ALL=C
N=${1:-30}
pid=$(pgrep -x quickshell | head -n1 || true)
[ -n "$pid" ] || { echo "shell-memory: no quickshell is running (friday shell start)" >&2; exit 3; }
backend=$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | sed -n 's/^QT_QUICK_BACKEND=//p' | head -n1)
mesa=no; grep -qE 'libLLVM|libgallium' "/proc/$pid/maps" && mesa=yes
echo "quickshell pid $pid, backend=${backend:-opengl}, software GL mapped: $mesa, $(nproc) CPUs"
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
  ((i < N)) && sleep 60
done
