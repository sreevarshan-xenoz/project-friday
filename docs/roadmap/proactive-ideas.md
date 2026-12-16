# Making FRIDAY proactive: 252 ideas, the roundtable and what to build first (2026-12-09)

Asked 12 independent sources the same brief (Claude Fable and Sonnet, codex, kiro-cli,
cline, ChatGPT twice, Gemini, Grok, Qwen, DeepSeek, Mistral; opencode's free models were
out of quota, Kimi needed a login, agy was out of quota): "make FRIDAY far more autonomous
and proactive". Merged and clustered into **252 distinct ideas** (the master table is
section A below, with votes, size, level and risk per idea). Then a roundtable on the merged
list with ChatGPT (two chats) and Claude Fable. This file is the result. It is input for
`proactive.md` (the plan) and `autonomy.md` (which wins on any disagreement).

**Read the status marks with care.** They were made by reading file headers and keyword
searches against an older checkout. Mail (read, triage, reply drafts), GitHub and GitLab
reads, and Obsidian notes are now built and merged (`mail_*`, `forge*`, `notes*`), so an
idea marked NEW or PARTIAL because "there is no mail yet" is further along than it says.

## The roundtable in one page

All three voices said the same first thing: **build the autonomy machinery before the
automations.** Otherwise 252 ideas become 252 maintenance problems for one maintainer. Votes
show demand, not what to build first.

### The 14 contested points: the verdict (all three agree unless noted)

| # | Contested point | Verdict |
|---|---|---|
| 1 | Break and posture nudges (11 votes) | Opt-in timer only, off by default, no camera. Never the default; one of the classic annoyances. |
| 2 | Mood inference from typing | No. Stated mood only. |
| 3 | Clipboard secret guard | No background watching. Check only at the moment text is about to go to a model, or when asked; nothing stored. |
| 4 | How fast to switch off a rejected reaction | Two dismissals pause it (30 days); one "never" is permanent and survives restarts and updates; an undone action pauses that reflex at once. |
| 5 | First file move (Downloads tidy) | Ask once per rule, then do-and-tell with undo. |
| 6 | Calendar writes | Only your own solo blocks, after opt-in. Anything with other people asks or is never touched. |
| 7 | Auto-remediation | Restarting a user service is do-and-tell; cache cleaning, deletes and updates ask. |
| 8 | Spending allowance | Split 2 to 1. Two ChatGPT chats: a limit never replaces per-payment approval. Fable: keep the owner's design (a limit you set is the approval) and add: the first payment to a new payee always asks. Recommended: the owner's design plus the new-payee rule. |
| 9 | Urgency and the interruption budget | Urgency reorders the queue; it never raises the budget. |
| 10 | Night work | Model-free jobs only, opt-in, on AC, no automatic wake, one paragraph in the morning. |
| 11 | The pet as the face of notices | An optional skin, never the only channel; a pet-free mode is equal. |
| 12 | Feature tours | No schedule, no weekly "trick". One contextual tip when you just did it the slow way. |
| 13 | Birthday and occasion drafts | Remind with facts; draft only when asked; never send. |
| 14 | Locking the screen or muting the mic as a break enforcer | Never. |

### What the merged picture is missing

- **Reliability:** crash recovery, doing each thing once (idempotency), event dedupe, two safe reflexes that fight each other.
- **Measurement:** accept, undo and dismiss rates per reflex, so there is a rule for killing one that is not earning its place.
- **Prompt injection** got only 2 votes but is the top risk once mail, web and issues feed reflexes.
- **Stale facts:** acting on old data; a card should say how old its source is or be dropped.
- **Maintenance cost:** most top ideas are per-vendor mail parsers that rot; one maintainer.
- **Outcome verification:** a step that ran is not a goal that was reached.
- **Windows parity** per signal; the **cold start** (week one has no history); **model outages**
  (everything essential must survive a provider failing); resource and energy budgets.
- **"Show and delete everything you learnt about me"**, and avoiding dependence on FRIDAY.
- The top 25 is a **generic productivity list**; little of it uses FRIDAY's own edge (screen
  context, coding agents, system signals).

### Twelve foundations, in build order, before most of the 252

1. **Typed events with dedupe** (the same event twice makes one reaction; recorded events replay).
2. **A reflex is one record** (trigger, source, level, undo) and a **policy kernel** that
   the hard stops cannot be bypassed through; **text from outside never chooses an action**
   (an injection corpus per source).
3. **Ledger plus undo and a transaction journal:** every do-and-tell is undone by one command;
   a crash midway recovers without a duplicate effect.
4. **The presence gate:** zero cards while typing, on a call, sharing the screen, full screen or in focus.
5. **The why-card:** every card says its trigger, its evidence, how old the data is and what it did not check; `friday why`.
6. **Card identity and batching:** the same fact never shows twice; non-urgent items land only in the digest; the budget is a ceiling.
7. **Backoff and a permanent "never"**, plus **expiring preferences** ("quiet for 2 hours" restores itself).
8. **A staleness stamp** on every fact a reflex uses.
9. **Conflict arbitration and an outcome verifier** (two reflexes cannot fight; a failed outcome is not reported as success).
10. **A resource governor:** jobs respect CPU, RAM, battery and network ceilings.
11. **Shadow mode:** a new reflex runs silently for a week and records "I would have done X, you did Y"; trust is then offered with evidence (the regret ledger).
12. **Per-reflex stats and a landfill review:** reflexes that never fire or are accepted under 30% of the time are proposed for removal.

The interruption auction (items bid for the daily slots) split the voices (two for, Fable
against: "sorting by accept rate is enough"). Start with the sort; revisit later.

### The starter kit: 15 reflexes, in build order

All opt-in, none sends, spends or deletes. Source in brackets, then the reaction.

1. **Space-hog list** [disk] tell: turns the full-disk alarm into a ranked list.
2. **Backup freshness** [backup timestamps] tell: catches the quiet failure.
3. **Canary tripwire** [a few planted files] tell: ransomware sign, no model.
4. **Guard failure explainer** [`friday guard`] tell: adds the diff and the failing test.
5. **Downloads tidy** [file events] ask once per rule, then do-and-tell with undo.
6. **Waiting-on nudge** [mail, Sent folder] tell, in the digest.
7. **Pre-meeting prep pack** [calendar, notes, mail] prepare (12 of 12 votes).
8. **Open loops list** [ledger, missions] tell, framed as "finish or drop".
9. **Bill and due-date extractor** [mail] prepare, with the source line.
10. **CI red triage** [GitHub or GitLab] prepare a fix branch in a worktree.
11. **Dependency advisory watch** [repos] tell, weekly.
12. **Attachment and receipt filer** [mail] do-and-tell, moves only.
13. **Forgotten-attachment check** [a draft] tell, no model.
14. **Morning digest** [all of the above] tell (already planned).
15. **Reflex proposals** [your own repeated asks] suggest (already planned).

Held in reserve because they use FRIDAY's own edge: **second opinion on an agent's diff**,
**where-you-stopped note**, **stale branch sweep**.

### What to cut (the voices' union; 4 are cut by all three)

