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
