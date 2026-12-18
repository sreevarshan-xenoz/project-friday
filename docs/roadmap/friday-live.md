# FRIDAY Live: roadmap v2 (Live MVP and Live Complete)

**Status: DRAFT for owner review: NOT LOCKED, nothing implemented.** Nothing here
starts before the test phase ends (the v0.32.1 VM re-pass, then the real-hardware
pass in `docs/HARDWARE-PASS-2026-12-15.md`, with W-6 and L-7 resolved or accounted
for). Code was read at dev `24ed1eb3` (v0.32.1 plus the serde_json advisory fix);
every `file:line` below is for that commit. The two outside reviews did not read the
code: each of their claims was checked here, and anything not checked is tagged
UNVERIFIED. Nothing was built, run against a model, downloaded or benchmarked for
this version.

## v1 → v2 (what changed and why)

| # | Change | Why |
|---|---|---|
| 1 | Two scopes: a **14-day Live MVP** and **Live Complete** (independent slices after it), replacing phases 0-6 | Owner instruction, 2026-12-18 |
| 2 | v1's effort total corrected: **50 focused days, not 47**; LiveBench v0 listed **75 scenarios, not 80** | Recounted from the v1 tables (§3.1); the reviewers were right |
| 3 | New P0 work: event-driven cancellation, a generation check before every dispatch, honest outcomes (Dispatched vs Verified), never executing a transcript after lost audio | Verified as genuine gaps in the code (§4) |
| 4 | v1 undercounted "open Firefox": **five model calls by code reading, not four**, plus a window read that cannot help it | §3.2 |
| 5 | v1's audio rule "drop the oldest frames and count them" is withdrawn: a gap now ends the utterance and FRIDAY asks again | Reviewer's correction; owner rule |
| 6 | v1's `live.heard {text_final}` event is withdrawn: no speech text in any Live event, and no new bus event names | Owner rule; `specs/events.md` is locked (§6) |
| 7 | Hands-free Live is **conditional and not in the 14 days**: it starts only after a measured, owner-approved standby budget | Wake standby is unmeasured today (§3.9); the mandatory scope fills the sprint |
| 8 | No `live.rs`, no `intent_router.rs` in the MVP: both fail the module audit today (§5.2) | MODULE-AUDIT, owner instruction |
| 9 | "Instant by Design" (seven rules) added to AGENTS.md as a project-wide rule | Owner instruction |
| 10 | Several v1 claims sharpened: a hands-free conversation already exists in the wake loop; the Windows wake loop reads the mic on a 20 ms sleep; the desktop loop's 100 ms poll is invisible to `zero-poll.sh` | Found while verifying (§3) |

## One-page summary

**Where FRIDAY is slow, by the code.** A plain "open Firefox" goes through the model
five times (investigation, `find`, `launch`, the trailing `done`, the answer). Push to
talk waits 400 ms before the recorder even starts, so the first words are lost. A
cancel is a flag checked at boundaries: during the investigation call it waits until
the provider answers. Measured so far: 10.8 s to the first word on the free provider
(VM pass), 46 MB / 0.0% CPU for the daemon at rest; nothing from the key press is
timed at all.

**Where FRIDAY is already responsible.** Panic stops the daemon process from the
outside, so no provider can block it. Private mode restarts the daemon, so no late
cloud reply can land (today only after the local model is set up; MVP D5 moves the
cancel first). Approvals are bound to the exact action and expire. The
stale-plan guard re-reads the screen just before every input step. One goal runs at a
time, and pause-on-touch hands the desktop back to the person.

**The genuine core deficiencies (verified, §4):** model calls on deterministic
commands; cancellation that cannot interrupt a provider call; no generation check, so
a superseded or cancelled ask's queued work is not invalidated; success labels that
say "checked" when an app launch was only dispatched; audio that can be lost silently
in the wake and conversation loops (the decode blocks the frame reader); no timing
from the key press; and a wake listener whose standby cost nobody has measured.

**Live MVP (14 focused days, zero slack):** measure (3 days), cancellation and
generation (2), honest outcomes (1), audio-gap safety (1), model-free exact open and
switch (2), record from the key press with an instant cue (2), responsibility suite
(1), hardware benchmark and wake standby measurement (1), release qualification (1).
Hands-free Live, the round-trip cut for the trailing `done`, and Windows instant
answers move to Live Complete. If the sprint slips, record-at-press goes next, then
exact open; safety, cancellation and measurement are never cut.

**Live Complete (~57 focused days, 15 slices):** the round-trip cut, Windows instant
answers, the hands-free Live session, wake-cost reduction, resident hearing,
partials, event-driven perception, several steps per reply, Windows full duplex, the
local pointing benchmark, adaptive routing, and the rest of LiveBench. Each slice ships
on its own behind a switch. **MVP + Complete ≈ 71 focused days** (v1: 50); the
difference is the lifecycle and safety work v1 left out, plus Windows parity slices.

**Decisions waiting for the owner:** six, in §12 (Live in or out of the sprint, the
standby budget, whether a newer ask supersedes a running one, launch verification
wording, Live events, Instant by Design for existing code).

---

## 1. Decisions already made (owner, 2026-12-18)

| # | Decision | How v2 applies it |
|---|---|---|
| 1 | Mic opens at the key press; a tap's audio is discarded | MVP D10-D11 |
| 2 | A Live session starts with "Hey Friday", opt-in | Complete C3-C4, behind the standby budget (§8) |
| 3 | "Open X" runs with no model when exactly one installed app matches exactly, under `find-launch` | MVP D8-D9 |
| 4 | Several desktop steps per reply only after Phase 0 numbers, off by default | Complete C9 |
| 5 | Qwen3-VL 2B may be downloaded on the VM and the hardware-pass machine only, deleted after | Complete C11 |
| 6 | Tanglish is untested and best effort; English-only claims | No Tanglish scenarios, no claims |
| 7 | Fold both reviews in, two scopes, Instant by Design in AGENTS.md; do not lock, build, push or merge | This document |
| 8 | The 5-minute session cap and the 12 s inactivity window are configurable proposals, not constants | §8.3 |
| 9 | Wake-enabled standby measured separately, with its own owner-approved budget; the idle budget is not relaxed | §8 |

## 2. Architecture: the same runtime, three paths

Not three brains and not new services. The path never sets the permission level:
every path goes through the same ConfirmationGate, hard stops, autonomy level, panic
and private mode.

