# Brainstorm 2026-12-02: ideas on all sides

18 models answered the same brief (project content only): Claude Fable, Sonnet and
Haiku; agy (Gemini); codex, kiro-cli, kilo, cline; OpenCode free models
(hy4-flash, deepseek-v4.1-flash); Gemini web, Grok, ChatGPT (the project chat and
a plain chat), DeepSeek, Qwen, Mistral and Z.ai on the web. Kimi's page did not
take the brief; two ccode and one OpenCode run had not answered when this was
written. Votes are how many answers named the idea; the checks against the code
are marked.

## The finding all of them agree on

**Breadth has outrun proof.** About 150 switches, verified mostly by a fake model
on one laptop and VMs; nobody knows the real-model answer pass rate, which
switches people use, whether a non-technical Windows person gets through the first
hour, or how FRIDAY behaves on other people's hardware. The next gains are
measurement, pruning, accessibility and outside users, more than features.
(Named as the blind spot by Fable, Sonnet, Haiku, Gemini, kiro, ChatGPT x2,
DeepSeek, oc-deepseek, Z.ai; Grok and Mistral said the same about Windows and
the first ten minutes.)

## Ranked ideas (votes)

| # | Idea | Votes | Checked against the code | Size |
|---|---|---|---|---|
| 1 | **Real-model answer eval, nightly, trend in the job summary** (not gating; free tiers flake) | 12 | `core-eval.sh` runs 30 asks against the fake model on Linux only | M |
| 2 | **A local-only "what is used" ledger per switch**, shown on the Usage page; tag switches Core / On / Experimental; retire the unused | 8 | nothing counts switch use today | S |
| 3 | **Accessibility pass**: names and focus on the answer pill and drawer, keyboard-only, screen-reader announcement of the answer, high contrast, text scale, reduce motion | 11 | `AnswerPill.qml` has no accessible names; only the Settings pages have some | M |
| 4 | **Windows parity made visible and enforced**: a generated table (switch x Linux / Windows / phone) that fails CI on an undeclared gap; `idle.sh` and `core-eval.sh` on the Windows runner; tray status orb | 14 | `idle.sh` and `core-eval.sh` run only in the Linux job | S-M |
| 5 | **First-hour guided success**: after install, three real harmless asks (selection, screen, a timer) with a skip, shown once; plus `friday check` (a per-component self-test) | 12 | the tour exists; it does not do real asks | S |
| 6 | **Signed updates with automatic rollback** (keep the last version, self-test, revert) | 10 | `upgrade-restore` covers system upgrades; releases have a signed SHA256SUMS | M |
| 7 | **Egress receipt per answer** ("sent 2 KB of text to X, no image") and a payload preview with the masked diff | 9 | `capture-receipt` says what was captured; `friday sent` lists egress | S |
| 8 | **One undo journal** every reversible action feeds (file writes, tidy, window moves, settings) with a 30-second undo chip | 9 | `undo.jsonl`, file undo and tidy's manifest exist separately | M |
| 9 | **Fast path and hedged first answer**: more local intents (time, battery, clipboard, settings); if no first token in 1.5 s start the second provider and keep the first to answer | 8 | `instant-answers` covers arithmetic and units only | S-M |
| 10 | **Editor and browser push bridge** (file, selection, diagnostics; visible text) for developers | 8 | the extension reads page text on ask; no editor bridge | M |
| 11 | **Battery-aware scheduling**: watchers, research, tidy and backups wait on battery saver or heat | 6 | `battery-model` only swaps local models | S |
| 12 | **Phone as approver for the four hard stops** (signed yes/no with a timeout that means no) | 6 | `agent-holds-phone` covers agent steps; the pairing-code leak is open | M |
| 13 | **Read-only calendar** (ICS file or URL) feeding the brief, quiet mode and promises | 5 | nothing reads a calendar | M |
| 14 | **Plain-language mode**: jargon-free alert lines with a technical drawer; a collapsed Shell for non-technical people | 5 | `friday why` and the watchers speak in plain words already; no switch for all | S |
| 15 | **Chaos tests**: kill the model, drop the network, fill the disk; assert a plain message and recovery | 4 | none | S |
| 16 | **Dry-run for any goal** (steps and risk classes, no side effects) | 4 | rehearsal (AW-5) is planned | S |
| 17 | **Prompt-injection replay suite** in the core eval | 3 | the "watched" level already asks first when a page's text is in the ask; no replay tests | S |
| 18 | **Support bundle with a redaction diff** and a canary-secret test | 3 | `friday report` exists | S |
| 19 | **Data portability**: one command exports everything FRIDAY knows as readable files | 3 | `friday backup` exists, not readable export | S |
| 20 | **Contributor path**: 15-minute build-and-test page, 10 good-first issues, archive stale vision docs | 3 | `docs/` holds old vision files | S |

