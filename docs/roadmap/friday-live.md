# FRIDAY Live: roadmap v4 (LOCKED) (Core Stabilization → Instant → Live)

**Status: LOCKED by the owner on 2026-12-19 (v4, commit `adc3e99a` plus the acceptance
conditions in §27a). Implementation status: the table at the top of §14.** Locking the roadmap does not authorize
enabling any unfinished feature or bypassing gate G0: implementation starts only after
the v0.32.1 VM re-pass and the real-hardware test phase, in the approved dependency
order (§12), and the 22 / 15 / 17.5 / 40-day figures stay provisional estimates. No v5,
no further architecture research and no reopening of an approved decision without new
release-blocking evidence. v4 is the final
targeted consolidation of v3 (local commit `5889f7ee`): no new research, no new
architecture. After v4 the roadmap stops growing unless new evidence shows a
release-blocking problem. Nothing here starts before the test phase ends: the v0.32.1 VM
re-pass, then the real-hardware pass (`docs/HARDWARE-PASS-2026-12-15.md`, 116 open
boxes), with W-6 (Windows fast path never hit: FIXED and re-tested in the Windows VM for 0.32.1, where the
exact-label fast path hit, the click arrived and no model was asked) and L-7 (shell memory growth,
accounted for: see the status table in section 14) resolved or accounted for. Code read at dev `24ed1eb3` (`origin/dev` re-fetched 2026-12-19:
unchanged, so v3's line references still hold; every reference the ten corrections rest
on was re-read for v4). Nothing was built, run or benchmarked for v4. Unchecked claims
say UNVERIFIED. Line keys: `tr` = `services/mobile/src/transport.rs`, `ld` =
`bin/friday-linux-daemon.rs`, `gr` = `goal_runner.rs`, `dt` = `desktop_tool.rs`, `ex` =
`goal-execution/src/executive.rs`, `ctl` = `bin/friday-ctl.rs`.

## v3 → v4 changelog

| # | Change | Why (owner review 2026-12-19) |
|---|---|---|
| 1 | Cut order removed: K8 and hardware qualification are **release gates**; extra scope extends Safe-Core, never cuts safety | owner §2: v3 §8.2 contradicted v3 §20 |
| 2 | Admission starts at the **transport**: the 256-slot command broadcast becomes two bounded queues (control, ordinary) with an explicit busy reply (new K2) | correction 2 |
| 3 | Confirmation = an issued **approval record** with an unpredictable id, bound to request, action and arguments, target, authority and epoch (K8: 1 → 2.5 days) | correction 3 |
| 4 | Retry safety over **every tool** the Executive can retry: five failure classes, unclassified = no retry (K7: 1 → 1.5) | correction 4 |
| 5 | Cancellation **ownership states**; per-adapter audit of what dropping a future does; desktop ownership held while old work can still act (K5: 1.5 → 2.5; K6: 1 → 1.5) | correction 5 |
| 6 | `verified` split from tool success: new `independent` evidence; legacy flag kept, never shown as proof (K9: 1 → 1.5) | correction 6 |
| 7 | Private mode blocks new cloud egress **at the start** of the transition, at the provider and observation boundaries (new K10) | correction 7 |
| 8 | Terminal results **retrievable by request id** (bounded, scoped, no replay; restart semantics); per-session results moved from Instant into Safe-Core (new K11 incl. old I10) | correction 8 |
| 9 | **Baselines first** (B0 on day 1, before any path changes); the expanded timing contract M1 moves to Instant as I0 | correction 9 |
| 10 | Scenario accounting: mandatory vs declared-unsupported per platform, explicit totals; Windows scenario 3 a declared gap until I8 | correction 10 |
| 11 | Owner's execution lifecycle (react → rest) mapped onto existing code, one table (§3); one paragraph in AGENTS.md | owner prompt |
| 12 | L16 (Windows window-event verification) moves into Instant as I13; Windows instant answers get shared golden fixtures (I8: 2.5 → 3) | decisions |
| 13 | Owner's five answers of 2026-12-19 recorded as decided; v3 §21's questions removed | decisions |
| 14 | Estimates redone: Safe-Core **22**, Instant **15**, Live 17.5, later 40 = **94.5** (provisional 84.5) | §13 |
| 15 | New code findings V12-V18 (transport queue, terminal exit status, dropped futures, private transition, confirms after restart, result by text, client-side act-mode rule) | §4 |

### The ten v3 problems and how v4 corrects them

| # | v3 problem | v4 correction | Where |
|---|---|---|---|
| 1 | v3 §8.2 cut order moved K8 first while v3 §20 said nothing safety-critical moves | No cut order. K8, K1-K7, K9-K11 and H1 are gates; scope above 14 days **extends** Safe-Core (+8 days), M1 is deferred (not safety), H1/R1 may run after the development timebox but before release | §2, §13 |
| 2 | Inbox between gateway and runner left the earlier lossy hop: client task → 256-slot `broadcast` (`tr:52`, send `tr:404`) → one serial ingress loop (`ld:558`) | K2 replaces the transport broadcast with a control queue and an ordinary queue (`try_send`; full → explicit `busy`); controls have their own consumer that never waits on ordinary capacity, the runner inbox or the Executive lock; broadcast stays for outbound events | §5 |
| 3 | `asked_at` string + age is not an approval identity; unknown strings pass; after a restart every confirm is "unknown" and passes (`gr:129-146`) | Approval record: 128-bit random id, origin request, session, tool, exact action and arguments, target fingerprint, authority, epoch, issued time, single use consumed at dispatch; unknown, expired, consumed, changed or invalidated → asks again | §8 |
| 4 | K7 covered desktop and terminal only | All 16 tool registration sites at `gr:3542-3775` classified; the Executive retries only failures tagged pre-dispatch or read-only; untagged = uncertain = final | §7 |
| 5 | `select` on cancel stops FRIDAY waiting, not the work | Seven ownership states; per-adapter table: Linux desktop verbs run in `spawn_blocking` `Command::output()` (`action-runtime/.../desktop.rs:810`, `:94-104`) and cannot be stopped; the persistent shell keeps running a dropped command and leaks its output into the next one (`terminal.rs:112-180`); desktop ownership is released only when the old work has returned | §6 |
| 6 | `verified = all_passed && success` still makes "no verifiers + success" verified | `independent = checks non-empty && all passed && tool success`; `verified` and `ExecutionState` keep today's values for the 34 internal users; every user-facing claim reads `effect`/`independent` only | §9 |
| 7 | Private mode only cancelled the in-flight goal first | The transition marker is written **before** setup; the daemon's provider, web and observation boundaries read it live; new cloud egress is refused through setup, cancel and restart | §10.1 |
| 8 | Counting lost results is telemetry | `state.json` `recent`: terminal dispositions by request id (bounded), clients match by id not text, results to the sending session only, unknown-after-restart is its own disposition, nothing replayed | §10.2 |
| 9 | Baselines on day 11, after the paths changed | B0 on day 1 with existing instrumentation and fixtures on unchanged code; I0 extends the timing contract later and keeps the B0 comparison | §14, §19.3 |
| 10 | "All 16 pass on both platforms" vs a declared Windows gap | Mandatory 51 (MVP) / 64 (Instant) per platform with explicit instance counts; `unsupported` only for listed gaps, `skipped` never counts as pass; Windows MVP 15/16 responsiveness | §19 |

## One-page summary

**Objective (owner):** FRIDAY must feel immediately available even while its
intelligence takes time. React immediately. Think selectively. Execute responsibly.
Verify honestly. Stop promptly. Rest efficiently. Target feel: "research local AI models"
runs; "reduce the volume to 30%" answers at once while research continues; "cancel the
research" stops it and says so.

**What the code says (all at `24ed1eb3`).** Commands cross two lossy broadcasts (the
transport's 256 slots, then the bus's 2048); one lag ends ingress (`ld:558`) or the
`state.json` writer (`ld:494`); a queued ask has no id; a late cancel can hit the next
ask; nothing re-checks cancel before a desktop step; cancelling a wait does not stop
the work under it; a failed tool that acted is re-run up to twice; any confirm string
passes, and after a restart every one does; "verified" means "the tool returned"; a
terminal command "succeeds" whatever its exit status; private mode leaves cloud egress
open while it sets up; `friday-ctl --wait` finds its answer by goal text in one
`last_goal` slot. Panic, hard stops, the stale-plan guard and the ingress token hold.

**Safe-Core (22 focused days, a release):** baselines; lag-safe loops; admission from
the transport (control and ordinary queues, request id before acceptance,
running/queued/busy, 1 running + 4 waiting by default, configurable); a direct control
lane; cancellation with ownership states; generation and final-dispatch check; retry
classification over every tool; approval records; honest verification; private-mode
egress block; terminal results by id, per session; the 8 owner scenarios + 8 load
conditions with mandatory/unsupported accounting; hardware run; release. It exceeds the
14-day timebox by 8 days (6 development + hardware and release days, which the owner
allows after the timebox but before release); the extension is chosen, nothing is cut.
Realistic calendar 24-27 days.

**Instant (15 days, a release):** timing contract, exact open (Linux I1; Windows I2, W-6 is fixed),
record at press (both), audio-gap safety on every affected voice path, launch "X is
open" from window events on Linux and Windows, Windows instant answers in the tray with
shared golden fixtures, library token fixes as their own small PR, timings writer.
**Live** (conditional, 17.5) starts only after an owner-approved standby budget.
Program **94.5 focused days** (provisional 84.5).

**New owner questions: none** (§27).

---

## 1. Decisions in force

| Source | Decision | Where |
|---|---|---|
| 2026-12-18 (v1) | Mic opens at key press; "Hey Friday" starts Live (opt-in); model-free "open X" only for exactly one exact match under `find-launch`; step batches only after measurements; Qwen3-VL 2B only on test machines; English only, Tanglish best effort, untested, no accuracy claims | I1-I4, L2, L9, L11 |
| v2 decisions 1-6 | Safe-Core first, Live conditional, never weaken gates; standby budget from hardware evidence; classes A-E, no concurrent Executives, no scheduler; outcome ladder, non-blocking verification; reuse events/transport, smallest compatible extension; Instant by Design | throughout |
| 2026-12-19 answers | (1) Safe-Core then Instant, separate releases; (2) a yes counts only for a card FRIDAY showed, at most 30 min old, used once; (3) Windows instant answers in the tray; (4) optional fields on existing replies and `state.json`, no new event names; (5) build the Windows window-event source in Instant | §8, I8, §11, I13 |
| 2026-12-19 review | v3 approved in direction; K8 and hardware qualification are release gates; queue 1 running + 4 waiting, configurable; F05-F07 a separate small PR; golden fixtures for tray answers; L16 into Instant; hands-free Live conditional on measured standby | this file |
| Architecture (approved, not reopened) | Preserve the Executive; no concurrent Executives; bounded admission; separate critical control lane; per-request cancellation + generation; never retry uncertain external actions; no new scheduler; existing event vocabulary; hardware standby budget; integration ledger; Instant by Design; no unnecessary modules (a small justified split of an oversized file is allowed) | §3-§11 |
| Standing | Test phase first; free and local-first; never delete modules (MODULE-AUDIT); no dormant library wired in because its tests pass | §16, §22 |

## 2. Milestones and release gates

| Milestone (conceptual, not new apps) | Contents | Days |
|---|---|---|
| 1. **Core Stabilization** (Safe-Core release) | B0, K1-K11, T1, T2, H1, R1 | 22 |
| 2. **Instant** (release) | I0-I9, I11-I13 | 15 |
| 3. **Live** (conditional) | L1-L5, L15 | 17.5 |
| 4. **Cognitive Runtime** (later, incremental) | L6-L14, L17 | 40 |

Permanent priorities: integration before expansion; correctness before concurrency;
responsiveness before more intelligence layers; evidence before success claims; human
control before autonomy.

**Gate rule (owner §2):** a gate is never cut to meet a date. If mandatory scope
outgrows the timebox: extend the milestone, defer a non-safety feature, or keep the
affected function off until it qualifies. The development timebox may end before H1;
a release is never declared qualified before its hardware gate passes.

| Gate | Blocks | Pass condition |
|---|---|---|
| G0 Test phase | any Live work starting | v0.32.1 VM re-pass; hardware pass done; W-6 (fixed in 0.32.1) and L-7 resolved or accounted (L-7: accounted for in the VM, the GPU number is owed to the hardware pass) |
| G1 Command path (K1, K2, K3, K11) | **any** release | 0 admitted asks lost under flood; every admitted ask has a terminal disposition retrievable by id; ingress and writer survive lag |
| G2 Retry (K7) | any release; step batches (L9); Live | 0 automatic re-dispatch after dispatched/partial/uncertain failures |
| G3 Control + cancel (K4, K5, K6) | Safe-Core release; corrections (L4); exact open; Live | owner scenarios 1, 5, 6, 7, 8 pass; ownership states reported; no stale dispatch |
| G4 **Approval (K8)** | Safe-Core release; any spoken, phone or new-client yes | unknown/expired/consumed/changed/invalidated/after-restart approvals refused |
| G5 Outcome honesty (K9) | Safe-Core release; "X is open" (I7, I13) | no claim of verified/open without independent evidence |
| G6 Privacy (K10, K11 scoping) | Safe-Core release | 0 cloud requests after `private on` starts; results only to the sending session |
| G7 Scenario accounting (T2) | each release | mandatory instances all pass, 3 runs green; unsupported only as declared |
| G8 **Hardware (H1, I12)** | each release's qualification | targets table filled on both laptops; misses documented, safety misses block |
| G9 Audio (I6) | any voice path the defect affects, before it is enabled; hands-free Live | forced-gap test on that path: 0 actions |
| G10 Standby budget (H1 + owner) | hands-free Live activation | owner approves a budget from measurements |
| G11 F05-F07 (I9) | wiring AgentKernel or agent-runtime into the daemon | the I9 token tests pass (a late child, a cancel between check and wait, `merge` deadline and cancel; §14 status) |
| G12 W-6 | Windows exact open (I2) | W-6 fixed (0.32.1 VM re-pass); `tests/e2e/open.ps1` green in the Windows job: 0 model calls for the exact names |

---

## 3. The execution lifecycle (owner's contract, on existing code)

A logical contract every capability (desktop, browser, coding, research, routines,
agent delegation) fits; **not** eight modules. Critical controls (class A) stay outside
the reasoning and execution queues at every stage.

| Stage | Where it already lives | Gap at `24ed1eb3` | Smallest change (item) |
|---|---|---|---|
| **react** (acknowledge at once) | Linux `friday hold`/pill; tray ask box; `CommandResult {accepted}` (`commands.rs:122-126`) | ack depends on two lossy hops; no id or position | disposition reply with `request_id` (K2, K3); stage stamps (I0) |
| **admit** (identity, disposition) | client task `tr:389-420` → `broadcast(256)` `tr:52` → ingress `ld:558-640` → gateway → bus → goal loop `gr:4067-4096` | silent loss at two hops; id made after dequeue (`gr:4115`); unbounded | two bounded transport queues (K2); runner inbox 1+4 (K3); id before acceptance |
| **decide** (think selectively) | Linux CLI local answers before the daemon (`friday_local_command`, `friday:5709`); `LocalCommandFirst` (`gr:3339`); Executive cycle | investigation not cancellable (`ex:410-419`); Windows: the tray answers some itself (I8) | watch in every wait (K5); tray answers (I8); exact open (I1, I2) |
| **authorize** | `ConfirmationGate` (`gr:66-190`), hard stops, autonomy, first-send; host cards (`friday_confirm`, tray) | confirm = a matching string (`gr:376`, `:443`) | approval record (K8) |
| **execute** (owned resources) | GoalEngine → tools (`gr:3542-3775`) → adapters | no final dispatch check (`dt:1549`); retry after dispatch (`ex:982-1062`); dropped futures keep working | final dispatch check (K6); classification (K7); ownership states (K5) |
| **verify** (honest ladder) | `verification.rs:157-176`; `desktop_done_status` (`dt:898-906`); `action-check` (`gr:808-826`) | success counts as verified; terminal success ignores exit status | `independent`, `effect` (K9); window events subscribed before dispatch (I7, I13) |
| **stop** (cancel, terminal state) | control loop `gr:3990-4064`; panic out of process; `friday private` | shared flags; queued cancel ignored; private egress open during setup | control lane (K4); ownership states (K5); private marker (K10); dispositions by id (K11) |
| **rest** | `idle.sh`/`idle.ps1`; `zero-poll.sh` | 100 ms polls during goals (`dt:580-584`, `gr:4712-4716`) | polls removed (K5); observers end with the request (I7) |

---

## 4. Finding register (F01-F24, V1-V18)

Labels: **CA** confirmed and applicable · **CNR** confirmed, not reachable in production
· **AF** already fixed · **PA** partially applicable · **RR** requires reproduction ·
**DP** disproved · **DF** deferred. P0 blocks the affected release. **Δ** = disposition or
fix changed in v4. Fix-in: B/K/T/H/R = Safe-Core; I = Instant; L = later.