Camera posture; typing-mood inference; always-on clipboard watching; forced screen lock or
mic mute; weekly feature tours; automatic PC wake; a mandatory pet; automatic payments,
sends, deletes and update installs; self-granted permissions; moving or declining meetings
with other people; reverse stand-up; anti-goal enforcement; parallel futures; slow agent;
letter to future self; wind-down lectures; leave-now alerts (needs a maps service); the
interruption auction (for now). Fable also cuts: the break nudge as a default, birthday
drafts, the subscription ledger (parser rot, false totals: it has 11 votes, so this one
is the owner's call), duplicate finder (ends in a delete) and read-later aging.

### Decisions this leaves for the owner

1. The spending allowance wording (point 8): keep your design and add "the first payment to a
   new payee always asks"?
2. The subscription ledger: build it despite the parser-rot warning (11 votes) or cut it?
3. Whether the break nudge exists at all, even as an opt-in timer.

---

# Merged brainstorm (all 252 ideas)

Merged from 12 independent answers to the brief in `brief.txt`. Read-only synthesis; the only file written is this one.

## Sources and vote labels

| Label | Source | Notes on extraction |
|---|---|---|
| fable | claude-fable.txt | 54 ideas, clean |
| sonnet | claude-sonnet.txt | 61 ideas, clean |
| codex | codex.txt | 50 ideas (answer printed twice, thinking trace ignored) |
| kiro | kiro.txt | 60 ideas, clean |
| cline | cline.txt | 60 ideas; tool/thinking trace ignored; the final answer was cut off after "Slow agent", so its top 10, annoy list, never list and unusual three come from its own draft in the same file, plus the extra weird items from that draft (coin-flip delegate, window ghost) |
| gptP | web-gpt-project.txt | 63 ideas (page chrome stripped) |
| gptX | web-gpt-plain.txt | 50 ideas |
| gemini | web-gemini.txt | 48 ideas |
| grok | web-grok.txt | about 63 ideas, plus 6 weird ones |
| qwen | web-qwen.txt | 50 ideas |
| deepseek | web-deepseek.txt | 58 ideas (thinking text ignored, final answer used) |
| mistral | web-mistral.txt | about 72 ideas |

Ignored as instructed: kilo.txt and web-zai.txt (empty or unfinished).

## How to read this

- One row is one canonical idea (near-duplicates clustered). Votes = how many of the 12 sources proposed it, with labels. A source counts once per idea even if it proposed two variants of it.
- Level is one of: tell, prepare, do-and-tell, needs approval. Size is the most common estimate (S, M, L) among the sources that gave one; where they differed I took the middle or the majority.
- Status was checked against the repo (2026-12-09): `docs/USING.md` headings, `docs/roadmap/autonomy.md`, `proactive.md` and `integrations.md` / `integrations-2.md` (these three live only on branches `origin/docs/proactive-plan`, `docs/integrations-plan`, `docs/integrations-2`), the 120 or so files in `services/mobile/src`, and keyword greps. EXISTS = a module or command already does it; PARTIAL = a building block exists or the idea is planned but not built, with what is missing named; NEW = nothing found. The status is from file headers and greps, not from running the code, so treat PARTIAL/EXISTS as a pointer to check, not proof.
- Important repo facts that shape the statuses: there is no mail module in `services/mobile/src` yet (IMAP triage and drafts are only planned in `integrations.md`); the reflex engine, reflex proposals and the morning "what needs me today" digest are planned in `proactive.md` (build order: reflex engine, forge/files/system sources, Settings page, digest, proposals); `calendar.rs` is read-only `.ics` with a meeting heads-up; calendar write is planned.
- `autonomy.md` has a "Don't build" list that several ideas collide with (continuous screen/OCR polling, mood or attention inference from camera/voice/typing, "I noticed you..." suggestions, keystroke or clipboard logging, always-on mic). Those ideas are marked and also appear in section G.

## A. Master table by category

### Awareness of the day (26)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| AW5 | **Open loops / loose ends list** | day start or evening -> lists stalled missions, unsent drafts, uncommitted work, unanswered items; finish-or-kill | tell | S | 8: fable, codex, gptP, gptX, grok, gemini, sonnet, deepseek | PARTIAL (promises.rs (FRIDAY's own promises), `friday project view`; no cross-source list) | reads as a guilt list; daily nagging |
| AW1 | **Morning "what needs me today" digest** | first activity of the day -> one card: needs-you mail, bills/dates, calendar, failing units, PRs, follow-ups, approvals waiting | tell | S | 7: fable, sonnet, kiro, cline, grok, deepseek, mistral | PARTIAL (brief.rs morning brief exists (agents, tasks, reminders); mail/calendar/forge digest is planned (proactive.md step 3)) | noise if long; duplicates other digests |
| AW3 | **Where-you-stopped note (handoff, park this)** | lock, shutdown, evening, focus end or a hotkey -> saves open files, branch, last command, exact next step and a return cue; shown at next start | do-and-tell | S | 6: fable, sonnet, codex, grok, mistral, gptP | PARTIAL (`friday project view`, workspace.rs, wrapup.rs exist; AW-15 handoff capsule not built) | stale notes pile up; sensitive selections |
| AW4 | **Restore the workspace on return** | login, relaunch or wake -> offers one-click reopen of yesterday's files, tabs, terminal dirs, scroll position | prepare | M | 5: kiro, gemini, mistral, qwen, grok | PARTIAL (workspace.rs saves and restores workspaces (Hyprland only); automatic offer and Windows missing) | wrong guess; Wayland/Windows differences |
| AW10 | **Use the free gap** | calendar gap or cancelled meeting -> suggests a pending task or wish-list item that fits | tell | S | 5: kiro, gptP, gptX, grok, mistral | NEW | pressure to be productive; interrupts real breaks |
| AW12 | **Mood / energy check-in you answer** | evening or on request -> one line "how was today?"; you state mood/energy, FRIDAY adjusts tone and budget for the day | tell | S | 4: kiro, cline, mistral, gptP | PARTIAL (know.rs asks up to five questions a day; wrap-up question exists) | feels like a boss |
| AW26 | **Promise / commitment catcher** | your own sent mail or notes say "I'll send it Friday" -> a dated commitment you confirm; resurfaces before the date; "done / running late" draft | prepare | M | 4: fable, codex, gptX, mistral | PARTIAL (promises.rs tracks only what FRIDAY itself promised) | small model misses or invents promises |
| AW2 | **Back-from-away card** | unlock after long idle (or reconnect) -> one card: finished, failed, waiting on you, done while offline | tell | S | 3: fable, codex, cline | PARTIAL (brief.rs answers "what did I miss" on ask; no automatic card on return) | noise after every lunch; braggy |
| AW6 | **Deadline radar** | dates found in mail, notes, issues, calendar -> one timeline; warns at 3 days and 1 day; offers a calendar entry | tell | M | 3: fable, sonnet, kiro | PARTIAL (letter.rs reads a document you point at; bills-and-dates triage planned) | wrongly parsed dates |
| AW8 | **Tomorrow kit** | evening -> assembles tomorrow's priorities, documents, weather, workspace | prepare | S | 3: gptP, gptX, cline | PARTIAL (evening report and wrap-up exist; no tomorrow prep) | overplanning |
| AW7 | **Deadline backplanner** | confirmed deadline -> milestones worked backwards as local tasks | prepare | S | 2: gptP, gptX | NEW | unrealistic estimates |
| AW11 | **Hold a focus slot on the calendar** | calendar plus idle history -> proposes (or adds) a reversible hold for your best 90 minutes | prepare | M | 2: sonnet, codex | NEW (calendar write is planned (integrations-2)) | bad guesses; calendar clutter |
| AW13 | **Frustration / stuck detector** | repeated undo/redo, a crash, or 40 min on one file -> asks once whether it can help or take a slice | tell | S | 2: kiro, mistral | NEW | intrusive mid-crisis; needs an activity signal |
| AW20 | **Blocked-mission prerequisites** | blocked mission -> says what must happen first | prepare | S | 2: gptP, gptX | PARTIAL (wait_park.rs parks the dependent step) | wrong dependencies |
| AW22 | **Queue-for-morning batch card** | "later" items and cards held in focus -> one yes/no card after focus or at morning, with dismiss-all | prepare | S | 2: codex, mistral | PARTIAL (AW-4 quiet delivery holds items for the brief) | batched items expire overnight; backlog shock |
| AW9 | **Weekly shape page** | Sunday -> one page "your week as it stands" | tell | S | 1: deepseek | NEW | noise |
| AW14 | **Drift notice** | 20 min in chat apps after deep work -> quiet "still on the thing?" | tell | S | 1: deepseek | NEW | nagging |
| AW15 | **Context-shift pause** | app focus changes -> pauses non-urgent background work | tell | S | 1: qwen | PARTIAL (presence.rs, battery_sched.rs, AW-4 quiet delivery) | delays background work |
| AW16 | **App-time audit** | end of day -> top 3 apps by time | tell | S | 1: cline | NEW | guilt; activity tracking |
| AW17 | **Idle screen digest** | away 10 min -> tells what changed on screen | tell | S | 1: cline | NEW | reads the screen without per-use consent; private tabs |
| AW18 | **Anticipatory workspace** | upcoming planned work -> opens approved documents and apps | do-and-tell | M | 1: gptX | NEW | unwanted windows; steals focus |
| AW19 | **Life timeline** | ledger plus calendar -> reconstructs what happened through your day | tell | M | 1: gptX | EXISTS (timeline.rs ("what was I doing yesterday")) | excess retention |
| AW21 | **Care window** | you pick a weekly slot -> small deferred decisions bundled there | tell | S | 1: codex | NEW | chores pile up |
| AW23 | **Household rhythm chores** | last done plus your interval -> chore queued into the care window | tell | S | 1: codex | NEW | calendar guilt |
| AW24 | **Preference expiry** | a temporary setting or preference runs out -> restores the prior one and logs it | do-and-tell | S | 1: codex | NEW | timing surprises |
| AW25 | **Learned rhythm for interruptions** | idle/active history -> learns your real schedule and times interruptions to it | tell | S | 1: mistral | EXISTS (quiet_hours.rs (learned-quiet)) | creepy if surfaced |

### Mail and messages (15)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| MM3 | **Waiting-on / no-reply nudge** | sent mail with a question or "by Friday" gets no answer after N days -> list plus nudge draft | prepare | S | 11: fable, sonnet, codex, kiro, cline, gptP, gptX, gemini, qwen, deepseek, mistral | PARTIAL (planned inside the digest ("no reply in three days")) | nags about FYIs; reply came by another channel |
| MM5 | **Attachment / receipt filer** | invoice, ticket or attachment arrives -> copy saved and indexed in a dated folder with a manifest; mail untouched | do-and-tell | M | 11: fable, sonnet, kiro, cline, gptP, gptX, gemini, grok, deepseek, mistral, codex | NEW | folder clutter; sensitive indexing; misfiles |
| MM2 | **Reply drafts waiting** | triage says needs you, or sender you answer fast -> reply draft waits in Drafts, never sent | prepare | M | 7: fable, sonnet, gptP, gptX, grok, deepseek, cline | PARTIAL (planned, step 4 of integrations.md) | wrong tone; drafts pile up |
| MM6 | **Unsubscribe pile** | senders unopened 60 days or 5th unread newsletter -> monthly list; you click the link yourself | prepare | S | 5: fable, sonnet, kiro, gemini, mistral | NEW | links are untrusted data; unsubscribes something wanted |
| MM4 | **Thread catch-up summary** | long thread (5-40+ messages) -> short summary, decisions, open question for you, last message quoted | prepare | S | 4: fable, sonnet, gptP, qwen | NEW | summary hides nuance |
| MM1 | **Needs-you mail triage card** | new mail -> sorted needs you / bills and dates / can wait; ranked digest | tell | S | 3: cline, grok, deepseek | PARTIAL (IMAP triage planned (integrations.md step 3); no mail code in services/mobile/src yet) | mis-triage hides real mail; over-prioritises |
| MM12 | **Phishing flag** | look-alike domain, display-name mismatch, urgent-money wording -> marks suspicious with the signals; never clicks | tell | M | 3: sonnet, deepseek, mistral | NEW | over-flagging real mail |
| MM11 | **New-login / security mail alert** | security mails from big services or a new-device login -> surfaces at once | tell | S | 2: kiro, cline | NEW | false alarm on your own new device |
| MM7 | **Newsletter distiller** | flagged newsletters -> five bullets into the research inbox | tell | S | 1: mistral | NEW | taste mismatch |
| MM8 | **Contradiction finder** | correspondence you authorised -> highlights conflicting dates or commitments | tell | M | 1: gptP | NEW | false positives |
| MM9 | **Thread cooler** | long dormant threads -> suggests archive or a one-line close draft | prepare | S | 1: grok | NEW | kills useful silence |
| MM10 | **Sender trust ladder** | repeated clean interactions with a sender -> offers a higher auto-triage level for that sender | needs approval | S | 1: grok | PARTIAL (earned trust exists per action class (trust.rs), not per sender) | trust drift |
| MM13 | **Urgency escalation** | mail flagged high priority -> raises the interruption budget | tell | M | 1: qwen | NEW | drains the budget; contradicts the hard cap |
| MM14 | **Draft nudge** | a mail draft open for 10 min -> offers to summarise or finish it | tell | S | 1: qwen | NEW | annoying |
| MM15 | **Telegram focus batch** | owner-bridge messages during focus -> one 5-minute summary | tell | M | 1: deepseek | PARTIAL (Telegram owner bridge planned) | feels surveilled |

### Communication drafts (never sent) (9)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| COM7 | **Thank-you / follow-up draft** | meeting ended, PR merged, issue closed, positive exchange -> short thank-you draft | prepare | S | 4: kiro, cline, deepseek, grok | NEW | performative; spammy |
| COM3 | **Tone variants and rewrite** | draft or pasted reply -> direct and warmer versions, shorter rewrite, options for a tense mail | prepare | S | 3: codex, mistral, cline | NEW | flattens a message that needed edge |
| COM6 | **Decline / shorten drafts** | invite type you always decline, or low-value recurring meeting -> polite decline draft | prepare | S | 3: sonnet, deepseek, grok | NEW | tone drift; social cost |
| COM1 | **Reply ingredients** | you open a FRIDAY draft -> gathers cited dates and facts from the thread | prepare | S | 1: codex | NEW | stale facts |
| COM2 | **Forgotten-attachment check** | draft mentions an attachment -> checks it is attached | tell | S | 1: codex | NEW | false positives |
| COM4 | **Draft style memory** | two corrections to drafts -> keeps a style note | tell | S | 1: deepseek | NEW | wrong memory |
| COM5 | **Quiet reply window** | learns when you usually reply to person X -> holds draft suggestions until then | do-and-tell | S | 1: kiro | NEW | delay feels rude |
| COM8 | **Meeting-request draft** | you suggest a time -> invite draft prepared | prepare | M | 1: cline | NEW | sending stays a hard stop |
| COM9 | **Status broadcaster** | mission complete -> drafts a short update for the owner bridge or a status page | prepare | S | 1: grok | PARTIAL (Telegram owner bridge planned) | oversharing |

### Calendar and time (12)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| CT1 | **Pre-meeting prep pack** | event in 10-30 min -> gathers linked notes, last thread with attendees, open PRs/issues into one card or scratchpad | prepare | M | 12: fable, sonnet, codex, kiro, cline, gptP, gptX, gemini, grok, qwen, deepseek, mistral | PARTIAL (calendar.rs has meeting-heads-up; prep card is a planned reflex reaction (proactive.md)) | wrong project or name match; private notes on a shared screen |
| CT6 | **Focus-block defender** | calendar "focus" block, or coding agent active -> quiet mode on, notices held, calls and named people pass, summary at the end | do-and-tell | S | 11: fable, sonnet, kiro, cline, gptP, gptX, gemini, grok, qwen, deepseek, mistral | PARTIAL (quiet mode, AW-4 quiet delivery exist; calendar trigger missing) | holds something urgent |
| CT5 | **Travel-time / leave-now alert** | event with a place -> departure alert from your travel-time setting; warns when it cuts the previous block; transit delay | tell | M | 7: sonnet, qwen, mistral, kiro, codex, grok, gemini | NEW | needs a data source; wrong estimates |
| CT2 | **Post-meeting follow-ups** | event ends -> asks "anything to follow up?", files decisions and tasks as a note | prepare | S | 6: fable, sonnet, qwen, grok, gptX, mistral | NEW | a nag after every meeting; invented action items |
| CT3 | **Calendar conflict finder** | overlapping invite, or travel booking vs calendar -> options card or decline draft | prepare | S | 6: sonnet, gptP, gptX, gemini, deepseek, cline | NEW | ignores intentional holds; writing needs approval |
| CT8 | **Propose a calendar entry from a found date** | bill, deadline, "I'll do X Thursday" -> event drafted for one-key confirm | prepare | S | 5: sonnet, mistral, cline, kiro, grok | PARTIAL (calendar write planned (integrations-2 step 3); today read-only .ics) | duplicates; double-booked slots |
| CT4 | **Back-to-back and overload check** | morning calendar read -> flags back-to-back, no lunch, overloaded day; suggests a buffer or protected break | tell | S | 4: fable, gptP, gemini, qwen | NEW | states the obvious; over-books the calendar |
| CT7 | **Soft-decline colliding invites** | new invite collides with a focus block -> decline or move draft | prepare | M | 2: grok, cline | NEW | social cost; calendar write |
| CT9 | **Time-zone translator** | invite or mail in another zone -> shows both times | tell | S | 2: gemini, mistral | NEW | wrong home zone |
| CT11 | **Task slip detector** | standing task keeps slipping -> asks to reschedule or drop | tell | S | 2: kiro, deepseek | NEW | wrong diagnosis |
| CT12 | **Weather warning for events** | outdoor or travelling event plus bad forecast -> tells the day before | tell | S | 2: kiro, gemini | NEW | needs a network source; wrong location |
| CT10 | **Meeting drift detector** | event ended and mic still active (opt-in) -> pet waves | tell | M | 1: gemini | NEW | intrusive if misconfigured |

### Code and developer life (26)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| DEV1 | **CI red triage and fix branch** | CI fails on your branch or main -> reads the log, names the failing test, flaky vs real, prepares a fix branch via the supervisor | prepare | M | 8: fable, sonnet, codex, gemini, grok, gptX, deepseek, mistral | PARTIAL (`friday guard`, agent supervisor and worktrees exist; forge CI source planned) | flaky tests waste runs; hallucinated fixes |
| DEV10 | **Dependency advisory / outdated watch** | weekly audit on touched repos -> ranked list, drafts a bump branch, never updates | prepare | M | 8: fable, sonnet, kiro, gptX, gemini, grok, qwen, mistral | NEW | alert fatigue; audit tools fetch advisories (network) |
| DEV13 | **Stale branch sweep** | weekly -> merged or old local branches and worktrees in one batch; delete asks | needs approval | S | 7: fable, sonnet, gemini, gptP, qwen, mistral, cline | NEW | squash merges misread; lost unpushed work |
| DEV6 | **Review requested: pre-read** | review request via gh/glab -> diff pre-read, three things to check, risky spots, optional local tests | prepare | M | 5: fable, sonnet, codex, gemini, cline | PARTIAL (forge reads and drafts planned (integrations-2)) | you trust the summary too much; CPU |
| DEV14 | **Changelog / release notes draft** | tag pushed or Friday -> notes from merged PRs/commits; release checklist | prepare | M | 5: kiro, gemini, gptP, gptX, deepseek | NEW | format mismatch; messy WIP commits |
| DEV7 | **My PR idle: follow-up** | own PR idle >3 days or new review comments -> status, ping draft, comment summary | prepare | S | 4: kiro, mistral, deepseek, grok | PARTIAL (forge planned) | social friction |
| DEV8 | **Error explainer / seen this before** | terminal error or log line matches the ledger -> likely cause and what fixed it last time | tell | S | 4: fable, sonnet, gptX, qwen | PARTIAL (lessons.rs, why.rs, diagnose.rs exist) | false matches |
| DEV12 | **Overnight coding agent on an approved issue** | approved issue plus clean tests, or nightly repo check -> supervisor runs an agent on a new branch; morning diff | do-and-tell | L | 4: gptX, gemini, mistral, gptP | PARTIAL (supervisor and worktrees exist; scheduling and issue queue are new) | runaway loops; wrong thing done well |
| DEV17 | **Secret-in-commit stop** | staged diff or save matches a key pattern -> stops and tells before the commit | tell | S | 4: fable, sonnet, kiro, gptX | NEW | false positives on fixtures |
| DEV3 | **Regression culprit finder** | tests fail on main -> bisect (overnight) names the likely commit | tell | M | 3: fable, gptP, gptX | NEW | battery and heat; wrong attribution |
| DEV5 | **Long-job heartbeat and finish report** | build/render/test ends or runs past its usual time -> three-line result; build-time regression | tell | S | 3: codex, sonnet, kiro | PARTIAL (watchers cover a kitty command finishing; no regression or overrun check) | slow builds look stuck |
| DEV9 | **Uncommitted / unpushed work guard** | shutdown, lid close, day end or branch unpushed 2 days -> tells; optional snapshot to a private ref | tell | S | 3: fable, cline, kiro | PARTIAL (`friday project view` lists dirty state; no guard) | nags mid-experiment; noisy for people who work dirty |
| DEV2 | **Local test-failure watcher** | save or schedule -> runs fast tests silently, speaks only on a new failure | do-and-tell | S | 2: kiro, cline | PARTIAL (`friday guard` polls a command you choose) | noisy on big suites |
| DEV15 | **Documentation drift** | code changes -> prepares matching doc corrections | prepare | M | 2: gptP, gptX | NEW | excessive edits |
| DEV16 | **Env drift** | .env vs .env.example, toolchain vs repo versions -> tells; offers a fix script (never sudo) | tell | S | 2: kiro, mistral | NEW | false alarms from version managers |
| DEV18 | **Stale TODO sweep** | old TODOs grouped into an issue or kill list | tell | S | 2: grok, deepseek | NEW | loses intent |
| DEV19 | **Dotfile / config commit** | watched dotfiles change -> committed to a local bare repo | do-and-tell | S | 2: kiro, gemini | NEW | captures temporary debug tweaks |
| DEV4 | **Flaky test ledger** | same test flips in guard logs -> "flaky, 4 of 10" | tell | S | 1: sonnet | NEW | low value |
| DEV11 | **Issue triage draft** | new issue on your repo -> duplicate link, label, reply draft | prepare | M | 1: fable | PARTIAL (forge drafts planned) | issue text must stay quoted data |
| DEV20 | **Commit message draft** | staged diff -> message to clipboard only | prepare | S | 1: sonnet | NEW | style mismatch |
| DEV21 | **Project root detector** | new code folder -> README or structure stub | prepare | S | 1: grok | NEW | opinionated |
| DEV22 | **Project resurrection** | reopen a dormant repo -> summary of state and unfinished work | prepare | S | 1: gptX | EXISTS (`friday project view`) | obsolete priorities |
| DEV23 | **Code-comment prompt** | function over 50 lines with no comment -> prompts to add | tell | S | 1: qwen | NEW | annoying |
| DEV24 | **Shortcut / alias learner** | long command repeated -> suggests an alias | tell | S | 1: qwen | NEW | wrong alias |
| DEV25 | **Repro-catcher** | build/test fails twice with the same signature -> minimal repro saved to the research inbox | do-and-tell | S | 1: mistral | NEW | saves noise for every flake |
| DEV26 | **Guard failure explainer** | `friday guard` check starts failing -> shows diff and failing test with the card | do-and-tell | S | 1: deepseek | PARTIAL (`friday guard` starts FRIDAY on failure; auto-explain not stated) | false alarm |

### Files and downloads (20)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| FD1 | **Downloads tidy / sorter** | new or 30-60-day-old files in Downloads -> classified, moved reversibly into dated/type folders in one batch with undo | do-and-tell | S | 12: fable, sonnet, codex, kiro, cline, gptP, gptX, gemini, grok, qwen, deepseek, mistral | PARTIAL (`friday tidy` (tidy.rs) on demand; automatic on arrival would use the planned files reflex) | misfiles; breaks "it's in Downloads" |
| FD2 | **Duplicate finder** | weekly hash scan of chosen folders -> lists exact duplicates, staging not deleting | prepare | S | 11: sonnet, codex, kiro, cline, gptP, gptX, gemini, grok, qwen, deepseek, mistral | NEW | intentional copies and hard links |
| FD5 | **Space hog list** | disk low -> ranked caches, build dirs, big old files, forgotten ISOs; delete asks | prepare | S | 8: fable, kiro, deepseek, qwen, cline, mistral, sonnet, gemini | PARTIAL (disk_full.rs says it is full; no ranked list) | lists things you need |
| FD3 | **Screenshot namer / OCR index** | new screenshot -> local OCR gives it a name and tags, added to a local search index | do-and-tell | M | 7: fable, sonnet, kiro, cline, gemini, grok, mistral | NEW (context_read.rs does OCR only on an ask) | OCR text of sensitive screens stored; CPU |
| FD9 | **Backup freshness check** | backup tool log or mtime older than N days, or drive mounted -> tells last confirmed backup | tell | S | 7: fable, sonnet, codex, gemini, gptP, cline, deepseek | NEW (backup.rs backs up FRIDAY's own data only) | rotated logs; a parser per tool |
| FD4 | **Disk runway forecast** | free-space trend -> days to full and what grew | tell | S | 6: sonnet, codex, gptP, gptX, gemini, mistral | PARTIAL (disk_full.rs gives a brief line when nearly full; no trend) | bursty usage misleads |
| FD10 | **Backup restore test** | monthly -> restores one sample or the latest backup into a scratch folder, verifies the hash | do-and-tell | M | 4: fable, codex, gptX, mistral | NEW | disk use; slow on big backups |
| FD7 | **Idle-file attic** | files untouched 30-90 days on Desktop/Downloads -> moved to Archive, reversible | do-and-tell | M | 3: cline, mistral, grok | PARTIAL (tidy.rs for Downloads) | "where did my file go" |
| FD11 | **Lost / missing file finder** | "that PDF about X from last week" or a broken reference -> candidate paths from recent use and indexed text | tell | M | 3: sonnet, gptP, gptX | PARTIAL (local_docs.rs, recall.rs) | index cost; wrong match |
| FD12 | **Project archivist** | mission completes -> structured, non-destructive archive | do-and-tell | S | 2: gptP, gptX | NEW | oversized archives |
| FD19 | **Window layout restore / tidy** | dock or monitor attached, or >5 windows -> restores a saved layout or snaps to a grid | do-and-tell | M | 2: sonnet, qwen | PARTIAL (workspace.rs saves layouts (Hyprland)) | Wayland glitches; ruins manual layout |
| FD6 | **Safe cleaner actor** | disk pressure or old temp files -> runs known safe cleaners, moves temp files to trash, reports | do-and-tell | M | 1: grok | NEW | aggressive on shared machines; deletes a needed cache |
| FD8 | **Project attic** | a project goes quiet -> lists bulky regenerable artifacts | prepare | S | 1: codex | NEW | regeneration cost |
| FD13 | **Document version snapshots** | tracked documents change -> keeps snapshots | do-and-tell | M | 1: gptP | NEW | storage |
| FD14 | **Archive auto-unpack** | zip/tar downloaded -> peeks inside, offers clean extraction | prepare | S | 1: gemini | NEW | annoying for archives you only forward |
| FD15 | **Installer leftovers** | old installers of apps already installed -> offers removal | needs approval | S | 1: sonnet | NEW | wrong "installed" check |
| FD16 | **Download receipt** | file lands -> records origin and location | tell | S | 1: codex | NEW | noisy |
| FD17 | **Scan queue** | PDFs dropped into a dedicated folder -> searchable copies via local OCR | do-and-tell | M | 1: codex | NEW | OCR errors |
| FD18 | **Folder summarizer** | file lands in a watched folder -> five-line summary to the research inbox | do-and-tell | M | 1: deepseek | NEW | shared-folder privacy |
| FD20 | **Tab hoarder** | more than 30 tabs -> groups and suspends | do-and-tell | S | 1: qwen | NEW | kills the active tab |

### System health and maintenance (20)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| SYS1 | **Failed service explainer / known fix** | systemd unit fails -> plain cause plus log lines; a restart that fixed it 3 times is done and told | tell | S | 5: fable, kiro, cline, deepseek, grok | PARTIAL (unit_watch.rs tells that it failed; explanation and known-fix reflex are new) | hides a real bug; restart may need sudo |
| SYS4 | **Update digest** | pending updates -> changelog flags breaking items and conflicts; proposes a time | tell | M | 5: fable, gptP, gptX, mistral, cline | NEW | distro-specific; Windows gives less text |
| SYS8 | **Battery wear / charge limit** | battery cycles or capacity drop; plugged at 100% for days -> reminder or charge limit | tell | S | 5: fable, sonnet, kiro, gemini, qwen | NEW | firmware differences; qwen would act on its own |
| SYS12 | **Self-throttle on low battery / heat** | battery low or hot -> pauses FRIDAY's own heavy work and says what it paused | do-and-tell | S | 5: gptP, gptX, grok, qwen, mistral | EXISTS (battery_sched.rs, power_profile.rs) | pauses something you wanted |
| SYS2 | **Crash pattern / autopsy** | repeated crashes of one app -> pattern and a suggested fix, no content read | tell | M | 4: cline, gptX, grok, mistral | PARTIAL (crash_watch.rs knows what crashed) | wrong cause; spammy |
| SYS7 | **Disk SMART warning** | SMART change -> calm card with one next step | tell | S | 4: fable, sonnet, kiro, deepseek | EXISTS (disk_health.rs) | scary false alarm |
| SYS11 | **Cert / token / domain expiry** | listed certs, tokens, domains, licences -> warns 14-30 days ahead | tell | S | 4: fable, kiro, gemini, gptX | NEW | manual list upkeep; abandoned certs |
| SYS10 | **New autostart / config change watch** | new autostart entry, or change to its own config outside FRIDAY -> reports | tell | M | 3: fable, deepseek, mistral | NEW | noise after installers |
| SYS3 | **Memory / swap pressure tell** | RAM or swap spike -> names the process once, never kills | tell | S | 2: kiro, deepseek | EXISTS (pressure_watch.rs, slow.rs) | frequent on low RAM |
| SYS5 | **Stage updates when idle** | idle on AC -> download only; install asks | do-and-tell | M | 2: sonnet, grok | NEW | install is a hard stop |
| SYS6 | **Reboot / update nag** | no reboot in 14 days or kernel update pending 3 days -> one card, weekly max | tell | S | 2: kiro, deepseek | NEW | annoying if deliberate |
| SYS9 | **Slow-boot blame** | boot 30% slower over 5 boots -> names the new startup item | tell | M | 2: fable, sonnet | EXISTS (boot_time.rs (boot-regression)) | variance |
| SYS13 | **New device / port on the LAN** | new device or port change on a known LAN -> notes it | tell | S | 2: grok, qwen | NEW | false alarm; no scanning beyond consent |
| SYS15 | **Printer / share offline** | failed print or share -> retries once, status | do-and-tell | S | 2: cline, grok | NEW | loops |
| SYS16 | **Resume after restart** | restart interrupts a mission -> resumes the replay-safe next step; checkpoints before reboot | do-and-tell | M | 2: codex, gptP | EXISTS (missions resume after daemon restart (A3)) | stale preconditions |
| SYS19 | **New listening port / door watch** | new listening port, SSH key, repeated failed logins -> tells | tell | M | 2: fable, gemini | NEW | false positives from dev servers; jargon |
| SYS14 | **Network diagnosis** | connectivity failure -> local diagnostics isolate the likely cause | tell | M | 1: gptX | EXISTS (diagnose.rs ("why is my wifi dropping")) | misdiagnosis |
| SYS17 | **Sleep / wake log** | unexpected sleep -> tells why (power event) | tell | S | 1: cline | NEW | niche |
| SYS18 | **Zombie reaper** | process at 0% CPU for 24 h -> kills or alerts | do-and-tell | M | 1: qwen | NEW | kills a hung dev task |
| SYS20 | **Battery low nudge** | unplugged at 20% -> tells | tell | S | 1: cline | EXISTS (standing task "when my battery drops below 20% tell me") | states the obvious |

### Money and bills (reading only) (8)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| MON2 | **Subscription ledger / radar** | recurring receipts or statements -> list with yearly total, renewal and trial-end warnings, unused flag | tell | M | 11: fable, sonnet, kiro, cline, gptP, gptX, gemini, grok, qwen, deepseek, mistral | NEW | misses app-store bundles; reading finance feels like spying (cline) |
| MON1 | **Bill / due-date extractor** | bill mail or statement -> payee, amount, due date into a list with countdown; calendar proposal | tell | M | 10: fable, sonnet, kiro, cline, gptP, gptX, grok, qwen, deepseek, mistral | PARTIAL (letter.rs reads a file you point at; bills-and-dates triage planned) | misparsed amount creates false urgency |
| MON3 | **Price-rise / bill delta** | bill up 10-15% vs last, or same charge twice -> shows both lines | tell | S | 5: sonnet, codex, gptP, gemini, mistral | NEW | seasonal spikes; one-offs |
| MON5 | **Warranty / renewal / return-window countdown** | receipts and notes -> 30/7/1-day tells; day 25 of a 30-day return | tell | S | 5: sonnet, gptP, gptX, gemini, codex | NEW | policy differences; over-reminding |
| MON4 | **Price-drop watch** | wish-list URL or saved product page -> tells on a drop | tell | S | 4: fable, kiro, cline, mistral | PARTIAL (page_watch.rs and wishes.rs exist) | sites break watchers; privacy |
| MON6 | **Receipt totals / tax-time index** | monthly -> totals and a tax-ready receipt index | prepare | S | 3: deepseek, mistral, codex | NEW | miscounts; a misfiled one is worse than none |
| MON7 | **Allowance soft warning** | opt-in spending allowance near its limit -> soft warning, never spends | tell | S | 2: cline, grok | PARTIAL (A6 allowance decided: opt-in, off by default) | under-use |
| MON8 | **Ticket-time guardian** | booking date in mail -> countdown; a human buys | tell | S | 1: mistral | NEW | false deadline from promo mail |

### Learning and research (12)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| LR1 | **Read-later digester / aging** | saved links or research-inbox items older than 1-2 weeks -> short summaries, keep or drop; resurfaced once, then a month | tell | S | 9: fable, sonnet, kiro, cline, deepseek, gemini, codex, mistral, qwen | PARTIAL (research_inbox.rs (reports go after seven days)) | guilt backlog |
| LR2 | **Spaced-repetition recall** | notes tagged learn -> one retrieval question a morning | prepare | S | 6: kiro, gptP, gemini, codex, sonnet, gptX | NEW | trivial or spammy |
| LR5 | **Link related notes** | new note or page you asked about -> suggests existing related notes, missing-note stubs | prepare | M | 6: kiro, gptP, deepseek, grok, gptX, mistral | NEW (Obsidian read planned) | spurious links; stub spam |
| LR4 | **Repeat-question recall** | same question twice or thrice -> shows the earlier answer with date, offers a note or cheat sheet | prepare | S | 4: fable, sonnet, mistral, deepseek | PARTIAL (recall.rs, answers history) | stale answers |
| LR6 | **Research challenger / evidence delta** | saved or rerun research -> counter-evidence, newly found evidence | prepare | M | 3: gptP, gptX, codex | NEW | weak sources; false balance |
| LR3 | **"Still relevant?" resurfacing** | research notes past their review date -> card; flags possibly outdated claims | tell | S | 2: gptP, grok | NEW | excessive scepticism |
| LR7 | **Tab-burst capture** | 6+ tabs on one topic (opt-in, titles only) -> one-page summary to the research inbox | prepare | M | 2: sonnet, qwen | NEW | feels like spying |
| LR8 | **Offline link mirror** | read-later link -> clean Markdown/PDF saved locally | do-and-tell | S | 1: gemini | NEW | paywalls and heavy JS |
| LR9 | **Wish-list catcher** | "I want to learn X" -> parked in the research inbox with three free resources | prepare | S | 1: grok | PARTIAL (research inbox and wishes.rs exist) | shallow |
| LR10 | **Inbox-to-mission converter** | 3 saved links on one topic -> proposes a summary mission | prepare | S | 1: mistral | PARTIAL (research inbox) | links rot |
| LR11 | **Learning companion** | a learning goal you set -> short exercises around gaps | prepare | M | 1: gptX | NEW | wrong assessment |
| LR12 | **Research thaw** | saved topic reaches its review date -> sources and the open question | prepare | S | 1: codex | NEW | cold interests |

### Health, breaks, focus (5)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| HF1 | **Break nudge** | 50-90 min without an idle gap (idle timer only) -> one line or the pet stretches; also eye-rest, hydration | tell | S | 11: fable, sonnet, kiro, cline, gemini, grok, qwen, deepseek, mistral, gptP, gptX | NEW | preachy; ignored after a week |
| HF2 | **Late-night wind-down** | past your usual stop time -> offers the stopping note, quiet deepens, non-urgent work deferred | tell | S | 7: fable, kiro, deepseek, cline, mistral, gemini, gptP | PARTIAL (quiet_hours.rs) | paternalistic; night owls |
| HF3 | **Webcam posture / eye distance** | opt-in camera frame -> posture or distance nudge | tell | M | 2: qwen, mistral | NEW | creepy; consent fatigue; conflicts with the no-camera constraint |
| HF4 | **Soft landing** | your timer ends -> quiet cue and a save-progress shortcut | tell | S | 1: codex | NEW | breaks flow |
| HF5 | **Ritual keeper** | you mark a ritual (weekly review) -> protects the time and preps materials | do-and-tell | S | 1: grok | NEW | rigid |

### Home and devices (6)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| HD1 | **Phone / laptop battery card** | either device low -> card on the other | tell | S | 3: sonnet, cline, codex | NEW | duplicates OS alerts |
| HD2 | **Home Assistant / MQTT reads or lights** | local status "garage open since 9pm"; adjusts approved lights | tell | M | 2: sonnet, gptP | NEW | setup friction; unexpected changes |
| HD3 | **Paired phone reconnect sync** | phone reconnects -> syncs authorised tasks locally | do-and-tell | M | 1: gptP | PARTIAL (phone app and pairing exist) | sync conflicts |
| HD4 | **Phone photo-backup check** | phone backup missed -> tells | tell | L | 1: cline | NEW | depends on the phone app |
| HD5 | **Photo share suggestion** | new photo in a folder -> suggests sending to family | tell | S | 1: qwen | NEW | privacy leak |
| HD6 | **Phone handoff when locked** | mission finishes while the laptop is locked -> result goes to the phone | tell | S | 1: fable | EXISTS (AW-7 escalation ladder (toast, pet, phone)) | duplicate alerts |

### Travel and errands (4)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| TR3 | **Errand grouping** | errand or wish lines -> grouped by shop or neighbourhood | prepare | S | 6: sonnet, codex, gptP, gptX, grok, mistral | NEW | location use stays off by default |
| TR1 | **Trip packet from booking mail** | flight/hotel confirmations -> one offline note with times, references, addresses (also on the phone) | prepare | M | 5: fable, sonnet, cline, codex, gemini | NEW | brittle parsing across airlines |
| TR2 | **Packing / departure list** | trip on the calendar 2-3 days out -> checklist tuned to weather, trip length, past trips | prepare | S | 5: gemini, grok, qwen, mistral, gptP | NEW | generic; weather source needed |
| TR4 | **Grocery list from recipes** | notes list ingredients -> shopping list | prepare | S | 1: cline | NEW | parsing errors |

### Social and family (4)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| SF1 | **Birthday / occasion prep** | dates in calendar, contacts or notes -> reminder 2-3 days ahead with a draft and gift ideas | prepare | S | 10: fable, sonnet, kiro, gptP, gptX, gemini, grok, qwen, cline, mistral | NEW | generic wishes feel worse than none |
| SF2 | **Check-in cadence** | close contact with no touch in 60 days -> catch-up draft | prepare | S | 2: gemini, grok | NEW | guilt; assumes closeness |
| SF3 | **Friend / family event reminder** | shared calendar or a friend's event -> reminder, RSVP prompt | tell | S | 2: cline, qwen | NEW | duplicates calendar apps |
| SF4 | **Name / person memory** | person mentioned in notes or mail -> remembers context, surfaces it next time | tell | M | 1: kiro | PARTIAL (know.rs, memory.md) | wrong person match |

### Security and privacy watch (15)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| SEC2 | **Unused permission / feature audit** | a FRIDAY switch or integration unused 30-90 days, or scope changed -> offers to turn it off | prepare | S | 4: fable, mistral, gptX, codex | PARTIAL (auto_disable.rs (after update), trust.rs) | turns off something seasonal |
| SEC1 | **Clipboard secret guard** | key-shaped string in the clipboard -> warns, or clears after 30-60 s | do-and-tell | S | 3: kiro, gemini, qwen | NEW (autonomy.md lists clipboard logging as don't-build) | frustrating when pasting twice; privacy optics |
| SEC4 | **OS permission watch** | apps with screen/accessibility permissions, or folder perms broadened -> tells | tell | L | 3: cline, deepseek, grok | NEW | Windows and Linux differ; alert fatigue |
| SEC5 | **Egress delta / outbound audit** | weekly: what changed in what left the machine; each network attempt in the daily report | tell | S | 3: sonnet, deepseek, gptP | PARTIAL (egress_receipt.rs, egress.jsonl, `friday usage`; weekly delta new) | number blindness |
| SEC3 | **Temporary grant expiry** | temporary authorisation ends -> local grant revoked and logged | do-and-tell | M | 2: gptP, codex | PARTIAL (mission-scoped consent (AW-14) planned) | interrupted workflows |
| SEC6 | **Camera / mic-in-use alert** | an app starts using camera or mic -> tells | tell | S | 1: cline | PARTIAL (presence.rs reads the mic-in-use flag) | false positives in calls |
| SEC7 | **Mic mute when silent** | mic active but no input -> mutes | do-and-tell | S | 1: qwen | NEW | breaks recording |
| SEC8 | **Screen lock on idle** | idle over 5 min -> locks | do-and-tell | S | 1: qwen | NEW | OS already does it; interrupts reading |
| SEC9 | **Outbound secret block** | FRIDAY payload contains a credential -> blocked | do-and-tell | M | 1: gptP | EXISTS (secrets masked before egress (secrets.rs, research inbox)) | false positives |
| SEC10 | **Integrity watch** | approved critical files change -> reports | tell | S | 1: gptP | NEW | legitimate changes |
| SEC11 | **Ledger anomaly** | action pattern outside earned trust -> that class asks first | do-and-tell | S | 1: grok | PARTIAL (trust.rs is read-only and never auto-demotes) | friction |
| SEC12 | **Panic aftermath** | panic key used -> offers session review or selective wipe | prepare | S | 1: grok | NEW | incomplete recovery |
| SEC13 | **Panic drill** | monthly, opt-in -> dry run of the panic path | do-and-tell | S | 1: mistral | EXISTS (panic_drill.rs) | a drill at a bad time |
| SEC14 | **Private-mode guard** | private mode or panic on -> all proactive work suppressed | tell | S | 1: cline | EXISTS (autonomy design) | you forget it is on |
| SEC15 | **Quote-only rule** | outside text (mail, web, issues) never acts without per-item opt-in | tell | S | 1: cline | EXISTS (autonomy design (quoted data)) | policy, not a feature |

### Creativity (7)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| CRE1 | **Idea capture** | voice memo, "remember this" or fragments -> local transcript, clustered into a note with a next micro-step | do-and-tell | S | 4: cline, grok, qwen, mistral | PARTIAL (voice and wish list exist; transcription of files new) | mishears; forces structure |
| CRE2 | **Neglected-idea resurfacing** | half-written notes or wish-list ideas older than a month -> one a week with a continuation prompt or experiment | prepare | S | 3: mistral, gptP, gptX | NEW | resurfacing abandoned ideas hurts |
| CRE3 | **Idea collision** | two notes or fragments relate -> pairs them when a writing session opens | tell | S | 2: codex, cline | NEW | forced associations |
| CRE5 | **Writing warm-up prompt** | morning or blank canvas for 5 min -> a prompt from your notes or a random constraint | tell | S | 2: cline, qwen | NEW | irrelevant; annoying |
| CRE4 | **First-page kit** | creative mission starts -> excerpts, constraints, starter outline | prepare | S | 1: codex | NEW | anchors creativity |
| CRE6 | **Style mirror** | recent creative output -> continuation prompts or variants | prepare | M | 1: grok | NEW | style drift |
| CRE7 | **Scrapbook mode** | files you keep returning to -> weekly mosaic | tell | S | 1: mistral | NEW | surveillance vibe |

### Feels like a person (12)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| PER3 | **Learn from undo / dismissal** | you undo or dismiss 2-3 times -> asks one "why", writes a rule, stops that kind and says so | do-and-tell | S | 6: fable, sonnet, kiro, gemini, codex, qwen | PARTIAL (trust.rs shows undo rates but never demotes; AW-12 drop-after-undo planned) | one more question; silent muting |
| PER8 | **Pet as the face of notices** | pet carries cards, mirrors system state (shivers on high RAM), naps in quiet mode | tell | S | 6: gemini, mistral, codex, cline, deepseek, grok | PARTIAL (pet_life.rs, pet reactions to agents) | cute then irritating; forced personality |
| PER5 | **Preference memory / personal constitution** | repeated corrections or "I always..." -> proposes editable preference updates | prepare | M | 4: gptP, gptX, grok, cline | PARTIAL (know.rs, memory.md) | wrong assumptions; creepy |
| PER1 | **Follow-through "how did it go?"** | mission finished or you ask -> answered from the ledger in the first person, cites the line ("Tuesday's linker error, fixed?") | tell | S | 3: cline, grok, sonnet | EXISTS (A5 follow-through; promises.rs) | nags; creepy if wrong |
| PER7 | **Celebration / done-list recap** | mission closed, green CI or end of day -> short note or pet reaction, three things finished | tell | S | 3: kiro, grok, cline | PARTIAL (pet reactions exist; no done-list) | hollow if sparse or overdone |
| PER2 | **Follow up once on an event you mentioned** | you mentioned an exam, interview, defence date -> asks the day after, once | tell | S | 2: fable, mistral | NEW | creepy if repeated |
| PER4 | **Reads the room** | several dismissals today -> halves its own budget until tomorrow | do-and-tell | S | 2: fable, sonnet | NEW (interrupt_budget.rs is a fixed 6/20 cap) | goes too quiet |
| PER6 | **What I learned about you** | new memories -> shown as a list, each deletable | tell | S | 1: fable | EXISTS (self_card.rs (`friday self`), forget.rs) | unsettling if long |
| PER9 | **"I noticed" daily observation** | once a day one small ledger observation | tell | S | 1: deepseek | NEW (autonomy.md lists "I noticed you..." as don't-build) | creepy if wrong |
| PER10 | **Inside joke** | a phrase you use -> logged for the pet | do-and-tell | S | 1: qwen | NEW | cringe |
| PER11 | **Mood inference from typing** | typing speed changes -> adjusts tone and interruptions | do-and-tell | S | 1: qwen | NEW (autonomy.md: no mood inference from typing) | wrong read |
| PER12 | **Still-here check-in** | 30 days without interaction -> "ledger is clean, nothing pending" | tell | S | 1: mistral | NEW | guilt for a busy user |

### Works while I sleep (5)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| SLP2 | **Idle housekeeping / model-free night janitor** | idle on AC -> reindex notes, OCR, trim caches, dedupe scan, log-rotation check; no model calls | do-and-tell | S | 6: fable, kiro, deepseek, qwen, mistral, cline | NEW | fan noise; disk I/O at the wrong time |
| SLP5 | **Overnight research on a queued question** | inbox item marked tonight, or a question left at night -> sourced report by morning, never interrupts | prepare | M | 6: fable, deepseek, gemini, grok, mistral, gptP | PARTIAL (research_inbox.rs (`friday look-into`) runs in the background) | weak free-model depth; CAPTCHAs |
| SLP1 | **Night queue** | tasks tagged "tonight" run when idle, on AC, cool; stop when you return; morning card | do-and-tell | M | 5: fable, sonnet, gptP, gptX, codex | PARTIAL (standing tasks have time and battery triggers; no capped "tonight" queue) | fan noise; surprises at 8 am |
| SLP4 | **Prebuilt morning card** | night jobs leave one paragraph, digest built at 5 am, ledger rolled up to 5 lines | do-and-tell | S | 5: kiro, grok, deepseek, cline, mistral | PARTIAL (brief.rs, daily report (AW-10)) | stale if you wake early; wall of text |
| SLP3 | **Nightly repo sync and tests** | after idle -> pulls repos, runs tests, failures into the morning report | do-and-tell | M | 2: kiro, qwen | NEW | merge conflicts; wakes the PC |

### Multi-agent work (11)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| MA1 | **Second opinion / cross-check / council** | agent finishes a diff or a hard question arrives -> a different model or persona reviews; disagreements shown | prepare | M | 8: fable, codex, gptP, gptX, deepseek, mistral, qwen, kiro | NEW | double cost; models agree wrongly |
| MA2 | **Stuck agent rescue** | no output for 10 min or a loop -> summarises, restarts with a hint, adds a reviewer, or asks | do-and-tell | M | 4: fable, qwen, grok, cline | PARTIAL (agent holds and finish notices exist; stuck detection new) | kills slow healthy work; token burn |
| MA3 | **Agent finish card** | agent done -> what changed and why, diff stat, one-click revert, next options | tell | S | 3: mistral, gemini, grok | PARTIAL (spoken finish summary, pet says done, brief lists agents) | translating badly; load first thing |
| MA11 | **Skill apprentice** | successful ledger runs -> proposes a reusable deterministic procedure | prepare | M | 2: gptP, gptX | PARTIAL (routines (routine.rs)) | overgeneralisation |
| MA4 | **Agent stand-up** | morning card: each agent's state, blocker, cost | tell | S | 1: sonnet | PARTIAL (activity.rs lists what FRIDAY is doing) | only useful with 2+ agents |
| MA5 | **Agent cost governor** | tracks token spend vs allowance, pauses near the limit | do-and-tell | S | 1: kiro | PARTIAL (usage.rs, monthly-limit) | limit too low |
| MA6 | **Same-file guard** | two agents on one worktree or path -> pauses the second | do-and-tell | M | 1: sonnet | PARTIAL (agents already get their own worktree (agent_sandbox.rs)) | false positives |
| MA7 | **Agent-to-agent handoff note** | agent A hands to B with a note | do-and-tell | M | 1: deepseek | NEW | context loss |
| MA8 | **Sub-mission splitter** | mission over 5 steps -> breakdown, reflex-safe vs model-needed | prepare | M | 1: mistral | NEW | over-engineering small missions |
| MA9 | **Research agent team** | topic -> local model summarises saved pages into a report | prepare | L | 1: cline | PARTIAL (research inbox) | weak local models |
| MA10 | **Delegate to a coding agent** | goal -> runs Claude Code/Codex under fixed approval rules | do-and-tell | L | 1: cline | EXISTS (agent supervisor) | runaway cost and loops |

### Onboarding and discovery (3)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| ONB1 | **Propose a reflex or routine from repeated actions** | same action or ask three times -> offers a rule in plain words (rule of three) | prepare | S | 6: sonnet, kiro, cline, grok, mistral, qwen | PARTIAL (planned (proactive.md step 5); routine-offer notice kind exists) | feels like surveillance; offered on the wrong repetition |
| ONB2 | **Feature discovery, one switch at a time** | something you do by hand that a switch covers, or a wish a new switch fits -> suggests that one switch; first-week ladder | tell | S | 6: fable, kiro, grok, mistral, cline, sonnet | PARTIAL (first_hour.rs, wishes.rs, whats-new) | feels like upselling; tutorial fatigue |
| ONB3 | **Reflex preview and replay** | before a rule is on -> shows it in plain English and replays recent events for conflicts | prepare | M | 2: kiro, codex | NEW | overwhelming if many at once |

### Trust, undo and tuning (meta) (6)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| TRU1 | **Shadow mode** | a new reflex runs silently for a week and records "I would have done X; you did Y" | prepare | M | 5: fable, codex, gptP, gemini, gptX | NEW (rehearsal.rs previews a plan but nothing records would-have-done) | unrepresentative week; feels passive |
| TRU2 | **Trust dashboard / monthly audit** | one screen: what it did, asked, earned, time saved, one-click downgrade | tell | S | 2: gemini, mistral | PARTIAL (`friday trust`, `friday self`) | a dashboard nobody opens |
| TRU4 | **Batch / topic-scoped undo** | "undo everything about the Jenkins issue" -> unwinds causally related actions together | do-and-tell | M | 2: codex, kiro | NEW (ledger and undo_feed.rs undo single actions) | later edits conflict |
| TRU6 | **Pre-mortem on a mission** | mission start -> three likely failure modes (and tripwires) before an unattended run | prepare | S | 2: fable, deepseek | PARTIAL (`friday rehearse` shows planned steps and risk classes) | theatre |
| TRU3 | **Earned-trust offer per action class** | after clean runs offers once to stop asking | needs approval | S | 1: grok | EXISTS (trust.rs, earned trust (5 clean runs)) | ignored |
| TRU5 | **Undo card on each do-and-tell** | every automatic action carries a one-line "I did X, undo?" | tell | S | 1: deepseek | EXISTS (undo_feed.rs, ledger) | noise |

### Weird (26)

| ID | Idea | Trigger -> action | Level | Size | Votes | Status | Risk |
|---|---|---|---|---|---|---|---|
| WEI9 | **Echo mirror / past-you oracle** | decision looming -> repeats your past phrasing ("last time you said no"); "what would past-me think?" | tell | M | 3: cline, qwen, grok | NEW | dredges up history; confabulation |
| WEI2 | **Letter / time capsule to future self** | monthly local letter from the ledger, or a quiet card six months after a big decision | tell | S | 2: sonnet, gemini | NEW | unsettling if long |
| WEI3 | **Devil's advocate** | before a self-set tripwire or an angry email -> strongest case against it, three things to check | prepare | S | 2: sonnet, qwen | NEW | a nanny |
| WEI5 | **Counterfactual receipts / memory** | after an action or a skipped chance -> what a stricter rule would have done, or what a held-back interruption later cost | prepare | M | 2: codex, gptX | NEW | speculative |
| WEI14 | **Idle curiosity / dream journal** | idle time -> connects unrelated saved ideas, runs bounded experiments within authorised projects, reports verified finds | prepare | M | 2: gptP, gptX | NEW | nonsensical connections; resource use |
| WEI15 | **Guardian of past you / anti-goal** | a declared long-term intention or no-go area -> notes conflicts or near misses in the digest | tell | S | 2: gptP, mistral | NEW | outdated intentions |
| WEI1 | **Interruption auction** | proactive items bid for the few daily slots from past accept rates; losers go to the evening report | do-and-tell | M | 1: fable | NEW | opaque scoring |
| WEI4 | **Weekend ghost mode** | say "out until Monday": holds noise into one Monday card, drafts replies, preps the week, forwards only named emergencies to the phone | do-and-tell | M | 1: sonnet | NEW | surprises on return |
| WEI6 | **Reef of abandoned projects** | closed mission checkpoints -> a shelf of reusable fragments with provenance and why work stopped | prepare | M | 1: codex | NEW | dwelling |
| WEI7 | **Confidence decay on beliefs** | each stored belief about you ages from known to probably to stale and stops being acted on | do-and-tell | M | 1: kiro | NEW | forgets useful facts |
| WEI8 | **Reverse stand-up** | FRIDAY interviews you 3 questions each evening and logs the answers | do-and-tell | S | 1: cline | NEW | you are the subject now |
| WEI10 | **Slow agent** | one tiny reversible act per day over a week with progress notes | do-and-tell | L | 1: cline | NEW | slow |
| WEI11 | **Coin-flip delegate** | can't choose between two drafts -> asks you | needs approval | S | 1: cline | NEW | pointless |
| WEI12 | **Window ghost** | leaves a small visible trace of its last action on screen | tell | S | 1: cline | NEW | visual clutter |
| WEI13 | **Parallel universe engine** | simulates alternative outcomes of a decision from saved mission states | prepare | M | 1: gptP | NEW | speculative predictions |
| WEI16 | **Parallel futures** | mission prepares plans for several outcomes (tests pass, fail, postponed) | prepare | M | 1: gptX | NEW | clutter |
| WEI17 | **Context-switch tax meter** | calendar density and mission switches only -> warns before another meeting or heavy shift | tell | M | 1: gemini | NEW | wrong estimate |
| WEI18 | **Micro-starter or bury it** | goal untouched 30 days -> stages a 5-minute first step, asks once: do it or bury the goal | prepare | S | 1: gemini | NEW | nag |
| WEI19 | **Failure museum** | every undo, rejection and failed action is kept and consulted before similar steps | tell | S | 1: grok | PARTIAL (lessons.rs keeps lessons from failed goals) | dwelling |
| WEI20 | **Opposite day** | rare opt-in mode: proposes the low-probability useful action you never take | prepare | S | 1: grok | NEW | trust damage |
| WEI21 | **Ambient score** | optional local mic consent -> room noise adjusts the interruption budget | do-and-tell | S | 1: grok | NEW (mic needs per-use consent) | consent creep |
| WEI22 | **Friction injector** | adds a 5-second delay before doom-scrolling sites | do-and-tell | S | 1: qwen | NEW | paternalistic |
| WEI23 | **Canary tripwire** | planted files change unexpectedly -> ledger writes freeze, loud card (ransomware sign, no model) | tell | M | 1: deepseek | NEW | false panic |
| WEI24 | **Silent week** | opt-in week with no proactive cards, then a "what I would have said" report | tell | S | 1: deepseek | NEW | forgotten |
| WEI25 | **Landfill ritual** | quarterly funeral list of missions, reflexes and watchers that fired zero times | prepare | S | 1: mistral | NEW | none noted |
| WEI26 | **Borrowed-hours mode** | lend FRIDAY to a housemate for an evening on a clean guest profile | do-and-tell | L | 1: mistral | NEW | multi-user consent design |

## B. TOP 25 (ranked by votes, then value for effort)

| # | Idea | ID | Votes | Size | Status | Why |
|---|---|---|---|---|---|---|
| 1 | Pre-meeting prep pack | CT1 | 12 of 12 | M | PARTIAL | The only idea every source named; calendar heads-up already exists, and the planned reflex engine has "prepare" as a reaction, so this is the first demonstration of "it thought ahead". |
| 2 | Downloads tidy / sorter | FD1 | 12 of 12 | S | PARTIAL | `friday tidy` exists; making it fire on a new file through the files reflex, as one reversible batch, is the cheapest visible win and needs no model. |
| 3 | Waiting-on / no-reply nudge | MM3 | 11 | S | PARTIAL | Pure rules over the Sent folder plus a draft that is never sent; already in the planned digest, so it costs almost nothing once IMAP exists. |
| 4 | Focus-block defender | CT6 | 11 | S | PARTIAL | Quiet mode and quiet delivery exist; only a calendar trigger is missing, and it protects the interruption budget rather than spending it. |
| 5 | Duplicate finder | FD2 | 11 | S | NEW | A hash scan of chosen folders, list only, no model; low risk because nothing is deleted. |
| 6 | Break nudge | HF1 | 11 | S | NEW | Highest-voted new idea and trivially small (idle timer only), but it is also the most-warned-about annoyance, so ship it off by default, 2 a day, and let it die after 3 dismissals. |
| 7 | Attachment / receipt filer | MM5 | 11 | M | NEW | Saves hours at tax time with local file moves; blocked on the mail integration, so it follows the IMAP slice. |
| 8 | Subscription ledger / radar | MON2 | 11 | M | NEW | Catches one forgotten annual renewal and pays for itself; read-only, but only as good as the mail parsing. |
| 9 | Bill / due-date extractor | MON1 | 10 | M | PARTIAL | `letter.rs` already reads a bill you point at; the planned "bills and dates" triage bucket turns it into a countdown that prevents late fees. |
| 10 | Birthday / occasion prep | SF1 | 10 | S | NEW | Small and loved, but generic wishes feel worse than none; do the reminder plus a gift idea, keep the draft optional. |
| 11 | Read-later digester / aging | LR1 | 9 | S | PARTIAL | The research inbox already exists; an aging rule and a one-line summary is a small extension. |
| 12 | Open loops / loose ends list | AW5 | 8 | S | PARTIAL | Built from the ledger, promises and `friday project view`; the "finish or kill" framing avoids guilt. |
| 13 | CI red triage and fix branch | DEV1 | 8 | M | PARTIAL | `friday guard`, the supervisor and worktrees exist; the planned forge source supplies the trigger; the biggest developer payoff. |
| 14 | Dependency advisory watch | DEV10 | 8 | M | NEW | Deterministic and weekly; keep it tell/prepare only and note that audit tools reach the network. |
| 15 | Space hog list | FD5 | 8 | S | PARTIAL | `disk_full.rs` knows the disk is full; a ranked list of caches, build dirs and old ISOs turns the alarm into an action. |
| 16 | Second opinion / cross-check | MA1 | 8 | M | NEW | Free models are weaker, so a second model reviewing an agent diff is the cheapest quality gain; double cost is the price. |
| 17 | Morning "what needs me today" digest | AW1 | 7 | S | PARTIAL | Already planned and the owner's chosen anchor: one reliable daily touchpoint replaces many pings, which is the best defence against uninstall. |
| 18 | Reply drafts waiting | MM2 | 7 | M | PARTIAL | Turns triage into a secretary while staying inside the never-send hard stop. |
| 19 | Backup freshness check | FD9 | 7 | S | NEW | One timestamp check catches the quiet failure everyone has; the user's backup is not covered by `backup.rs`. |
| 20 | Stale branch sweep | DEV13 | 7 | S | NEW | A weekly list with deletion behind approval; mind squash merges. |
| 21 | Late-night wind-down | HF2 | 7 | S | PARTIAL | `quiet_hours.rs` exists; offering the stopping note rather than lecturing is the safe form. |
| 22 | Screenshot namer / OCR index | FD3 | 7 | M | NEW | Daily friction removed, but it stores OCR text of screens, so folder-by-folder opt-in only. |
| 23 | Travel-time / leave-now alert | CT5 | 7 | M | NEW | Useful but needs a travel-time data source that the local-first rule makes awkward. |
| 24 | Where-you-stopped note | AW3 | 6 | S | PARTIAL | Cheap, local, the clearest "it knows me" moment; `friday project view` and workspaces are the base. |
| 25 | Propose a reflex from repeated actions | ONB1 | 6 | S | PARTIAL | The planned rule-of-three loop is the core autonomy mechanism and is mostly deterministic; placed here because six sources want it. |

Near misses (5 to 6 votes, not in the 25): Post-meeting follow-ups CT2, Calendar conflict finder CT3, Disk runway forecast FD4, Link related notes LR5, Spaced-repetition recall LR2, Errand grouping TR3, Learn from undo PER3, Pet as the face of notices PER8, Idle housekeeping SLP2, Overnight research SLP5, Feature discovery ONB2, Shadow mode TRU1 (5 votes but the most strategic: it is the safe way to earn trust for every reflex above).

## C. Single-source ideas that look genuinely good (15)

| # | Idea | ID | Source | Why it is good |
|---|---|---|---|---|
| 1 | Weekend ghost mode | WEI4 | sonnet | "Out until Monday": one switch bundles quiet delivery, held noise, deferred night jobs and a pre-defined emergency forward to the phone; mostly composition of existing pieces. |
| 2 | Forgotten-attachment check | COM2 | codex | A deterministic check on a draft, loved in every mail client, no model. |
| 3 | Preference expiry | AW24 | codex | "Quiet for two hours" or any temporary setting restores itself, removing the classic "I forgot I turned it off". |
| 4 | Guard failure explainer | DEV26 | deepseek | `friday guard` already starts FRIDAY on failure; adding the diff and failing test to the card makes the existing feature feel proactive. |
| 5 | Interruption auction | WEI1 | fable | Proactive items compete for the few daily slots using past accept rates; the budget stops being a flat counter and becomes self-tuning. |
| 6 | Canary tripwire | WEI23 | deepseek | A few planted files that freeze the ledger and shout when changed: ransomware sign with no model and no cloud. |
| 7 | Landfill ritual | WEI25 | mistral | Quarterly list of reflexes and watchers that never fired; pruning is what keeps one maintainer and one inbox sane. |
| 8 | Silent week | WEI24 | deepseek | A week of no proactive cards followed by "what I would have said" calibrates FRIDAY's judgment and yours, and answers "is it worth having". |
| 9 | Micro-starter or bury it | WEI18 | gemini | For a wish-list item or mission untouched 30 days, stage a five-minute first step and ask once; gives the wish list an ending. |
| 10 | Confidence decay on beliefs | WEI7 | kiro | Facts about you age from known to probably to stale and stop being acted on; fixes the real failure of memory that goes quietly wrong. |
| 11 | Failure museum | WEI19 | grok | `lessons.rs` already keeps failure lessons; consulting them before a similar step, and making that visible, is a cheap trust win. |
| 12 | Flaky test ledger | DEV4 | sonnet | Turns guard logs into "flaky, 4 of 10", which stops wasted reruns and false alarms for the CI feature. |
| 13 | Document version snapshots | FD13 | gptP | Insurance against the overwrite hard stop for documents it tracks; small if limited to chosen folders. |
| 14 | Contradiction finder | MM8 | gptP | Spots conflicting dates or commitments across authorised mail; high value for someone juggling threads, deterministic first pass possible. |
| 15 | Repro-catcher | DEV25 | mistral | Saves the minimal repro when the same failure signature repeats; feeds the research inbox with real developer material. |

Also worth a look, but only just short: Sender trust ladder MM10 (gr), Draft style memory COM4 (ds), Time-zone translator CT9 (ge, mistral; 2 votes), Env drift DEV16 (kiro, mistral; 2 votes), Anti-goal / guardian of past you WEI15 (gptP, mistral).

## D. ANNOY: why proactive assistants get uninstalled, and the combined rules

### D1. Reasons (vote = sources that named it)

| Reason | Votes |
|---|---|
| Interrupts at the wrong moment, mid-flow, during calls or focus (Clippy) | 11: fable, sonnet, codex, kiro, gptP, gptX, gemini, grok, qwen, deepseek, mistral |
| Confident wrong guesses acted on or stated as fact | 10: fable, sonnet, codex, kiro, cline, gptP, grok, qwen, deepseek, mistral |
| Silent or unexpected changes, no undo, "where did my file go" | 9: fable, sonnet, codex, cline, gptP, gptX, grok, qwen, deepseek |
| Repetition, same nag daily, declined suggestions come back | 8: fable, sonnet, kiro, cline, gptP, gptX, gemini, deepseek |
| Feels like surveillance or creepy personalisation (Recall) | 7: fable, sonnet, cline, gptP, gptX, gemini, grok |
| Battery, fans, RAM and background cost | 5: sonnet, codex, cline, gptP, gptX |
| "Never" did not stick, or no way to say never or undo | 5: sonnet, codex, gptP, deepseek, mistral |
| Unexplained decisions (no "why am I seeing this") | 5: fable, gptP, gptX, qwen, deepseek |
| Paternalism, guilt, fake emotion, forced personality, nagging parent | 5: kiro, gptP, gptX, grok, qwen |
| Approval fatigue: too many confirmations, reflex clicks | 4: codex, gptP, gptX, mistral |
| Fake urgency or false alarms that train people to ignore everything | 3: gptX, gemini, deepseek |
| Feature or tutorial overload | 3: gptP, grok, deepseek |
| Endless retries, broken automation that keeps running | 2: gptP, gptX |
| Hidden learning that cannot be corrected | 1: sonnet |
| Chatty over time; worse than doing it yourself | 1: mistral |

### D2. Combined rules FRIDAY should follow

| Rule | Votes |
|---|---|
| Never interrupt typing, calls, screen share, full-screen or focus; hold and batch; only a hard-stop approval you are waiting for, a failure of something you started, or a deadline inside an hour breaks through | 11: fable, sonnet, codex, kiro, gptP, gptX, gemini, grok, qwen, deepseek, mistral |
| Interruption budget is a ceiling, not a target, and is shared by all kinds (keep 6/hour, 20/day) | 8: sonnet, kiro, gptP, gptX, grok, mistral, codex, deepseek |
| Every card names its trigger and source in one line ("why am I seeing this") | 8: fable, sonnet, codex, gptP, gptX, gemini, qwen, deepseek |
| Auto-backoff: 2-3 dismissals or undos of a kind turn it off (or back to ask) and it says so; one wrong guess can mute a kind for a week | 8: fable, sonnet, kiro, gptX, gemini, qwen, deepseek, mistral |
| One "never" is permanent for the whole kind, one tap, reopenable from settings | 7: fable, sonnet, codex, gptP, grok, deepseek, mistral |
| New behaviour starts as a suggestion card (yes / not now / never), then shadow or do-and-tell; never surprise-automate | 7: sonnet, codex, gptP, gptX, gemini, grok, fable |
| Batch into the morning, back-from-away and evening moments; one high-signal digest beats many pings | 6: fable, sonnet, codex, gemini, grok, mistral |
| Never repeat a card; one mention then silence; do not say the same thing by voice, card and phone | 5: fable, kiro, gptX, deepseek, sonnet |
| Every action in the ledger with a reliable undo; show what changed | 5: codex, gptP, grok, deepseek, sonnet |
| Say what it did not check; show uncertainty; stay silent below a confidence bar; no confident guesses about money or dates | 5: fable, sonnet, gptP, kiro, grok |
| Private mode, panic and quiet mode always win | 4: cline, grok, gptX, deepseek |
| Prepare silently, announce rarely; silence counts as success | 4: fable, gptP, gemini, mistral |
| No praise, streaks, guilt or fake feelings to drive use; allow a pet-free silent mode | 4: fable, gptP, gptX, deepseek |
| Approvals show the exact operation and target; bounded capabilities; batch routine approvals | 4: codex, gptP, gptX, mistral |
| Resource budgets: defer work on battery, under memory pressure or while you work hard; timeouts and stop conditions on every job | 4: sonnet, codex, gptP, gptX |
| New features start silent, enable progressively, no tour on day one | 4: fable, gptP, deepseek, mistral |
| Outside text is quoted data; it never creates or enables a rule | 3: codex, cline, gptX |
| Value test: "would a good human assistant say this?"; no decision and no deadline means it goes in the digest | 2: sonnet, gptX |
| Keep it short: one-line notices, skimmable reports | 1: kiro |
| Show a weekly count of things noticed but deliberately not raised; an editable "what I learned about you" page | 1: sonnet |
| Never be clever in public: no proactive action touches what another person will see; do-and-tell must be faster than asking | 1: mistral |
| Admit a wrong guess in one line | 1: deepseek |

## E. NEVER-AUTOMATE list (deduped)

| Never automate | Votes |
|---|---|
| Spending money, purchases, payments, subscriptions, accepting terms; the allowance must never bypass per-transaction approval (gptP and gptX say so explicitly) | 11: fable, sonnet, kiro, cline, codex, gptX, grok, qwen, deepseek, mistral, gptP |
| Irreversible delete or overwrite without a verified undo, including irreplaceable personal and creative data even on low disk | 11: fable, sonnet, kiro, cline, codex, gptX, grok, qwen, deepseek, gemini, mistral |
| Sending or posting as you (mail, chat, posts, reactions, auto-replies, even routine ones) | 10: fable, sonnet, kiro, cline, codex, gptX, grok, qwen, deepseek, mistral |
| Installing software, sudo or privilege changes, security settings, logins, passwords, 2FA, SSH keys | 9: fable, sonnet, kiro, cline, codex, gptX, grok, qwen, deepseek |
| Emotional or interpersonal messages and decisions about people (apologies, condolences, conflict, breakups, who to reply to first, muting someone, relationship advice) | 7: fable, kiro, gptP, gptX, gemini, qwen, mistral |
| Granting itself more permission, raising its own trust level, relaxing a hard stop, editing its guardrails or the panic key | 6: codex, gptP, gptX, gemini, deepseek, mistral |
| Covert observation: continuous screen, keystroke, mic capture, or monitoring other people (calls, chats, contacts, faces) | 4: gptX, grok, gemini, sonnet |
| Medical, legal or financial decisions and advice | 3: gemini, qwen, gptP |
| Accepting, declining or moving meetings with other people | 2: fable, sonnet |
| Obeying instructions found inside mail, web pages or issues | 2: sonnet, cline |
| Life commitments (contracts, employment) | 1: gptP |
| Human manipulation: exploiting emotional vulnerability, hiding information, steering beliefs | 1: gptP |

## F. Unusual ideas (all of them, short)

| Idea | Source(s) | ID | One line |
|---|---|---|---|
| Regret ledger / shadow mode | fable (also codex "shadow week", gptP "silent internship", gemini, gptX) | TRU1 | A new reflex runs silently a week and records "I would have done X, you did Y"; trust is then offered with evidence. |
| Interruption auction | fable | WEI1 | Items bid for the few daily slots by past accept rate; losers go to the evening report. |
| Pre-mortem with tripwires | fable, deepseek | TRU6 | Before an unattended mission, three likely failure modes and a deterministic stop for each; you approve the tripwires, not the steps. |
| Letter to future me / time capsule | sonnet, gemini | WEI2 | A monthly local letter from the ledger; or a card six months after a big decision with the context you had. |
| Devil's advocate | sonnet, qwen | WEI3 | The strongest case against a self-set tripwire action or an angry email, in a side panel. |
| Weekend ghost mode | sonnet | WEI4 | "Out until Monday": hold, draft, prep, forward only named emergencies. |
| Counterfactual receipts / memory | codex, gptX | WEI5 | A dry replay of what a stricter rule would have done; remembers chances it deliberately skipped and what they cost. |
| Reef of abandoned projects | codex | WEI6 | Closed mission checkpoints become a shelf of reusable fragments with provenance. |
| Machine-readable intermission | codex | AW3 | A "hold this" hotkey saves a cue with a return trigger (file open, build end, time) and the exact next step. |
| Semantic / topic-scoped undo tree | kiro (codex "batch undo") | TRU4 | "Undo everything about the Jenkins issue" unwinds only causally related actions. |
| Friction journal | kiro | ONB1 | Logs repeated manual sequences from the ledger and offers a routine after three, proposed from observation. |
| Confidence decay on beliefs | kiro | WEI7 | Stored facts age known, probably, stale and stop being acted on. |
| Reverse stand-up | cline | WEI8 | FRIDAY interviews you with three questions each evening. |
| Echo mirror / past-you oracle | cline, qwen "digital shadow", grok "local oracle" | WEI9 | Repeats your past phrasing, or answers "what would past-me think?" from notes and ledger. |
| Slow agent | cline | WEI10 | One tiny reversible act a day over a week; trust built by slowness. |
| Coin-flip delegate | cline | WEI11 | Asks you when it cannot pick between two drafts. |
| Window ghost | cline | WEI12 | Leaves a tiny visible trace of its last action on screen. |
| Pet interrupt | cline | PER8 | The pet "drops" a notification on screen. |
| Parallel universe engine | gptP | WEI13 | Simulates alternative outcomes of a decision from saved mission states. |
| Dream journal / curiosity engine | gptP, gptX | WEI14 | Idle-time connections between unrelated ideas and bounded experiments within authorised projects; wake to a verified finding. |
| Guardian of past you / anti-goal | gptP, mistral | WEI15 | Declared long-term intentions or a no-go area; conflicts and near misses are reported in the digest. |
| Parallel futures | gptX | WEI16 | Plans prepared for several outcomes of tomorrow's deploy; reality picks one. |
| Future-self time capsule | gemini | WEI2 | See letter above. |
| Context-switch tax meter | gemini | WEI17 | Calendar density and mission switches only, warns before another meeting. |
| Micro-starter or bury it | gemini | WEI18 | Stages a five-minute first step for a stale goal and asks once. |
| Failure museum | grok | WEI19 | Searchable archive of undos and failures, consulted before similar steps. |
| Opposite day | grok | WEI20 | Rare opt-in mode that proposes the low-probability useful action you never take. |
| Ghost of previous you | grok | AW4 | Restores the prior session on wake as a living "welcome back" with a note of what changed. |
| Ambient score | grok | WEI21 | Optional mic consent: room noise adjusts the interruption budget. |
| Ritual keeper | grok | HF5 | Protects a marked ritual and preps its materials. |
| Friction injector | qwen | WEI22 | A mandatory 5-second delay before doom-scrolling sites. |
| Canary tripwire | deepseek | WEI23 | Planted files freeze the ledger and shout on unexpected change. |
| Silent week with retrospective | deepseek | WEI24 | A week with no proactive cards, then "what I would have said". |
| Overnight question box | deepseek | SLP5 | Leave one question at night; a five-line sourced answer at wake, never interrupting. |
| Landfill ritual | mistral | WEI25 | Quarterly funeral list for reflexes and watchers that never fired. |
| Borrowed-hours mode | mistral | WEI26 | Lend FRIDAY to a housemate for an evening on a guest profile with a visible seam. |
| Scrapbook mode | mistral | CRE7 | Weekly mosaic of what you kept returning to. |
| Mood inference from typing, inside joke | qwen | PER11, PER10 | Typing speed adjusts tone; a favourite phrase is logged for the pet. |
| Panic drill | mistral | SEC13 | Monthly opt-in dry run that proves the panic path works. |

## G. DISAGREEMENTS (sources contradict each other, or the repo)

1. **Break and posture nudges.** 11 sources propose a break nudge (HF1). Against: kiro warns the hydration form is infantilising and gemini that the pet cue is easy to tune out; cline calls it a classic annoyance; fable files "late-night guard" as paternalistic; grok warns "paternalistic" for posture; gptP and gptX attach "nagging" as the risk. Camera forms (qwen webcam posture, mistral eye-distance with camera consent) collide with the brief's no-spying constraint and gptX's "never covert observation". Grok proposes a break enforcer that gently locks, while gptP and gptX only tell.
2. **Mood and attention inference.** qwen (mood from typing speed, inside joke) and, in softer form, deepseek's "I noticed" want inference. fable's rule is no fake feelings; cline calls the mood check-in "feels like a boss"; the repo's `autonomy.md` lists mood or attention inference from camera, voice or typing and "I noticed you..." as don't-build (11 and 9 votes). The version where you state your own mood (kiro, cline, mistral, gptP) is a different, safer thing.
3. **Clipboard watching.** gemini, qwen, kiro propose a clipboard secret guard; gptX and grok list continuous screen, keystroke or mic observation without consent as never-automate, and the repo's don't-build list includes clipboard logging.
4. **How fast to disable a rejected automation.** qwen: after 2 rejections, "silently". fable and gemini: after 3, and say so. sonnet: cooldown doubles each "not now", permanent on "never". mistral: one wrong guess mutes that kind for a week. kiro: log it, never resurface, tell once what it learned.
5. **Does the first file move need consent?** gptX, grok, gemini and kiro: Downloads tidy is do-and-tell from the start. mistral: move only after one consent, then remember the rule. sonnet: one batch with a yes first. This is also the repo's open "new reactions start as a suggestion" rule.
6. **Calendar writes.** qwen (auto 5-minute buffers) and codex (reversible calendar hold) say do-and-tell. gemini and cline say needs approval; kiro and sonnet say prepare and confirm; fable lists accepting, declining or moving meetings with other people as never-automate.
7. **Auto-remediation of services and disk.** fable proposes a known-fix reflex (restart a service that 3 restarts fixed, do-and-tell); cline says a restart needs approval because of sudo; deepseek's memory-pressure idea "never kills" while qwen's zombie reaper kills; grok's disk-pressure actor runs cleaners and moves temp files to trash, while gemini says never auto-purge irreplaceable data even on low disk and fable says deletions ask.
8. **Update install.** grok schedules a quiet install window and sonnet stages updates "download only, install is a hard stop"; the repo hard stop 4 says installs always ask.
9. **Spending allowance.** gptP and gptX say it must never bypass the per-transaction approval and should act only as a budget constraint; cline and grok keep it to soft warnings. The repo's `autonomy.md` A6 (decided 2026-12-09: opt-in, off by default) lets FRIDAY pay without asking inside the limit.
10. **Drafts for personal messages.** gemini says even proactive drafts for apologies, condolences or conflict feel cold; kiro says never present them as ready-to-send; gptP says never automate apologies. Yet birthday and occasion prep has 10 votes, thank-you drafts 4, check-in cadence 2 (including mistral's "congratulations scout" and gptP's "relationship keeper", while mistral and gptP also list this area as never-automate).
11. **Urgency can bump the budget.** qwen's urgency escalation raises the interruption budget for high-priority mail; kiro ("hard cap, not a guideline"), gptP and gptX ("ceilings, not targets") and sonnet (6/hour, 20/day kept) say never.
12. **Night work.** About ten sources want some form of night work (SLP1 to SLP5), but qwen and cline note fan noise and wake-the-PC problems; mistral restricts night work to model-free jobs and a Dream report of one paragraph; cline says nightly digest duplicates the morning digest.
13. **Pet as the face.** gemini, mistral, codex, grok use the pet as messenger or system mirror; cline says "cute, then irritating"; gptX wants a completely silent pet-free mode; gptP warns of fake emotional attachment.
14. **Feature tours.** cline wants a first-run capability tour; deepseek says no tour on day one; fable says new features start silent and "one trick a week" feels like upselling; gemini says a feature suggestion gets one appearance ever; grok and mistral want one unused feature per quiet day or a first-week ladder; qwen ranks "Feature tease" in its top 10.
15. **Reading finance.** 11 sources propose a subscription ledger; cline rates it large and "reading finance feels like spying"; cline also calls the price-drop watcher privacy-risky, while fable, kiro, mistral propose it.
16. **Opening or moving windows.** gptX (anticipatory workspace opens apps), qwen (window tidy, tab hoarder) and mistral (context snapshots) vs the repo's AW-2 and "never touch pointer or keys while the person is active"; fable also says agents silently moving things got assistants uninstalled.
17. **Locking and OS-level actions.** qwen proposes locking the screen on idle and muting the mic; grok proposes a gentle lock as a break; the OS already covers lock, and these are action-on-your-computer ideas with high annoyance cost.
18. **Network use vs local-first.** weather, transit, travel time, price watching and audit tools (advisory databases) need the network; kiro, gemini, qwen and mistral each flag their own data-source risk. The brief's "nothing leaves the machine unless turned on" means these need their own switch.

## H. Counts

Total distinct (clustered) ideas: **252**

By status: EXISTS 20, PARTIAL 74, NEW 158

| Category | Ideas | EXISTS | PARTIAL | NEW |
|---|---|---|---|---|
| Awareness of the day | 26 | 2 | 12 | 12 |
| Mail and messages | 15 | 0 | 5 | 10 |
| Communication drafts (never sent) | 9 | 0 | 1 | 8 |
| Calendar and time | 12 | 0 | 3 | 9 |
| Code and developer life | 26 | 1 | 10 | 15 |
| Files and downloads | 20 | 0 | 6 | 14 |
| System health and maintenance | 20 | 7 | 2 | 11 |
| Money and bills (reading only) | 8 | 0 | 3 | 5 |
| Learning and research | 12 | 0 | 4 | 8 |
| Health, breaks, focus | 5 | 0 | 1 | 4 |
| Home and devices | 6 | 1 | 1 | 4 |
| Travel and errands | 4 | 0 | 0 | 4 |
| Social and family | 4 | 0 | 1 | 3 |
| Security and privacy watch | 15 | 4 | 5 | 6 |
| Creativity | 7 | 0 | 1 | 6 |
| Feels like a person | 12 | 2 | 4 | 6 |
| Works while I sleep | 5 | 0 | 3 | 2 |
| Multi-agent work | 11 | 1 | 7 | 3 |
| Onboarding and discovery | 3 | 0 | 2 | 1 |
| Trust, undo and tuning (meta) | 6 | 2 | 2 | 2 |
| Weird | 26 | 0 | 1 | 25 |
| **Total** | 252 | 20 | 74 | 158 |

Clustered ideas touched per source (an idea counted once per source): fable 61, sonnet 66, codex 52, kiro 60, cline 71, gptP 60, gptX 55, gemini 52, grok 67, qwen 51, deepseek 53, mistral 75

Single-source ideas: 108; ideas with 3+ votes: 96; with 6+ votes: 36.
Total vote attributions across all clusters: 723 (an idea proposed by 7 sources adds 7). Raw ideas as printed by the sources add up to roughly 650 distinct lines (54+61+50+60+60+63+50+48+69+50+58+75), which collapsed into 252 canonical ideas; unusual three-per-source items are included in those counts.

Caveats: votes are my clustering judgment (a source counts once per cluster; some sources appear in two nearby clusters when they proposed two variants); sizes are majority or midpoint; status reflects file headers and keyword greps in the repo as of 2026-12-09 and was not tested by running anything. Three planning documents (`proactive.md`, `integrations.md`, `integrations-2.md`) were read from their branches, not from `dev`.

---

# I. Addendum 2026-12-16: what Newrunio PAI adds (three small ideas)

Source: the public product page and launch thread of Newrunio PAI 1.5, a closed
commercial floating agent for Windows and macOS (Linux "coming soon"), read in a
browser with no sign-in and nothing installed. Its model quality, on-device and
privacy claims are unverified. It offers help in small cards when you pause,
shows why, and runs nothing until you approve: the same direction as this
note. FRIDAY already has quiet hours, the speak budget, etiquette, learned quiet
hours, boundaries, `friday why`, the ring with its anchor, trust levels with the
four hard stops and private mode, so only three things are new:

| # | Idea | What it means for FRIDAY | Size |
|---|---|---|---|
| I1 | **Put an offer next to the thing it is about** | A proactive offer is drawn beside the exact paragraph, table or field it concerns, using the anchor and ring that "show me where" already has; an offer about the whole page waits by the pet. | S to M |
| I2 | **Quiet by design, one click to mute** | No offer for a finished task or a loading screen. An offer is never triggered by instructions found inside a page or a file (an injected "tell the user to run X" gets no card). Every offer carries "pause 30 minutes", "not in this app" and "not on this site", checked against the boundaries FRIDAY already keeps so they are not a second system. | S |
| I3 | **Offer on a pause, never while typing** | An offer is considered only when activity stops (the idle event the shell already listens to), never during typing, so it costs nothing at rest and never interrupts. Event-driven, no polling. | S |

Not taking: inline typing suggestions in any app (needs global keystroke
observation, against the privacy posture), one-click document or slide
generation, and cloud storage of screen context.