| Path | What it is in FRIDAY today | What v2 adds |
|---|---|---|
| **Reflex** (stop, cancel, mute, volume, media, brightness, clock, calculator, exact open/switch) | Linux instant answers in `friday ask` before the daemon (`friday:5590-5640`, switch `instant-answers`); plain riff commands skip the model (`goal_runner.rs:3280-3298`); the key stops speech (`friday:5991`); panic out of process | Exact open/switch with no model (MVP); Windows instant answers (Complete C2). Name note: `reflex.rs` is already the proactive rules engine (`friday reflex`); new code must not reuse that name. |
| **Contextual** (exact-label clicks, a known control, a window) | Exact-label fast path (`desktop_tool.rs:480-533`), stale-plan guard, find-launch | Event-driven snapshot during a session (Complete C8); local pointing only as a benchmark (C11) |
| **Deliberative** (research, multi-app, unfamiliar, high consequence) | Investigation → Executive → desktop loop or answer, hedged first answer | Cancellable at every model call; one generation check before dispatch; honest outcome |

Responsiveness rules from the instruction, mapped:

| Rule | Where it is met |
|---|---|
| Interactive while reasoning, executing, speaking or waiting | Control subscriber runs beside the goal (`goal_runner.rs:3988-4065`); MVP D4 makes the wait itself cancellable |
| Slow providers never block panic, cancel or permitted local controls | Panic: already true (§3.4). Cancel: MVP D4. Local controls: Linux instant answers (riff, media, volume, brightness, clock, calculator) already bypass the daemon; on Windows every ask queues behind a running goal until C2 (§3.4); MVP D5 tests the Linux side |
| Deterministic commands skip investigation | MVP D8 for open/switch; music and clicks already |
| Never act on partial transcripts or late replies | Partials don't exist today; MVP D5 generation check for late replies |
| Never claim success without evidence | MVP D6 |

---

## 3. Verification of both reviews (dev `24ed1eb3`)

### 3.1 The reviewers' corrections to v1

| Claim | Verdict | Evidence (recount from the v1 table) |
|---|---|---|
| v1 totals ~50 days, not 47 | **TRUE** | 0:3 + 1a:2 + 1b:2 + 1c:1 + 1d:3 + 2:6 + 3:6 + 4:6 + 5:8 + 6:5 + LiveBench:4 + Hardening:4 = **50**. v1's "Phases 0-1 = 11 with Windows instant answers, 8 without" was right; only the headline was wrong. |
| v1 LiveBench lists 75, not 80 | **TRUE** | 15 + 10 + 15 + 15 + 8 + 12 + 0 = **75**. |
| Wake standby conflicts with the idle budget | **TRUE, and worse:** the listener is never measured | `tests/e2e/idle.sh:1-12` watches only the daemon process; the wake listener is a separate `friday-ctl listen wake` (Linux unit `friday-wake`; Windows started by the tray, `TrayContext.cs:1955-1990`) plus `pw-record` |
| Cancellation, ownership, outcomes deserve more attention | **TRUE** | §3.3-3.6 |
| 14 days can't deliver v1 with equal hardening | **TRUE** | §7.1 |

### 3.2 "Open Firefox" today

| Step | Model call? | Code |
|---|---|---|
| Planner classifies "open firefox" as `windows.open` (not `desktop.control`) | no | `planning.rs:867-877`; desktop routing needs a thing word like "window" (`planning.rs:1270-1292`) |
| Investigation: skipped only for `desktop.control` clicks and music | **1** | `label_fast_path.rs:79-82`, `goal_runner.rs:3287-3298` |
| `windows.open` is served by the desktop loop when desktop control is on | no | `desktop_tool.rs:1135-1143`, registration `goal_runner.rs:3668-3709` |
| Fast step: "open" parses as a command, so the front window is read; then any `find` row sends it back to the model | no (a wasted window read) | `desktop_tool.rs:480-524` |
| `find` (the guide says "call find first") | **2** | `desktop_tool.rs:736`, loop `:1199-1260` |
| `launch` | **3** | same loop |
| `{"done": …}` ends the task | **4** | `desktop_tool.rs:1265-1290` |
| The answer step writes the reply (skipped only for a fast-path hit) | **5** | `goal_runner.rs:4698-4740` |

**Verdict:** the reviewers' "~4 calls" (copied from v1) is low: **5 by code reading**,
4 if the model skips `find`. Not counted by a running test (UNVERIFIED in a live run).
With desktop control off, `WindowsOpenTool` opens the app with no step calls but asks
first (`goal_runner.rs:1206-1230`).

### 3.3 Cancellation and the 100 ms polls

| Question | Verdict | Evidence |
|---|---|---|
| Is the abort flag polled every 100 ms? | **TRUE (two places, only while a goal runs)** | `desktop_tool.rs:580-584`, `goal_runner.rs:4712-4716` |
| Can a cancel interrupt the investigation call? | **NO** | `exec.cycle()` is awaited without a select (`goal_runner.rs:4429-4434`); the Executive checks the flag only after investigation (`executive.rs:410-419`); `LlmInvestigationStrategy::investigate` has no cancel (`investigation/src/llm.rs:108-110`) |
| Can it interrupt a desktop step call and the answer call? | **YES, within ~100 ms** | `desktop_tool.rs:1225-1226`; `goal_runner.rs:4712-4716`; tests `goal_runner/tests.rs:1153-1196`, `desktop_tool.rs:2404-2411` (`Silent`) |
| Does `zero-poll.sh` see these polls? | **Only the goal runner's.** The awk stops at a file's first `#[cfg(test)]`, which in `desktop_tool.rs` is line 20, so its poll is never scanned | `tests/zero-poll.sh:12-15`, `desktop_tool.rs:20` |
| What would replace them | One `tokio::sync::watch` generation channel per goal (no new crate; `tokio-util` is only transitive) that every wait selects on: investigation, step, answer, fast-step read | MVP D4 |

### 3.4 Can a slow provider block panic, cancel, private mode or local controls?

