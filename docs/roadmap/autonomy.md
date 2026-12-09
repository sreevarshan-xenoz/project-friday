# FRIDAY autonomy and presence: more than an assistant

Direction agreed with the owner on 2026-11-30, after v0.13.1. It changes the
limits in AGENTS.md and in `vnext.md`, and where it disagrees with them this
file wins. Every milestone still has an exit test, is verified, and says
what wasn't.

**The promise:** give FRIDAY a goal and it does it, on its own, and tells
you. It notices what needs doing and starts on it. It feels like someone who
knows you, not a tool you operate.

## What changes, and what doesn't

| Before | Now |
|---|---|
| "The daemon acts only on an explicit request" (AGENTS.md) | It acts on a goal you gave or a mission you granted, at the trust level you chose, and takes initiative inside it. |
| FRIDAY "helps when invited" and "stays quiet" (`vnext.md`) | It is proactive. Quiet is a setting (speak budget, quiet hours, etiquette), not a rule that it never starts anything. |
| It asks before most steps | Reversible things are done and told (default); a fully autonomous level reports daily. |

**Unchanged:** every feature has an on/off switch; private mode stops
everything that leaves the computer; `friday panic` stops all of it; secrets
are never printed or logged; the resource budget (initiative comes from
events and schedules, never an endless model loop); the tone from `vnext.md`
(it reports and offers, it doesn't nag or judge your priorities); no camera,
microphone or screen unless turned on (see open decision 1).

## Trust levels

Set per goal or mission, and as a default (`friday autonomy ask|tell|auto`).

- **Ask first.** Asks before each step. Today's behaviour for most things.
- **Do and tell** (the default). Does reversible things on its own (read,
  search, open, draft, organise or rename inside your folders, run read-only
  commands, start a coding agent in its own worktree) and says what it did,
  with an undo. Asks before anything irreversible or outward-facing.
- **Autonomous.** Does everything it can for the goal and gives a daily
  report. Asks only for the hard stops.

## Hard stops: always ask, at every level

1. Spending money or signing up for anything: payments, purchases, new
   accounts, subscriptions, cancelling them.
2. Sending as you: email, chat, posts, replies, anything that leaves in your name.
3. Deleting or overwriting what it can't undo: files, data, branches.
4. Installing software or using sudo or admin rights.

**Opt-in, off by default: a spending allowance.** You may give FRIDAY a
limit (per task and per month); inside it, and only for spending, it may
pay without asking. Nothing else on this list loosens. Every spend is in the
ledger, and past the limit it asks.

## Initiative

FRIDAY notices and starts. What it notices comes from what it already
watches: a build or test failing in the project in front, a coding agent that
finished or is waiting, a standing task whose result changed, a chore you
repeat (routines), the start and end of your day, machine events (disk
full, battery).

- At *do and tell* it starts reversible work itself and says so once. At
  *ask first* it proposes. At *autonomous* it goes further and reports.
- Bounds: a speak budget (a few unprompted lines a day, in its own voice),
  quiet hours, etiquette (screen share, do not disturb), one thing at a time.
- Every initiative says why it happened, and "stop doing that" teaches it.

## Feeling like a person

What makes software feel like someone: it remembers you (facts, projects,
what you were in the middle of; exists), it has a steady character (voice,
temperament, mood; the pet's life engine is the start), it has a rhythm
(the morning brief, an evening wrap-up), it keeps its word (says it will do
X, does X, reports X), it speaks as itself ("I moved the invoices; undo?",
not a log), and it has a face (the pet, the voice, the phone).

One firm rule: person-like in presence, never deceptive. FRIDAY never claims
to be human, to you or to anyone.

## The ledger and undo

Everything FRIDAY does on its own is written to an owner-only ledger: what,
why, when, which mission, how to undo. `friday ledger` lists it, the daily
report summarises it, and a reversible action has an undo (file moves
already do: `file_undo.rs`; worktree runs: `friday agents discard`).

## What exists to build on

| Part | In the code |
|---|---|
| Steps and gates | the goal runner and its confirmation gate (`goal_runner.rs`); the agent firewall |
| Goals that repeat | standing tasks (`standing.rs`), routines (`routine.rs`), timers |
| Doing things | desktop control (UIA, AT-SPI), coding-agent runs in worktrees (`agent_runs.rs`), MCP tools |
| Undo | `file_undo.rs`, `friday agents accept|discard` |
| Memory of you | `memory.md`, thoughts, lessons, answers, workspaces |
| Character and face | `pet_life.rs` and the pet, voice, the phone app |
| Reach | `brief.rs` (morning brief), notifications, FRIDAY Mobile |

## Milestones, in order

Each has an exit test: how a person would see it work.

- **A1 Levels and hard stops.** `friday autonomy`, and the four hard stops
  enforced in the goal runner and its tools. *Exit:* at the default level,
  "tidy my downloads folder" moves the files and says so, with an undo;
  "email the landlord", "buy this", "delete the old branch" and "install X"
  each stop and ask, at every level; `friday panic` stops a task mid-way.
- **A2 Ledger, daily report, undo.** *Exit:* after the A1 tasks, `friday
  ledger` lists each with why; undo restores the files; the morning brief
  includes yesterday's report.
- **A3 Missions.** Goals that outlive one ask ("keep the build green this
  week"), resumable and reachable from the phone. *Exit:* restart the daemon
  mid-mission and it carries on and tells you.
- **A4 Initiative.** Watchers that turn events into proposals or actions
  within the level and the speak budget. *Exit:* break a build; within a
  minute FRIDAY says so once and starts a fix in a worktree (or proposes, at
  *ask first*); say "stop doing that" and it doesn't again.
- **A5 Presence.** Steady character, daily rhythm, follow-through. *Exit:*
  next day, "Friday, how did it go?" is answered from the ledger in the
  first person, and what it promised yesterday is done or said to be undone.
- **A6 Spending allowance** (opt-in, off). *Exit:* with it off every
  purchase asks; with a limit of X it pays under X without asking, asks over
  X, and each payment is in the ledger.

## Awareness, work in another window, call me (AW queue)

From the 2026-11-30 brainstorm of 21 models; the owner approved all of it, to
be built one at a time in this order (votes of 21 in brackets). Each item
keeps the milestones' rules: an on/off switch, idle budget, private mode and
the panic switch win, and the four hard stops always ask.

**Owner decision (2026-11-30):** a standing consent may be granted per
mission, never blanket: it names the sensor or data, the apps and projects,
a time limit and what may leave the device; it shows an indicator; panic and
private mode revoke it at once. Microphone and camera stay per use.

1. **AW-1 Activity and presence state** [21]. One coarse state (app, project,
   focused / in a call / away) from compositor and UIA/AT-SPI focus events,
   idle and lock, and the mic-in-use flag. No pixels, no polling.
2. **AW-2 Own workspace for each job** [21]. The job runs in its worktree and
   a marked Hyprland workspace or Windows virtual desktop, never stealing focus.
3. **AW-3 One-tap question card** [21]. Two or three options, a recommended
   default, why, what happens if ignored, and always "something else";
   redacted on the lock screen. Extends the phone Yes/No.
4. **AW-4 Quiet delivery** [21]. A do-not-disturb state; non-urgent doubts
   wait for the end of a call or a natural break and feed the brief; hard
   stops queue and are never dropped.
5. **AW-5 Rehearsal** [21]. Plan, diff, files and commands shown (labelled an
   estimate) before acting.
6. **AW-6 Undo journal** [20]. The inverse is recorded before each reversible
   step; "cannot undo" is flagged. No inverse, no autonomy for that step.
7. **AW-7 Escalation ladder** [20]. Toast, then pet or voice, then phone
   after N minutes; voice only for hard stops or deadlines; stops at the
   first answer. Urgency comes from the risk table, never a model.
8. **AW-8 Look-in pane** [19]. A glanceable card: step, last output, files
   changed, controls.
9. **AW-9 Take over and hand back** [19]. Pause at a clean point, open the
   same worktree, resume with a diff-aware re-read; one writer at a time.
10. **AW-10 Daily report** [16]. Receipts and undo links; skip empty days.
11. **AW-11 Wait without blocking** [15]. Park only the dependent branch, do
    reversible prep, never cross a hard stop.
12. **AW-12 Earned trust per action class** [14]. Suggest a promotion after
    clean runs, drop after an undo; never auto-promote; hard stops never offered.
13. **AW-13 Steer at a step boundary** [13]. Notes queue and apply at the
    next gate, shown as queued or applied.
14. **AW-14 Mission-scoped standing consent** [13]. The lease above.
15. **AW-15 Handoff and resume capsule** [11]. "Where I got to" and the next
    step when you leave or return.
16. **AW-16 Explainable context card** [10]. Shows the guess and its sources,
    with "wrong" and "not now", or pin the task by hand.
17. **AW-17 Interruption budget** [9]. A cap on pings per hour and day, shown;
    hard stops exempt.
18. **AW-18 Mission card** [7]. Done-when, allowed folders, max time, tokens
    and steps, trust level.
19. **AW-19 Learned quiet hours** [5]. Confirm once, learn from corrections only.
20. **Small:** confidence gate (risk x uncertainty x irreversibility); a
    shared notebook of what it believes; never touch pointer or keys while
    the person is active.

**Don't build** (votes): continuous screen or OCR polling [21]; mood or
attention inference from camera, voice or typing [11]; acting as you without
the hard stops [10]; pretend-human personality [9]; a global or default
autonomy switch, auto-promotion by habit [9]; "I noticed you..." proactive
suggestions [9]; model polling or an "anything to do?" loop [8]; keystroke or
clipboard logging [7]; always-on mic or wake word [7]; a cursor-moving agent in
the live session or a nested desktop per job [7]; constant pings, voice as the
default channel [7]; swarms of self-started goals [4]; a Recall-style
timeline [4]; cloud sync, accounts or relay dashboards [3].

**Still open between models:** how long to wait for an answer (most: continue
the reversible parts; never a timeout default on an irreversible step); batch
doubts versus ask early (start with batching, measure); whether to detect a
call from the mic-in-use flag (audio-session metadata only, never audio).

## Built so far (2026-12-01, v0.15.0)

A1 levels and hard stops (`act` is the default, do and tell), A2 ledger and
the opt-in daily report, A3 missions (`friday mission`), A4 initiative as
`friday guard "<command>"` (a check of yours that starts FRIDAY when it
starts failing; polling at the interval you chose, the model cannot create
one), A5 follow-through ("how did it go?" is answered from the ledger),
AW-1 presence, AW-2 job workspace, AW-3 question card, AW-4 quiet delivery,
AW-7 escalation ladder, AW-8 look-in card, AW-9 take over, AW-10 daily
report. AW-6 is mostly covered: the undo journal records the inverse of
files, volume and windows, and at `act` only steps with an inverse run
(terminal commands go through a strict allowlist). AW-5 rehearsal,
AW-11 wait without blocking, AW-13 steer at a step boundary, AW-14
mission-scoped standing consent (per mission lease only), AW-15 handoff
capsule, AW-16 context card, AW-17 interruption budget, AW-18 mission card
and AW-19 learned quiet hours are built. AW-12 earned trust and A6 spending
allowance (opt-in) are being built; the confidence gate has a design only.

## Open decisions for the owner

1. **Screen, camera and microphone** (answered 2026-11-30: standing consent per mission only, see the AW queue). AGENTS.md says screen capture needs
   per-use consent, and that stays until you decide. A proactive FRIDAY could
   use a standing consent for a mission you grant. Keep per-use, or allow standing?
2. **The autonomous level:** a global switch, per mission, or both?
   (Proposed: both, with the default at *do and tell*.)
3. **The daily report:** when, and where (phone notification, FRIDAY Shell, voice)?
4. **The character:** the pet (Mote) as FRIDAY's face and voice, or a named person-like character?
