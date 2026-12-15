# Ideas from Freefall, 2026-12-15

Status: notes, nothing built. Source: the public repo `walidboulanouar/freefall`
(MIT, created the same day, about 360 stars, Python plus Swift), read through
the GitHub API: its README, its file list and its safety gate. Nothing of it
was installed or run (it asks for Screen Recording, Accessibility and Input
Monitoring). Its headline claims ("the #1 open-source alternative to OpenAI
Skydive") are unverified, and its own README calls Live mode a preview with
the OpenAI Realtime backend never run against the live API.

## What it is

A voice and screen agent for **macOS only**: a Swift menu-bar app (ScreenCaptureKit
capture, Quartz mouse and keyboard events, Accessibility) talking over a local
WebSocket to a Python "brain": a planner model that writes one command per line
(`click`, `type`, `press`, `drag`, `scroll`), a small decision model for bounded
questions (is this speech for me, is the step done, is this action risky, is the
plan stale), a safety gate, an MCP server, and an on-screen companion that shows
where it is about to act. Its default modes are dry-run, background (acts inside
another app while your pointer stays put) and drive.

## Not for FRIDAY

- The app and its Swift, ScreenCaptureKit, Quartz and Keychain code: macOS only;
  FRIDAY is Rust, Windows and Linux.
- Gemini Live, OpenAI Realtime and Gemini Computer Use as the default brain: they
  stream the screen and voice to a cloud model all the time. FRIDAY asks per use.
- Its safety gate as a design: a regex deny list and a model "risk score" with
  macOS key combos. FRIDAY's four hard stops (money, sending as you, deleting or
  overwriting, installing or sudo) plus the trust levels are stronger.
- Already in FRIDAY: an MCP client with per-server switches, `friday trace` (stage
  timings), `friday panic` and its drill, agent takeover, "FRIDAY as an MCP server"
  (already planned: `after-0.7.3.md` item 17, `after-0.8.2.md` AGT-7).

## Take

| # | Idea | Why it helps FRIDAY | What exists today | Size |
|---|---|---|---|---|
| 1 | **A stale-plan guard**: before a queued screen action runs, check that the screen still looks like it did when the step was planned (a cheap change fingerprint), and re-plan when it moved. | A goal that clicks or types into a window that changed since planning is a real failure class; this is cheap and makes UI goals safer. | The goal runner acts on what it planned; no screen-changed check. | S |
| 2 | **"You touch it, it pauses"**: while FRIDAY is driving the UI, any real mouse or keyboard input from you pauses it at once (and Esc twice stops it). | The natural "I take over" gesture. FRIDAY has panic and agent takeover, but nothing that notices you grabbing the mouse mid-action. Event-driven only: an idle-notify event on Wayland compositors that have it, a low-level input hook only while an action runs on Windows. | `friday panic`, `agent-takeover` (coding agents). | M |
| 3 | **Show where, then do** (dry-run with a visible target): at the trust level that asks first, ring the control it is about to act on (the new "show me where" ring), with the reason, before the click. | Makes the ask-first level concrete and checkable at a glance; reuses the ring, the finder and the anchored pill, no new surface. | Show me where (Linux and Windows), trust levels in `autonomy.md`. | M |
| 4 | **A fixture app for end-to-end UI tests**: one tiny test window per platform (a GTK window on Linux, a WinForms form on Windows) with named buttons, a search box, a password box, a label that shows the last action, used by `tests/e2e` to prove `ui.where`, point asks and UI actions in CI. | The show-me-where work was proven by hand in VMs with throwaway forms; a permanent fixture turns that into a test that runs every time. | Throwaway forms in helper scripts; `tests/e2e/ask.sh`, `hotkeys.*`. | M |
| 5 | **Safety checks that overlap the model's writing**: when a plan streams in, assess each step's risk while the next one is still being written, and ask the person in order. | Cuts the wait before the first action of a multi-step UI goal without skipping any check. Needs the streaming-plan idea below. | Risk checks run per step, in series. | M |
| 6 | **Run each step as soon as it is written** (the planner emits one command per line and each runs when its line is complete). | Latency for UI-driving goals; only for steps that need no later step's result. | The goal runner plans, then acts. | M to L, measure first |
| 7 | **More clocks per UI action** (observation, dispatch, app response, feedback) in `friday trace`. | Tells where the time goes in a slow UI step. | `friday trace` has the ask stages. | S |
| 8 | **The tool list as the shape of "FRIDAY as an MCP server"**: observe the screen (with consent), run a task, task status, act through the gate, stop, set mode; stdio by default and a bearer token for HTTP on localhost. | Gives the planned AGT-7 a concrete, small tool list; every tool still behind its own permission and the hard stops. | Planned, not built. | M |

Check before relying on any of them: row 2 needs a real test on Hyprland, Sway and
Windows; row 6 needs a latency measurement first (planning may already be a small
part of the wait); row 4 follows the "a subsystem earns its place" rule (it has a
call from a test and a person would notice a regression).

## If code is ever ported

The repo is MIT, so code can be ported into AGPL FRIDAY with its copyright header
kept and a line in `CREDITS.md`. Nothing here needs that: the ideas are small and
the useful parts of the repo are macOS code.