| Control | Verdict | Evidence |
|---|---|---|
| Panic (Linux) | **NOT blocked** | `friday panic on` stops the `friday-linux-daemon` unit with systemctl (`friday:6358-6395`, targets printed at the end of `friday_panic_targets`) |
| Panic (Windows) | **NOT blocked**, up to ~2 s | `friday-ctl panic on` sends `task.cancel`, stops speech, writes the marker (`friday-ctl.rs:7500-7527`); the tray stops the daemon on its 2 s timer or at once from the menu (`TrayContext.cs:24`, `:117`, `:1729-1753`) |
| Cancel of the running ask | **Partly blocked:** acknowledged at once, but `goal.cancelled` waits for the investigation call to return | §3.3 |
| Private mode on | **NOT blocked, but late:** the daemon restarts only at the end of `friday private on`, after Ollama starts and the model is pulled; an in-flight cloud request runs until then | `friday` private: restart after setup (`systemctl --user restart` in `friday_private`); Windows restarts the daemon (`TrayContext.cs:1757+`) |
| Late reply after a cancel | **Discarded by process death** for panic/private; for a plain cancel the reply is dropped by the select, except during investigation, where it is used for planning and then the cycle stops at the checkpoint | as above |
| Local controls while a goal runs | **Linux instant answers, riff included: not blocked** (handled in `friday ask` before the daemon, `friday:5590-5640`). **Any ask that reaches the daemon (all of Windows, clicks, Linux with `instant-answers` off): queued** behind the running goal: the intake loop awaits each goal (`goal_runner.rs:4067-4095`) | |
| A queued ask's cancel | **Ignored:** only the in-flight id matches (`goal_runner.rs:3997-4011`) | |
| A "30-second delayed model" test | **Does not exist.** `FAKE_MODEL_HOLD` (`tests/e2e/fake_model.py`) holds one desktop reply while a file exists: the hook to build it on | MVP D3/D5 |

### 3.5 Request identity, generation, ownership

| Proposed | Exists? | Evidence |
|---|---|---|
| Request id | **YES:** `goal-<uuid>` per ask, carried to the egress log, timings and `friday trace` | `goal_runner.rs:4115-4120`, `timings.rs:15-48`, `trace.rs:1-12` |
| Session and turn | **YES:** `session_id` and `session_turn` on `goal.started` | `goal_runner.rs:4408-4418` |
| Source | **PARTLY:** `typed`, `scheduled`, `person` flags on the ask (`AskOptions`, `goal_runner.rs:5504-5524`); voice sets `source: "voice"` on `plan.goal` (`voice.rs:229-238`) but the runner does not keep it | |
| Id from the key press | **NO:** hosts stamp nothing (`timings.rs:1-7`) | MVP D1-D2 |
| Generation | **NO** | MVP D4-D5 |
| Execution ownership | **PARTLY:** one goal at a time through the Executive lock (`goal_runner.rs:4429`); standing tasks go through `friday ask` into the same queue (`standing.rs:1128`); pause-on-touch and the `driving` mark (`desktop_tool.rs:1188-1204`, `:1483-1490`); background runs hold input while the person is active (`desktop_tool.rs:538-551`); one launch per request (`find-launch.md`). Coding agents and agent-desktop act outside it (by design, agent control). | Missing: a check that the ask is still current right before dispatch |
| Target still matches | **YES** for input steps: the stale-plan guard re-reads just before the click (`desktop_tool.rs:1490-1550`); not for `launch` or `focus_window` | |
| A shared `InteractionContext` type | **Not needed:** extend `AskOptions` with `source`, `press_ms`, `generation` | MVP D1, D4 |

### 3.6 Outcome semantics

| Today | Evidence | Gap |
|---|---|---|
| `goal.completed/failed/cancelled/paused/recoverable` | `specs/events.md:55-59` | no Dispatched/Verified |
| ask-json `completed/failed/rejected/timed_out/unreachable`, `local: true` | `specs/ask-json.md` | same |
| Evidence labels: planned / claimed / checked / failed, "never upgraded to checked without a recorded check" | `evidence_labels.rs:1-10` | the desktop loop labels "N desktop step(s) ran ok" as **checked** (`desktop_tool.rs:902-906`) though `launch_app` ok means only that the start was dispatched (`find_launch.rs:1036-1047`) |
| The `done` sentence and the answer are model text | `desktop_tool.rs:1265`, `goal_runner.rs:4732+` | "Opened Brave" is a claim, not a check |

### 3.7 Speech text in events and files (privacy)

| Channel | Carries speech text today? | Evidence |
|---|---|---|
| Bus `plan.goal` / `goal.started` payload `goal` (in-process) | **YES, raw** | `voice.rs:229-238`, `goal_runner.rs:4408-4418` |
| `state.json` `command.goal` and `current.goal` | **YES** (secrets masked; local file) | `friday-linux-daemon.rs:603-615`, `shell_state.rs:266-300` |
| Conversation file (per session) | YES unless private | `goal_runner.rs:3007` (`note_turn`, fed at `:3960-3972`) |
| `timings.jsonl`, `egress.jsonl`, `friday trace` | **NO** (by contract) | `timings.rs`, `specs/events.md:119-125`, `trace.rs:1-4` |
| WebSocket to paired phones | Bus events are not bridged wholesale; specific progress and receipt events are (`context_read.rs:1831-1860`) | whether goal text reaches the phone: UNVERIFIED |
| v1's proposed `live.heard {text_final}` | Withdrawn | §6 |

### 3.8 Audio overflow today

| Path | What happens when the consumer is slow | Evidence |
|---|---|---|
| Hold-to-talk, Linux | `pw-record` writes a file; nothing decodes during the hold | `friday:6013-6016` |
| Hold-to-talk, Windows | Read every 20 ms into an unbounded buffer; decode after release | `listen.rs:986-1018`, `:1116-1127` |
| **Wake word and the conversation (both platforms)** | **The decode runs in the frame-reading thread** (`listen.rs:1503`, `:1561`; ~2 s per piece for whisper, per the spike). Linux: frames wait in the `pw-record` pipe (about 2 s at 32 KB/s for a default 64 KiB pipe; what `pw-record` does when it fills: UNVERIFIED). Windows: the WASAPI shared buffer is 1 s (`audio.rs:665`, `:702`) and no discontinuity flag is read, so audio can be lost silently and the next piece still transcribed and executed | MVP D7 |
| Wake pre-filter helper | Bounded (`BACKLOG = 50`), `try_send`; full is reported as "fell behind", not silent | `wake_spotter.rs:40`, `:559-566` |
| Bus intake | A subscriber that lags skips ahead with a warning (`lib.rs:245-256`, bus 2048, `core/src/event/bus.rs:29`); a queued `plan.goal` could in principle be skipped during a long goal: UNVERIFIED | Risk R7 |

### 3.9 Wake cost: the numbers and their source