Smaller, one vote each worth a look: outcome verification after an action
(`action-check` partly), per-app capability cards, offline ask queue with a
"sent when back" badge, a weekly "what I learned and got wrong" card (partly:
self card), clipboard lineage, voice "wait / go on" interrupt, Home Assistant
through MCP as a recipe, a portable try-me build, typing-pause-aware voice.

## Do NOT build (near-unanimous)

Always-on screen recording or "remember everything"; a plugin marketplace before
the sandbox and MCP contract are frozen; a cloud account or sync server of our
own; fine-tuning or a custom model; mood meters, streaks or guilt; mail
auto-reply or auto-send; more pets or watchers before the existing ones show a
low false-alarm rate; telemetry that is on by default; an always-listening cloud
wake word.

## Where they disagree

- Telemetry: Sonnet and Qwen want an opt-in crash count; Fable and Haiku want
  none. Decision: no telemetry; the local ledger (#2) is the substitute.
- Hedged first answer (Fable): doubles quota use on the free tiers; do it only
  when the first provider is already slow today (`ask-timings` data).
- Private mode as the default for the first 24 hours (Grok): safe but makes first
  answers worse; not adopted.
- Phone approval (several): useful but blocked until the pairing-code leak is fixed.

## Build order (autopilot)

1. #2 the use ledger (it tells us what to prune), #4 Windows idle and core-eval
   in CI plus the parity table, #3 accessibility names on the answer pill.
2. #7 egress receipt on the pill, #11 battery-aware scheduling, #5 `friday check`.
3. #9 hedged first answer behind data, #15 chaos tests, #6 rollback.
4. The rest, one at a time, each with its switch and tests.

## Round 2: three more Fable runs, each with a lens

Everyday people and Windows; engineering (reliability, security); growth and
ecosystem. Each saw the list above and was asked for NEW ideas and for ranking
corrections.

### New ideas (votes among the three unless marked)

- **Sign the Windows MSI and tray exe** (Authenticode, e.g. SignPath for open
  source): 2 of 3 put it first. No signing step exists in `release.yml`; an
  "unknown publisher" SmartScreen wall ends the first hour. Pair with a hotkey
  recovery balloon when Win+Y is taken.
- **Taint from tool results** (engineering): `quoted` is set only from the goal
  text and earlier turns (`goal_runner.rs`), not when a step reads a file, page or
  search result, so text the model read mid-run can lead to unasked actions.
- **New files in run-at-login places are a hard stop** (engineering): a new file
  in `~/.config/autostart`, `~/.config/systemd/user` or `.git/hooks` persists
  code; the hard stop covers overwriting an existing path only. Riskiest
  assumption named: "untrusted instructions arrive only in the goal text".
- Smaller engineering items: allowed git verbs without repo-config programs
  (`core.fsmonitor`, `diff.external`); exec allow-listed commands by argv, not in
  the shared shell; on Windows ask for every terminal command until a `cmd` table
  is tested; keep the state folder (session token) out of sandboxed agents'
  view; approvals as a one-time nonce, not a string; secret paths ask before an
  unasked read; one hard-stop test across every tool; idle budget on a lived-in
  profile and a nightly soak; kill -9 consistency test; shellcheck and
  `cargo audit` in CI (non-gating).
- Everyday/Windows: "is this a scam?" checklist card, Explorer right-click "Ask
  FRIDAY about this file", drop a file onto the ask box, honour Windows high
  contrast and text size, reply in the OS language, highlight the control the
  answer names ("show me where"), starter chips in the empty ask box, a "that
  wasn't right" button that retries on the better model, uninstall with
  keep-or-remove data, "explain this error box", proxy support for work PCs, one
  "simple" preset for helping a parent.
- Growth: a 30-second demo clip and a one-screen README, AUR (`friday-git`,
  `friday-bin`) and winget submissions from the next tag, a static tarball for
  non-Arch distros, an ask-only tier for GNOME/KDE/sway through the
  GlobalShortcuts portal, store listings for the browser extension, a public proof
  page (pass rate, idle budget, egress summary), ten outside first-hours,
  SECURITY.md and issue forms, a threat-model and honest comparison page, a signed
  free-provider list, FUNDING and a stated support promise, an AGPL
  attribution-term FAQ for packagers, shareable recipes as plain reviewed files.

### Ranking corrections they asked for

Up: first-hour success (all three), injection replay and chaos tests (engineering:
round 1), rollback, plain-language mode, calendar, contributor path (growth: an
hour of archiving old vision docs). Down: hedged first answer (quota is shared by
the whole install base), phone approver (blocked by the pairing-code leak and by a
missing nonce), dry-run (a plan is not what later runs), one undo journal (the
separate undos already work), editor push bridge (MCP already reaches editors).
Keep: real-model eval, and run it on Windows too.

### Decisions for the build order

1. Security first, because it is cheap and the stakes are highest: the
   autostart/persistence hard stop and taint-from-reads (test the engineering
   Fable's scenario before fixing).
2. Then proof and reach: the use ledger (done), Windows idle and core-eval in CI,
   Authenticode signing application, demo clip and one-screen README, AUR/winget.
3. Then the first-hour card and accessibility names on the answer pill.

## Round 3: full texts of the web chats and the late CLI runs

The web answers were first read in part; their full texts were then saved from
the browser and read whole, and the two ccode runs (glm-5.3, kimi-k3.1) arrived.
They repeat the themes above; the ideas that are new:

- **Shadow mode for autonomy** (Z.ai): propose-not-act for a week, then show the
  acceptance rate per action class: real data for earned trust (A7) instead of
  guesses. A **panic drill** button (test the kill switch, get a report of what
  stopped) and **per-feature auto-disable** when a switch's error rate spikes
  after an update (one notice, one-click re-enable).
- **Flight recorder** (Z.ai, ccode): a 24-hour local ring buffer of events,
  exported as a sanitized bundle you read before attaching (extends `friday
  report`), and `friday trace <ask>`: the exact bytes, endpoint and stage
  timings of one ask.
- **Persistent context tree** (Mistral, ccode): subscribe to AT-SPI/UIA trees and
  keep one cached tree per window instead of scraping per question; extension
  context first, pixels as the fallback (DeepSeek, Gemini).
- **Zero-poll enforcement** (Mistral): a CI check that fails on a new sleep-loop
  timer in the daemon; with a lived-in-profile idle run it protects the idle budget.
- **Switch scaffolding and a generated switch catalog** (DeepSeek): `friday new-switch`
  emits flag, UI toggle, test and doc stub; a searchable catalog generated from
  the registry. Fits the pruning work.
- **Record-to-recipe** (DeepSeek, ccode): show a task once, get a recipe with
  approval points, typed confirmation on risky steps for the first runs.
- **Shadow updates** (DeepSeek, ccode): run the new daemon beside the old for a day,
  roll back on a crash loop; staged updates with an offline golden ask.
- **"Where was I?"** (DeepSeek, ccode): on demand only, ephemeral, with a visible
  scope; and a return-to-task recap.
- **Memory provenance and decay** (Mistral): source and age on every memory;
  unconfirmed ones fade (this is A6).
- Smaller: local speaker identification for voice commands, a portable no-admin
  Windows zip, multilingual answers and dictation, a reading-mode extraction
  before anything leaves the machine, QR anchors, `friday awake` (what kept the
  machine up), a two-tier answer (a local draft at once, the hosted one replaces
  it), a one-shared-capture-pipeline refactor, a versioned local automation API.

Same blind spot from every one: no measured definition of a useful answer and no
non-technical person in the loop.
