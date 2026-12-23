#!/usr/bin/env python3
"""Parity gate: which FRIDAY_FEATURES switches exist on Linux and in the Windows tray.

Writes docs/PARITY.md and exits 1 when a switch is on one side only and is not
listed in docs/parity-declared.txt (name, then a reason). Run from anywhere.
"""

import re
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent

linux = []
lines = (root / "packaging/linux/friday").read_text().splitlines()
start = next(i for i, row in enumerate(lines) if row.startswith('FRIDAY_FEATURES="'))
# The list is one multi-line quoted string of `name|description` rows. A row may
# itself end in a quote (an escaped one in its text), so the end is the first line
# that is not a row, never the first line ending in a quote.
for row in lines[start:]:
    if row.startswith('FRIDAY_FEATURES="'):
        row = row[len('FRIDAY_FEATURES="') :]
    if not re.match(r"[a-z0-9-]+\|", row):
        break
    linux.append(row.split("|", 1)[0])

tray_src = (root / "windows-tray/FridayTray.Core/AppSettings.cs").read_text()
block = tray_src.split("Features =", 1)[1].split("];", 1)[0]
windows = re.findall(r'\(\s*"([a-z0-9-]+)"\s*,\s*"', block)

declared = {}
for row in (root / "docs/parity-declared.txt").read_text().splitlines():
    if row.strip() and not row.startswith("#"):
        name, _, why = row.strip().partition(" ")
        declared[name] = why

names = sorted(set(linux) | set(windows))
rows, bad = [], []
for n in names:
    lx, wn = n in linux, n in windows
    note = ""
    if lx != wn:
        if n in declared:
            note = declared[n]
        else:
            note = "UNDECLARED"
            bad.append(n)
    rows.append(f"| {n} | {'yes' if lx else '-'} | {'yes' if wn else '-'} | {note} |")