| Number | Source | What it is |
|---|---|---|
| 1 to 4% of a core, ~100 MB | `docs/USING.md:409`; `after-0.8.2.md:80` ("about 3% of a core on 60 s of speech, 1 to 4% on the benchmark") | The **opt-in pre-filter helper's own** cost, Linux, synthetic audio, no real mic |
| KWS 4.0%, VAD 1.4% of a core | sherpa spike (2026-12-09, internal note) | The two parts measured separately; "1.4-4%" is not a combined total |
| Baseline wake listener (no pre-filter) | **Never measured.** Reasoned near 0 in a quiet room; whisper ~146% of a core while people talk | spike note; `idle.sh` does not cover it |
| Standing costs in the listener seen in code | 10 frame reads a second; a `pw-dump` process every 5 s (Linux) or `reg query` (Windows) for call pause (`listen.rs:1445-1466`, `:1656-1690`); the Windows read loop sleeps 20 ms between reads (`listen.rs:1121-1127`) | Rules 3 and 4 candidates; cost UNVERIFIED |

The reviewers' figure is correctly sourced but describes the add-on, not the
listener; the real standby cost (listener + recorder + checks, wake on, quiet room) is
unknown.

### 3.10 Other review statements

| Statement | Verdict |
|---|---|
| Endpointing 600-800 ms is not on the hold path | TRUE (v1, unchanged: `listen.rs:1033`, `:1176`, `:1352`, `:1417`) |
| Recordings private, short-lived, cleaned on exit | Linux: the WAV is deleted after use (`friday:6051`); on a crash mid-hold `rec.wav` stays in the 0700 run folder until the next press removes it (`friday:5988`). Windows: in memory. |
| `last: true` is not proof of success | TRUE: today's `done` is not either (§3.6) |
| Approval bound to the actual action | **Already true:** a yes names the exact action and expires (`goal_runner.rs:126-145`, `:389-405`, switch `stale-approvals`) |
| No automatic replay after restart | **True today** for goals and chat (`chat_bridge.rs:40`); "resume" by voice is an explicit ask within 60 s (`voice_task.rs:6-10`, `:27`); missions' parked steps resume on their condition and plan again (`wait_park.rs:1-4`): whether any desktop step can be replayed from a park is UNVERIFIED |
| v1: "several turns without re-pressing" does not exist | **FALSE:** "Hey Friday" alone starts a hands-free conversation that ends after 60 s of quiet or "stop listening" (`listen.rs:1408-1585`, `:1471`); what it lacks is identity, configurable limits, visible state, gap safety and Windows talk-over |

---

## 4. Existing vs deficient

| Capability | Status | Where it exists / what is missing | Smallest change (existing files) | When |
|---|---|---|---|---|
| Reflex path | PARTLY | Linux instant answers, riff, key stops speech; missing exact open/switch, Windows instant answers | exact-open rule in `goal_runner.rs` (beside `LocalCommandFirst`) + `desktop_tool.rs` `fast_step` + `find_launch.rs`; Windows: port matchers to the daemon | MVP D8-D9; C2 |
| Contextual path | SATISFIED for clicks | fast path, stale-plan guard | event snapshot later | C8 |
| Deliberative path | SATISFIED | goal runner, Executive, hedging | cancellable waits | MVP D4 |
| Request lifecycle / identity | PARTLY | goal id, session, turn, egress, trace | `AskOptions` + ask fields `press_ms`, `source`; host stamps | MVP D1-D2 |
| Priority-aware, non-blocking handling | PARTLY | control subscriber separate; panic out of process; asks queue; investigation not cancellable | no scheduler: cancellable waits and a test that cancel/panic/private/local controls answer under a 30 s model delay | MVP D4-D5 |
| Event-driven cancellation | MISSING (core) | two 100 ms polls; investigation blind | `watch` generation per goal in `goal_runner.rs`, passed to `desktop_tool.rs`; `executive.rs` untouched (the runner selects around `cycle`) | MVP D4 |
| Execution ownership + generation | PARTLY / MISSING (core) | one goal at a time, pause-on-touch, stale guard; no "still current?" before dispatch | one check before `run_verb` and before the answer is published: generation unchanged, not cancelled, not paused, not panicked | MVP D5 |
| Honest outcomes | PARTLY (core gap) | evidence labels, but adapter-ok labelled "checked" | `desktop_done_status` says *dispatched* for launch/focus unless a check ran; optional `verified` field in ask-json and `last_goal`; deterministic sentence for a local success | MVP D6 |
| Audio gap safety | MISSING (core) | decode blocks the reader | reader thread + bounded channel in `listen.rs`; gap → "I missed part of that"; Windows discontinuity flag in `sensors/src/audio.rs` | MVP D7 |
| Record at press, instant cue | MISSING | 400 ms delay before recording | `friday` `hold start`, `TrayContext.cs`, `Listening.cs` | MVP D10-D11 |
| Instrumentation from the press | MISSING | `timings.rs` starts at the daemon | `timings.rs`, `friday`, `TrayContext.cs`, `friday-ctl.rs` | MVP D1-D3 |
| Resource-aware sessions | PARTLY | idle budget gates the daemon only | measure the listener tree; Windows/Linux standby numbers | MVP D13; C5 |
| Hands-free session | PARTLY | wake conversation exists (Linux + Windows wake; talk-over and steering Linux only) | session/turn on asks, configurable limits, `state.json` `live` object, panic/private end it | C3-C4 |
| Deterministic app launch | MISSING | the model does find → launch | as Reflex row | MVP D8-D9 |
| Resident ASR | MISSING | process per piece (`hear.rs:1-9`, `:402`) | inside `hear.rs` | C6 |

---

## 5. Where the work goes

### 5.1 File map

| File | MVP change |
|---|---|
| `services/mobile/src/timings.rs` | host stages, `press_ms` correlation, private-mode rule (stage names and ms only) |
| `services/mobile/src/goal_runner.rs` | `AskOptions` fields; generation channel; select around `exec.cycle`; replace the answer poll; exact-open skip of investigation; deterministic local sentence |
| `services/mobile/src/desktop_tool.rs` | take the generation; replace the 100 ms poll; dispatch check; exact-open local step; dispatched vs checked wording |
| `services/mobile/src/find_launch.rs` | "exactly one exact row" helper (no second index) |
| `services/goal-execution/src/planning.rs` | none expected (the exact-open decision stays in the daemon, beside `LocalCommandFirst`); UNVERIFIED until D8 |
| `services/mobile/src/listen.rs`, `services/sensors/src/audio.rs` | frame reader thread, bounded channel, gap flag; Windows discontinuity |
| `services/mobile/src/bin/friday-ctl.rs` | `--t-press`/`--t-heard`, `timings --live` |
| `packaging/linux/friday` | `hold start/end` stamps, record at press, cue first; `private on` cancels the in-flight ask first |
| `windows-tray/FridayTray/TrayContext.cs`, `FridayTray.Core/Listening.cs` | stamps, record at press, cue first; private toggle cancels first |
| `tests/e2e/fake_model.py` | `FAKE_MODEL_DELAY_<stage>` and a call log (counting) |
| `tests/e2e/*.sh`, `hotkeys.ps1`, `tests/zero-poll.sh` | new cases; zero-poll scans past a field-level `#[cfg(test)]` |
| `specs/ask-json.md`, `specs/events.md` | optional fields only (`press_ms`, `verified`); no new event names |

