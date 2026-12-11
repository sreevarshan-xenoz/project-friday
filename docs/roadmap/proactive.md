# A more proactive FRIDAY: reflexes, proposals and a morning digest (2026-12-09)

Owner: "I want FRIDAY to be more autonomous and proactive." Studied: The Harness and
Ghost Bot (EvolvingLMMs-Lab, MIT): a reactive layer that evaluates incoming events
locally at zero model cost, recurring patterns turned into tested programs, and a
safety layer with daily budget caps and desktop yield. FRIDAY already has most of
the safety half (`autonomy.md`: levels, the four hard stops, missions, earned
trust, the ledger and undo, desktop yield, the interruption budget) and several
single-purpose watchers (`watch`, `unit-watch`, `crash-watch`, `pressure-watch`,
`friday guard`, standing tasks with a few triggers, routines). What is missing is
the piece that joins them: one place where an event from any source can trigger a
reaction without a model call, and a way for FRIDAY to offer new reactions. Where
this file and `autonomy.md` disagree, `autonomy.md` wins.

## Decisions (owner, 2026-12-09)

- Build, in order: the event-to-reaction engine ("reflexes"), FRIDAY proposing
  reflexes from your habits, and the morning "what needs me today" digest. The daily
  budget for autonomous work is left for later; the engine gets a plain cap on
  reflex runs per day in the meantime.
- **A new kind of reaction is a suggestion first.** A card offers it (yes, not now,
  never for this). After a yes it runs on its own for reversible things and tells
  you, with undo. The four hard stops, private mode and `friday panic` are
  unchanged and always win.
- A short plan first (this file), then one pull request at a time.

## 1. Reflexes: events in, reactions out, no model in the middle