# Surfaces that are not switches (the Safe-Core work of docs/roadmap/friday-live.md). Hand
# written here so the table below stays generated; keep each row to what was actually run.
surfaces = [
    (
        "Responsiveness suite (`tests/e2e/responsive.sh`)",
        "16/16, gating in CI",
        "`responsive.ps1`: 16/16, gating in CI; scenario 3 drives the tray's local-answer "
        "code (parse, gate, answer) through `friday-tray.exe --local` on its own folders, with "
        "panic, the switch and the model call count checked; it does not drive the ask box. "
        "AskRunTests test the one-owner rule (AskRun), not the real Win+Y wiring: that wiring "
        "is only read and reviewed, and owed to the hardware pass",
    ),
    (
        "Baseline numbers (`tests/e2e/baseline.sh`)",
        "yes",
        "`baseline.ps1`, informational in CI; idle wakeups per second are unsupported "
        "(no cheap count)",
    ),
    (
        "Hardware scripts (`tests/hardware/`)",
        "`measure.sh`, `livebench.sh`; the run on a real machine is owed (gate G8)",
        "`.ps1` twins written and self-tested in CI, never run on a real Windows machine",
    ),
    (
        "Approval ids (a yes counts for its own card, once, 30 minutes)",
        "CLI (also used by pet and voice) and phone answers pass the id",
        "the daemon round trip (card id, bare and unknown ids refused, replay refused) runs in "
        "`ask.sh` on the installed binaries; the tray Run click is owed for the hardware pass; "
        "a terminal card is bound by its text only",
    ),
    (
        "Private mode: marker first, a failed setup keeps the block",
        "`friday private on`",
        "tray toggle writes the marker, cancels the ask in flight, then restarts; "
        "a Windows run of the daemon checks is owed",
    ),
    (
        "Results by request id (`friday-ctl goal --wait`, `result <id>`, exit 6 `unknown`)",
        "yes",
        "yes, through `friday-ctl`; `tests/e2e/requests.ps1` checks ids, `result <id>`, "
        "exit 6 and two clients on the Windows daemon; the Rust daemon-level tests are Linux only",
    ),
    (
        "Timing stamps from the host (I5: `press`, and `react` from a first-card stamp)",
        "`press` from `friday ask` with its words in hand (`/proc/uptime`); "
        "no first-card stamp yet",
        "the tray stamps the ask it hands on (the talk key's words, a question typed into the "
        "pet's box, a confirmed pet drop) with `GetTickCount64`: `press` is that to the daemon, "
        "`react` is that to the first card's show call returning; none for the ask box, a "
        "screen ask or the wake word; `tests/e2e/timings.ps1` sends the same stamp with "
        "`friday-ctl` and checks the ordered stages, bad stamps, the switch turned off and on "
        "through `friday.env`, and private mode; the tray itself is not driven in CI (unit "
        "tests: PressStampTests), the real key-to-card run is owed to the hardware pass",
    ),
    (
        "Cancel by id, `busy`, bounded queues",
        "yes",
        "yes, through `friday-ctl`; the daemon-level tests are Linux only",
    ),
    (
        'Audio-gap safety (audio lost mid-sentence: nothing asked, "I missed part of that.")',
        "wake, spoken answer, talk-over, call notes and hold to talk (`friday-ctl listen record` "
        "reads the microphone's frames with the same detector); `tests/e2e/audio-gap.sh` (a fake "
        "microphone that stalls 3 s and 0.4 s), gating in CI",
        "wake and spoken answer (same detector; exit code 7, the tray shows the notice), hold "
        "(the whole recording against the time it ran) and the daemon's mic sensor (timing "
        "against the sample count; unit tests only); never run on "
        "a real WASAPI device or through the real tray: the hardware pass",
    ),
    (
        "Record at press (the microphone opens at the key press, so a hold's first word is heard)",
        "yes, I3: `friday hold` starts `friday-ctl listen record` at the press, behind "
        "`listen-at-press` (on by default); a tap keeps nothing (what it hears stays in memory), "
        "and the desktop's microphone indicator blinks for up to 0.4 s on a tap; "
        "`tests/e2e/audio-gap.sh`, gating in CI. The pet's press-and-hold does not gain it "
        "(its own 0.4 s press starts the hold)",
        "yes, I4: the tray starts `friday-ctl listen hold --at-press` at the press, behind "
        "`listen-at-press` (on by default); a thread of its own looks at the ask key only (no "
        "keyboard hook) until the delay is over, a tap "
        "kills the process and keeps nothing, a microphone that is not clearly built in waits "
        "for the hold; `PressDecisionTests` and `tests/e2e/hold_press.py` (real recognizer, fake "
        "microphone), gating in the Windows job; the tray's own watch is not driven with "
        "real keys there",
    ),
    (
        'Exact open and switch ("open Firefox", "switch to Mail": no model when exactly one)',
        "installed apps' desktop entries (I1, #1083); `tests/e2e/open.sh`, gating in CI",
        "Start menu shortcuts to programs under Program Files or the per-user Programs folder, "
        "read only by the host (I2, #1094; Store apps, per-user apps elsewhere, shortcuts with "
        "arguments and run-as-administrator ones go to the model); "
        "`tests/e2e/open.ps1` (the real host on made-up menu folders, recorder programs) and "
        "`windows-host.Tests`, gating in the Windows job; a real Start menu and a translated "
        "Windows are owed to the hardware pass",
    ),
    (
        'Launch evidence ("Firefox opened." only when a new window of that app was seen)',
        "Hyprland's window events (I7, #1085); `tests/e2e/launch-seen.sh` with a fake event "
        'socket, gating in CI; other compositors stay "Requested"',
        "the host's window watch (I13): subscribed and baselined before the program starts, a "
        "new normal window of the started program, or of another process of the same program "
        "file, counts; `tests/e2e/launch-seen.ps1` (real host and daemon, a fixture program "
        "that opens windows) and the decision rule in `windows-host.Tests`, gating in the "
        "Windows job; real programs (splash screens, launchers, Store apps) are owed to the "
        "hardware pass",
    ),
    (
        "Terminal command reports its exit status",
        "yes",
        "yes (the cmd error level, read after a reset; the cases run on the Windows job)",
    ),
    (
        "Deterministic local commands with no provider",
        "`friday ask` answers locally",
        "the tray answers the time, the date, sums, battery, timers, settings pages and the "
        "brief itself (I8); volume, media, brightness, unit conversions, reminders and notes "
        "are declared per platform in `tests/fixtures/instant-answers.json`",
    ),
]

out = (
    [
        "# Parity: Linux and Windows switches",
        "",
        "Generated by `python3 tests/parity.py` (do not edit). A switch on one side only",
        "must be named, with a reason, in `docs/parity-declared.txt`; CI fails otherwise.",
        "",
        f"On both: {sum(1 for n in names if n in linux and n in windows)} of {len(names)}.",
        "",
        "## Safe-Core surfaces (not switches)",
        "",
        "Written by hand in `tests/parity.py`. A gap here is stated, not hidden: nothing marked",
        "owed or not built has been run.",
        "",
        "| Surface | Linux | Windows |",
        "|---|---|---|",
    ]
    + [f"| {a} | {b} | {c} |" for a, b, c in surfaces]
    + [
        "",
        "## Switches",
        "",
        "| Switch | Linux | Windows tray | Declared gap |",
        "|---|---|---|---|",
    ]
    + rows
)
(root / "docs/PARITY.md").write_text("\n".join(out) + "\n")
print("\n".join(out[-len(rows) - 2 :]))
stale = [n for n in declared if n not in names or (n in linux) == (n in windows)]
if stale:
    print("note: declared but not a gap any more:", ", ".join(stale), file=sys.stderr)
if bad:
    print("undeclared gaps: " + ", ".join(bad), file=sys.stderr)
    sys.exit(1)