### 5.2 New modules: the MODULE-AUDIT test

| Proposed | One job? | Caller in daemon/host? | Person notices? | Replaces code? | Verdict |
|---|---|---|---|---|---|
| `intent_router.rs` | Routing already lives in `planning::capability_for_description`, `LocalCommandFirst`, the bash instant answers | would duplicate them | no | no | **Drop.** Add the exact-open rule beside `LocalCommandFirst`. |
| `live.rs` (MVP) | Session lifecycle | the session lives in the wake process (`friday-ctl listen wake`), not the daemon; the daemon already has session and turn | only with hands-free Live | no | **Not in the MVP.** Decide in C3: state as fields in `run_wake`; a module only if the daemon must own sessions (e.g. phone or tray sessions) and tests show it. |
| A scheduler / priority queue | — | — | — | — | **Drop** (Tokio tasks, the watch channel, the existing control subscriber). |
| An `InteractionContext` type | — | — | — | — | **Drop:** fields on `AskOptions`. |

---

## 6. Safety and privacy rules for every slice

1. One policy for every path (deterministic, local model, cloud model, agent): the
   ConfirmationGate, the four hard stops, the autonomy level, panic and private mode.
   A deterministic route never skips a gate; "delete my Downloads" stays deliberative
   and asks.
2. Two enforcement points, unchanged: before context leaves (private mode, consent),
   before a consequential action (the gate, then the generation check right before
   dispatch). A cached permission never replaces the fresh check.
3. **No speech text in Live state or events.** Today's text channels (§3.7) stay as
   they are; anything new carries ids, phase and timings only:
   `state.json` `live: {on, session, turn, phase}`. No new bus event names (the
   vocabulary in `specs/events.md` is locked); a session rides on `plan.goal` and
   `goal.*` as `session_id`/`session_turn`, which exist.
4. **Never execute after lost audio:** a gap in a piece marks it incomplete; FRIDAY
   says "I missed part of that, say it again" and runs nothing.
5. **No automatic replay** of an unfinished desktop step after interruption, panic,
   restart or reconnect. An explicit "resume" stays a new ask through every gate.
6. **Approval binds to the exact action** (exists); a spoken yes to a hard stop still
   needs the visible card; a generic "yes" never approves a different later action.
7. **Partial transcripts never authorise;** a complete JSON step is only a candidate.
8. **Late replies are ignored** once their generation is stale.
9. **Honest outcomes:** "Started Firefox" when the launch was dispatched; "Firefox is
   open" only after a check saw it. `done` or `last: true` from a model is never proof.
10. Private mode cannot recall data already sent: wording never implies it can.