- **An event** is a small structured record: `source` (mail, calendar, forge, files,
  system), `kind` (needs-you, starts-soon, review-requested, ci-failed, new-file,
  unit-failed), a stable `key`, a one-line masked `summary`, a time, and a few typed
  fields (a sender address, a repo and number, a path, a minute count). Raw text from
  outside (a mail body, an issue body, a file's contents) is never in an event.
- **A rule** (a reflex) is `when` (a source, a kind and field tests: equals, glob,
  at-least, within) and `then` (one reaction) with a cooldown and a daily cap. The
  tests are deterministic: no model call decides whether a rule fires. Rules live in
  `reflexes.json` in the config folder (hand-editable, versioned), listed with
  `friday reflex list|show|disable|remove`.
- **Reactions**, in order of how much they do: **tell** (a notice through the
  interruption budget), **prepare** (make something local: a mail reply draft, a
  PR-status summary, a calendar prep card; never post, send or change anything of
  yours), **goal** (run a goal at your trust level; events are unattended, so the
  same limits as a standing task apply: reads and reversible steps run and are told,
  everything else holds for you). Event text never becomes part of the goal beyond
  its typed fields.
- **Sources, in the order they are built** (all pushed, none polled, except the forge,
  which has no push and is read only on a timer the person sets; `tests/zero-poll.sh`
  stays green): mail (a message triaged as needs-you or bill, from the existing
  triage), calendar (one timer to the next event, "starts in N minutes"), forge (a
  review request or failing CI from the person's own `gh`/`glab`, read on a
  schedule they choose), files (a folder you name, by inotify or
  ReadDirectoryChangesW), system (the existing unit, crash and pressure watchers,
  moved onto the same bus without changing what they say).
- **Defaults.** A rule starts as a **suggestion**: the first time it matches, a card
  shows what would happen and asks. Yes makes it automatic (do and tell); not now
  snoozes it a week; never removes it. Private mode silences all reflexes; quiet
  mode delays them; they share the interruption budget; each rule has a cooldown and
  a daily cap, and there is a cap of 20 reflex runs a day in total. `friday panic`
  stops every reflex and keeps them off until turned on.
- **Capabilities**: `reflex.read` (see events), `reflex.tell`, `reflex.prepare`,
  `reflex.goal`; person-made only (a mission, an agent or text from outside cannot
  create or enable a rule). The switch is `reflexes` (off by default for the goal
  reaction; tell and prepare are on once a rule exists).
- **Settings**: a Reflexes page listing each rule in plain words ("When a mail from
  X needs you, tell me"), on or off, last fired, and delete.
- **Exit test**: with a fake mail source, a rule "when mail needs me, tell me"
  suggests itself once, then after yes fires on the next event with no model call and
  respects the cooldown; a malicious mail cannot create, change or enable a rule; a
  goal reaction holds at a hard stop and says so; private mode, quiet mode, the
  interruption budget and the daily cap each stop it; panic stops it; a disabled
  rule never fires.

## 2. FRIDAY proposes reflexes from your habits

- **What it looks at** is only what you asked FRIDAY to do: the ledger of your asks,
  goals, routines you ran by hand and notices you acted on. Never the screen, the
  keyboard or other apps. Local, opt-in, off by default (`reflex-proposals`).
- **The rule of three.** When the same kind of ask or action recurs three times in
  ten days, at a similar time or after the same event, FRIDAY offers once to make it
  a reflex ("You ask for your PR queue most mornings. Do it at 9 and tell you?").
  Yes creates a rule (as a suggestion-then-automatic reflex per section 1, shown to
  you in full before it is saved), not now snoozes a week, never stops that pattern.
  Never automatic, hard-stop kinds are never proposed, and one offer a day at most,
  inside the interruption budget.
- **Exit test**: three identical asks across a week produce one offer; yes writes
  exactly the rule the card showed; never is remembered; a hard-stop pattern (a
  repeated "send") is never offered; nothing is offered in private mode.

## 3. The morning "what needs me today" digest

- One card at your first activity of the day (or a time you set), and the same text
  at the top of the daily report: mail triaged as needs-you and bills with due dates,
  today's calendar and what to prepare, review requests and failing CI, drafts waiting
  in your Drafts folder, follow-ups with no reply in three days, and approvals still
  waiting. Counts and one line each, with "show me" for the detail.
- **Local only.** It reads the existing caches and the ledger; if a model is used for
  the wording it is a local model, and without one the sentences come from templates.
  A source you have not enabled is simply absent. Private mode shows nothing.
- It is the same card the mail plan called step 5, widened to the new sources.
- **Exit test**: with fake sources the card lists the right items in order, skips an
  empty day, is silent in private mode, and never contains raw mail or issue text.

## Build order, one PR each

1. The reflex engine: the event type, the rule store, the matcher, the suggestion
   card, `friday reflex`, the caps, with the mail and calendar sources, and an
   injection corpus (events and rules that try to widen themselves).
2. The forge, files and system sources onto the bus. **Built**: `reflex_sources.rs`;
   `friday reflex source list|forge every <dur>|forge off|files add|files remove`; the forge
   on the person's own timer (5 minutes at least, off by default), files by the system's
   file-change notification (the `notify` crate), the unit, crash, pressure and disk
   watchers publishing at the moment they already speak; free text (a file name, a check,
   a unit) can be matched by a rule but never goes into a goal; injection corpus extended.
   **Trust foundations built** (the roundtable's foundations 7, 8, 11 and 12, `reflex_trust.rs`):
   shadow mode (`friday reflex add --shadow`, `friday reflex shadow <id> [days]`, a per-rule
   "would have" log, one end-of-period card with yes / not now / never, `shadow-report`); per-rule
   stats and a landfill review every 30 days (one card, only the person's yes removes);
   expiring leases (`friday reflex pause <id> <duration>`, `friday quiet for <duration>`, `friday
   reflex pauses`, one timer to the nearest date); a staleness stamp (`observed_at` on every event,
   limits by source, `--max-age`, the age on cards and ledger lines, "dropped: stale" in `friday
   reflex events`); and `friday reflex why` with the last five decisions and their reasons.
3. The reflexes Settings page, on both apps.
4. The morning digest (it needs only the sources, so it can move ahead of 3). **Built**:
   `digest.rs`; `friday digest [show|at <HH:MM>|at first-activity|on|off|status]`, switch
   `morning-digest` (off by default); built from the mail triage cache, the calendar files, the forge
   source's own record (`forge-seen.json`, written at each look so the digest never calls `gh`), the
   action log (drafts FRIDAY saved), the agent runs and the reflex files, with templates and the
   secret masker; one card a day through the interruption budget (kind `digest`) at the first
   activity after 05:00 or a set time, once per day (`digest-day`), private mode computes nothing,
   quiet and calls delay it, panic stops it; the same text first in `friday brief` and the daily
   report. Left out: "no reply in three days" (the triage keeps no Sent folder data).
5. Reflex proposals. **Built**: `reflex_propose.rs`; `friday reflex proposals [list|on|off|forget <pattern>|yes|later|never <pattern>]`, switch
   `reflex-proposals` (off by default; it also needs `reflexes`). The record is `reflex-asks.jsonl`: written at the moment of a typed
   `friday ask` (no selection, screen, paste or follow-up), a `friday goal` or a routine run by hand, as a fixed intent (PR queue, mail
   triage, today's calendar, what you missed, a saved routine) with the part of the day and the reflex event of the 15 minutes before, never
   the ask's words; an ask with any other word or a second topic, a hard-stop ask, private mode, panic and agent, mission, standing or reflex
   runs write nothing. Three times in 10 days (asks within 30 minutes count once) makes one offer a day at most, a line in the digest when
   it is on, else one card through the budget (kind `reflex`) that quiet mode and calls hold back; the card shows the exact rule; yes writes
   exactly it as the person's, in shadow for 7 days, with its origin in the rule and the action log; not now and an unanswered week snooze
   it a week; never persists until `forget`. To give a time-of-day rule something to wait for, the clock became a source (`clock day-part`
   at about 09:00, 14:00 and 19:00, one sleep to the next, only while a rule waits for it). Left out: the notices-acted-on source is
   in the record's code but nothing calls it (no existing notice maps to one of the five intents; the digest's "Show me" would only
   propose the digest itself).

6. The starter kit, the first five. **Built**: `reflex_kit.rs`; `friday reflex kit list|add <name>|remove <name>`,
   no switch of its own (it lives under `reflexes`). Five templates the person adds by name from a terminal, each an
   ordinary rule (origin `starter kit`) that starts in shadow for 7 days unless `--now`, each using only tell and
   prepare with a registered local hook (no model, no network): `space-hogs` (a ranked list with sizes and the exact
   commands, never a delete), `backup-freshness` (a morning check on FRIDAY's own backups or a folder or file named,
   told once per stale backup, also in the digest, never runs a backup), `canary` (decoy files with a recorded hash,
   watched by the files source; a change, rename or removal is a critical tell that skips quiet mode and the budget,
   and `--freeze` pauses reflexes, goals and standing tasks), `guard-explainer` (the last 40 lines of a failing
   `friday guard` check, masked and capped, with the `git diff --stat`), `downloads-tidy` (the `friday tidy` preview as
   a card the first time, then one new file at a time, a taken name gets a number, `friday tidy undo` works). To make
   them possible the engine gained: hooks that report what they made and a sentence for the notice, a hook that can
   say there is nothing to do (silent, no budget used), a preview on the card, the `files canary-changed` and `guard
   failed` events, and `friday guard` keeping the masked tail of a failing check. Left out: the other ten of the
   fifteen, and a `friday tidy undo` that is also an entry in `friday undo`'s journal (that one has no kind for it).

7. The starter kit, the other five: **built** (starter kit: ten built). `waiting-on` (mail you sent with no reply in N days,
   one digest line each, from the headers the mail triage keeps of a Sent folder you granted; no card, no draft),
   `meeting-prep` (a pack half an hour before, one card ten minutes before: domains, the last three mail subjects,
   open forge items; the notes part waits for the notes integration, which is not on this branch), `open-loops` (a
   "finish or drop" digest list; `friday reflex kit drop <key>` only stops listing; nothing is closed), `bill-dates`
   (digest lines from 3 days before, one card on the due day, never pays) and `ci-red-triage` (a detached worktree of
   the failing commit in FRIDAY's own folder for a repo you listed, a ready note, no agent started; removed when the
   check passes or after 7 days, only if unchanged). To make them possible the engine gained: a hook result that is
   counted but shows no notice (and costs no interruption), the calendar parser keeping the domain of each attendee,
   the forge look keeping a failing check's commit and first log lines, and a commit-aware key for a failing check.
   Left out: the remaining five of the fifteen.

Each step ends with its exit test, a switch, a parity line and an honest paragraph
in `docs/USING.md` that says what it never does.

## Not building

Learning from the screen, keystrokes or other apps; rules written by a model without
you seeing them; any reflex that sends, spends, deletes or installs without the
existing ask; a reflex that fires from a free-text match on outside content; a
marketplace of shared reflexes.

## Risks

Notification fatigue (the budget, cooldowns and caps are the answer, and the first
version is deliberately small); a rule that fires on text from outside (events are
typed fields only); a surprising action after a yes (reflexes tell and keep an undo,
and goal reactions hold at every hard stop); two rules fighting (the engine runs
each event through every matching rule once and logs it).
