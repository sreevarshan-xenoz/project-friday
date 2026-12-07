#!/usr/bin/env bash
# Shared synthetic day-one scenario seeding for tests/e2e/day-two.sh and
# tests/e2e/day-two-real.sh. Sets PROJ_A and PROJ_B in the caller's shell.

day_two_seed_files() {
  local w="$1"
  local py="$2"

  PROJ_A="$w/repos/site-alpha"
  PROJ_B="$w/repos/site-alpha-docs"
  mkdir -p "$PROJ_A" "$PROJ_B"

  git -C "$PROJ_A" init -q -b alpha-main
  git -C "$PROJ_A" config user.name "Test"
  git -C "$PROJ_A" config user.email "t@example.com"
  printf 'fn main() {}\n' >"$PROJ_A/app.rs"
  git -C "$PROJ_A" add app.rs
  git -C "$PROJ_A" commit -q -m "initial alpha commit"
  printf '// wip\n' >"$PROJ_A/wip-alpha.rs"

  git -C "$PROJ_B" init -q -b docs-main
  git -C "$PROJ_B" config user.name "Test"
  git -C "$PROJ_B" config user.email "t@example.com"
  printf '# Guide\n' >"$PROJ_B/guide.md"
  git -C "$PROJ_B" add guide.md
  git -C "$PROJ_B" commit -q -m "initial docs commit"
  printf '# Draft\n' >"$PROJ_B/draft-docs-only.md"

  "$py" - "$w" "$PROJ_A" "$PROJ_B" <<'PY'
import json, os, sys, time
W, proj_a, proj_b = sys.argv[1], sys.argv[2], sys.argv[3]
now = int(time.time())

# Saved workspace for A (used first, then deleted to test missing-resource reporting).
with open(os.path.join(W, "data/friday/workspaces/site-alpha.json"), "w") as f:
    json.dump({
        "name": "site-alpha",
        "saved": now - 3600,
        "project": proj_a,
        "windows": [],
    }, f)

# One finished run (earlier day) and one unfinished run for A, plus a run for B.
runs = [
    ("r-done", "opencode", proj_a, "FINISHED_ALPHA_RUN_OLD", "done", now - 2 * 86400, now - 2 * 86400 + 60),
    ("r-open", "opencode", proj_a, "UNFINISHED_ALPHA_MIGRATION", "running", now - 1800, None),
    ("r-b", "opencode", proj_b, "UNFINISHED_DOCS_ONLY_RUN", "running", now - 1800, None),
]
for rid, agent, folder, req, status, started, ended in runs:
    rec = {
        "id": rid,
        "agent": agent,
        "folder": folder,
        "request": req,
        "task": req,
        "status": status,
        "started": started,
    }
    if ended is not None:
        rec["ended"] = ended
    with open(os.path.join(W, "agents", f"{rid}.json"), "w") as f:
        json.dump(rec, f)

# One past failure lesson for A.
with open(os.path.join(W, "lessons.jsonl"), "w") as f:
    f.write(json.dumps({
        "ts": now - 1800,
        "goal": "deploy site-alpha staging",
        "failed": "ALPHA_LESSON_MISSING_ENV",
        "fixed": None,
        "project": "site-alpha",
    }) + "\n")
PY
}

# Usage: day_two_seed_decisions <proj_a> <proj_b> <ctl_cmd...>
day_two_seed_decisions() {
  local proj_a="$1"
  local proj_b="$2"
  shift 2
  local out1 out2 out3
  out1=$(cd "$proj_a" && "$@" decisions remember "ALPHA_SUPERSEDED_SQLITE_CHOICE" 2>&1)
  out2=$(cd "$proj_a" && "$@" decisions remember --supersedes d-1 "ALPHA_ACTIVE_POSTGRES_CHOICE" 2>&1)
  out3=$(cd "$proj_b" && "$@" decisions remember "DOCS_B_ONLY_MARKDOWN_CHOICE" 2>&1)
  if grep -q "Remembered d-1 for site-alpha" <<<"$out1" \
      && grep -q "Remembered d-2 for site-alpha (supersedes d-1)" <<<"$out2" \
      && grep -q "Remembered d-1 for site-alpha-docs" <<<"$out3"; then
    return 0
  fi
  echo "$out1 | $out2 | $out3"
  return 1
}