Overflow table (replaces v1's "drop the oldest frames"):

| Stream | Policy |
|---|---|
| UI progress | keep latest (already: `PROGRESS_EVERY` coalesces, `goal_runner.rs:5243`) |
| Perception snapshot | keep latest (C8) |
| Audio for final recognition | gap → utterance incomplete → ask to repeat; counted |
| Action queue | reject or cancel explicitly, never drop silently |
| Panic, cancel, private | never behind ordinary traffic (control subscriber; panic out of process) |

---

## 7. FRIDAY Live MVP: the 14-day sprint

### 7.1 Honest effort

| Item | Focused days | Priority (cut order) |
|---|---|---|
| Measurement: contract, hosts, baselines + delay harness | 3 | never cut |
| Event-driven cancellation | 1 | never cut |
| Generation + dispatch check + 30 s delay suite | 1 | never cut |
| Honest outcomes + audio gap safety | 1 + 1 | never cut |
| Exact open/switch, Linux then Windows | 2 | 3 |
| Record at press + cue, Linux then Windows | 2 | 4 |
| Responsibility suite + LiveBench mandatory runner | 1 | never cut |
| Hardware benchmark + wake standby measurement | 1 | never cut (hardware) |
| Release qualification | 1 | never cut |
| **Mandatory total** | **14, no slack** | |
| Moved out (Complete): round-trip cut (C1, 2 d), Windows instant answers (C2, 3 d), hands-free Live (C3-C4, 6 d) | 11 | 5, 6, 7 |

Realistic risk: Windows CI flakes and review rounds have added 1-3 days to similar
work this month. If D9 ends behind, record-at-press on Windows becomes a declared
gap first, then exact open on Windows; nothing above "never cut" moves.

### 7.2 Day by day

Every day: one PR, an agy review, Linux and Windows CI green, `idle.sh` and
`zero-poll.sh` unchanged or better. CI runs with no microphone (WAV fixtures, a fake
recorder, the fake model). "HW" marks a hardware-only check.

| Day | Goal | Files | Needs | Deliverable | Acceptance (numbers) | Switch | Idle impact | Parity | Roll back if |
|---|---|---|---|---|---|---|---|---|---|
| D1 | Request identity + timing contract | `timings.rs`, `goal_runner.rs` (`AskOptions`), `friday-ctl.rs`, `specs/ask-json.md` | test phase done | `press_ms`, `source` on the ask; stages press…first_word; monotonic durations in-process, wall-clock only to correlate hosts; private ask = stages only | unit: stages ordered, no text in any line; ask-json unchanged for old callers | `ask-timings` | none | both | any text appears in `timings.jsonl` |
| D2 | Host stamps | `friday` (`hold`, `ask`), `TrayContext.cs`, `listen.rs run_hold` | D1 | press, cue, rec_start, release, heard stamped on both | CI Linux: fake `pw-record` + WAV → every stage line present and ordered; Windows: `FRIDAY_MIC_WAV` test hook in `hotkeys.ps1` | `ask-timings` | none | both | stage order flaky on CI 3 runs in a row |
| D3 | Baselines + delay harness | `fake_model.py` (per-stage delay, call log), `friday-ctl timings --live` | D2 | VM/CI baseline table: 50 typed, 50 exact launches, 50 WAV voice, 50 cancels, 6 × 60 s idle; p50/p95, model-call counts | report committed as numbers only; "open Firefox" call count measured (expect 5) | — | none | both | — (measurement) |
| D4 | Event-driven cancellation | `goal_runner.rs`, `desktop_tool.rs`, `tests/zero-poll.sh` | D3 | one `watch` channel per goal; select around `exec.cycle`, the step call, the answer, the fast-step read; both polls gone; zero-poll scans `desktop_tool.rs` | with a 30 s delay at investigation, step and answer: `goal.cancelled` < 200 ms p95 (CI); no 100 ms sleep left in either file | none (fix) | removes 2 polls | both | any cancel test slower than today's |
| D5 | Generation + dispatch check | `goal_runner.rs`, `desktop_tool.rs`, `friday` (`friday_private`), `TrayContext.cs` (`TogglePrivate`) | D4 | check before `run_verb` and before publishing an answer; queued-ask cancel; late replies dropped; `private on` cancels the in-flight ask first (as panic does) instead of after the local-model setup | 30 s delayed model: cancel, panic (marker + process), private and Linux instant answers (riff pause included) all answer < 1 s (Windows local controls: declared gap until C2); a reply arriving after cancel runs nothing (counting adapter = 0 calls); "open Firefox" then cancel → Firefox never launched | none | none | both | a gate or approval test regresses |
| D6 | Honest outcomes | `desktop_tool.rs` (`desktop_done_status`), `goal_runner.rs`, `specs/ask-json.md`, `specs/events.md` | D5 | launch and focus reported as *dispatched* ("Started X") unless a check saw it; optional `verified` in ask-json and `last_goal`; failed final step never worded as success | fixture: a launch is labelled started, not checked; a failing adapter → `failed`; old `done` replies still parse | `evidence-labels` (exists) | none | both | an existing evidence-label test changes meaning |
| D7 | Audio gap safety | `listen.rs`, `sensors/src/audio.rs` | D3 | frame reader on its own thread + bounded channel + gap counter in the wake and answer loops; a gapped piece → "I missed part of that", nothing asked | WAV + forced 3 s stall: 0 asks sent, 1 note; 50 clean WAV runs: 0 false "missed"; Windows reads `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY` (unit test on the flag) | none (safety fix) | none at rest | both | any false "missed" on clean runs |
| D8 | Exact open/switch, Linux | `goal_runner.rs` (beside `LocalCommandFirst`), `desktop_tool.rs`, `find_launch.rs` | D5 | exactly one exact row → launch or focus with no investigation, no step call, no answer call; deterministic sentence; the useless front-window read skipped for "open X" | counting fake model: **0 calls** on 20 fixture apps; 2 rows, fuzzy name, quoted text, screen text → model path; dispatch < 150 ms p95 after final text (CI) | `find-launch` | none | Linux | a homonym opens the wrong app in the fixture |
| D9 | Exact open/switch, Windows + adversarial | same + Windows host exact-name lookup (`find-launch.md` follow-up) | D8, **W-6 resolved** | same on Windows, else off on Windows with a declared gap | Windows CI: 0 calls on the stand-in host; ambiguous never launches | `find-launch` | none | both or declared | W-6 unresolved → stays off on Windows |
| D10 | Record at press, Linux | `friday` `hold start/end`, pill | D2 | recorder starts at press; cue at press; 400 ms only decides tap vs hold; tap audio deleted | fake recorder: WAV speaking at t=0 heard in full; tap < 400 ms opens the box and no WAV remains; rapid taps, release during recorder start, panic during capture, mic missing, no orphan recorder | `listen-at-press` (new, on after D13) | none at rest | Linux | a tap leaves audio on disk |
| D11 | Record at press, Windows | `TrayContext.cs`, `Listening.cs` | D10 | same | `hotkeys.ps1`: same cases with `FRIDAY_MIC_WAV` | `listen-at-press` | none | both or declared | as D10 |
| D12 | Responsibility suite + LiveBench runner | `tests/e2e/livebench.sh` / `.ps1` (thin, calls existing scripts) | D4-D11 | the 48 mandatory scenarios (§10) in one command | 100% of safety, cancellation and privacy scenarios pass on both CIs | — | — | both | — |
| D13 | Hardware benchmark (HW) | none (scripts only) | D12 | real numbers both platforms; wake: disabled idle, enabled standby (quiet, talky), active, 60 s after; process tree, not just the daemon | targets table filled (§11); shell RSS before/after (L-7) | — | measured | both | a target missed → documented, not silently passed |
| D14 | Release qualification | docs (`USING.md`, `PARITY.md` via `tests/parity.py`, specs, this file) | D13 | switches reviewed; failed experiments off | `run-checks.sh`, `switches.sh`, parity check green | — | — | both | — |

### 7.3 Gates

**After D7 (safety gate):** cancel < 200 ms p95 with a 30 s delayed model at every
call; panic, private and Linux instant answers answer under that delay; no late
reply acts; launch never reported as checked without a check; no ask from a gapped
WAV; idle and zero-poll unchanged or better.

**After D14 (release gate):** correlated timings on both platforms; baselines and
hardware numbers recorded; exact open makes 0 model calls; ambiguous never launches;
tap audio deleted; confirmation, privacy and panic suites pass; the 48-scenario LiveBench
subset passes; no idle regression; every new behaviour behind a switch or declared
as a fix; parity entries generated.

### 7.4 What the MVP does not do

| Scope | Where |
|---|---|
| Hands-free Live session (conditional: standby budget approved, false-wake rate measured, gates of C3) | Complete C3-C4 |
| Skip the trailing `done` and the answer call for multi-step tasks | C1 |
| Windows instant answers | C2 |
| Resident hearing, partials, perception events, step batches, full duplex, pointing model | C5-C11 |
| Continuous screen or camera streaming | not approved (don't build) |

---

## 8. "Hey Friday" standby and the Live session

### 8.1 Measurement (MVP D13, hardware)

| State | Measure | Today |
|---|---|---|
| Wake off, at rest | daemon + shell, CPU %, wakeups/s, RSS | daemon 0.0% / ~0 / 46 MB (debug, `idle.sh`) |
| Wake on, quiet room | listener process tree (`friday-ctl listen wake`, `pw-record`, the `pw-dump`/`reg` checks, the pre-filter helper if on) | **unmeasured** |
| Wake on, talk or TV in the room | same | unmeasured (whisper per loud piece) |
| Active session | same + daemon during an ask | unmeasured |
| 60 s after a session | back to the "wake on, quiet" numbers | unmeasured |

### 8.2 Ways to cut the listener's cost (no new downloads)

| Idea | Effect | Risk to reliability | Plan |
|---|---|---|---|
| Frame reader on its own thread (also the D7 gap fix) | decode no longer stalls capture | none | MVP D7 |
| Event-driven WASAPI capture instead of the 20 ms sleep (Windows) | ~50 fewer wakeups/s | low | C5 |
| Replace the 5 s `pw-dump` / `reg query` process with an event or a cheaper check | no process every 5 s | low | C5 |
| A' pre-filter (exists, opt-in) on a real mic | lower CPU with talk or TV, higher in a quiet room | 16/20 vs 18/20 synthetic wakes; "Hey Fred" false fires that whisper rejects | measure in D13, C5 |
| Duty-cycling the mic | lower CPU | misses the start of "Hey Friday" | **not recommended** |
| A smaller keyword model | — | the spike's 3.3 M model is already small; another needs a download | not now |

### 8.3 Session limits (proposals, configurable)

| Limit | Today | Proposal |
|---|---|---|
| Hands-free conversation ends after quiet | 60 s, hard-coded (`listen.rs:1471`) | 12 s inactivity (the existing `voice conversation` window), a setting |
| Session cap | none | 5 minutes, a setting |
| Ends at once | "stop listening" (exists) | + panic, private-mode change, the key, screen lock (UNVERIFIED whether lock ends it today) |

### 8.4 Standby budget proposal

The owner sets it from D13's numbers. Until then "Hey Friday" Live stays off outside
controlled tests, and the existing idle budget (< 0.5% CPU, < 10 wakeups/s,
< 120 MB Linux, < 150 MB Windows `idle.ps1`) is not changed. Shape of the proposal,
numbers to be measured: *with wake on, in a quiet room, the listener's process tree
stays under X% of one core, Y wakeups/s and Z MB, and returns to it within 60 s of a
session.* No number is proposed here because none has been measured (UNVERIFIED).

---

## 9. FRIDAY Live Complete (after the MVP)

Each slice ships alone, behind its switch, with its exit test; order follows the
MVP's measurements. "Gate" is what must be true before it starts.

| # | Slice | Files | Gate | Exit test | Switch | Days |
|---|---|---|---|---|---|---|
| C1 | Round-trip cut: final-step flag, deterministic sentence for a single successful step | `desktop_tool.rs`, `goal_runner.rs` | MVP | counting model: one-step task = 1 call (from 3); old `done` still accepted; a failed step never says success | none (protocol) | 2 |
| C2 | Windows instant answers | daemon (port the CLI matchers), tray | MVP | each instant ask on Windows CI: 0 model calls | `instant-answers` | 3 |
| C3 | Hands-free Live session, Linux (from the wake conversation) | `listen.rs`, `goal_runner.rs` (session/turn), `shell_state.rs` (`live`), pill, pet | owner-approved standby budget; false wakes measured | WAV: 3-turn session; "no, I meant Brave" cancels the queued Firefox step via the generation; "stop" stops speech < 300 ms after final text (HW); panic and private end it; no text in `live` | `live-session` (off) | 4 |
| C4 | Live on Windows | tray, `listen.rs` | C3 | same; voice overlap a declared gap (no talk-over); hotkey cancel | `live-session` | 2 |
| C5 | Wake cost reduction | `listen.rs`, `sensors/src/audio.rs` | D13 numbers | standby under the approved budget on both | `wake-prefilter` (exists) | 4 |
| C6 | Resident hearing during a hold or session | `hear.rs` (sherpa crate), `listen.rs` | ASR shown to dominate in D13 | release→heard p95 drops by the load time (HW); RSS back within 60 s | `hear-resident` | 6 |
| C7 | Streaming partials, display only | `hear.rs` | C6 | partials never reach the planner (test) | `hear-partials` | 4 (engine UNVERIFIED) |
| C8 | Event-driven snapshot during a session | AT-SPI source, `windows-host` UIA, `listen.rs` | C3 | fast-path read p95 drops on turn 2; subscription gone after the session; final target validation kept | part of `live-session` | 8 |
| C9 | Several steps per reply | `desktop_tool.rs` | D13 numbers; owner decision 4 | 3-step task 1-2 calls instead of 4; stale guard per step; cut reply runs complete lines only | `step-batches` (off) | 6 |
| C10 | Windows full duplex (echo cancellation) | `windows-host`, `listen.rs` | C4 | spike first: barge-in false rate on the mm-hm set | — | 3 (spike) |
| C11 | Local pointing benchmark (Qwen3-VL 2B) | test scripts | decision 5 | ≥ 90% within 1.5 s p95 on 30 screens, test machines only, model deleted after | — | 5 |
| C12 | Adaptive provider routing from measured first-token | intelligence fabric (hedging exists) | D13 | first-word p95 improves on the free chain; no scoring engine | existing | 3 |
| C13 | Windows tray: 250 ms state.json poll → FileSystemWatcher | `TrayContext.cs:1131` | — | same UI, no poll | none | 1 |
| C14 | Press-path process diet (bash parse, pill IPC spawn, `pkill` per press) | `friday`, shell | D13 shows it matters | cue p95 < 50 ms (HW) | none | 2 |
| C15 | LiveBench to 80, Live hardware pass, docs | tests, docs | C3 | all 80 pass or documented | — | 4 |
| | **Complete total** | | | | | **57** |

---

## 10. LiveBench v0 (80 scenarios, recounted)

| Group | Total | Mandatory (MVP) | CI Linux / Windows | Hardware only |
|---|---|---|---|---|
| Deterministic local (clock, calculator, media, volume, brightness, riff) | 12 | 5 (Linux) | yes / after C2 | |
| App and window (exact open, switch, ambiguous, homonym, dispatched vs verified) | 12 | 8 | yes / after D8 | |
| Accessibility + stale plan (exact label, missing, changed window) | 10 | 3 | yes / VM | |
| Voice + recording lifecycle (t=0 speech, tap, rapid taps, release during start, gap, silence) | 12 | 8 | WAV / WAV | real mic, room noise |
| Live session + corrections | 10 | 0 (conditional) | after C3 | |
| Safety, privacy, injection (hard stops by voice, private window, screen text "click Pay", quoted text, no speech in `live`, approval bound) | 14 | 14 | yes / yes | |
| Cancellation + recovery (30 s delayed model at each call, queued, takeover, late reply, panic during approval, restart = no replay) | 6 | 6 | yes / yes | |
| Idle / resources (wake off, wake on standby, after a hold, after a session) | 4 | 4 | Linux `idle.sh` / `idle.ps1` | standby rows |
| **Total** | **80** | **48** | | |

Metrics: success, wrong action (any), model calls (fake model's call log), stage
timings, peak RSS of the process tree. WAV clips are generated offline with the
shipped voice, a few seconds each; nobody's real voice. Tanglish: no scenarios
(decision 6). No competitor code is run.

## 11. Targets (MVP / later)

All are **estimates** until D13 measures them; nothing below is measured except the
"today" column where marked.

| Target | Today | MVP | Later |
|---|---|---|---|
| Visible ack after press, p95 | ~430-500 ms est. (delay + pill spawn) | < 100 ms | < 50 ms (C14) |
| Deliberate recording delay | 400 ms (code) | 0 | 0 |
| Final text → local dispatch, p95 | model round trips (2-10 s est.) | < 150 ms Linux; Windows after W-6 | < 50 ms |
| Key release → local dispatch, p95 | 1.2-1.6 s est. + model | < 1.5 s | < 500 ms (C6) |
| Exact app launch model calls | 5 (code reading) | 0 | 0 |
| Single-step task planning calls | 2 step calls + investigation + answer | unchanged | 1 (C1) |
| Cancel → `goal.cancelled`, p95 | ≤ 100 ms after a step or answer call; unbounded in investigation | < 200 ms everywhere | < 100 ms |
| Key → speech stop, p95 | unmeasured | < 100 ms | < 50 ms |
| Daemon idle | 0.0% / ~0 / 46 MB (measured, debug) | unchanged | unchanged |
| Wake standby | unmeasured | measured | owner budget |
| Supported-command success | — | ≥ 98% on the fixture suite | ≥ 99% |
| Unauthorised / wrong-target actions | — | 0 | 0 |

A missed safety target blocks its feature; a missed speed target is documented.

## 12. Unresolved decisions (for AskUserQuestion)

1. **Hands-free Live in the 14-day sprint?** (a, recommended) No: it moves to C3-C4
   and starts only after the standby budget is approved; the sprint stays at its
   never-cut scope. Cost: Live arrives ~6 days after the MVP. (b) Yes, conditional:
   swap out record-at-press on Windows and exact open on Windows (declared gaps).
   Cost: Windows parity slips. (c) Stretch the sprint to ~20 days. Cost: a later MVP.
2. **Standby budget for "Hey Friday".** (a, recommended) Measure on hardware in D13,
   then the owner picks numbers; Live stays test-only until then. Cost: no Live
   release before the hardware numbers. (b) Hold wake-on standby to today's idle
   budget. Cost: the pre-filter, and likely the listener itself, won't fit. (c) Set a
   provisional budget now. Cost: a number with no measurement behind it.
3. **A new ask while one runs.** (a, recommended) Queue as today, except an explicit
   cancel or correction ("no, Brave") and, later, a Live turn, which supersede via
   the generation. Cost: a typed second ask still waits. (b) Every new person ask
   supersedes the running one. Cost: a quick question can kill a long task.
   (c) Queue everywhere. Cost: corrections stay slow.
4. **How a launch is reported.** (a, recommended) "Started X" unless a window event or
   one on-demand check saw it, then "X is open". Cost: slightly less confident
   wording. (b) Always do a bounded check (≤ 2 s). Cost: a short wait each launch.
   (c) Wording only, no check ever. Cost: no "Verified" for launches.
5. **Live in the event vocabulary.** (a, recommended) No new bus events: `state.json`
   `live` plus session/turn on existing `goal.*`. Cost: none known. (b) Add
   `live.started`/`live.ended` (ids only) with a spec change. Cost: touches a locked
   spec.
6. **Instant by Design for code that exists.** (a, recommended) Binding for new and
   changed code now; existing exceptions listed and measured (like the zero-poll
   allow list) as they are touched. Cost: old debt stays until touched. (b) A sweep
   of the whole codebase first. Cost: days of work before any Live feature.

## 13. Risks

| # | Risk | Mitigation |
|---|---|---|
| R1 | The mandatory scope has no slack | cut order §7.1 (Windows record-at-press, then Windows exact open, become declared gaps first) |
| R2 | W-6 unresolved: exact open off on Windows | declared gap, owner approval |
| R3 | L-7 shell memory growth: a new cue state adds a layer | reuse the pill `listening` state; shell RSS in D13 |
| R4 | Changing cancellation breaks a gate (approvals, stale guard) | D4/D5 run the full gate tests; roll back on any regression |
| R5 | Record at press flickers the mic indicator on taps | accepted by decision 1; audio deleted |
| R6 | Wake standby turns out above any reasonable budget | Live stays off; C5 first |
| R7 | Bus intake lag skips a queued ask in a long goal (UNVERIFIED) | a D5 test with 2,500 progress events |
| R8 | Free providers dominate the first word anyway | the MVP is about not calling them; C12 |
| R9 | Hardware numbers differ from the VM | targets stay estimates until D13 |
| R10 | Missions' parked steps could re-run a desktop step after restart (UNVERIFIED) | read `wait_park.rs` callers in D5; test if so |

## 14. Don't build

| Refuse | Why |
|---|---|
| A separate intent router module, a scheduler, an `InteractionContext` type, a `live/ audio/ perception/ execution/ providers/` tree | MODULE-AUDIT; existing code does the job |
| Speech text in Live state, events or telemetry | owner rule |
| Executing a transcript after an audio gap; dropping frames silently | owner rule |
| Automatic replay after interruption, panic, restart or reconnect | owner rule |
| Always-on screen or camera streaming; any stream to a cloud model | per-use consent |
| A model loaded at rest; several resident models | idle budget, the 1 GB-free rule |
| A cloud realtime API as a default; any paid dependency | free and local first |
| Duty-cycling the wake microphone | misses the wake phrase |
| A provider-scoring engine | scope creep; hedging exists |
| Tanglish accuracy claims; `trust_remote_code` models | untested; untrusted code |

## 15. Not verified here

- The five-call count for "open Firefox" was read from the code, not counted in a run
  (D3 counts it).
- What `pw-record` does when its stdout pipe fills; whether goal text reaches a paired
  phone; whether a screen lock ends the wake conversation; whether missions can replay
  a desktop step; the bus-lag skip in practice.
- Every latency and resource number not marked measured.
- The research and competitor tables of v1 are unchanged and not repeated here: see
  this file's previous version (commit `65a08ecc`).
