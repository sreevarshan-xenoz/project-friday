# Ideas from Open Vetta

Open Vetta (`openvetta/open-vetta`, Apache-2.0) is an open-source desktop AI
agent for real work: a TypeScript/Electron app with projects and sessions, MCP
and skills, a git panel, remote SSH projects, batch tasks, an IM gateway and a
mobile client. It overlaps FRIDAY's agent side, but it is a heavy windowed app
and FRIDAY is a light Rust assistant built around what is on your screen, so
this is a list of ideas worth borrowing, not code to take.

Status of this note: written on 2026-12-05 from Open Vetta's README and file
layout only. Nothing here was checked by running it or reading its source, and
each idea needs its own design before anything is built. Nothing is approved to
build yet; the owner picks.

## Ideas, with how each fits FRIDAY's rules

1. **Review each turn of an agent run.** Open Vetta shows only the files the
   agent changed in the last turn, lets you revert or restore them one by one,
   and lets you comment on lines and send all the comments back at once. FRIDAY
   has the supervisor cards and the undo feed but no per-turn change review.
   Fits: reversible things are done and told, and "delete or overwrite" is a
   hard stop. Smallest build: a "what changed this turn" list on the agent run
   card with a per-file revert that reuses `file_undo`.
2. **Commit messages that follow the project's own rules.** It writes the
   message from the diff, following the rules in the project's `AGENTS.md` or
   `CLAUDE.md` first, then a template, then the style of recent commits.
   Small and local. Fits: it only drafts; the person commits.
3. **A "what needs you" list for GitHub.** Review requests, own pull requests
   with failing CI, mentions and assignments in one list, and the AI is told to
   draft first and wait for the person's yes before it posts, merges or pushes,
   with the exact command shown first. That is the same rule as FRIDAY's hard
   stops (sending as you). Smallest build: a read-only list using `gh` that the
   morning brief can show.
4. **Remote projects over SSH.** Commands, edits and searches run on the other
   machine while keys and history stay local; a port-mapping panel lists what
   runs on the host. Needs a design for what leaves the computer (the four hard
   stops, private mode) before anything is built; probably later.
5. **Batch tasks.** Run a task that worked once across several folders, or
   schedule it. FRIDAY has missions and standing tasks; the missing part is
   "do the same for these folders" with the mission card's limits applying to
   each. Fits the autonomy roadmap (AW-18, the mission card).
6. **Skills and plugins from a marketplace.** Reusable skills, MCP servers and
   plugins to install. FRIDAY has MCP import and skills; a marketplace is a
   supply-chain risk (installing is a hard stop) and is last in line.

## Not taking

- The Electron footprint and the window-first design: FRIDAY has a resource
  budget (idle under 0.5 percent CPU and 120 MB).
- The design canvas: not FRIDAY's job.
- Anything installed by default: every idea above stays off until turned on.

## Why watch it

It ships almost daily, which is a good source of ideas and a bad thing to
depend on. The watch line is in `ecosystem-backlog.md`.
