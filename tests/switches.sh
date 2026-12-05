#!/usr/bin/env bash
# Switch check: every name in FRIDAY_FEATURES (packaging/linux/friday) must be
# read somewhere outside its own list row: the friday script, services, core,
# planner, windows-tray (.cs) or the shell (.qml). docs/, tests/ and *.md don't
# count. Switches read only through a pattern go in tests/switches-allow.txt as
# `name reason`; the allow-list must stay honest (no gone or no-longer-dead name).
set -euo pipefail
cd "$(dirname "$0")/.."
SRC=packaging/linux/friday
ALLOW=tests/switches-allow.txt

start=$(grep -n '^FRIDAY_FEATURES="' "$SRC" | head -1 | cut -d: -f1)
# The list runs to the first line that is not a `name|description` row.
end=$(awk -v s="$start" 'NR>s && !/^[a-z0-9-]+\|/ {print NR-1; exit}' "$SRC")
span=$(sed -n "${start},${end}p" "$SRC")
rows=$(sed -E '1s/^FRIDAY_FEATURES="//' <<<"$span" | grep -cE '^[a-z0-9-]+\|')
[[ "$(sed -n "${end}p" "$SRC")" == *\" ]] || { echo "FAIL: FRIDAY_FEATURES does not end in a quote at line $end"; exit 1; }
[[ "$rows" == "$(wc -l <<<"$span")" ]] || { echo "FAIL: counted $rows rows in $(wc -l <<<"$span") lines"; exit 1; }

names=$(sed -E '1s/^FRIDAY_FEATURES="//' <<<"$span" | cut -d'|' -f1)

# All code that may read a switch, with the list span removed from the friday script.
corpus=$(mktemp); trap 'rm -f "$corpus"' EXIT
sed "${start},${end}d" "$SRC" >"$corpus"
find services core planner windows-tray packaging/linux/shell -type f \
  \( -name '*.rs' -o -name '*.cs' -o -name '*.qml' -o -name '*.js' -o -name '*.sh' -o -name '*.py' -o -name '*.json' -o -name '*.toml' \) \
  -not -path '*/target/*' -not -path 'windows-tray/*/bin/*' -not -path 'windows-tray/*/obj/*' -not -path '*/tests/*' -not -path '*/Tests/*' \
  -not -path '*.Tests/*' -print0 | xargs -0 cat >>"$corpus" 2>/dev/null || true
find packaging/linux -maxdepth 1 -type f -not -name friday -print0 | xargs -0 cat >>"$corpus" 2>/dev/null || true

dead=$(NAMES="$names" python3 - "$corpus" <<'PY'
import os, re, sys
# A comment or the FRIDAY_SIMPLE_OFF list mentioning a switch is not a read of it.
text = "\n".join(
    l for l in open(sys.argv[1], errors="replace").read().split("\n")
    if not re.match(r"\s*(#|//|/\*|\*)", l) and not l.startswith("FRIDAY_SIMPLE_OFF=")
)
words = set(re.findall(r"[a-z0-9-]+", text))
for n in os.environ["NAMES"].split():
    if n not in words:
        print(n)
PY
)

total=$(wc -l <<<"$names")
allowed=$( (grep -vE '^\s*(#|$)' "$ALLOW" || true) | awk '{print $1}')
fail=0
for n in $dead; do
  grep -qxF "$n" <<<"$allowed" || { echo "dead switch (read nowhere): $n"; fail=1; }
done
for n in $allowed; do
  grep -qxF "$n" <<<"$names" || { echo "allow-list names a switch that no longer exists: $n"; fail=1; continue; }
  grep -qxF "$n" <<<"$dead" || { echo "allow-list names a switch that is no longer dead: $n"; fail=1; }
done
[[ $fail == 0 ]] || exit 1
echo "switches: $total checked, $(grep -c . <<<"$dead" || true) dead, all on the allow-list; the rest are read somewhere"