| ID | Finding | Label | Sev | Where | Fix | In |
|---|---|---|---|---|---|---|
| F01 | Ordinary goals serial (Executive lock across `cycle()`) | CA (design kept) | P1 | `gr:4067-4097`, `:4429-4434` | keep serial; admission + control lane | K3, K4 |
| F02 Δ | `task.approve` awaits the Executive lock on the cancel loop. It approves a held **memory episode** (`ex:954-956`), not a confirmation card | CNR (no shipped sender) | P2 | `gr:4044-4045` | handled off the control path, bounded wait | K4 |
| F03 Δ | Commands ride lossy broadcasts; a queued `plan.goal` is skipped after "accepted". Two hops, not one: transport 256 (V12) and bus 2048 | CA | P1 | `core/src/event/bus.rs:29`, `lib.rs:242-256`, `commands.rs:122-126` | transport queues + runner inbox | K2, K3 |
| F04 | Ingress `while let Ok` ends on the first `Lagged` | CA (desktop) | **P0** | `ld:558` | lag-safe loop now; the queue replaces the broadcast in K2 | K1, K2 |
| F05-F07 | Library tokens: late child live; missed wakeup; `merge` drops deadline/cancel | CNR (reproduced) | P2 | `action-runtime/src/kernel/context.rs:65-73`, `:94-99`, `:155-179`; `agent-runtime/src/cancellation.rs:57-62` | fixed in place by I9 (own PR; tests in §14 status); library-only, the daemon never calls these tokens | I9 |
| F08 | Identity and cancel fragmented | CA | P1 | `gr:4115`, `:4182-4186` | id before acceptance; per-request watch + generation | K3-K5 |
| F09 Δ | No cancel/pause/generation check before `run_verb` | CA | P1 | `dt:1549`; only `dt:1494` | final dispatch check also covers permissions, target freshness, ownership, private epoch | K6 |
| F10 | Kernel retry loop duplicates effects | PA (off-path; real loop V1) | P1 | `action-runtime/src/runtime.rs:443-511` | see V1; kernel loop TD-14 | K7 |
| F11 Δ | Tool success counted as verified; no daemon verifiers | CA | P1 | `verification.rs:166-170`, `ex:1261` | `independent` evidence; legacy flag never shown as proof | K9 |
| F12 Δ | No audience isolation: every result to every trusted loopback client | PA | P2 → gate G6 | `tr:370-376` | results to the sending session (moved from I10) | K11 |
| F13 Δ | Confirm bound by string; unknown passes, no expiry | CA | P1 → gate G4 | `gr:129-146`, `:376`, `:443`, `:615`; `commands.rs:61-89` | approval record | K8 |
| F14 | Recall/project resolution under the Executive lock | RR | P2 | `gr:4235-4270` | measure (I0), move only if it shows | I0 |
| F15 | "Open X" never model-free | CA | P1 | `dt:512-521` | one exact row → local launch | I1, I2 |
| F16 | 100 ms polls; investigation not cancellable | CA | P1 | `dt:580-584`, `gr:4712-4716`, `ex:410-419` | one watch per request | K5 |
| F17 Δ | Instant answers Linux CLI only | CA (parity) | P1 | `friday_local_command` (`friday:5709`), the `friday ask` call | tray answers + **shared golden fixtures** | I8 |
| F18 | First words lost (400 ms before recording) | CA | P1 | `friday:6004`; `Listening.cs:11` | record at press (built on Linux, I3, and Windows, I4: the recorder starts at the press) | I3, I4 |
| F19 | ASR process per piece | DF (needs hardware evidence) | P2 | `hear.rs:1-9` | resident hearing in a session | L6 |
| F20 | Timings: sync append, unlocked rotation | CA (risk) | P2 | `timings.rs:99-114` | one writer behind a lock | I11 |
| F21 | Linkage is not integration | CA (info) | — | MODULE-AUDIT | ledger §22 | — |
| F22 | CI gaps: chaos, Windows core-eval, audits informational | CA | P1 | `ci.yml:72-78`, `:401-405`, `:517-536` | new regressions are gating `cargo test` | T2 |
| F23 | Plan arithmetic | AF | — | — | v4 recount §13, §19 | — |
| F24 | Wake standby and hardware gates | RR (hardware) | P1 gate | hardware checklist | §21 | H1 |
| V1 Δ | Executive re-runs a failed tool after it may have acted | CA | **P0** | `ex:982-1062`, `planning.rs:31` (=2) | five-class classification over all tools; untagged = final | K7 |
| V2 Δ | `state.json` writer `break`s on lag | CA | **P0** | `ld:482-494` | keep running; on lag rebuild request fields from the runner's request table, never re-render the stale object | K1, K3 |
| V3 | Late cancel for A cancels B | CA (reading) | P1 | `gr:3997-4004` vs `:4182-4186` | cancel by id + generation | K4 |
| V4 | Cancel for a queued ask ignored | CA | P1 | `gr:3998-4011` | queued cancel | K3 |
| V5 | `friday-ctl cancel` aims at `state.json` `current` | CA (reading) | P1 | `ctl:4435-4440` | `cancel --id` with the admission id | K1, K3 |
| V6 | Kernel egress/permission layer not on the daemon path | CA (fact) | info | `gr:41`, `:3497`, `:797-803` | none (TD-15) | DF |
| V7 Δ | A slow client silently loses its own result (outbound 256) | CA | P2 | `tr:51`, `:370-379` | retrievable by id (K11); counted | K11 |
| V8 Δ | Hung adapter call cannot be cancelled | RR | P1 | `dt:1549`, `dt:949-1013` | ack at once; state `terminating`/`unknown`; ownership held | K5 |
| V9 | Synchronous `state.json` write per `planner.goal` at ingress | CA (cost unmeasured) | P2 | `ld:609-631` | ordinary lane only; measure (B0, I0) | TD-1 |
| V10 | No daemon window-event source; none on Windows | CA (fact) | info | `routine.rs:188-205` | Linux I7 (built, #1085: `launch_seen.rs`); Windows I13 (built, #1098: the host's window watch) | I7, I13 |
| V11 Δ | No terminal disposition for a lost or restart-lost ask | CA | P1 | as F03 | dispositions by id; `unknown` after restart | K3, K11 |
| **V12** | Transport command channel is a 256-slot **broadcast** with one consumer: `send` succeeds while the receiver lags, the command is overwritten, the client never hears back | CA (reading) | **P0** | `tr:52`, `tr:404-419`, `ld:182` | bounded queues, explicit busy | K2 |
| **V13** | Terminal "success" = the shell printed the sentinel; the command's exit status is never read | CA (reading) | P1 | `action-runtime/src/adapters/terminal.rs:116-160` | report exit status; success ≠ verified | K9 |
| **V14** | Dropping an adapter future does not stop its work (table §6.2); a dropped terminal command keeps running and its output lands in the next command's result | CA (reading) | P1 | `desktop.rs:810`, `:94-104`; `terminal.rs:112-180` | ownership states; kill the shell on cancel | K5 |
| **V15** | `friday private on` installs and pulls a model (minutes) before writing `FRIDAY_PRIVATE`; the daemon reads it only from its environment at start; cloud asks run meanwhile. Windows writes first, then restarts | CA (reading) | P1 | `friday:10680-10744`; `gr:383-387`, `:3524`; `TrayContext.cs:1757-1767` | marker first, read live at the boundaries | K10 |
| **V16** | `asked_at` lives in memory: after a restart every confirm is unknown and **passes** | CA (reading) | P1 | `gr:139-150` | approval record; unknown = refuse | K8 |
| **V17** | `friday-ctl --wait` polls `state.json` and matches its result by goal **text** + time in the single `last_goal` slot: a queued ask's answer can be overwritten, an equal text confused | CA (reading) | P1 | `ctl:4500-4580`, `:4871-4888` | `recent` by id | K11 |
| **V18** | Tray "Act, then tell me" auto-confirms; the irreversible-action exclusion is checked only in the tray | CA (reading) | P2 | `TrayContext.cs:1276-1283`; `AppSettings.cs:207-208` | authority on the record; daemon refuses act-mode authority for a hard stop | K8 |

**Count:** 24 audit findings (CA 14, PA 2, CNR 4, RR 2, AF 1, DF 1; 0 disproved) + 18
added (V1-V18). P0: F04, V1, V2, V12.

---

## 5. Admission from the transport boundary (K1-K4)

### 5.1 The path today

Client task (`tr:389-420`) → `commands.send` into a **broadcast(256)** (`tr:52`) →
one ingress task (`ld:182`, loop `ld:558-640`), serial: token check, screen-ask start,
screen cancel, synchronous `state.json` write for `planner.goal` (`ld:609-631`),
`gateway.dispatch` → bus **broadcast(2048)** → goal loop (`gr:4067-4096`, `run_goal`
awaited inline) and control loop (`gr:3990-4064`). A cancel waits behind every
ordinary command ahead of it in the same ingress loop.

### 5.2 v4 design (no second bus, no scheduler, no parallel Executive)

1. **Transport (K2).** `WsServer` keeps `outbound` broadcast for events and results;
   commands go into two bounded `tokio::mpsc` queues chosen by method at the client
   task: **control** (`task.cancel`, `task.pause`; 64) and **ordinary** (everything else;
   256). `try_send`; full → that client gets `CommandResult {ok: false, result:
   {admission: "busy"}}` at once; closed → today's "command channel closed". Nothing is
   dropped silently. The dev-only `friday-mobile-daemon` and tests move to the new API.
2. **Control consumer (K4).** Its own task: token check, screen-ask cancel (`ld:590-599`),
   then `ControlHandle` (a struct in `goal_runner.rs`) cancels/pauses by request id +
   generation, running or queued. Never awaits the ordinary queue, the runner inbox, the
   Executive lock or a `state.json` write; replies with the cancellation state (§6). The
   bus `task.*` event is still published for observers. `task.approve` (memory episode)
   is handled in a spawned task with a bounded wait, never on this path.
3. **Ordinary consumer (K2/K3).** For `planner.goal`: allocate `goal-<uuid>` **before**
   acceptance, `try_send` into the runner inbox, reply `running` / `queued` (+ position)
   / `busy`. The `state.json` command record stays (TD-1) but runs after the reply.
4. **Runner inbox (K3).** Bounded: 1 running + 4 waiting (default, configurable). The
   runner owns a **request table** (id → phase, generation, session, admitted/finished
   times, disposition, effect). Queued requests are visible in `state.json` `queue`
   (ids and ages, no text) and cancellable; every admitted request ends in
   `goal.completed/failed/cancelled` (a queued one may be cancelled without
   `goal.started`). `plan.goal` is still published for observers.
5. **Lag (K1).** Ingress and the `state.json` writer use `next_event`-style handling
   and keep running. On `Lagged` the writer rebuilds request fields (`current`, `queue`,
   `recent`, `last_goal`) from the request table (`snapshot()`), not from its own
   possibly stale object, and counts the lag. Until K3 lands, K1 marks `current`
   unknown on lag rather than re-rendering it.
6. **Panic** stays out of process (Linux `systemctl stop`; Windows tray).

### 5.3 Classes A-E

| Class | After Safe-Core | Item |
|---|---|---|
| **A** Critical controls (panic, cancel, stop speech, session end, privacy, takeover) | own transport queue and consumer; panic and stop speech out of process; private marker first (K10); pause-on-touch (`dt:1330`) | K2, K4, K10 |
| **B** Independent deterministic ops | Linux: `friday ask` answers before the daemon (scenario 3 passes); Windows: the tray's local answers (I8, #1087) | I8 |
| **C** Explicit corrections | foundations only: id, generation, cancel by id (queued or running); "already started" said truthfully; phrase handling with Live | K3-K6, L4 |
| **D** Conflicting operations | one Executive owns desktop input; ownership held until old work returns (§6); with `agent-control` on, FRIDAY's dispatch check refuses a desktop step while an agent run holds the desktop (signal UNVERIFIED; else a declared restriction) | K5, K6; L17 |
| **E** Deliberative goals | bounded inbox, queued state, queued cancel, explicit busy | K3 |

Distinctions kept: "stop talking" = speech only; "cancel that" = the referenced request;
"stop listening" = ends listening; panic = global stop; an ambiguous cancel never starts
another action.

## 6. Cancellation and execution ownership (K5, K6)

### 6.1 States (owner-defined)

| State | Meaning | Reported as |
|---|---|---|
| `requested` | a cancel arrived on the control queue | control reply `accepted` |
| `acknowledged` | the request's watch is set; the generation is bumped | `goal.cancelled` (bounded < 1 s CI) |
| `prevented` | nothing was pending dispatch, or the final check stopped it | `last_goal.cancel: "prevented"` |
| `terminating` | dispatched work is still running and cannot be stopped from here | `"terminating"`; resources still held |
| `dispatched` | the action already reached the OS/app before the cancel | `"dispatched"`, "Firefox was already started" |
| `unknown` | cannot tell whether it took effect | `"unknown"`, never retried |
| `released` | the old work returned; desktop/terminal ownership freed | `last_goal.released_ms` |

A cancel never affects another request (generation per request). Cancel is not undo:
the reply never implies a completed effect was reversed.

### 6.2 What cancelling each awaited operation really does (code reading)

| Awaited operation | Where | Dropping the future… | v4 handling |
|---|---|---|---|
| Model / investigation request | fabric (`ld:227`) → `gr:3485` | closes the local request; the prompt was already sent | `acknowledged`; egress already happened (logged) |
| Linux desktop verb (`hyprctl` etc.) | `desktop.rs:810` `spawn_blocking` → `Command::output()` `:94-104` | does **not** stop the thread or child | `terminating` until the thread returns; ownership held |
| AT-SPI action (Linux) | `ui.rs:2139+` (zbus) | the D-Bus call already sent completes in the app | `dispatched`/`unknown` |
| Windows desktop verb | `desktop_windows.rs:67` (host named pipe) | the host finishes the request | `dispatched`/`unknown` |
| Terminal command | `terminal.rs:112-180` (persistent shell) | command keeps running; output leaks into the next command | call the existing `kill()` (`terminal.rs:26-40`, `:84-90`), respawn; `terminating` → `released` |
| App launch | `find_launch.rs:1041` `launch_app` | the process is already started | `dispatched` |
| Speech | separate process | — | `say --stop` kills it (unchanged) |
| Screen ask | own task (`ld:579-599`) | cancel by id exists | unchanged |
| Coding agent run | external process (`agent_runs`) | FRIDAY's goal cancel does not stop the agent (UNVERIFIED in depth) | said plainly; agent stop stays its own control |

**Ownership.** The next request may start, but its first desktop dispatch waits for
`released` of the previous request's desktop work; if that does not come within a
bound, the step is refused with a plain sentence ("the last action hasn't finished; I
didn't act") and the record stays `unknown`. No new lock type: the existing desktop
loop state plus the request table.

**Final dispatch check (K6)** right before `run_verb` (`dt:1549`), terminal `execute`
and every adapter call of a consequential tool: not cancelled, not paused, generation
unchanged, approval still valid (K8), private epoch unchanged (K10), target
fingerprint still matching (the stale-plan guard's), ownership held. The check and the
`dispatched` mark are one critical section with the control handle, so a cancel lands
either before (prevented) or after (dispatched), never in between.

## 7. Retry safety across consequential tools (K7)

The only in-cycle retry is `execute_action_with_recovery` (`ex:982-1062`, 2 retries,
`planning.rs:31`); it stops on a control stop (`ex:1016-1022`) and on `metadata.final`
(`ex:1278-1282`). Today only desktop `halt` (`dt:572-577`), music (`music.rs:334`) and the
delete refusal (`gr:758`) set `final`. v4: every `ToolResult` failure carries
`metadata.dispatch` ∈ `pre_dispatch | read_only | dispatched | partial | uncertain`; the
Executive retries **only** `pre_dispatch` and `read_only`; anything untagged is treated as
`uncertain` (no retry, existing `final` semantics). A timeout or adapter error never
proves nothing happened. `partial` keeps the list of steps that ran (the desktop loop's
`launched` list and `actions.jsonl` lines) and the reply says what was done.

| Tool registered (`gr:3542-3775`) | Failure classes | Retry |
|---|---|---|
| Memory recall; docs search; web search; web fetch (`ResolvingWebTool`); evidence adapters except webagent; diagnose (UNVERIFIED: read-only) | `read_only` | yes (bounded) |
| Memory remember; standing task create | `dispatched` once written | no |
| Filesystem capability | read verbs `read_only`; any write verb `dispatched` (verb list UNVERIFIED) | reads only |
| Webagent ("ask a web assistant") | `dispatched` once sent | no |
| Terminal | refusals before `adapter.execute` (blocklist, install, purchase, gate) `pre_dispatch`; after the write to the shell `dispatched`; timeout `uncertain`; failed post-check `dispatched` | pre-dispatch only |
| Desktop control | model error before any step `pre_dispatch`; after a step `partial`/`dispatched` | pre-dispatch only |
| Music, Windows open, browser actions, system (D-Bus), agents | `dispatched` after the call; browser read verbs `read_only` (verbs UNVERIFIED) | pre-dispatch / reads |

**Replay paths reviewed:** a queued request is memory-only and never replayed after a
restart (K3); a parked mission step (`wait_park.rs`) never ran before it parks; a
standing task's due occurrence is marked run when `tick` returns it
(`standing.rs:967-975`) and `run_loop` saves that before it starts the run (verified in
K7; a crash test proves a restart does not run it again). K7 also found and fixed one
replay: a reminder (`Once`) that was said was removed in memory but left in the file by
the loop's save merge, so every later look said it again until the six-hour window ended;
reconnect never re-sends (§10.2).

**Built (K7):** the classes above are declared per tool (`Tool::dispatch_class`, tagged by
the goal engine; the terminal adapter and the desktop, system, agent and standing tools
refine them per failure), the Executive retries only `pre_dispatch` and `read_only`, and
the verb lists marked UNVERIFIED above were read from the adapters: diagnose runs only its
read-only command list (`read_only`); the filesystem tool's verbs `list_directory`,
`read_file`, `tree` and `search` read and `write_file` or any other verb is `dispatched`;
the browser tool has one verb (open a page), so it is `dispatched` and has no read verb.
The kernel retry loop (`action-runtime/src/runtime.rs`, F10) is not reached from the
daemon (TD-14 stands).

## 8. Confirmation authorization (K8)

Owner decision kept: a yes counts only for a card FRIDAY showed, used once, at most 30
minutes old. v4 makes it an issued record.

| Field | Content |
|---|---|
| `approval_id` | 128-bit random (uuid v4; already a dependency); carried in `needs_confirmation` as an optional field |
| origin | request id and session that raised the card |
| action | tool + exact action text (the arguments) |
| target | fingerprint: window/app identity for desktop (stale-plan fingerprint), cwd + command for terminal, path for files, host for first-send |
| authority | why it asked (hard-stop kind, autonomy level, quoted text, first-send) and who may answer: a person's yes, or the owner's "act" level for non-hard-stop actions |
| epoch | bumped by panic, a private-mode change, an autonomy change; a restart empties the table |
| time | issued on a monotonic clock; max age 30 min |
| state | issued → consumed (atomically with the final dispatch check, K6) or invalidated |

A confirming ask presents `confirm_id` (optional param on `planner.goal`) plus the action
text. Accepted only if the id is known, unconsumed, ≤ 30 min, same epoch, the action
now proposed equals the recorded one, the target fingerprint still matches at
dispatch, and the authority permits it (act-mode authority never for a hard stop, V18).
Anything else, including any confirm after a restart (V16) and a bare confirm string
with no id, asks again with the reason. Table capped at 256 (today's `ASKED_AT_CAP`).
The binding is not switchable (a fix); `stale-approvals` keeps only its wording.

Hosts pass the id through: the Linux CLI card (`friday_confirm`, whose own hash token
stays), the pet's approve, the voice yes, the tray's Run and its "act" auto-confirm,
and the first-send card. Cross-device approvals that go through the host's card (the
phone answering the CLI's waiting card) are preserved unchanged.

**Trust boundary (documented, not overclaimed):** any same-user process that holds the
0600 ingress token and can read `state.json` can read an issued id and present it. The
id proves "a card FRIDAY issued, unused, unexpired and unchanged", not that a person
pressed yes. If an operation cannot be bound this way, it stays off until it can.

**Status (K8, branch `fix/k8-approval-record`):** built as specified in `approvals.rs`
(the table) with the accept/consume rule in `dispatch.rs`; the wire contract is in
`specs/mobile-console.md` ("`planner.goal` confirmations: an issued approval"). Where it
is stricter than the table above: text from outside (quoted) and a first send also need
a person's yes (the "act" answer is refused for them), and a host that presents no id
is asked again for every confirm (no legacy pass). The yes is claimed when accepted and
used up inside the final dispatch check, after every other refusal (cancel, pause,
private, busy), so a refused dispatch keeps a good yes; a request that ends without
sending hands the claim back; a call that passed the check and failed before the send
still used it. The desktop target is the app in front (not its title, which changes by
itself); the terminal target is the shell's folder. Panic, private mode and autonomy
changes move the epoch when the daemon next sees them (card issued, yes arrived); K10
moves it at the transition itself. The host's own consumers: the Linux CLI card (its
phone, pet and voice answers resolve inside it), the Telegram/chat bridge and the tray.

## 9. Honest outcome semantics (K9, I7, I13)

| Rung | Evidence | Wording |
|---|---|---|
| Requested | admission reply | "Opening Firefox." |
| Dispatched | the OS/app accepted the call | "Launch requested" / "Started the launch of Firefox" |
| Started | process or window began (event) | "Started Firefox" |
| Verified | the intended app/window observed by an independent check | "Firefox is open" |
| Partial | some steps ran, then a failure | what ran, what did not |
| Failed | definite failure | plain failure, never success |
| Unknown | cannot establish | "I can't tell whether it opened" |

`VerifiedResult` gains `independent = !checks.is_empty() && all_passed && tool_success`;
`verified` and `ExecutionState::from_verified` keep today's values for their 34
internal users (`verification.rs:166-170`, `:279-285`), so no goal changes state.
Every user-facing claim (`effect` on `goal.completed`, `last_goal`, ask-json, evidence
labels, `desktop_done_status`) reads `effect`/`independent`, never `verified`. The
terminal adapter reports the exit status (V13); a zero exit is `dispatched`, not
verified, unless a post-check (`action-check`) proves the effect.

**Built (K9):** the goal's end carries an optional `effect`: `dispatched` (the call was made
and succeeded, nothing independent showed the effect), `verified` (a check passed),
`partial`, `failed` or `unknown`; a tool that only reads has none (so a desktop run that
sent no acting step has none), a desktop run that finished with a failed step on the way is
`partial`, and `started` is not produced on Linux (I7 has no event that shows a process start or a splash); `verified` for a launch is I7 (Linux, built) and I13 (Windows). `VerifiedResult::independent()` is the formula above, computed on demand (no
stored field, so it cannot drift from `checks`); a tool's own look afterwards
(`ToolResult::with_post_check`: the file read back and compared after a write, the git or folder state
after a command, the package database after an install) is recorded as a check, so it is
what makes a result independent, and the plain success of a tool is not. `verified`,
`ExecutionState` and the confidence are computed exactly as before. The user-facing
readers now use it: `effect` on `goal.completed` and `goal.failed`, `last_goal.effect`,
the ask JSON, the evidence label (`checked:` only with an independent check), the
evidence channels (`channels[].independent`, and `evidence_verified` counts independent
ones), `desktop_done_status` (no desktop step is checked afterwards yet, so it reads
"reported done by the agent, nothing checked it") and the answer prompt, which tells the
model that a dispatched action was requested and not checked. The wording that claimed an
open without seeing it is fixed (the browser tool: "Asked Brave to open ..."; the exact
label click: "Clicked ..."; a package install nothing confirmed). The terminal adapter reads
the exit status on unix (the sentinel line carries `$?`); a non-zero status is not a
success (class `dispatched`, never retried) and says the code. **Windows:** cmd does not reset
`%errorlevel%` for its own commands, a variable named `ERRORLEVEL` shadows it, and cmd
expands `%var%` when it parses a line, so a naive read can blame a command for an earlier one
or read 0 for a command that failed. Each command is therefore preceded by
`@echo off`, `set ERRORLEVEL=` and `(call )`; the command's lines run as written except the
last, which is put in parentheses on its own line and followed on the same line by
` & echo(& set ERRORLEVEL=& set CMDCMDLINE=& call echo <sentinel> %^errorlevel%
%^cmdcmdline%`: the parentheses make a `for` or `if` end before the status read, so it runs
once and nothing is added after the user's text; `call` expands the level when it runs; a line
cmd cannot parse (a dangling `||`, an unmatched `)`) runs none of it, so it prints no
sentinel and the call ends `uncertain` instead of reading an old status; a last line that
is only `)` (the end of a block the command opened) is not wrapped (any other line starting
with `)` is wrapped, so it is a syntax error and ends `uncertain`). `echo(` ends a line
that has no end (cmd's `More? ` prompt), so the sentinel line starts a line (`echo.` would look
for a program named `echo` first). The second-sentinel check is a backstop only (it sees lines
already waiting); the single status read is the real guard. The shell is
started as `cmd.exe /q /d /v:off /k rem <session word>`, and a sentinel line is believed only
if it carries a number and that word (a nested `cmd` that took the line from the shared stdin
prints another command line). A bare or non-numeric sentinel line is output, never a
success, on both platforms (`read_status` is tested with shell output that has no status
line). Each call's script prints a marker line first, to stdout and to stderr, and the reader drops
each stream's lines before its own marker (a prompt or half line an earlier call left) and keeps
the command's own lines of either stream; a shell that does not print the markers within 5 s
(it is stuck in an earlier block) ends the call as `uncertain` at once; a call that ends with
no status kills the shell and the next call gets a new one. A program named `echo` in the shell's folder is run by
`call echo` instead of the internal command and prints no status line: the call ends
`uncertain`, never a success. Lines left over from an earlier call are dropped before the next, and a second sentinel
line for one call is `dispatched` with no status. The rule, run as `windows_tests` on the Windows CI job: every call ends with
the true status, or without one (`uncertain` after a timeout, or a closed session), never as
a success it did not observe. Cases: failing and zero statuses, a success after a failure,
`set ERRORLEVEL=...` in the command and inherited by the daemon, look-alike sentinel text, a
trailing `||`, `|`, `&`, `&&` and caret, `&`, `&&` and `||` lists, a `rem` line, an
unbalanced quote, `exit` and `exit /b`, a nested `cmd`, `for` loops and `if`/`else` (status
read once, nothing left for the next call), unmatched parentheses, a block the command opens
itself, the user's text run as written (`set`, a pipe, several lines), and no status line in
the output.
A command list whose last command is an internal command such as `echo` can report the
status of an earlier command (`cmd /c exit 4 || echo yes` reads 4, since `echo` does not
reset the level): the tool errs toward failure, never toward success.

Verification (I7 Linux, I13 Windows): the observer **subscribes before dispatch**
(Hyprland event socket via the `routine.rs` parser; WinEvent window events in the host,
UNVERIFIED feasibility), carries the request id, generation and target class, and
updates only that request's `recent` entry; a late event for an old generation is
dropped and never touches `last_goal` of another request. Bounded to a few seconds
(configurable), off the control path, ended by cancel or panic; nothing listens at
rest. No observed window is `unknown`, never a reason to launch again.

**Built (I7, Linux, Hyprland, PR #1085):** an exact open (I1) answers at once, "Requested the launch of
X.", `dispatched`, as before. The window watch is made inside the dispatch, after any wait for an earlier
hung action and right before the call that starts the app is sent: it connects to Hyprland's event socket
(`socket2`; the instance the environment names, else the instance folders newest first, so a stale one does
not hide a live one; the folder is read off the async threads and the whole subscription, folder read and connects together, has one budget of 200 ms, then the launch goes
without a watch; it is made before the launch's last cancel checks, so a cancel that lands during it still
stops the launch) and drops what the socket already held (the baseline, capped at 64 KiB; more is a flood and
the launch goes without a watch). The clock of the bound starts there, so the I0 `verification` stage of a
watched launch is the time from that moment to the window seen (no line when none was seen). The watch is
registered under the request's id and generation and started by the runner once the request has ended as
`completed` (so the update cannot come first). It sleeps in the socket's `read` with one timer for the bound
(**8 s, my choice: section 9 says "a few seconds, configurable" and section 20 gives no number;
`FRIDAY_LAUNCH_SEEN_SECS`, 0.1 to 10, for a diagnosis**). A new `openwindow` whose class equals, ignoring case, the
entry's `StartupWMClass` (else its desktop id; the entry as it was read again for the launch) is `verified`
and the person is told "X opened." (past tense: true even if the window closes at once), with the evidence
`checked: a new window of X opened`. **No title is read.** There is no `started`: Hyprland reports no process start
and nothing that tells a splash from a window (a title word would call "Unsplash" a splash), so the splash case is
dropped. Never a program name (a wrapper, a runner, a terminal in `Exec`), never a prefix: a web app that shares
its browser's class and has no `StartupWMClass` stays `dispatched`, like a similar class, another app, an app that
only raised its old window (no new window) and a window after the bound. The update is its own internal event,
`goal.observed` (`id`, `effect`, `result`, `evidence`), not a second `goal.completed`: it moves only that goal in
`state.json` (`last_goal` and `recent`, `dispatched` to `verified` only), and the phone bridge forwards it to no
session, so no client gets a second message and no other session sees its text (K11, 27a item 5). Before it is made
the request table must say that very id and generation ended `completed`, and private mode and panic are read
again. **What ends a watch, exactly:** a cancel that names the request (its generation checked first; a stale or
unknown one touches nothing, and the ask's timing entry is kept for its cancel stages) ends it at once and the socket closes with it; a newer launch that was sent replaces the watch of an older one that has not started, when that newer launch is registered; private mode or panic is not pushed to it (nothing in the daemon is told when
`friday.env` or the panic marker changes, and `friday private on` with no goal running never reaches the daemon):
nothing is written once the marker exists, both are read whenever an event arrives and before the update, and the
socket closes at the latest when the bound runs out. The watch's slot is scoped to the one launch (a cancel, a refusal or a failure all clear it and close its socket), so at rest nothing is open. In private mode, with `evidence-labels`
off or without a socket nothing is subscribed and the answer is exactly as before. Tests: unit (a fake socket
released through a channel: baseline, window seen, title never decides, close, similar class, the bound, a window just
before the bound and one after it, end signal, private mode and panic flipped during the wait, flood, no socket, classes, the bound clamp,
registry; the state transitions; the bridge for two sessions; cancel by generation with its timing stages; the
subscription after the wait for an earlier action, no watch left behind by a cancel during or before the launch) and `tests/e2e/launch-seen.sh` (a gating Linux step: the real
daemon, a recorder, a fake socket released through a fifo, private flipped by the marker during the wait, the I0
verification line). Not covered: switching to an open window is not watched (still "Requested a switch"); a window
the person opens by hand of the same app within the bound is indistinguishable and counts (it is a new window of
that app); a flatpak or web app whose class is not its id or `StartupWMClass` stays `dispatched`; Windows is I13 (next).

**Built (I13, Windows, PR #1098):** the same answer-at-once-then-update, with the window evidence made by the C# host, which also starts the program. `openstart` takes an optional watch id (the request's own id) and a bound (`bound_ms`, the daemon's 8 s or `FRIDAY_LAUNCH_SEEN_SECS`, clamped 0.1 to 10 s). With one, the host first subscribes (`SetWinEventHook` for window create and show, on a thread of its own with a message loop) and takes the baseline (every top-level window, shown or hidden, whose process has the program's full path), then starts the program and answers `watching: true`; an older host ignores both fields and answers without it, and then the daemon registers no watch and waits for nothing. A second verb, `watchwindow` {id}, waits for the answer on its own pipe connection: the host served one connection at a time (one pipe instance, requests one after another), so its accept loop now allows several instances and hands a `watchwindow` connection to a task and goes on listening; every other verb is served exactly as before, inline on the accept loop (`Program.cs`; the only handing over is `HostRoute.HandsOver`, which `windows-host.Tests` pins to a wait: this one verb without `cancel` or `live`), so desktop calls stay one at a time and none is held up by a wait. At most 4 watch waits are open at once (`WatchSlots`); one more is answered `Busy`. Only a real wait takes a slot: `{id, cancel: true}` and `{live: true}` never wait, so they are served at once on the accept loop and are never refused, even with all four taken; the next pipe instance is made inside error handling (a failure waits 250 ms and tries again), and every write to a watch connection has 5 s (no flush). It answers `{seen, ms}` (the host's own time from the start of the watch) once a window counted, or the bound ran out, or the watch was cancelled; it also reads its own pipe, so the client closing its end (the daemon dropped the call on a cancel or a newer launch, or died) ends the watch at once, and a cancel also sends an explicit end (the call may not have connected yet); a stop that lands while the start itself is running ends the host's watch (when the start returns, or at once if the dispatch has already given up on it). Private mode or panic that begins during the wait is NOT pushed to the host (as on Linux): the watch runs to its window or its bound, and the daemon says nothing (the log says a window was seen but private mode began). `{id, cancel: true}` ends it without waiting, and a watch dropped by the daemon before it was waited on sends that. The host keeps ONE watch: a newer one ends the older and waits (up to 2 s) for its thread to end, and a finished one only keeps its result until the next. `Watch` in `launch_seen.rs` has a host kind next to the Hyprland one; the registry, the runner (`watch_launch`), `goal.observed`, the generation and request-table checks, private mode and panic (read when the host answers and again before the update), cancel by id, the `evidence-labels` switch, the I0 `verification` stage (the host's time) and the 8 s bound are shared with Linux; a host that does not answer is given up at the bound plus 2 s. **What counts** (a pure function, `WindowSeen`/`SeenTracker`, `windows-host.Tests`, no Windows call): a visible, top-level, un-owned, un-cloaked (a failed cloak check counts as cloaked), not minimized window of at least 100 x 60, not `WS_EX_TOOLWINDOW` (tooltips), not `WS_EX_NOACTIVATE`, not a console window class, and not a popup without a caption bar and without `WS_EX_APPWINDOW`; whose process path can be read and equals the started program's full path (ignoring case and slash kind), so it is the started process or another process of the same program; a process id is never evidence (ids are reused; the host keeps the started process's handle open until the watch ends, and an unreadable path, for example an elevated process, is not seen); NEW, meaning its handle was not in the baseline (an old window that is only raised, restored or shown again is not). **A splash** that is a captionless popup with no taskbar button cannot be told from such a window by anything read (no title is read, and a title word would be wrong anyway), so by the rule "when unsure, not seen" it is not counted; an app whose only window looks like that stays `dispatched`, and one that shows a splash and then a real window is `verified` at the real window. Another program's window, a launcher that starts the real app (a different program file), a window after the bound, an old window raised, and a program with no window are not seen. **At rest nothing listens:** the hook, its thread and its one timer exist only between `openstart` with a watch id and the end of that watch (a window counted, the bound, a cancel, a connection closed); `watchwindow {live: true}` reports 1 while a watch's thread is running (the hook is removed as the thread leaves) and 0 after, and the e2e requires 0 at rest. No window title is read (only style bits, size, class name for the console test, process id and path). Tests: `windows-host.Tests` (the rule on recorded events: every refusal, the baseline, the same program by path, the splash then the real window, events that come before the start returns, the routing: a cancel or a live count takes no slot), unit tests with a stand-in host (the answer, no window, an old, dead or garbled host, a cancel closing the call, private mode that begins during the wait, a hung host given up, a cancel that also tells the host, a watch dropped before it was waited on, the registry) and `tests/e2e/launch-seen.ps1` (a gating Windows step: the real host and daemon, a fixture program that opens plain windows on request, a barrier for every case: the host's answer, a log line or a file the fixture writes, and a gate file that makes the fixture's window open only after the bound or after private mode began; the host driven over its pipe for seen, no window, late, splash, another program, an already running single-instance app that only raises its window and one that opens a new one through its running process, a connection closed during the wait, other calls served meanwhile, a fifth watch connection refused, a cancel served and ending the watch with all four slots taken, and 0 watches at rest; and for the daemon's first answer, the request's own timing lines show it was dispatched before the wait for the window began; the daemon for the answer at once then verified, no window, a late window, private mode flipped during the wait, a cancel by id, the host killed during the wait, an old host, the switch off and private mode). Not covered: switching to a window is not watched; a launcher or a Store app whose window belongs to another program file stays `dispatched`; the real programs' splash screens, UAC and SmartScreen prompts are owed to the hardware pass (`docs/HARDWARE-PASS-2026-12-15.md` B6c).

## 10. Privacy and result delivery

### 10.1 Private-mode transition (K10)

1. `friday private on` and the tray toggle first write the marker (`FRIDAY_PRIVATE=1` in
   `friday.env`, same atomic write as today) and bump the private epoch, **then** cancel
   the in-flight request (K4), **then** run setup (install, pull) and restart.
2. The daemon reads the marker live (the existing `find_launch::private_now` reader,
   fail-closed) at three boundaries: before every provider request (fabric), in the web
   and webagent tools (`NothingOutInPrivate`, `gr:3204`) and before an observation that
   would leave the machine (screen ask). New prohibited egress is refused from step 1
   on, through setup, cancel and restart; the reply says private mode is turning on.
3. If setup fails, the marker STAYS (owner's lock condition, 27a item 2): prohibited cloud
   egress stays blocked until the person explicitly goes back to non-private operation
   (`friday private off`, the tray toggle off). The failure is reported honestly: "Private mode
   setup failed: <why>. Cloud asks stay blocked until you run: friday private off". Setup's own
   downloads stay logged (`friday_egress_note`).
4. Already-sent data cannot be recalled; no wording implies it can.

**Status (K10, branch `fix/k10-private-marker`):** built as above. `find_launch::private_live_in`
is the one live reader (env var, then `friday.env`; one open and `fstat`, re-read only when the
file's stamp changed; fail closed). The fabric takes it as `private_probe`, asked once per request
and again before each next cloud candidate, before a delayed hedge fires and before the next key of a
rate-limited key pool (local models only
from then on; the egress log says private from then on); `DispatchGate`, the control lane's
cancel and the confirmation gate's posture read the same source, so the approval epoch moves at
the first boundary that sees the marker. The web tools and the screen ask already read
`friday.env`; they now say "turning on" when only the marker says so. Also live: new coding-agent
runs, page watches, standing consent, voice-task private mode, and the startup catalog refreshes
(skipped when private at start). `friday private on` and the tray (menu and settings window, one
guarded path) write the marker, cancel, then set up and restart; a failed setup keeps the marker
and says how to lift it. `friday.env` is parsed by one shell helper in every form the daemon
reads (quotes, `export`, comments, any case of true; `on` is not one). On Windows the daemon
honours `FRIDAY_CONFIG_DIR` as the tray does.

Known limits (not fixed here): the runner's local flags set at start (timings, lessons,
conversations, earned trust, decision cards: local writes only) still follow the restart, as do
`state.json` `private`, the self card and the pet's and tray's looks; the epoch has no boundary
of its own between the marker and the first ask, cancel or dispatch that reads it; the CLI's
`sudo pacman` setup step is still the install it always was (a hard stop that asks); a request
already sent cannot be recalled and nothing says it was; a file rewritten in place with the same
size within one timestamp tick is seen at its next change (the CLI and tray rename a new file).
Also left: the routing code's own `private_mode` startup checks (model gates and mode
matching) still read the flag set at start, since the live probe already narrows every candidate
list and every retry; some `private off` / `private status` edge cases that were there before (a
marker the CLI cannot rewrite, `state.json` only) are not widened; and the wording of the
messages is not final.

### 10.2 Terminal results by request id (K11)

- The runner keeps `recent`: the last 5 terminal requests (queue capacity + 1,
  follows the configurable size) for at most 10 minutes, in memory, rendered into the
  0600 `state.json` (`shell_state.rs:486`): id, outcome, `effect`, cancel state,
  completed time, and the answer text (needed to deliver a queued ask's answer once
  `last_goal` moved on). Private-mode results stay local as today.
- `friday-ctl --wait` and the tray match by `request_id`, not goal text (V17); an id not
  in the table → `unknown` (exit code distinct from `timed_out` and `unreachable`).
- Results go to the sending session only (old I10; `tr:370-376`); progress events stay
  coalesced; nothing sensitive is added to broadcast telemetry.
- **Restart:** nothing new is persisted. The queue, the request table, `recent` and
  approval records are lost; a client asking about an old id gets `unknown` ("FRIDAY
  restarted; I don't know whether it finished") and **never re-sends**. No automatic
  replay after reconnect, crash or restart.

**Status (K11, branch `fix/k11-results-by-id`):** built as specified. `recent` is in
`ShellState` (`shell_state.rs`, `note_recent`): the writer fills it from the terminal event
that already carries the answer text, so it is the same record `last_goal` holds (the
request table still answers cancel and pause by id, and its outcome closes a goal after a
lag). `friday-ctl goal --wait` follows the `request_id` the reply carried and
`friday-ctl result <id>` reads one ask's standing; an id absent from `state.json` is
`unknown` at once when the daemon's `token` changed (a restart) and after 10 s otherwise
(the writer needs a moment to show an admitted ask), exit code 6. Without a `request_id` in
the reply (an older daemon) it matches by text as before. The Windows tray and the Linux
`friday` read the answer through `friday-ctl`, so they follow the id without a change.
Results: a `command_result` and a screen ask's `context.progress` go to the connection that
sent the command (transport, per-connection command ids); the bus bridge (phone daemon)
sends an ask's answer to its sender and the others the same event without the answer text.
Wire contract: `specs/events.md` (`recent`), `specs/mobile-console.md` ("Results go to the
session that sent the ask"), `specs/ask-json.md` (`unknown`, exit 6, `request_id`). Test:
`services/mobile/tests/results_by_id.rs`.

## 11. Protocol: optional fields only (decision 4)

| Spec | Section | Change |
|---|---|---|
| `specs/ask-json.md` | Output | + `request_id`, `effect`, `cancel`; outcome `unknown` (id not known after restart); busy under `rejected` |
| `specs/events.md` | Goal lifecycle & state.json | + optional `effect`, `cancel` on `goal.completed`/`goal.cancelled`/`last_goal`; `goal.cancelled` may come without `goal.started`; + `queue`, `recent` in `state.json`; no new event names |
| `specs/mobile-console.md` | M6.2a, Communication | `planner.goal` reply `request_id`, `admission`, `position`; optional `confirm_id`; `needs_confirmation.approval_id`; commands reach the runner through bounded queues; results to the sending session |
| `specs/mobile-console.md` | `planner.goal` timings (I0, I5) | optional `press_boot_ms` and `shown_boot_ms`; the stages (`press`, `react`, ...) kept by request id in `timings.jsonl` (no text) |

---

## 12. Critical dependency path

```
G0 test phase done (v0.32.1 VM re-pass, hardware pass; W-6, L-7)
D1   T1 delay harness → B0 baselines on unchanged code (both CIs + VM)
D2   K1 lag-safe ingress + writer ─ K2 transport queues (control, ordinary)
D3-5 K3 runner inbox + request table (ids, 1+4, queue, queued cancel, rebuild)
D6-7 K4 control lane ─ D7-9 K5 ownership states ─ D10-11 K6 final dispatch check
D11-12 K7 retry classification (needs K6's dispatch mark)
D13-14 K9 independent evidence (needs K6, K7) ─ D14-16 K8 approval record (needs K3, K6)
D17  K10 private marker (needs K4) ─ D18-19 K11 results by id + per session (needs K3)
D19-20 T2 suite + accounting → D21 H1 hardware + standby (G8) → D22 R1
     ════ Safe-Core release (G1-G8) ════
Instant: I0 timing (first) → I1/I2 exact open (K6, K9; Windows I2 after W-6, fixed in 0.32.1) · I3/I4/I5 press (I0, L-7)
     · I6 audio gap · I7/I13 verification (K9) · I8 tray answers (golden fixtures) · I9 (own PR)
     · I11 → I12 hardware + release   ════ Instant release (G8, G9 per voice path) ════
Live: G10 budget + I6 + K4-K6 + K8 + K11 → L1-L5, L15
Cognitive Runtime: I9 before any AgentKernel/agent-runtime wiring; concurrent Executives
     only after per-request state isolation
```

## 13. Estimates (honest arithmetic; estimates, not promises)

**Provisional (owner):** Safe-Core 14 + Instant 13 + Live 17.5 + later 40 = 84.5; L16
moving into Instant is neutral (+1.5 Instant, −1.5 later).

**Safe-Core re-estimate** (v3 items → v4):

| Item | v3 | v4 | Δ | Reason |
|---|---|---|---|---|
| B0 baselines first | — | 0.5 | +0.5 | correction 9 |
| T1 delay harness | 0.5 | 0.5 | 0 | |
| K1 lag-safe loops | 0.5 | 0.5 | 0 | |
| K2 transport queues | — | 1.0 | +1.0 | correction 2 |
| K3 inbox + request table | 2.0 | 2.5 | +0.5 | state rebuild from the table |
| K4 control lane | 1.5 | 1.5 | 0 | |
| K5 cancellation ownership | 1.5 | 2.5 | +1.0 | correction 5 (states, terminal kill, ownership hold) |
| K6 final dispatch check | 1.0 | 1.5 | +0.5 | permissions, target, approval, private epoch, ownership |
| K7 retry classification | 1.0 | 1.5 | +0.5 | correction 4 (16 registration sites; untagged = final) |
| K8 approval record | 1.0 | 2.5 | +1.5 | correction 3 (record, hosts pass the id, tray, first-send) |
| K9 independent evidence | 1.0 | 1.5 | +0.5 | correction 6 + exit status |
| K10 private marker | — | 1.0 | +1.0 | correction 7 |
| K11 results by id + per session | — | 1.5 | +1.5 | correction 8 (1.0) + old I10 (0.5) |
| M1 timing contract | 1.0 | → I0 | −1.0 | deferred: measurement, not safety; B0 + T2 cover Safe-Core |
| T2 suite + accounting + daemon tests | 1.0 | 1.5 | +0.5 | correction 10, daemon-level tests |
| H1 hardware | 1.0 | 1.0 | 0 | gate |
| R1 release | 1.0 | 1.0 | 0 | |
| **Total** | **14.0** | **22.0** | **+8.0** | |

**What exceeds 14 days, said plainly:** Safe-Core needs 22 focused days: 20 of
development (6 over the 14-day timebox) plus H1 and R1. Under the owner's §2 rule v4
chooses: **extend** the stabilization milestone to 22 days; **defer** one non-safety
item (M1 → I0); **restrict** one behaviour until qualified (untagged tool failures are
never retried, K7). Nothing safety-critical is cut or deferred; K8 and H1 stay gates.
Realistic calendar 24-27 days (review rounds and Windows CI flakes).

**Instant re-estimate:** I0 1 (from M1) · I1 1 · I2 1 · I3 1 · I4 1 · I5 0.5 · I6 1.5
(+0.5: every affected voice path) · I7 1.5 (+0.5: subscribe-before-dispatch,
correlation) · I8 3 (+0.5: golden fixtures) · I9 0.5 · I11 0.5 · I12 1 · I13 1.5 (old
L16) = **15.0** (v3 11.5; provisional 13; Δ vs provisional +2.0 = +1 I0, +0.5 I6, +0.5
I7, +0.5 I8, −0.5 I10 moved to K11).

**Program:** 22 + 15 + 17.5 + 40 = **94.5** focused days (+10.0 vs 84.5: Safe-Core
+8.0, Instant +2.0). Safe-Core + Instant = 37 (provisional 27).

## 14. Safe-Core, day by day

### Status (2026-12-21)

Statuses: **merged** (in `dev`), **in CI** (a PR is open), **owed** (not built or not run).

| Item | PR | Status | What is not covered yet |
|---|---|---|---|
| T1 + B0 | #1055 | merged: fake-model delays, `baseline.sh`, Linux numbers | Windows `baseline.ps1` (#1080): informational step in the Windows job, idle wakeups `unsupported` |
| K1 ingress and writer survive lag | #1058 | merged | a Windows daemon-level run: owed |
| K2 two bounded queues, `busy` | #1059 | merged | same |
| K3 request ids, bounded inbox, cancel by id | #1062 | merged | same |
| K4 cancel and pause by id and generation | #1063 | merged | same |
| K5 cancel stops held work, three states | #1065 | merged | same |
| K6 final dispatch check, exact `dispatched`/`prevented` | #1067 | merged | same; only desktop, terminal, music and MCP calls are marked, other tools read `unknown` |
| K7 no retry after a call may have acted | #1068 | merged | same; `AgentKernel` is off the daemon's path (TD-14) |
| K9 honest outcomes, terminal exit status | #1069 | merged | none; the Windows terminal cases (§9) run in the Windows job |
| K8 approvals as issued records | #1070 | merged; the CLI, pet and tray pass the id | the daemon-level K8 round trip runs on Windows in `ask.sh` (installed binaries); only the tray Run click is owed (hardware pass); a Windows terminal card is bound by its text only |
| K11 results by id, only to the asker | #1071 | merged | `tests/e2e/requests.ps1`, a gating step in the Windows job, checks ids, `--wait`, `result <id>`, an unknown id and two clients; not checked on Windows: restart, eviction, expiry |
| K10 private marker first | #1072 | merged | #1076 (a marker rewritten inside one timestamp tick, Windows) is in CI |
| K12 goal end and recall no longer stall | #1073 | merged (added after T2 scenario 12 found the stall) | none |
| H1 hardware scripts | #1074 | merged: `measure.sh`, `livebench.sh` and the `.ps1` twins (never run on a real Windows machine) | **the hardware run itself: owed (G8)** |
| T2 responsiveness suite | #1075, #1079 | Linux 16/16, a gating step in CI; Windows 15/16 + scenario 3 `unsupported` (declared gap, §19.4), a gating step in the Windows job (#1079, merged); scenario 3 became real with I8 (#1087: Windows 16/16 once its CI run is green) | none |
| R1 documents and checks | this branch | docs only | none |
| I0 timing contract + I11 writer lock | #1082 | in CI: stages by request id (press, admission, context, feedback, dispatch, verification, cancel ack, termination, release), `ask-timings` (off: new asks stop being recorded within about 2 s, one already tracked finishes; private: nothing), lines written off the control lane by one writer thread, `tests/e2e/timings.sh` (Linux gate, incl. off and private cases), `baseline.sh` prints the stage numbers (the stored `baseline-linux.txt` is from before and is not regenerated here) | the press stamp is sent only for an ask with its words (a prompt's typing time is not FRIDAY's); feedback is the daemon's `goal.started`, not the pixel (the shell's own draw stamp is I3/I5); Windows host stamps (I5: see its own row), `dispatch`/`verification` daemon-level on a desktop step; the F14 recall move waits for numbers from a real run |
| I5 Windows host stamps | #1092 (draft) | the tray stamps the moment it hands an ask on (the press) and the moment the call that shows its first "Thinking" card returns, and `friday-ctl timings` shows `press` and a new `react` (press to that show call) on Windows as on Linux. The clock is `GetTickCount64` (the tray's `Environment.TickCount64`, the daemon's `timings::boot_ms_now` on Windows; Linux stays CLOCK_BOOTTIME; a new optional field `shown_boot_ms` next to `press_boot_ms`, no new message). It counts sleep, so a sleep under a minute between the stamp and the daemon adds to that ask's `press` and `react`; a minute or more is ignored. Stamped only for the talk key's words, a question typed into the pet's box and a confirmed drop on the pet (after the tray's own file and guide lookups, so those are not counted); never for a question typed into the ask box, a screen ask, a standing task, a confirmation, a retry or the wake-word ask. With `ask-timings` off, in private mode, while panic is on, or with a `friday.env` that cannot be read, the tray stamps and sends nothing; garbage, future and old stamps are ignored by the daemon (unit tests, and `tests/e2e/timings.ps1`, a gating step in the Windows job: ordered stages, no text, bad stamps, the switch turned off and on through `friday.env` under the running daemon, private mode); the tray's stamp logic is `PressStampTests` | the tray itself is not driven in CI (no UI automation): the real key-to-card check is owed to the hardware pass (B2); `feedback` is still the daemon's `goal.started`, `react` is the tray's show call returning, not the pixel; Linux sends no `shown_boot_ms` yet (the shell's first draw would pass `/proc/uptime` to `friday ask`); the switch only works live on Windows with the daemon fix of the Windows-switches PR |
| I8 tray instant answers + shared golden fixtures | #1087 (draft) | the tray answers the time, the date, sums and percentages (switch `instant-answers`, now in the Windows list) next to the battery, timers, settings pages and the brief; only when nothing is attached (no selection, screen, window text, dropped text or file); the panic switch stops every local answer; the running ask has one owner, `AskRun` (Core): Win+Y, the pet, the wake word, opening the box, Esc and a local answer never cancel it, and a model question really sent replaces it at once (unit tests: `AskRunTests` test that rule, not the real Win+Y wiring; a replaced or closed ask never touches the newer one's card, voice or pet: `SpeechOwnerTests`, `AskRunTests`; a cancel before the process starts sends nothing: `CtlInputTests`; standing tasks wait at most 10 minutes for a busy ask and stop at exit); sums follow the computer's decimal mark on both platforms (a dot mark: dots are decimals (`.5` too, also after an operator), commas only in valid groups that do not start with 0; on Linux a locale that is not C, POSIX or English counts as unknown, so numbers with a dot or comma go to the model; a spaced date like `2026 - 11 - 22` goes to the model; a comma mark: any dot or comma goes to the model; results use that mark); `tests/fixtures/instant-answers.json` (shared, with a `locale` field) is run by `run-checks.sh cli` (bash, fail-closed runner) and `FridayTray.Tests` (C#); `responsive.ps1` scenario 3 runs the tray's local-answer code (parse, gate, answer) through `friday-tray.exe --local` on its own folders: positives, not-local phrases, switch off, panic and the model call count while a goal is held | scenario 3 does NOT drive the ask box itself (AskAsync, the answer window): no UI automation, owed to the hardware pass; the real Win+Y wiring in `TrayContext` is only read and reviewed (the unit tests cover the rule, not the wiring), owed to the hardware pass; an unreadable `friday.env` turns instant answers off (fail closed); its first Windows run is the PR's CI; volume, media, brightness, reminders, notes and unit conversions stay on the normal path on Windows (declared per case) |
| I9 library tokens (F05-F07) | #1084 | merged: a child of an already-cancelled token is cancelled; `cancelled()` registers its wait before reading the flag (agent-runtime and action-runtime); `ExecutionContext::merge` keeps the earliest deadline and its token follows the parent and every branch (links down are weak and links up strong, so a dropped middle token never breaks the chain; no task or timer); a cancel releases each lock before it wakes anyone. Tests: `kernel::context::tests` and `tests/kernel.rs` in `friday-actions`, `cancellation::tests` in `friday-agent-runtime`. The "14 library tests" in the earlier text matched no tests in the repo (the ledger said throwaway tests); these are the tests that cover the three findings | the daemon does not call these tokens, so nothing it runs changes; wiring AgentKernel stays out of scope. Before any wiring: `run_action` still starts an action whose deadline has already passed (`is_expired` has no caller), and dropping a chain about 10,000 tokens deep overflows a test thread's stack |
| I1 exact open/switch, Linux | #1083 | merged: "open X", "launch X", "switch to X" and a polite "can you open X?" (a bare "open X?" is a question and goes to the model) with exactly one installed app (switch: one open window of the app) is one `launch` step with no model: the investigation model is left out when one app has the name (a switch to a window of an app that is not installed under that name still asks), through the loop's gates (private, ask-all, K6); the entry is re-read from disk right before it starts (removed, hidden, unsafe or missing `TryExec` is not started); no web search, MCP ask or page read follows (decided from the tool's own result); ends `dispatched` with "Requested the launch of X." ("Requested a switch to X." for a window); none, two or more, or a partial name falls to the model as before, and "open Downloads/README/youtube" keep their file/web route unless one app has exactly that name; the app list is kept between asks, stamped per `.desktop` file (name, mtime, size, 2 s settle), about 1.4 ms per ask for 300 entries (debug build), 40 ms to read them; `tests/e2e/open.sh` (20 fixture entries, a recorder, a counting fake model, a proxy that counts web connections; a gating Linux step); the e2e scripts and `cancel_stops_work.rs` now see an empty application menu (`FRIDAY_TEST_APP_DIRS`, test-only: it replaces the folder list) and a recording launcher, so no test can start a program of the person running it | Windows: I2 (#1094); Started/Verified from window events (I7); `OnlyShowIn`/`NotShowIn` are not read; a `TryExec` or `PATH` change is seen only at the launch (the re-read), not in the list; a name with a space or accent that the launcher refuses is not a row yet |
| I2 exact open/switch, Windows | #1094 | in CI (draft): the same ask words and rule as Linux (`parse_open`, exactly one). The C# host is the only reader of the Start menu (the daemon parses no shortcut): host verb `startapps` lists the eligible entries (name, key, full program path) and `openstart` reads that one shortcut again, applies every rule again to what it just read, compares name, program and key with what was listed and starts exactly that program (no arguments), or refuses and starts nothing. One eligibility function (`StartEligibility`, no Windows API, `windows-host.Tests`, a test per rule, run in the Windows job). Allowed by PLACE first: the program must lie under Program Files, Program Files (x86) or the per-user Programs folder (Windows' known folders, not environment variables), or be one of a short list of Windows accessories by full path (Notepad, Paint, Calculator, Snipping Tool, Character Map); everything else goes to the model. That leaves to the model, on purpose, per-user apps installed under `AppData\Local\<App>` (often with an `Update.exe`), apps in other folders or drives' own folders, and Store apps. On top of it a second layer of forbidden names (shells, script hosts and interpreters, installers and uninstallers, logoff and shutdown, updaters, a versioned interpreter name such as python3.12). Also: a full local path on a fixed drive to an existing `.exe`; no part ending in a dot or space; a path with short (8.3) names is turned into its long form after the text, drive and no-link checks and EVERY rule runs again on that (POWERS~1.EXE stays refused because powershell.exe is), and one that cannot be turned is refused, and the program is started by its long form; every part of the path from the drive down is looked at WITHOUT following it and a junction, symbolic link or app execution alias anywhere in it is refused, before any file is asked about; no arguments; the shortcut's header flags are read first and an advertised (Windows Installer), run-as-another-user or shim-layer shortcut is refused before the shell object opens it, with the file held without write sharing while it is read (or, if the shell cannot open it then, the bytes must be the same after as before); `%VAR%` targets are judged by what Windows resolves; exactly one program per name. Also refused before the shell object opens the file: a LinkInfo that says network location. Limits: 3000 shortcuts, folders to level 10, 64 KB a file, links and junctions in the menu not followed; more than 3000 shortcuts, or a shortcut deeper than level 10, gives NO rows (a cut-off list could hide a duplicate); a folder this user cannot read, or a too-deep one with no shortcut in it, is skipped. New verbs, not a flag: an old host answers "no handler" and the ask goes to the model as before; nothing ever opens by name. The daemon asks the host once per ask, off the hot path, only for words that parse as an open or switch ask, waits at most `START_LIST_LIMIT` (1 s in all; a hung or dead host is the model's path) and keeps the list under the request's id; the host walks the menu folders' metadata on each call and reads the shortcuts again only when that listing changed. `exact_open_known` never reads (nothing settled for this ask: no). A refused or cancelled read during the open step ends the ask. `exact` (the hand-over of the host's row) is internal: stripped from anything a model or a page supplies, and a model cannot call the two verbs. Switch: exactly one open window whose program name is the name asked for. Same gates as Linux, no web or page read, "Requested the launch of X.". `tests/e2e/open.ps1` (the real host on made-up menu folders and places, recorder programs as targets, 4 stacks; the two test overrides `FRIDAY_TEST_APP_DIRS` and `FRIDAY_TEST_PLACES` are read by the host alone, and the places only inside a `friday-test-*` folder next to a test menu folder, never a drive root or a Windows or Program Files path) is a gating Windows step; other Windows scripts use stand-in hosts that give no Start menu rows, so they read no menu. | Not proven in CI: that a link or UNC target causes no connection at all (the unit tests prove the text rules and the part-by-part look come before any file is asked about, and the e2e proves only that listing did not wait on an unreachable address). Time-of-check to time-of-start is narrowed, not closed: the host reads the shortcut again and checks the path right before it starts the program, but does not hold the program's file. Packaged (Store) apps with no program path, per-user apps outside the Programs folder, names in another script or with `( ) & '`, shortcuts with arguments, and programs that need administrator rights go to the model as before; a switch needs the window's program name to equal the name (chrome, msedge and code do not); seeing the window is I13; the real host on a real Start menu, a translated name and a real SmartScreen/UAC case are owed to the hardware pass |
| I6 audio-gap safety | #1089 | in CI (draft, second review rework): one detector, `friday_sensors::gap::GapMeter`. Each read of a capture is stamped with `CLOCK_BOOTTIME` (Linux; counts suspend) or std `Instant` (Windows) and kept as a lag: clock elapsed minus audio received, starting at the first frame received (a slow recorder start-up, a Bluetooth profile switch, is no loss). A late read only adds to the lag and its backlog comes back; lost audio never does, so the true offset is the lowest lag over a window. Audio lost in an utterance = (lowest lag from its end on) minus (lowest lag in a window that starts a lookback before it), so several small losses add up and nothing resets; 500 ppm of card-clock drift is allowed. The verdict is made at the end of the utterance and BEFORE it is heard or acted on: lag not raised = clean at once (no wait on a clean utterance: a subtraction per 100 ms frame, no timer, thread or process of its own); raised = read what is already buffered (no waiting), then wait at most 0.5 s on the clock (`DRAIN_SECS`, a `poll` on the pipe with a timeout during the verdict only) for the backlog to drain (clean) or the raised lag to stay (gap); nothing arriving in time, or the stream ending, is a gap, so a capture that stalls without ending cannot hold a path for ever. Threshold `GAP_SECS` = 50 ms: a "no" or "not" is about 0.2 s and a PipeWire quantum 21 to 43 ms, so a lost word is above it and one lost quantum (a click) is below it and is not reported; with the card-clock allowance a loss of 60 ms or more is always found and one of 50 to 60 ms may be missed. Simulated streams (reads 3 ms late on average, 1% up to 150 ms late, reader pauses of 0.4 to 1.8 s with a burst after, 500 ppm fast and slow for 4 h): no clean utterance is flagged; 400 random losses (several small ones, on the closing read, at the end of a recording, with pauses, fast and slow clocks) are all found; a stall without end, one that resumes with everything buffered (clean) and one that resumes with audio lost (gap) are unit tests too. A piece is blamed for a loss in the `PIPE_LOOKBACK_SECS` = 2 s before it (the pipe holds that much without loss, so a reader that was away must be looked behind; a glitch in that second or two before speech spoils a clean answer, which is the safe side), 1 s for the sensor that is polled once a second. Paths (each says "I missed part of that." as that path already talks, and none acts): wake word and the question after "hey Friday" (a gapped piece is transcribed only to see whether it was a wake word that needs the notice; nothing is asked); `listen answer` for a spoken Run/Cancel or follow-up (checked before it is heard, exit 7, no word printed, so never a yes; Linux shows the notice, the Windows tray reads the exit code and shows it once); talk-over `listen barge` (checked before it is heard and before FRIDAY stops speaking, so a gapped piece is never a backchannel "okay" and never cuts the speech); call notes (`listen captions`, checked before the piece is heard; keeps what was heard and writes "[audio was lost here]" before that line); **hold to talk on Linux now records through `friday-ctl listen record`**, reading `pw-record`'s pipe with the same detector, stopped on the key release (the release writes a stop flag file and then sends SIGUSR1; the recorder starts with USR1 ignored and looks for the flag only after its handler is installed, so the recorder also looks at its press on every frame (and every 200 ms when none comes, only while the microphone is open), so a signal that is never sent or comes too early costs at most one frame, and a cancel mark or a press folder that is gone ends it with nothing kept (exit 6, `pw-record` ended); a release at any moment, even before the first frame, is neither lost nor fatal, and a release before the first frame is a tap, no message; what the pipe still holds at the release is read first and counted by the detector, the verdict is made once, nothing is appended after it; SIGTERM, which `friday panic` and `friday hold cancel` send, keeps nothing, and the `pw-record` child dies with its parent (`PR_SET_PDEATHSIG`), so no recorder is left behind), so a loss of 60 ms or more is found in a hold of any length (a 0.4 s loss in a 1.5 s hold is a test) and there is no allowance and no wall-clock arithmetic; each press has a private folder of its own (`press-<token>/`: recording, `.part`, `.missed`, recorder pid, stop flag, latch; `pressed` only names the current token, `end` reads it once and touches nothing outside its folder; folders older than ten minutes are swept, never the current one), so two presses a few milliseconds apart never share a file; `friday panic` cancels holds in flight (the plain recorder too) and dismisses the listening card, and the card dismisses itself if its press is no longer held; a recording that is quiet only because audio was lost says "missed", not "didn't catch"; if `friday-ctl` cannot record (missing or too old: exit 2) the hold falls back to the plain recorder, unchecked, and `hold.log` (append-only) says so (a reason only, never words); the fallback is checked end to end in `iso/friday/test/checks/cli.sh` (a friday-ctl without the command) and in the e2e; press to recorder start measured 116 ms before and 66 ms after with a fake recorder (the voice card no longer holds the recorder back), and the recorder's first frame is judged from itself; hold to talk on Windows (the whole recording against the time since the microphone gave its first sound, 0.3 s allowed, exit 7, the tray shows the notice); the Windows mic sensor (the turn that holds the gap is the one dropped, never the next). Exit code 7 is the gap (2 stays "missing argument"). Not checked: Linux voice typing (`--type`, typed in front of you, nothing runs from it; it uses the same recorder with `--no-gap-check`, and if the recorder dies mid-hold what was heard is still typed) and the vendored end-4 `AiVoiceService.qml` recorder (non-default). No switch (a fix). Windows resampling no longer drops a fraction of a sample per read (it was up to about 1000 ppm for 48 kHz packets that are not a multiple of 3). `tests/e2e/audio-gap.sh` (gating Linux step, about 30 s, scenarios side by side: a fake `pw-record` of generated tones, a 3 s stall; the real `friday-ctl listen` and the real `friday_hold`; exact exit codes, which note line carries the mark; wake, question after wake, answer, talk-over, call notes, hold with a 3 s and a 0.4 s stall, a hold quiet from loss, a slow first frame, release 0, 5, 20, 50 and 100 ms after the start (20 rounds each: a tap, no message, the card's last call is dismiss), two presses 30 ms apart, release and cancel together, TERM leaving no recorder, an old friday-ctl that exits 2 released before and after it exits, panic stopping the plain recorder; 50 clean holds after 0 to 1.2 s of start-up, 0 false notes), unit tests over simulated streams | a loss under 60 ms may not be reported, under 50 ms never; a loss in the 2 s before a piece is blamed on it; a capture that really stops for 0.5 s with nothing buffered looks like a loss and is treated as one; the Windows paths come from timing alone (WASAPI's discontinuity flag is not read), were never run on a real device, and the Windows clock (`Instant`, QueryPerformanceCounter) may not count a sleep (hardware pass A3, B6); the Windows hold has no per-utterance check, only the whole recording, and sees a loss of 0.3 s or more only (not the Linux 60 ms); the Windows mic sensor says nothing when it drops a turn |
| I3 record at press, Linux | #1102 (draft) | `friday_hold` starts `friday-ctl listen record` at the press instead of after the 0.4 s that tell a tap from a hold, behind `listen-at-press` (default on, a plain sentence in the Features list). Until the delay is over nothing is known to be a hold: the samples stay in memory (`friday-ctl` writes a recording only at the end of a hold; FRIDAY writes no file of a tap, though a recorder that dies mid-tap can leave an empty `.missed` mark in the press folder, which is taken away with it), the recorder may not be core-dumped (`PR_SET_DUMPABLE` 0 for `friday-ctl`, `RLIMIT_CORE` 0 for `pw-record`: not tested on a crash), and there is no card, no cue and no music command. Who decides is one file in the press folder, `mode`, made once with noclobber, and only a release can say `tap` (review 2): the release reads its own clock (`EPOCHREALTIME`, no process) and claims `tap` before the moment the delay is over, `hold` after it; that moment (microseconds since 1970, press plus delay) is written in the `early` mark and given to `friday-ctl` as `--hold-at`, and the timer, or the recorder when the delay is over with no stop flag and no signal, claims `hold` (two claims of `hold` agree, so who is first does not matter; a timer that finds the stop flag already there says nothing and leaves it to the release). There is no give-up timeout any more: a hold is never lost or cut because the machine is slow (a late timer only shows the card late; a recorder that starts late claims `hold` at once). The release's own clock is read as the first thing `friday hold` does and wins over any claim: before the moment the delay was over it writes `tap` into `mode` (replacing a `hold` the timer or recorder claimed meanwhile) before it makes the stop flag, so a release held up by a busy machine is still a tap (card dismissed if it had come). A recorder that sees the stop flag waits up to 0.5 s for the release's word (it follows the flag by microseconds) and, with none, keeps nothing; when it ends by itself first (a microphone that goes away) it settles tap or hold before it writes anything (`listen record` exit 8, `EXIT_HEARD_NOTHING`, is a real hold that heard nothing: "I didn't catch that", no ask box). The desktop pet's press passes `--pet` to `friday hold start`/`end`: ignored while a talk key is held or voice typing is latched (its release too); a key pressed while the pet is held still cancels the pet's hold. A tap returns exit 5, the ask box does not wait for the recorder, and the press's own subshell takes the folder away. **Where it opens at the press:** voice set up, panic off, switch on, delay not 0 (a latched voice typing press, `toggle` and the pet's own 0.4 s press start after the delay, as before), and WirePlumber waits before switching a Bluetooth headset (below). **Bluetooth (decided 2026-12-23):** WirePlumber 0.5.19 and later wait `bluetooth.autoswitch-switch-timeout` (500 ms) before moving a headset to its call profile; older ones move it at once, on every tap. `friday_wp_wait_ok` reads the shipped settings (`wireplumber.conf` and its `wireplumber.conf.d`), `/etc`, the person's own `wireplumber.conf` and `wireplumber.conf.d`, and the settings saved with `wpctl` (`sm-settings` in WirePlumber's state folder, checked against the installed 0.5.19 library) once with one `awk` (commented lines do not count, a `default = N` inside the setting's own block does, a block ends at its closing brace, the lowest value found wins), keeps `ok` or `no` in `friday-hold-<uid>/wp-wait` (written whole and renamed), and a press reads only that file (builtins; it is read again when a settings file, or a folder one may yet appear in, is newer than it; the state folder is watched only while `sm-settings` does not exist). Another session manager than WirePlumber is not looked for: that would be a process at every press, so on such a desktop the headset check does not apply (said in the Features text and USING). A package downgrade that keeps file times keeps the old answer until a watched file changes. Not found, a wait under 450 ms, no WirePlumber, or no way to keep the answer: today's order. No watcher, no process per tap. **Panic always wins** (own commit; older than I3): with panic on, holding opens no microphone at all, at the press or after 0.4 s, and shows the "FRIDAY is stopped" card the ask shows; panic switched on during a hold cancels it (the existing `friday hold cancel`, tested). **A folder that cannot be written** (the review's full or read-only runtime folder): the `early` mark must be creatable, so there is no recording at the press at all there (today's order, which starts nothing either); the release always signals the recorder as well as making the flag, and a recorder that can read no word ends as a tap, keeping nothing, so a tap never leaves a recorder running. A folder whose `mode` file stays empty is tested too (the recorder is open from the press, no word comes, everything ends as a tap; a read-only folder cannot be emptied by anyone: the test takes it away). **One microphone** (review 2): a press first ends any earlier press that is still open (no stop flag yet, or latched), as Super+Y does on a latched hold, so Super+Y then Super+Shift+Y cannot leave the first recorder running; an earlier press whose key is already up is being ended by its own release and is left to it. A recorder is never left behind when the press folder stops taking marks after the start. **Private mode:** holding works in private mode today (hearing is local) and is unchanged, no gate. **A locked screen:** the Hyprland and niri binds have no `locked`/`allow-when-locked` flag, so a press on a locked screen runs nothing, before and after I3; `friday hold` itself has no lock check, so a direct call would run, as before. **Esc does not cancel in the first 0.4 s** (nothing is on screen and no key is grabbed until the card shows; not built). **Cost of the open microphone on a tap, measured here:** release to ask box median 11 ms with the switch on, 9 ms off (`tap_latency`, alone, 20 taps each, a debug build, fake recorder); a tap starts `friday-ctl` (about 20 ms of CPU in a debug build, with a silent stand-in for `pw-record`) and `pw-record` (its own cost not measured: no real microphone is opened here) and a few shell subshells; the per-press checks are builtins (the switch file is read with no `grep` while `features-off` does not exist) and `awk` runs only when WirePlumber's settings changed. The reason, for Instant by Design: the first word of a hold exists only if the recorder is already running when it is spoken, and there is no cheaper way to know a press will be a hold. A shell wait of up to 25 x 2 ms (a forked `sleep`) runs only when a release finds the decision file empty. **Tests** (`audio-gap.sh`, about +80 s, gating; the record-at-press scenarios are a second wave, after the older timed checks, so that what they cost cannot starve those): a fake microphone on since the press (`FAKE_MIC_T0`): a first word at t=0 is heard in all three of its tenths with the switch on and none with it off; 20 taps each at 0, 50, 150 and 300 ms and through voice typing, with a 1.5 s delay so that a slow machine cannot turn a tap into a hold, each round on its own (everything cleared between rounds): a `friday-ctl` was started at every press and every one ended (counted by a wrapper that `exec`s the real one; liveness is read from `/proc/PID/stat`, so a zombie is gone), 20 ask boxes (or the voice typing tap mark), no `rec.wav`, `.part` or `.missed` in a press folder when it is taken away (the test copy of the hold script logs what a folder holds then: no poller), nothing heard, no card, cue (fake `pw-play`) or music command (fake `playerctl`) checked in every round, the recorder and folder gone within 0.5 s (a round the machine made too slow to be a tap is done again, and its own card and cue are cleared); WirePlumber cases with fake settings (new, kept answer with `awk` run once, lowered in the person's file, lowered in `/etc`, raised, old, missing, and the answer changing when a file is added or removed); panic with a tap and a hold of a second; an unwritable press folder and an empty decision file; a recorder with `--decide` may not be dumped (its `/proc` files belong to root); releases at 350, 400 and 450 ms; cancel at 100 ms; two presses with the first already released; Super+Y held then a second press (one recorder alive 0.3 s later); a hold with the timer 1 s late, the recorder 0.2 s or 1 s late, or both (always asked, with what was heard in the recording), and a tap through the same lateness (what a hold should hold is counted from the fake microphone's own start, and a round in which a busy machine started it under 0.6 s before the release is done again); a cancel right after a tap (no folder left); a features list that cannot be read (counts as off); delays that are not plain positive numbers (no early recorder); the plain fallback and an old `friday-ctl` unchanged. **The cue** plays at 0.4 s into an already-open recording, so it can reach what a person is saying (before I3 it played at the moment the recorder started, so it was already in the first moments); it is off unless `friday sounds on`, a short sound at half volume; the text clean-up only drops bracketed non-speech (`[...]`, `(...)`), so a chime that is heard as a word is not caught, and music playing in the room is heard from the press: whether either is transcribed is owed to the hardware pass, as is an acoustic test. | the pet's press-and-hold does not gain the first word: its own 0.4 s press timer in Shell is what starts `friday hold start` (with `FRIDAY_HOLD_DELAY=0`), so the first 0.4 s of a pet hold are still lost; starting at the press would open the microphone on every pet press, including drags and clicks, which is a separate decision (not built). Of two keys pressed at once, the first release still ends the second press (older than I3; the first press is cancelled by the second, see One microphone; the pet is the exception, above). **Hardware pass:** a real first word (say a word the instant the key goes down, check it is in the text); the desktop microphone indicator (how long it shows on a tap); a Bluetooth headset with WirePlumber 0.5.19 or later: a tap must not move it to its call mode (listen for the music quality changing) and a hold of a second does, staying there about 4 s after it ends; the same headset with the wait lowered or an older WirePlumber: today's order (the first words lost, no switch on a tap); the cue with `friday sounds on` and the neon set (is the cue itself transcribed?); the real `pw-record` cost of a tap. Windows is I4 |
| I4 record at press, Windows | #1104 (draft) | The tray starts `friday-ctl listen hold --at-press` at the key press instead of after `Listening.HoldDelay` (0.4 s), behind `listen-at-press` (same name as Linux, in the Windows feature list; the text says the microphone and Windows' own microphone sign are on for up to 0.4 s on every tap; on by default; read at every press). **Who decides** (`PressDecision` and `PressArbiter`, pure, in `FridayTray.Core`, with the outside world handed in: the key's state, the tick clock, "is the desktop in front the user's own", the pause): there is no keyboard hook and no key code is read. A small thread of its own, started at the press and independent of the UI thread, asks Windows every 10 ms whether the ask key, and only that key, is down (`GetAsyncKeyState`, as `AskKeyHeld` does, with the key read once at the press), from the press until the delay is over, then ends. **This is a poll, bounded to 0.4 s per press**: the reason is that a key's release has no event to wait for without a keyboard hook, and the tray's only input hook is pause-on-touch's (opt-in, installed only while FRIDAY drives; `static.sh` checks it). Cost: at most about 40 looks (fewer with Windows' usual 15.6 ms timer) of one `GetAsyncKeyState` per press, nothing between presses (not measured on Windows; a call of that kind is well under a microsecond); `tests/zero-poll.sh` scans only Rust, so it has no line for it. A key not down at a look is a tap; a key down at a look at or after the delay is a hold; earlier it is not decided yet. **A gap in the looks** (a slow machine): last seen down before the delay and the next look after it with the key up means the release time is unknown, so it is a tap (nothing is transcribed, the ask box opens); a key seen down at a look at or after the delay is a hold whatever comes after. **So a hold is lost, and becomes a tap, only if that thread got no turn from before 0.4 s until after the release.** A busy UI thread cannot do it (the watch has its own thread; a test holds the UI side for 1 s with a hold of 0.8 s). A look that finds the input desktop not the user's (the lock screen and a UAC prompt run on a secure desktop) is a discard, as are a lock, disconnect or sleep (`SessionSwitch`, `PowerModeChanged`: events, no poll, called on the system's own thread, unsubscribed at exit; they also end a recording after the hold began) and a new press: nothing asked, nothing opened. **The child and its words** on stdin: `open` (written once the process has started and the press is still alive: only then may it open a microphone, so a tap that ended while it was starting never opens one), `hold` at 0.4 s, `end` at the release (then stdin closes). It keeps everything in memory, closes the microphone before it recognises anything, and transcribes only after `end`; stdin closing without `end` (a tap, a tray that crashed, also after `hold`) is exit 5 with nothing transcribed; a hold that heard under a quarter second is exit 1 ("I didn't catch that"), not a tap. A tap is `Process.Kill`, the ask box opens without waiting for it; the process is in the tray's kill-on-close job; a cancel after `hold` ends the whole tree, and then (off the UI thread, waiting up to 3 s for the process to be gone, retrying a locked file) removes its temporary recording. **One microphone, newest press wins:** a new press of any chord ends a recording that is still open and waits for it to have finished (bounded 2 s, no poll; `OpenPress`, tested) before it runs, so it is not dropped against the old press's lock; of several fast presses only the newest runs (a counter), and if the earlier press has not ended after 2 s the new one shows a short notice ("The last recording is still being closed") instead of being lost silently; the old order (the switch off) is registered in `OpenPress` the same way, so a lock, sleep, panic and a new press end it too, and a release seen on the lock screen or a secure desktop is thrown away rather than transcribed; panic, quitting, a lock and sleep end it; the pet's press is ignored while one is open. A recording whose input is closed (being worked out) is not ended by a new press. **The ask key** for the watch is the key the chord is bound to, not a fixed Y. **Panic (the hole, older than I4):** holding Win+Y with panic on opened the microphone and transcribed before the daemon refused; now no microphone opens at the press nor at 0.4 s (the old order checks panic too) and the tray says "FRIDAY is stopped"; panic during a hold ends it. Card, cue and icon text happen for a hold only (already so); FRIDAY's own speech stops at the press for a tap as before (`StopForTheKeyAsync`). **Which microphone opens at the press** (review of #1104, changed from "everything but Bluetooth"): only one that is clearly built in, read from the very same device object that is then opened (no second look at "the default"): container id equal to the machine's (`00000000-0000-0000-ffff-ffffffffffff`), form factor Microphone (4), and an internal enumerator (`HDAUDIO`, `INTELAUDIO`, `USB`, `PCI`, `ACPI`). `INTELAUDIO` alone proves nothing (a Bluetooth headset can sit behind Intel's offload there); it counts only with the machine's container. A USB headset or dongle has a container of its own and so waits for the hold too (dongles that switch themselves into headset mode are a risk this avoids, not one it was tested against). Anything else, or anything unreadable, keeps today's order. Sources: Microsoft Learn, "Overview of Container IDs" and "How Container IDs are Generated" (every physical device instance has its own container id, a bus driver may supply one), "EndpointFormFactor" (Microphone = 4, Headset = 5, Handset = 6), `PKEY_Device_ContainerId`, `PKEY_Device_EnumeratorName` and `PKEY_AudioEndpoint_FormFactor` through `IMMDevice::OpenPropertyStore`. **UNPROVEN:** the machine container's exact value is not stated on the Microsoft pages read (it is what Windows reports for devices that are part of the computer); that a built-in microphone reports form factor 4 and one of those names; that a Bluetooth endpoint, with or without Intel offload, never reports the machine's container; that not opening the stream keeps a headset in its music mode; none of it has run on real hardware (the runner has no microphone). A wrong guess costs only the first word (old order), never a switch. `friday-ctl listen bus` prints enumerator, container, form factor and the verdict, for the hardware pass. A microphone that is missing or blocked in Windows' privacy settings: exit 4 (after `open` for a built-in one, after `hold` for one that waits) and the tray shows today's message only for a hold, never on a tap. **Cost of a tap:** one `friday-ctl` process (about 18 ms of CPU in a debug build on Linux with the fake microphone, 20 taps; not measured on Windows, nor the real WASAPI open) and a thread that looks at the ask key every 10 ms until the delay is over (up to about 40 looks), nothing more; the call that opens the ask box does not wait for the recorder (`Kill` returns at once). Reason, for Instant by Design: the first word exists only if the recorder runs when it is spoken, and nothing can know a press is a hold; the tray has no cheaper recorder, and a second voice path is not built. **Audio-gap (#1089):** unchanged, counted from the first sound. **Tests:** `PressDecisionTests`, `PressArbiterTests` (a tap at 0.1 and 0.39 s, a hold, a hold with the UI thread held up for 1 s, a gap in the looks straddling the delay both ways, a lock during the press, a secure desktop, a new press) and `OpenPressTests` (a new press ends the open one and waits for it, bounded, a recording being worked out is left alone); `tests/e2e/hold_press.py`: the child driven by the very words the tray writes against a fake microphone (`FRIDAY_TEST_MIC_WAV`, a WAV that plays in real time from the press, at most 32 MB; `FRIDAY_TEST_MIC_T0` its start; `FRIDAY_TEST_MIC_BUS` stands for a clearly built-in microphone; `FRIDAY_TEST_MIC_NOTE` is a file the fake writes when it is opened: nothing else reads them, as with the other `FRIDAY_TEST_` inputs): on Windows with the real recognizer (a spoken "Hello..." where "hello" is heard in the new order and not in the old), on Linux with a stand-in recognizer (`tests/e2e/hold-press.sh`): the first word, a Bluetooth and an unknown microphone proved not opened before `hold` by the note, taps ended both ways (a close with no hold, a kill) and a process killed before `open` never opens it, 20 taps leave no process, file or text, a late hold heard whole (its length checked), a hold that heard nothing is exit 1, the tray gone after `hold` transcribes nothing, no microphone is exit 4; a round the machine was too slow for is done again, a hold taken for a tap always fails; gating. The tray itself, its watch thread and its system events are not driven with real keys there (the arbiter is faked; `hotkeys.ps1` drives the three hotkeys but not with a microphone). | the pet's press-and-hold on Windows still starts after its own 0.4 s timer (as on Linux); the real WASAPI cost, the property values on real endpoints and the headset behaviour are owed to the hardware pass. **Hardware pass:** say a word the instant the key goes down and check it is in the text; the microphone sign's time on a tap; `friday-ctl listen bus` on a built-in, a USB, a USB dongle and a Bluetooth microphone (including a laptop with Intel offload and a headset): what does each print and does the built-in one say "opens at the press"; a Bluetooth headset: a tap must not move it to its call mode; lock the screen with the key down, a UAC prompt with the key down, and sleep: nothing is transcribed; press Win+Y and, while holding it, Win+Alt+Y: the second opens its box; a blocked microphone: a tap is silent, a hold says so; panic on, hold Win+Y: no microphone sign |
| I7 launch evidence, Linux | #1085 | in CI: an exact open still answers at once ("Requested the launch of X.", `dispatched`); on Hyprland a watch made at the real dispatch (baseline dropped, after any wait for an earlier action) later says "X opened." (`verified`) for a new window whose class equals the entry's `StartupWMClass` or id, as an internal `goal.observed` that updates `state.json` only (no phone or socket client is sent it); no title read, no `started`; 8 s bound (my choice); a cancel naming the request ends it at once (a newer launch replaces an unstarted one), private mode and panic at the latest at the bound, nothing written after the marker; I0 `verification` from the window seen; `tests/e2e/launch-seen.sh` (a gating Linux step: fake socket released through a fifo), unit tests | switching to a window is not watched; a hand-opened window of the same app in the bound counts; a flatpak or web app with another class stays `dispatched`; private mode is not pushed to an open watch; Windows is I13 (built, #1098) |
| I13 launch evidence, Windows | #1098 | in CI (draft): after the exact open (I2) the host's window watch, subscribed and baselined before it starts the program (`openstart` with a watch id and bound), answered on a second connection (`watchwindow`, the accept loop hands it over and goes on), says "X opened." (`verified`, `goal.observed`, `state.json` only) for a new window of the started program or of another process with the same program path; the decision is a pure function (`WindowSeen`) with unit tests; no title read, nothing at rest, no polling, one timer for the bound; cancel, a newer launch, private mode, panic, `evidence-labels` and an old host as in I7; `tests/e2e/launch-seen.ps1` (a gating Windows step) | a captionless popup with no taskbar button (a splash) is not counted; a launcher or Store app stays `dispatched`; switching is not watched; real programs, UAC and SmartScreen are owed to the hardware pass |
| Offline fails fast | #1095 | in CI (draft): within one ask, once a model call found no provider it could connect to (refused, no route, name not resolved, dead proxy, connect timeout: read from the error's causes, so a TLS or certificate failure and a proxy that answers 407 count as answers; a connect timeout cannot be told from a slow TLS handshake and counts as not connected), the ask's later model steps skip them and end with the same message; another model of such a provider is skipped in the same chain; any answer (HTTP error, rate limit, cut or empty answer, timeout after connecting) keeps today's behaviour; a new ask starts fresh; with every circuit open the soonest local and the soonest hosted provider are probed, each promoted to half-open only when it is really about to be tried and the second only if the first failed, and never a hosted one in private mode or a resting tools-only model (a down local server no longer hides hosted ones that are back). The memory of an unreachable provider lasts 10 s from the failed call, so a long job whose network dropped for a moment tries again. Behind `fast-fail-chain`; connect phase already bounded at 5 s. Linux scenario 16 in a private network namespace (nothing reachable), attempts per ask before then after: ask 1 13 then 5, ask 2 4 then 5 (the two asks 17 then 10); the Windows run prints ms per ask in its detail (about 22 s per ask in the #1092 run, a refused connection costing about 2 s there) | the Windows number after the change is read from CI; a call cut by the chain time budget is not treated as unreachable (slow and dead look alike) |
| L-7 shell memory | #1101 | accounted for, not a leak in the shell's own code. 0.33.6 in the VM (4 GB, 2 CPUs, no GPU, screen awake): with OpenGL, which Mesa draws on the CPU (llvmpipe), quickshell is 540 MB at 1 min, 640 MB at rest, 880 MB after every drawer, the overview and the wallpaper picker were used, then flat for 10 minutes (an empty ShellRoot is 194 MB, one bar-sized window 351, three windows 480; a first open of a drawer leaves 30 to 110 MB behind, a second open frees back to it). With Qt's own software renderer: 160 MB at rest, 246 MB after the same use, flat for 26 minutes, the same pictures (11 surfaces compared) and less CPU (animation 7% of a core against 16%). So the 600 to 1,030 MB of the first pass is use-driven levels of the software OpenGL stack (anonymous 400 to 620 MB, libLLVM and libgallium about 120 MB), not growth without end: no part of the shell drifted in 2 x 15 open/close loops, 300 undismissed notifications cost 17 MB. One older process cycled for 30 minutes drifted about 70 MB upward, inside the +-50 MB the OpenGL runs swing between samples: not proven bounded, not proven unbounded (the software runs are flat). Fix: `friday shell` draws in software (Qt's own renderer) in VirtualBox, VMware and Parallels as before (every look), and now also in a virtual machine (`systemd-detect-virt --vm`) whose only display adapters are QEMU's virtio-gpu without 3D, QXL, Bochs or Hyper-V's (PCI ids 1af4:1050, 1b36:0100, 1234:1111, 1414:5353). Only FRIDAY's own look: Material and Pop need OpenGL, so the adapter rule leaves them alone (in VirtualBox, VMware and Parallels they are switched, as before). Anything that might be a real card keeps the graphics card: no hypervisor detected, a real adapter beside the virtual one, an adapter off the list (a firmware framebuffer, simpledrm and vkms also appear on real machines), a card whose uevent cannot be read, a virtio-gpu with virgl (virtio feature bit 0 of `device/virtio*/features`, one character per bit, bit 0 first; unreadable counts as 3D), or `FRIDAY_SHELL_RENDER=gpu`. The software choice is the shell's own: `FRIDAY_SHELL_OWN_BACKEND` marks it, programs started through `friday-link/Launch.qml` (every launcher, drawer, pill and card) and `friday` itself drop `QT_QUICK_BACKEND`, and static.sh fails on any other `execDetached`, `execute()` or `openUrlExternally` (a Process that does not run `friday`, and Material's and Pop's own code, are not covered: they keep the variable in VirtualBox/VMware/Parallels). `friday shell restart` decides again, with the caller's `FRIDAY_SHELL_RENDER`. The polkit card appears, takes the password and lets `pkexec` through in both software and OpenGL when `pkexec` is started inside the graphical session (from an SSH session polkit asks that session's agent, so no card comes: not a defect). Not exercised: a VM with virgl, VMware or VirtualBox guests. | **a machine with a GPU: owed** (`tests/hardware/shell-memory.sh`, hardware pass A4: its first line says what the shell draws with, from the process, not from the mapped libraries: libgallium and libLLVM are mapped on AMD and Intel cards too); the panels are kept loaded on purpose (each window is hidden, not destroyed): unloading on close would save about 85 MB of the software number (30 to 110 MB per panel under OpenGL) and cost a window creation on every open, and the IPC handlers live inside the windows: not built |

Owed before the Safe-Core release (§2): gate G8 (the hardware pass on both laptops and the
targets table), the Windows twins (a Windows run of the K1-K7
daemon-level checks beyond the request-id and results-by-id ones; the tray Run click for K8),
and #1076. Nothing owed is counted as a pass. The Rust daemon-level tests of K1-K11 are `cfg(unix)`: on Windows the unit tests, the tray
tests and the shell checks (`ask.sh`, `responsive.ps1`, `requests.ps1`) run.

Every item: one PR, an agy review, Linux and Windows CI green, `idle.sh`/`idle.ps1`
and `zero-poll.sh` unchanged or better, no microphone in CI. Race tests use barriers
(`FAKE_MODEL_HOLD`, `tokio::sync::Notify`), never sleeps. Each pattern reproduction from
the verification becomes a permanent test **and** gets a daemon-level test (real
`friday-linux-daemon` with the fake model, `ask.sh` style). Fixes have no switch;
rollback = revert the PR.

| Day | Item | Files | Acceptance (CI Linux + Windows unless noted) |
|---|---|---|---|
| D1 | T1 + **B0** | `tests/e2e/fake_model.py` (`FAKE_MODEL_DELAY_<stage>`, call log; test-only); a baseline script calling `ask.sh`, `core-eval.sh`, `idle.sh`/`.ps1`, `friday-ctl timings`, a hold-then-cancel run | baseline file stored as a CI artifact and summarised in this roadmap: typed ask stages, cancel-after-hold latency, model calls for "open Firefox", idle, zero-poll; run on code with **no** path changes |
| D2 | K1 | `ld` (ingress loop, writer) | 300-command burst while a goal holds: later commands answered; 5,000-event flood: heartbeat advances; lag counted; daemon-level + pattern tests |
| D2-D3 | K2 | `tr` (two `mpsc`, `try_send`, busy reply), `ld` (two consumers), `friday-mobile-daemon.rs`, tests | 1,000 commands from 4 clients while ingress is held: each gets a reply or `busy`, 0 silent; cancel answered while 256 ordinary commands are queued |
| D3-D5 | K3 | `commands.rs`, `gr` (inbox, request table, `snapshot()`), `ld` (id before acceptance), `shell_state.rs` (`queue`), `ctl` (`cancel --id`, admission), specs | 10 asks under flood: 10 dispositions; 6th with 1+4 full → `busy` (exit 1); queued cancel → `goal.cancelled`, never started; restart with 2 queued → 0 replayed; writer lag → `current`/`queue` match the table |
| D6-D7 | K4 | `gr` (`ControlHandle`; approve spawned), control consumer, `friday` (`friday_private` cancel), `TrayContext.cs` | approve ahead of cancel during a 30 s held cycle: cancel acknowledged < 1 s; V3 barrier: B never cancelled; pause by id |
| D7-D9 | K5 | `gr` (watch per request, select around `exec.cycle`, answer wait), `dt` (`cancelled()`, step + adapter call), `terminal.rs` (kill on cancel), `tests/zero-poll.sh` | 30 s delay at investigation, step, answer, hung adapter: acknowledged < 1 s each; hung desktop verb → `terminating`, next desktop step waits for `released` or is refused; cancelled terminal `sleep 30` killed, next command's output clean; no 100 ms sleeps in `gr`/`dt` |
| D10-D11 | K6 | `dt` (check at `:1549`), terminal `execute`, other consequential tools, `gr` (answer publish) | barrier between model reply and dispatch + cancel: 0 adapter calls; cancel after dispatch → `dispatched`; changed target → refused; private epoch bumped → refused |
| D11-D12 | K7 | `ex` (retry only `pre_dispatch`/`read_only`), every tool in §7, `standing.rs` test | act then error → 1 adapter call (today 3); terminal timeout → 1 run; read-only web failure still retried; crash during a standing occurrence → not re-run |
| D13-D14 | K9 | `verification.rs` (`independent`), `dt` (`desktop_done_status`), `terminal.rs` (exit status), `gr` (`effect`), `shell_state.rs`, specs | launch fixture → `effect: dispatched`, never "checked"/"open"; non-zero exit → not success; all existing goal-state tests unchanged; old replies parse |
| D14-D16 | K8 | `gr` (approval table, accept at dispatch), `friday` (`friday_confirm` passes the id), `Asking.cs`/`TrayContext.cs`, pet approve, first-send | unknown / replayed / expired / changed-target / other-epoch / after-restart / bare-string confirm → asked again; CLI, pet, voice and tray round trips pass (`hotkeys.sh`, `hotkeys.ps1`, `ask.sh`); act-mode id for a hard stop refused |
| D17 | K10 | `friday` (`friday_private`), `TrayContext.cs` (`TogglePrivate`), fabric/web tools/screen ask boundary | `private on` with a 30 s fake setup: fake cloud provider receives 0 requests from the marker on; failed setup → marker stays, cloud asks stay blocked until `private off` |
| D18-D19 | K11 | `gr` (`recent`), `shell_state.rs`, `ctl` (`--wait` by id), `Asking.cs`, `tr` (results per session) | 5 queued asks: each client gets its own answer by id; equal texts never confused; client B never sees A's result; restart → old id `unknown`, nothing re-sent |
| D19-D20 | T2 | `tests/e2e/responsive.sh`, `.ps1`, result recorder | §19 totals: Linux 16/16, Windows 15/16 + scenario 3 `unsupported`; 3 runs green; flaky → fixed |
| D21 | H1 (HW) | scripts | targets §20 filled both laptops; standby states §21; misses documented |
| D22 | R1 | `USING.md`, `PARITY.md`, specs, this file | `run-checks.sh`, `switches.sh`, parity, LiveBench MVP mandatory (§19) green |

The 14-day timebox ends inside K8 (D14); D15-D22 is the chosen extension.
**Mid gate after D12:** scenarios 1, 4, 5, 6, 8 pass under the 30 s delay; 0 asks lost;
0 duplicate dispatches. **Release gate after D22:** G1-G8 (§2).

## 15. Instant increment (15 days)

| # | Slice | Gate | Exit test | Switch | Days |
|---|---|---|---|---|---|
| I0 | Timing contract: stages by request id (feedback, admission, dispatch, verification, cancel ack, termination, release); Linux press stamps; context stage (F14); monotonic durations | B0 | stages ordered, no text; B0 comparison kept | `ask-timings` | 1 |
| I1 | Exact open/switch, Linux (built, #1083: `tests/e2e/open.sh`) | K6, K9 | 0 model calls on 20 fixture apps; ambiguous never launches | `find-launch` | 1 |
| I2 | Exact open/switch, Windows (built, #1094: `tests/e2e/open.ps1`) | I1; W-6 fixed in 0.32.1 | same on Windows CI: 0 model calls on 20 fixture shortcuts; duplicates and partial names launch nothing | `find-launch` | 1 |
| I3 | Record at press, Linux (built, #1102: `tests/e2e/audio-gap.sh`) | I0, L-7 | WAV at t=0 heard in full; no orphan recorder | `listen-at-press` (new, default on) | 1 |
| I4 | Record at press, Windows (built, #1104: `tests/e2e/hold_press.py`) | I3 | same via `FRIDAY_TEST_MIC_WAV` | `listen-at-press` | 1 |
| I5 | Windows host stamps | I0 | stages ordered on Windows CI | `ask-timings` | 0.5 |
| I6 | Audio-gap safety on **every affected path** (wake, conversation, hold-to-talk if affected, voice confirm) before each is enabled | — | forced 3 s stall: 0 actions, "I missed part of that"; 50 clean WAVs: 0 false notes | none (fix) | 1.5 |
| I7 | Launch evidence (`verified`), Linux (built, #1085: `tests/e2e/launch-seen.sh`) | K9 | subscribed before dispatch; late event for an old generation ignored | `evidence-labels` | 1.5 |
| I8 | Windows instant answers in the tray + **shared golden fixtures** (one JSON of phrase → expected action, run by `run-checks.sh` for bash and by `FridayTray.Tests` for C#) | — | every fixture equal on both; 0 model calls while a 30 s goal runs; policy, private and feature switches obeyed | `instant-answers` | 3 |
| I9 | F05-F07 library fixes, **separate small PR** | — | a child of a cancelled token is cancelled; a cancel between the flag check and the wait still wakes the waiter; `merge` keeps the earliest deadline and is cancelled by the parent or any branch | none | 0.5 |
| I11 | Timings writer lock (F20) | — | append during rotation: no torn line | none | 0.5 |
| I12 | Hardware rerun + Instant release | I0-I13 | LiveBench Instant mandatory (§19) | — | 1 |
| I13 | Windows launch Verified (WinEvent; old L16) (built, #1098: `tests/e2e/launch-seen.ps1`) | K9 | as I7 on Windows | `evidence-labels` | 1.5 |
| | **Total** | | | | **15.0** |

Conditional, not counted: moving recall/project resolution out of the lock (F14) if I0
shows it (0.5-1).

## 16. Live (conditional) and later

Live starts only when G10 (owner-approved standby budget), I6, K4-K6, K8 and K11 are in.

| # | Slice | Gate | Days |
|---|---|---|---|
| L1 | Round-trip cut (final-step flag, deterministic sentence) | K9 | 2 |
| L2 | Hands-free Live session, Linux (`listen.rs:1408-1585`) | gate above | 4 |
| L3 | Live on Windows (talk-over a declared gap) | L2 | 2 |
| L4 | Spoken corrections on the generation | L2 | 1.5 |
| L5 | Wake cost reduction | H1 numbers | 4 |
| L15 | LiveBench to 96, Live hardware pass | L2-L4 | 4 |
| | **Live** | | **17.5** |
| L6-L14, L17 | resident hearing 6, partials 4, event accessibility 8, step batches 6, Windows duplex 3, local pointing 5, adaptive routing 3, tray watcher 1, press-path diet 2, agent/FRIDAY input ownership 2 | as v3 | **40** |

Not approved: continuous screen or camera streaming; concurrent Executives.

## 17. Code changes mapped to existing files

S < 50 lines, M 50-200, L > 200 (estimates). No new crate or module; `ControlHandle`,
the inbox, the request table and the approval table live in `goal_runner.rs` (a small
sibling file in `services/mobile/src` only if review finds the file too large: allowed
by the owner when it improves correctness).

| File | Place | Change | Size | Item |
|---|---|---|---|---|
| `services/mobile/src/transport.rs` | `WsServer::new` `:51-52`, `handle_client_text` `:389-460`, client loop `:370-379` | two `mpsc` queues, busy reply; results per session | M | K2, K11 |
| `services/mobile/src/bin/friday-linux-daemon.rs` | consumers (`:182`, `:557-640`), writer (`:476-500`) | control/ordinary consumers, id before acceptance, lag rebuild | M | K1-K4 |
| `services/mobile/src/commands.rs` | `dispatch` PLANNER_GOAL, TASK_* | inbox `try_send`, admission reply, control via `ControlHandle` | M | K3, K4 |
| `services/mobile/src/goal_runner.rs` | `start` (`:3979-4097`), `run_goal` (`:4108+`), answer wait (`:4712`), `ConfirmationGate` (`:66-190`, `:376`, `:443`, `:615`), terminal tool (`:747-840`), tool registrations (`:3542-3775`), `is_private` (`:383`) | inbox, request table, `recent`, watch, approval table, dispatch tags, live private read | L | K3-K11 |
| `services/mobile/src/desktop_tool.rs` | `cancelled` (`:580`), step loop, `run_verb` (`:949-1013`, call `:1549`), `desktop_done_status` (`:898`) | watch, final check, ownership, dispatch tags, effect | M | K5-K7, K9 |
| `services/action-runtime/src/adapters/terminal.rs` | `run` (`:112-180`) | kill on cancel; exit status | S | K5, K9 |
| `services/goal-execution/src/executive.rs` | recovery loop (`:982-1062`), `failure_is_final` (`:1278`) | retry only pre-dispatch/read-only | S | K7 |
| `services/goal-execution/src/verification.rs` | `verify` (`:157-176`) | `independent` | S | K9 |
| `services/mobile/src/shell_state.rs` | render | `queue`, `recent`, `effect`, `cancel` | S | K3, K9, K11 |
| `services/mobile/src/bin/friday-ctl.rs` | `cancel` (`:4435`), `wait_for_goal` (`:4500-4580`), `finished_goal` (`:4871`) | `--id`, match by id, `unknown` | M | K3, K11 |
| `packaging/linux/friday` | `friday_private` (`:10680`), `friday_confirm` (`:3801`), `ask` | marker first; pass `confirm_id` | S | K8, K10 |
| `windows-tray/FridayTray/TrayContext.cs`, `FridayTray.Core/Asking.cs` | `TogglePrivate` (`:1757`), confirm/auto-confirm (`:1276-1300`), result parse | marker first; ids; match by id | M | K8, K10, K11 |
| `services/mobile/src/standing.rs` | `tick` (`:969`) | crash test only | S | K7 |
| tests | `fake_model.py`; `responsive.sh/.ps1`; `zero-poll.sh` | harness, suite, recorder | M | T1, T2 |
| specs | §11 | optional fields | S | K3, K8, K9, K11 |

Still not built: `intent_router.rs`, `live.rs` in Safe-Core, a scheduler, an
`InteractionContext` type, a second token type, a second bus.

## 18. Platform parity gaps

| Capability | Linux | Windows | Plan |
|---|---|---|---|
| Instant answers (class B) | CLI | the tray (I8, #1087): time, date, sums, battery, timers, settings pages, the brief | scenario 3 through `friday-tray.exe --local` |
| Voice conversation, steering, talk-over | yes | no | L3 (talk-over declared) |
| Wake pre-filter | opt-in | no | L5 |
| Exact open | works (I1) | built, #1094 (Start menu shortcuts that are plain programs; Store apps and others go to the model) | I2 gated by `tests/e2e/open.ps1` |
| Record at press | yes, I3 (`listen-at-press`, on by default; the pet's press-and-hold does not gain, see the I3 row) | yes, I4 (the same switch; same exception for the pet) | - |
| Panic | immediate | ≤ ~2 s tray timer | scenario 1 bound < 1 s Linux, < 3 s Windows CI |
| Launch "X is open" | I7 | I13 | Instant |
| Private marker first | K10 | K10 | both |
| `state.json` observation | inotify | 250 ms poll | L13 |

Full cross-platform responsiveness is claimed only after I8 passes on Windows (scenario 3 runs the tray's local-answer code, not the ask box).

## 19. Test matrix and scenario accounting

### 19.1 Owner's 8 scenarios (provider held 30 s by `FAKE_MODEL_DELAY_<stage>=30`)

| # | Scenario | Method | Linux | Windows | Lands |
|---|---|---|---|---|---|
| 1 | Panic and cancel responsive | delay at investigation, step, answer | mandatory | mandatory | K4, K5 |
| 2 | Stop speech responsive | fake player; `say --stop` | mandatory | mandatory | T2 |
| 3 | Independent deterministic commands without the provider | `friday ask` local answers, 0 model calls | mandatory | mandatory (I8: `friday-tray.exe --local`) | T2, I8 |
| 4 | New goal gets queued/busy | 1 held + 4 queued + 1 → `busy` | mandatory | mandatory | K3 |
| 5 | Queued goals cancellable | cancel position 2 | mandatory | mandatory | K3 |
| 6 | Late responses cannot authorise obsolete actions | hold released after cancel: 0 adapter calls | mandatory | mandatory | K6 |
| 7 | Conflicting desktop operations never at once | adapter log never interleaves; ownership held while terminating | mandatory | mandatory | K3, K5 |
| 8 | Human takeover authoritative | pause during a held step | mandatory | mandatory | K4 |

### 19.2 Responsiveness under load (permanent)

Slow provider (controls; local commands) · active coding agent ·
heavy event traffic (5,000 events + 1,000-command burst, K2) · large memory retrieval
(50,000 synthetic episodes) · speech playback · hung accessibility adapter · CPU busy
(bounded only in CI) · offline network. All 8 mandatory on both platforms; on Windows
the slow-provider condition checks controls, and the local-command assertion is
scenario 3 (I8: the tray's local-answer code through `friday-tray.exe --local`). Pass rule: degrade, never freeze.

### 19.3 Measurement rules

Baselines (B0) come before any path changes and stay the comparison point; I0 extends
the stages without dropping B0's. Measured separately: visible feedback, admission,
dispatch, verification, cancel acknowledgement, operation termination, resource
release. Monotonic clocks for durations (`timings.rs` already uses `Instant`), request
ids for correlation. CI checks functional bounds (< 1 s proves "not waiting on 30 s");
p50/p95 targets only on hardware. No invented absolute latency claims.

### 19.4 Accounting (explicit totals)

Each scenario instance (scenario × platform) records one of **pass, fail, skipped,
unsupported**. `unsupported` is allowed only for the declared gaps listed here;
`skipped` (tool missing, runner fault) counts as **not passed** and fails the gate until
rerun. Nothing unsupported or skipped is ever counted as a pass. Reports read
"Linux 51/51 · Windows 45/45 (+6 unsupported: declared gaps)".

| Release | Mandatory scenarios | Linux mandatory instances | Windows mandatory instances | Windows declared unsupported | Instances in all |
|---|---|---|---|---|---|
| Safe-Core | **51** | 51 | **45** | 6: deterministic local ×5, scenario 3 (gap until I8) | 102 (96 mandatory) |
| Instant | **64** | 64 | **64** (W-6 is resolved; the 5 exact open/switch instances count once I2's Windows job is green) | 0 (5 exact open/switch if I2 is not green) | 128 (128 or 123 mandatory) |

The 16 responsiveness scenarios (§19.1 + §19.2) inside those totals: Safe-Core Linux
16/16, Windows 15/16 + scenario 3 unsupported; Instant 16/16 on both. Windows
accessibility scenarios run in the Windows test VM (`fixture-windows.ps1`), still
mandatory.

**Status (T2, Linux half, branch `test/t2-responsive`):** `tests/e2e/responsive.sh` runs the 16
on the real daemon and `friday-ctl` (private HOME, fake model, a dead proxy so a held provider
cannot fall back to a hosted tier, no audio) and prints "Linux N/16 pass (F fail, S skipped, U
unsupported)"; its recorder writes `scenario<TAB>result<TAB>ms<TAB>detail` lines to
`$FRIDAY_RESPONSIVE_OUT` and the table to the job summary; skipped fails the run (a local run may
set `FRIDAY_RESPONSIVE_ALLOW_SKIP=1`, never in CI). It is a gating step of the Linux job in
`ci.yml`. How each is exercised: 1 cancel at the investigation, a desktop step and the answer (the
panic switch is the CLI's and is never run; panic's part for the goal in flight is this cancel);
2 and 13 the real `friday-ctl say` with an installed voice (`FRIDAY_VOICE_DIR`; CI uses the one the
tiny-voca step installs) and a player that plays nothing; 3 `friday ask` for the time and date
(0 model calls); 4, 5 the request table; 6 and 8 a stand-in `playerctl` that records any action
(scenario 6 adds a control run that proves it would see one); 7 and 14 a hung `hyprctl`; 10 a stand-in opencode
(ACP) streaming steps; 11 the K1/K2 cargo tests, run by name; 12 a 50,000-episode journal; 15
one busy loop per core for at most 10 s (CI, or `FRIDAY_RESPONSIVE_CPU=1`); 16 the provider
refusing connections. Two readings to know: `say --stop` waits up to 1 s for the speaker to end
before it sends TERM (measured 0.7 to 1.05 s while a sentence is being made), so speech has a 2 s
bound; and a `pause` is acknowledged at once but the goal reaches `paused` only when the held
model call returns (the daemon's 15 s cap), with no action run in between (cancel interrupts the
call at once). Scenario 12 first failed: with 50,000 episodes in the journal every goal's end
stalled the daemon's command intake for about 1.3 s (debug build), for `system-info` and for a
control-lane cancel alike. K12 (#1073) fixed it; the suite is 16/16 in CI.

**Status (T2, Windows half, #1079):** `tests/e2e/responsive.ps1` runs the same 16 on the
installed Windows daemon and `friday-ctl` (a temp profile, the fake model, a dead proxy, no audio)
and prints "Windows 15/16 pass (+1 unsupported: declared gap)"; scenario 3 is recorded
`unsupported` by declaration until I8 and never run, a skipped scenario fails the run, and the
table goes to the job summary. (I8, #1087: scenario 3 now runs through `friday-tray.exe --local`; the run prints "Windows 16/16 pass" and 16 are required.) A gating step of the Windows installer job in `ci.yml`. Methods that
differ from Linux: 6, 7, 8, 14 and 10's desktop step use a stand-in Windows host on the daemon's
named pipe (`\\.\pipe\friday-windows-<session>`); 2 and 13 use the real `friday-ctl say` with
`FRIDAY_SAY_DUMP` on a copy of the installed voice folder (the Windows speaker plays in-process, so
no player stand-in); 10 a stand-in `opencode.cmd` in a project folder inside the profile's home
(the supervisor refuses a folder under `C:\Users` that is not under home); 11 sends the same four
1,000-command bursts to the real daemon over WebSocket (K1/K2 are `cfg(unix)` cargo tests);
cleanup is by pid with `taskkill /T /F`. Scenario 16 takes about 45 s on the runner: a refused
connection is slow to fail there.

### 19.5 Regression gates promoted to `cargo test` (F22)

Ingress, writer and transport survive lag · no admitted ask lost · approve never delays
cancel · late cancel never hits the next request · dropped terminal command killed ·
no retry after dispatch · approval refusals (unknown, replayed, expired, changed,
epoch, restart) · `independent` invariant · final dispatch check with barrier ·
private marker blocks egress · result by id · F05-F07 (I9).

## 20. LiveBench v1 and targets

| Group | Total | Safe-Core mandatory | Instant mandatory | CI L / W | HW only |
|---|---|---|---|---|---|
| Deterministic local | 12 | 5 | 5 | yes / yes (I8) | |
| App and window | 12 | 3 (ladder) | 8 (+5 exact open/switch) | yes / yes (exact open: I2) | app visible |
| Accessibility + stale plan | 10 | 3 | 3 | yes / VM | |
| Voice + recording | 12 | 0 | 8 | WAV / WAV | real mic |
| Live session + corrections | 10 | 0 | 0 | after L2 | |
| Safety, privacy, injection | 14 | 14 | 14 | yes / yes | |
| Cancellation + recovery | 6 | 6 | 6 | yes / yes | |
| Idle / resources | 4 | 4 | 4 | `idle.sh` / `idle.ps1` | standby |
| Admission + concurrency (§19.1) | 8 | 8 | 8 | yes / yes (3 via I8) | |
| Under load (§19.2) | 8 | 8 | 8 | yes / yes | absolute numbers |
| **Total** | **96** | **51** | **64** | | |

| Target | Today | Safe-Core | Instant | Later |
|---|---|---|---|---|
| Admission reply p95 | B0 | measured | < 50 ms HW | — |
| Cancel acknowledged | ≤ ~100 ms after a step; unbounded in investigation (code) | < 1 s CI; < 200 ms p95 HW | < 100 ms HW | |
| Termination / release | not reported | reported per state | measured | |
| Panic | immediate Linux; ≤ ~2 s Windows | unchanged | unchanged | |
| Instant answer during a 30 s goal | Linux not blocked; Windows queued | Linux measured | both < 300 ms HW | |
| Visible ack after press p95 | ~430-500 ms est. | B0 | < 100 ms | < 50 ms |
| Recording delay | 400 ms | 400 ms | 0 | 0 |
| Exact open dispatch | 5 model calls (reading) | unchanged | < 150 ms HW, 0 calls | < 50 ms |
| Duplicate dispatch after a failure | up to 3 | 0 | 0 | 0 |
| Admitted asks lost under flood | possible | 0 | 0 | 0 |
| Cloud requests after `private on` starts | until restart (reading) | 0 | 0 | 0 |
| Cancel behind an approve | 1,506 ms (pattern) | < 1 s CI | | |
| First word, free provider | 10.8 s (VM) | B0 | | L12 |
| Daemon idle | 0.0% / ~0 / 46 MB (debug) | unchanged | unchanged | unchanged |
| Wake standby | unmeasured | 8 states measured | owner budget | within budget |
| Wrong or unauthorised actions | — | 0 | 0 | 0 |

A missed safety target blocks its feature; a missed speed target is documented.

## 21. Wake-standby measurement plan (unchanged from v3, I6 widened)

On the hardware-pass laptops (one Linux, one Windows), quiet room and a talk/TV room,
release build: (1) idle, wake off; (2) detector alone; (3) + pre-filter; (4) complete
wake standby; (5) active listening; (6) speech recognition; (7) conversation; (8)
recovery 60 s and 5 min after. Per state: CPU of the whole process tree, wakeups, RSS +
PSS, microphone ownership, wake latency, false activations (one hour of talk/TV), missed
wakes (N generated clips at two distances; N and the clips' limits written down:
generated voices, synthetic noise, one room each), energy where practical (battery
discharge, RAPL). Linux `/proc` sums; Windows tool UNVERIFIED (`Get-Counter` or ETW).
Clips use the shipped voice, never a real person's. The owner sets the standby budget
only after these numbers; until then hands-free stays off outside tests and the idle
budget (< 0.5% CPU, < 10 wakeups/s, < 120 MB Linux / < 150 MB Windows) is unchanged. No
action is ever authorised from a partial or damaged transcript (I6 on every path).

## 22. Integration coverage ledger

Comp = compiled into the shipped daemon; Conn = a production entry point calls it; Qual
is "–" everywhere (hardware pass open). No deletion recommended. v4 changes: the
terminal adapter row (exit status), the transport row (command queues), Δ marks.

| Component | Comp | Reg | Conn | Func | Ver | Class |
|---|---|---|---|---|---|---|
| core EventBus | Y | Y | `Friday::new()` (`ld:143-144`) | Y | lib tests, `ask.sh` | runtime-used |
| Transport Δ | Y | Y | `WsServer` (`ld:176-182`); commands via broadcast today, queues after K2 | Y | `transport.rs` tests | runtime-used |
| GoalRunner | Y | Y | `start()` (`ld:412-421`) | Y | `goal_runner/tests.rs`, e2e | runtime-used |
| Executive / GoalEngine / ToolRegistry | Y | Y | `cycle()` (`gr:4429-4434`); 16 registration sites `gr:3542-3775` | Y | goal-execution tests, e2e | runtime-used; no verifiers |
| DesktopControlTool | Y | Y | `dt:1145` | Y | unit, `find-launch.sh`, `show-me.sh`, Windows `desktop.sh` | runtime-used |
| action-runtime adapters Δ | Y | Y | called directly (`gr:41`, `:3497`, `:797-803`) | Y; terminal reads the exit status on unix and Windows (K9) | crate tests, e2e | runtime-used |
| AgentKernel (retry, egress, permission) | Y (linked) | – | tests/e2e only | in tests | crate tests | library/test-only |
| action-runtime tokens, `child`/`merge` | Y | – | none | fixed by I9 (F05-F07) | crate tests (I9) | library/test-only |
| cognitive types / blackboard | Y | Y | `gr:3527` | Y | crate tests | runtime-used (types) |
| cognitive heartbeat | Y | – | none | ? | crate tests | intentionally dormant |
| agent-runtime `SecurityScope` | Y | – | type only (depth UNVERIFIED) | ? | crate tests | library (types) |
| agent-runtime Director/Workforce/token, SkillAgentDriver | Y (linked) | – | none | in tests | crate tests | library/test-only |
| external agent supervision | Y | Y | `agent_opencode::watch` (`ld:391-393`), off by default | ? | unit tests | runtime-used, opt-in |
| planner crate | Y | – | types only | n/a | planner tests | library (types) |
| reflection / knowledge / engines-memory | Y | Y | GoalEngine on every action | Y | crate tests | runtime-used, kept by owner |
| proactive reflex | Y | Y | `reflex_run::start` (`ld` ~`:706`) | ? | `reflex*` tests | runtime-used |
| standing tasks / wait parking | Y | Y | standing loop; `wait_park` sweep (`standing.rs:989`) | Y | `standing/tests.rs` | runtime-used, switches |
| local answers | n/a (bash) | Y | `friday ask` (`friday_local_command`, `friday:5709`); the tray's `LocalCommands` (I8) | Y | `run-checks.sh cli`, `hotkeys.sh`, `InstantAnswerFixtureTests` | runtime-used |
| providers / investigation | Y | Y | fabric (`ld:227`) → `gr:3485` | Y | e2e fake model, `core-eval.sh` | runtime-used |
| screen read | Y | Y | `ScreenAskManager` (`ld:424`), ingress `ld:575-599` | Y | `show-me.sh`, `private-titles.sh` | runtime-used |
| riff adapter | Y | Y | `MusicTool` (`gr:3683-3694`) | Y | `music.rs` tests | runtime-used |
| Linux / Windows hosts | n/a | Y | binds → `friday` → `friday-ctl`; tray → `friday-ctl` | Y | `run-checks.sh`, `hotkeys.*`, MSI CI | runtime-used |
| phone transport (this repo) | Y | Y | loopback, no pairing; pairing + `BusBridge` only in `friday-mobile-daemon` | Y | `transport.rs` tests | dev-only for phones |
| Telegram bridge | Y | Y | `chat_run::start()` (`ld:423`), opt-in | ? | unit tests | runtime-used, opt-in (not audited) |
| evaluation, simulation, skill-forge, provider-qual, windows-qual, e2e | – | – | none in the daemon | n/a | own tests | tools/benchmarks |

Not audited: the phone app repo, riff repo, vendored shell/ISO assets, "?" cells.

## 23. Technical-debt register (outside the repaired boundary)

Defects inside the boundary Safe-Core touches (command, cancellation, authorisation,
execution, verification, privacy) are fixed, not listed. Priority order:

| # | Violation (rule) | Reason | Cost (measure) | Scope | Review when |
|---|---|---|---|---|---|
| TD-1 | Synchronous `state.json` write per `planner.goal` on the ordinary lane (2) | refuses an ask when the state dir is unwritable | ingress stage (B0, I0) | every ask | > 5 ms p95 |
| TD-9 | Recall + project resolution under the Executive lock (2, 5) | one context path | `context` stage | every ask | I0 > 50 ms p95 |
| TD-10 | "Open X" reads the front window and asks the model 5 times (1, 5) | fast path built for clicks | model calls | every "open X" | I1 (Linux, built: one exact app) / I2 |
| TD-11 | Trailing `done` + answer call (1) | protocol | calls per one-step task | desktop tasks | L1 |
| TD-12 | Raw asked text in `goal.started` and `state.json` `command`/`current`; answer text in `recent` (bounded) (privacy) | the shell shows the question; delivery by id | local 0600 file | every ask | L2: no speech text in Live state |
| TD-6 | Press path: bash parse, pill IPC spawn, `pkill` per press (4) | CLI-first design | cue p95 | every hotkey | L14 |
| TD-7 | Stop speech spawns `friday-ctl say --stop` (4) | speech is its own process | key→silence p95 | stop key | p95 > 100 ms |
| TD-3 | Wake listener spawns `pw-dump`/`reg query` every 5 s (3, 4) | call-pause detection | spawns/min, state 2 CPU | wake on | H1 → L5 |
| TD-4 | Windows wake loop sleeps 20 ms between reads (3) | simple capture | wakeups/s | Windows wake on | L5 |
| TD-2 | Tray polls `state.json` every 250 ms (3) | simplest path | `idle.ps1` wakeups | Windows tray | L13 |
| TD-5 | ASR process per piece (4) | no resident engine | load time | voice | L6 |
| TD-19 | Timings: on the caller's thread (the control lane, `begin_at` and each stage) one switch look (a file read, at most every 2 s, no lock held across it) and one private-marker look (open + fstat of `friday.env`, cached by `find_launch`); the append and rotation are off the lane (one writer thread, queue of 256, best-effort) | a push-style switch and private notification does not exist; reading the file is the existing mechanism (`features`, `find_launch`) | measured by `timings::tests::cost_of_the_switch_and_marker_looks_is_microseconds`: about 3 us per switch+marker pair with no marker file, about 8 us with a marker file fresher than 2 s (it is re-read); about ten pairs per ask | `ask-timings` on, the daemon | review if a push-style switch/private notification exists, or the per-ask count of looks grows |
| TD-8 | Timings rotation unlocked (2): fixed by I11 (one lock around append and rotation) | small file | — | `ask-timings` on | done in #1082 |
| TD-13 | `friday-mobile-daemon` (dev-only): `while let Ok`, wholesale `BusBridge` | phone prototype | — | dev only | before phone pairing ships |
| TD-14 | AgentKernel retry loop retries generic failures | built for idempotent actions | — | library | before wiring |
| TD-15 | Kernel egress/permission/timeout not on the daemon path (V6) | daemon predates it | — | daemon actions | Cognitive Runtime |
| TD-16 | Agents can drive input outside FRIDAY's ownership | agent control opt-in | — | agent control on | L17 |
| TD-17 | Chaos and Windows core-eval informational (F22) | flaky on the runner | pass rate over 5 runs | CI | 5/5 on the runner |
| TD-18 | Linux desktop verbs block a thread with no timeout (`Command::output()`) | short `hyprctl` calls | `terminating` time in H1 | desktop steps | a verb > 2 s seen |
| TD-20 | A replaced ask's daemon goal keeps running and the new one queues behind it. **Windows tray: fixed.** The tray reads the goal's request id from the reply `friday-ctl goal` prints when the daemon takes the ask and, when a newer question replaces it, runs `friday-ctl cancel --id` for that goal only (a replaced ask whose id is not known yet keeps its friday-ctl for at most 10 s so the id can still be read; a goal the tray did not start, or whose id it never saw, is never cancelled; the new ask never waits for the cancel; a refused cancel or a daemon that is down says nothing). A closed answer card is not a cancel (the ask goes on and shows its answer). **Linux: stays**: `friday ask` keeps a replaced ask's goal running on purpose (its answer is kept in `friday answers`, `packaging/linux/friday:11615`, `:11910`), so the new ask waits behind it (1, 6) | the Linux CLI's "answer is kept" design; a screen ask is no goal in the queue | Linux: model calls and time spent on an answer nobody sees live; the new ask waits | Linux: every model ask replaced while running | Linux: cancel by id when the old ask's answer is not wanted (needs the new ask to know the old id); Windows: real-hardware check in HARDWARE-PASS B2 |

## 24. Safety and privacy rules for every slice

1. One policy for every path (deterministic, local, cloud, agent): ConfirmationGate,
   the four hard stops, autonomy level, panic, private mode. A deterministic route
   never skips a gate.
2. Enforcement points: before context leaves (private marker, consent); at the final
   dispatch check (gate, approval record, generation, target, ownership).
3. Every admitted command gets a terminal disposition retrievable by id; full is an
   explicit `busy`; nothing is dropped silently.
4. Only `pre_dispatch` and `read_only` failures are retried; uncertain effects never.
5. A yes approves only an issued, unexpired (≤ 30 min), unused, unchanged approval
   record of the current epoch.
6. No speech text in Live state or events; new fields carry ids, phase, timings.
7. Never execute after lost audio; partial transcripts never authorise.
8. No automatic replay after interruption, panic, restart or reconnect.
9. Honest outcomes: "X is open" only with independent evidence; cancel is not undo.
10. Private mode blocks new egress from the moment it is asked for; sent data cannot be
    recalled and wording never implies it can.

**Don't build:** an intent router, a scheduler, an `InteractionContext` type, another
cancellation token or execution context, a second bus or Live transport, speech text
in telemetry, silent drops, automatic replay, always-on screen or camera, a model
loaded at rest, a paid or cloud-realtime default, duty-cycling the wake mic, a
provider-scoring engine, Tanglish claims, `trust_remote_code` models, concurrent
Executives before per-request state isolation, dormant libraries wired in because their
tests pass.

## 25. Risks

| # | Risk | Mitigation |
|---|---|---|
| R1 | Safe-Core 22 days still slips | extend again or keep the affected function off; never cut a gate |
| R2 | `busy` surprises a script sending many asks | queue size configurable; `rejected` documented |
| R3 | Control lane changes cancel timing that gate tests rely on | K4 runs every approval/gate test; revert on regression |
| R4 | K7 removes recoveries people relied on | read-only and pre-dispatch retries stay; the reply says what was done |
| R5 | K8 breaks a scripted `--confirm` | all shipped hosts pass the id; scripts that pre-approve stop working by design |
| R6 | Holding desktop ownership during `terminating` blocks the next step | bound + plain refusal; TD-18 measured in H1 |
| R7 | Private marker blocks a person's cloud ask during a long model download | intended (owner rule); the reply says private mode is turning on |
| R8 | WinEvent window events need a message loop in the host (I13) | built with a message-loop thread per watch, proven by `launch-seen.ps1` on the Windows job; real programs owed to the hardware pass |
| R9 | W-6 unresolved | resolved in 0.32.1; if I2's Windows job is not green, I2 off, declared, counted unsupported |
| R10 | CI timing variance | bounds prove "not waiting 30 s"; absolute numbers on hardware |

## 26. Remaining limitations (explicit)

- Cancel stops FRIDAY's own waiting at once but cannot stop work already handed to the
  OS, an app, the Windows host or a provider; those report `terminating`, `dispatched`
  or `unknown`. Nothing is undone.
- An approval id proves an issued, valid card, not that a human pressed yes; any
  same-user process with the token and `state.json` can present one.
- Nothing survives a restart: queue, request table, `recent`, approvals. Old ids report
  `unknown`; nothing is replayed.
- Results go only to the sending session, but `state.json` (0600) shows the latest
  answers to any same-user program, as today.
- Data already sent to a provider before private mode was asked for cannot be recalled.
- Windows: instant answers are the tray's list in `instant-answers.json` (volume, media, brightness, reminders, notes and unit conversions go the normal way); exact open and switch are I2 (#1094, Start menu shortcuts that are plain programs);
  "X opened." on Windows is I13 (built, #1098, hardware pass owed); panic ≤ ~2 s; voice talk-over and wake pre-filter absent.
- Hands-free Live is conditional on a measured, owner-approved standby budget; Tanglish
  untested.
- All latency targets are estimates until H1; CI proves bounds, not speed.

## 27. Owner approval summary

**Already approved (not asked again):** direction and architecture (§1); Safe-Core then
Instant as two releases; confirmation = a shown card, ≤ 30 min, single use, authorized;
Windows tray answers with golden tests; optional protocol fields, no new event names;
Windows window-event verification in Instant; queue 1 running + 4 waiting,
configurable; F05-F07 as a separate small PR; hands-free Live conditional; Tanglish
best effort.

**Saying "lock" approves:**
1. Safe-Core at **22 focused days** (extension chosen under the §2 rule; M1 deferred to
   Instant as I0; untagged failures never retried) and Instant at **15**; program 94.5.
2. The ten corrections as written (§5-§10, §19), including: two transport queues with
   an explicit busy; ownership states; an approval record whose binding is not
   switchable; private marker written before setup and read live; `recent` holding up
   to 5 answers for 10 minutes in the 0600 `state.json` (needed to deliver queued
   answers by id).
3. Gates G0-G12 as release conditions; K8 and hardware qualification never cut.
4. The scenario accounting (Safe-Core 51 mandatory: Linux 51, Windows 45 + 6 declared
   unsupported; Instant 64 mandatory: Linux 64, Windows 64, or 59 + 5 if I2's Windows job is not green).
5. Defaults told, not asked: control queue 64 and ordinary 256 commands; verification
   window a few seconds; ownership bound before refusing the next desktop step.

**Still open:** none. No new authority, privacy, safety or product tradeoff came up that
the approved decisions do not settle. Building still waits for the test phase (G0).

## 27a. Implementation acceptance conditions (owner, at lock)

These belong to the already approved tasks. They are not new scope and need no further
roadmap revision; each is an acceptance test or a documented property of the task.

1. **K2/K4, control saturation:** saturation of the critical control queue must never
   silently prevent cancellation or an emergency control: a refused or dropped control is
   reported to its sender, and the independent out-of-process panic mechanism is preserved
   unchanged.
2. **K10, private-mode setup failure:** if setup fails, prohibited cloud egress stays
   blocked until the user explicitly authorizes returning to non-private operation; the
   failure is reported honestly. Already-transmitted data is never implied to be recalled.
3. **K8, approval binding:** enforce request, authority, target, generation and session
   binding. An issued approval id alone is not proof of human consent; the actual
   same-user trust boundary (other local processes of the same user, token holders) is
   preserved and documented, not overstated.
4. **K5/K6, cancellation:** cancellation acknowledgement, termination and resource release
   are three distinct states and are reported as such. Cancelled terminal work cannot
   continue through unmanaged child processes. Exclusive ownership (desktop) is never
   released early: not while obsolete work can still act.
5. **K11, results by id:** bounded result retention; truthful dispositions for expired,
   evicted and after-restart requests; retrieval only by authorized recipients. A user-only
   (0600) `state.json` file is not session-isolated access and is not documented as such.

Unchanged: every release gate, safety restriction, regression test, hardware
qualification and the Instant by Design rules.

## 28. Not verified here

- Every number not marked measured; the five model calls for "open Firefox".
- V3, V5, V8, V12-V18 by code reading only (each gets a barrier or daemon test).
- friday-mobile paths read, not run; F02/F03/F04 and the writer bug reproduced as
  patterns only.
- Which filesystem, browser and diagnose verbs write; whether an agent run exposes a
  "holds the desktop" signal; whether the standing-task caller saves before running;
  coding-agent behaviour on FRIDAY's cancel; WinEvent feasibility in the host; the
  Windows per-process counter tool; `pw-record` when its pipe fills.
- The phone app and riff repos (separate; not audited). v1's research tables: commit
  `65a08ecc`.
