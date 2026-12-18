# FRIDAY Live: roadmap v3 (Core Stabilization → Instant → Live)

**Status: DRAFT v3 for owner review: NOT LOCKED, nothing implemented.** Nothing here
starts before the test phase ends: the v0.32.1 VM re-pass, then the real-hardware
pass (`docs/HARDWARE-PASS-2026-12-15.md`, 116 open boxes), with W-6 (Windows fast path
never hit) and L-7 (shell memory growth) resolved or accounted for. Code read at dev
`24ed1eb3` (`origin/dev` re-fetched 2026-12-19: unchanged, so no verified line moved
or got fixed; the load-bearing references were re-read for this version). Inputs: the
owner's decisions on v2, the outside core audit (F01-F24) and its independent
verification (throwaway tests at `24ed1eb3`: 3 passed, 14 failed as expected). Nothing
was built, run against a model or benchmarked for v3. Unchecked claims say UNVERIFIED.

## v2 → v3 changelog

| # | Change | Why |
|---|---|---|
| 1 | The sprint is now a **14-day Safe-Core MVP** (Core Stabilization plus the request foundations Live needs). Exact open, record-at-press, Windows instant answers and launch verification move to an explicit **Instant increment (11.5 days)** after it | The confirmed defects cost 10.5 days, not v2's 4 (§8); owner: defer features, never weaken gates |
| 2 | New: the reconciled finding register (F01-F24 + 11 findings the verification and v3 added), each with one owner label | §3 |
| 3 | New: request handling by the owner's classes A-E mapped onto the real code (control lane, bounded admission, queued state, queued cancel) | §4; replaces v2 decision 3 ("queue as today") |
| 4 | New: launch outcome ladder (Requested/Dispatched/Started/Verified/Failed/Unknown), non-blocking verification, never retry an uncertain action | §5; replaces v2's optional `verified` field |
| 5 | New: the smallest backward-compatible protocol extension, with the exact spec sections | §6 |
| 6 | New: critical dependency path, release-blocking defects, parity gaps, test matrix (8 scenarios + 8 load conditions), wake-standby measurement plan (8 states), integration ledger, technical-debt register | §7, §10, §12, §13, §15, §17, §18 |
| 7 | LiveBench recounted: **96 scenarios** (80 + 8 admission/concurrency + 8 under load); MVP mandatory 51, Instant 64 | §16 |
| 8 | Program total recounted: **84.5 focused days** (v2: 71) | §8.4 |
| 9 | AGENTS.md "Instant by Design": one paragraph on the debt register and on not grandfathering defects in architecture-critical paths | owner decision 6 |

**Corrections to v2** (v2 was wrong; the verification is right):

| v2 said | Correct (dev `24ed1eb3`) |
|---|---|
| "Approvals are bound to the exact action and expire" (summary, §3.10, §6 rule 6) | Bound **by string** only; an unknown confirm string passes `accept_confirm` and never expires (`goal_runner.rs:128-146`); only cards the daemon recorded in `asked_at` expire after 30 min. F13, fixed in K8 |
| The control subscriber keeps cancel responsive (§2) | True **except** behind a `task.approve`, which awaits the Executive lock on the same loop (`goal_runner.rs:4044`; pattern: cancel delayed 1,506 ms). No shipped client sends `task.approve`. F02 |
| A queued `plan.goal` might be skipped on bus lag: UNVERIFIED (R7) | Confirmed as a pattern (F03). Worse, missed by v2: the ingress loop **ends** on one lag (`friday-linux-daemon.rs:558`) and the `state.json` writer **stops** on one lag (`:494`) |
| "No automatic replay" is true today (§3.10, §6 rule 5) | Violated inside one ask: the Executive re-runs a whole failed tool up to 2 more times, after it may have acted (`executive.rs:982-1062`, `planning.rs:31`) |
| Request id exists: `goal-<uuid>` (§3.5) | Made **after** dequeue (`goal_runner.rs:4115`): a queued ask has no id, so it cannot be cancelled; `friday-ctl cancel` targets `state.json` `current` (`friday-ctl.rs:4435-4440`) |
| Whether goal text reaches the phone: UNVERIFIED (§3.7) | The shipped daemon sends every outbound message (answers included) to every trusted loopback client (`transport.rs:370-376`); the wholesale `BusBridge` runs only in the dev-only `friday-mobile-daemon` |
| CI acceptance with absolute p95 (e.g. cancel < 200 ms) | CI checks structure, counts and a bound that proves no wait on the 30 s provider (< 1 s); absolute p95 only on hardware (F23 note) |
| Panic cannot be blocked by a provider | **Stands**: panic stops the process from outside (Linux `systemctl stop`; Windows tray) |

## One-page summary

**Direction (owner):** FRIDAY must feel immediately responsive even when its
intelligence takes time; its availability never depends on its intelligence finishing.
React immediately. Think selectively. Execute responsibly. Verify honestly. Stop
promptly. Rest efficiently.

**What the code says.** The core is sound but its command path is not reliable yet:
one lag ends command ingress for good, one lag freezes `state.json` (and with it the id
that `friday-ctl cancel` targets); an ask told "accepted" can be dropped; a cancel for a
queued ask is ignored and a late one can cancel the next ask; nothing re-checks cancel
right before a desktop step; a failed tool that already acted is re-run up to twice;
any confirm string is accepted; "verified" means "the tool returned ok". All confirmed
at `24ed1eb3` (§3). Panic, hard stops, private mode and the stale-plan guard hold.

**Safe-Core MVP (14 focused days, zero slack, recommended):** lag-safe loops; request id
at ingress with bounded admission (running / queued / busy, queued cancel, a terminal
disposition for every admitted ask); a direct control lane that never takes the
Executive lock; event-driven cancellation; generation and final-dispatch guards; no
retry after dispatch; confirms bound to a shown card; honest outcome ladder; timing
contract; the 8 owner scenarios under a 30 s delayed provider plus 8 load conditions on
Linux and Windows CI; hardware run with wake-standby measurement; release. It lays every
runtime foundation Live needs (§7). Realistic calendar 15-17 days (review rounds, CI).

**Instant increment (11.5 days, next):** exact open/switch (Linux, Windows after W-6),
record at press (both), audio-gap safety, Linux launch "Verified" from window events,
Windows instant answers, three hygiene fixes. **Live** (conditional, ~17.5 days) starts
only after an owner-approved standby budget. **Alternative:** one ~24.5-day sprint.

**Release-blocking:** lag loops, lossy admission and retry-after-dispatch block any
release; cancel/generation block corrections, exact open and Live; audio gap and the
standby budget block hands-free; confirm binding blocks voice or phone approvals (§10).

**Parity gaps:** Windows has no instant answers (every Windows ask waits behind a running
goal), no voice conversation/steering, no wake pre-filter, no window-event source for
"Verified", a ~2 s panic, and W-6 blocks Windows exact open (§12).

**Owner decisions left:** five (§21): sprint shape, confirm strictness, Windows instant
answers, protocol form, Windows launch verification.

---

## 1. Decisions in force

| Source | Decision | Where in v3 |
|---|---|---|
| 2026-12-18 (v1) | Mic opens at key press, tap audio discarded; "Hey Friday" starts Live (opt-in); model-free "open X" only for exactly one exact match under `find-launch`; step batches only after measurements; Qwen3-VL 2B only on test machines; English only (Tanglish untested) | I1-I4, L2, L9, L11 |
| v2 decision 1 | 14-day SAFE-CORE MVP; hands-free Live conditional after; the MVP lays Live's runtime foundations; never weaken gates to fit | §8, §9 |
| v2 decision 2 | Standby budget from hardware evidence (8 states, process tree, energy where practical); idle budget unchanged; owner approves before release activation | §15 |
| v2 decision 3 | Hybrid request handling, classes A-E; no concurrent Executives; no scheduler, no new polling loop; 8 acceptance scenarios with a 30 s delayed provider | §4, §13 |
| v2 decision 4 | Outcome ladder; non-blocking verification; never retry an uncertain action because verification timed out | §5 |
| v2 decision 5 | Reuse events/WebSocket/state; smallest backward-compatible extension for owner review; no second bus or Live transport | §6 |
| v2 decision 6 | Instant by Design for new and changed code; no repo-wide rewrite; defects in critical paths not grandfathered; technical-debt register | §18, AGENTS.md |
| Audit reconciliation | Disposition F01-F24; integration ledger; no new cancellation framework or execution context before auditing the existing ones | §3, §17 |
| Standing | Test phase first; free and local-first; never delete modules; hard stops, ConfirmationGate, autonomy, panic and private mode preserved | throughout |

## 2. Release direction and permanent priorities

| Milestone (conceptual, not new apps or services) | Contents | Plan |
|---|---|---|
| 1. **Core Stabilization** | Repair execution boundaries, admission, cancellation, retry, verification semantics | Safe-Core MVP K1-K9 |
| 2. **Instant** | Immediate acknowledgement, zero-model local commands, independent controls, lower latency | MVP M1/T1/T2 + Instant increment I1-I12 |
| 3. **Live** (conditional) | Hands-free sessions, corrections, resident hearing | L1-L5, L15 |
| 4. **Cognitive Runtime** (long term) | Perception, concurrent reasoning, adaptation, responsible autonomy | L6-L14, L16-L17; concurrent Executives only after per-request state isolation |

Five permanent priorities: **integration before expansion; correctness before
concurrency; responsiveness before more intelligence layers; evidence before success
claims; human control before autonomy.**

---

## 3. Reconciled audit finding register (item 1)

Labels (owner's): **CA** Confirmed and applicable · **CNR** Confirmed but not reachable
in the relevant production path · **AF** Already fixed · **PA** Partially applicable ·
**RR** Requires reproduction · **DP** Disproved · **DF** Deferred (with justification).
Severity: P0 blocks the affected release, P1 important, P2 improvement. Lines at
`24ed1eb3` (`gr` = `services/mobile/src/goal_runner.rs`, `dt` = `desktop_tool.rs`,
`ld` = `bin/friday-linux-daemon.rs`, `ex` = `goal-execution/src/executive.rs`).
"Fix in" = item ID (§9 K/M/T/H/R = MVP; I = Instant increment; L = later).

| ID | Finding | Label | Sev | Where | Smallest fix on existing files | Test | Fix in |
|---|---|---|---|---|---|---|---|
| F01 | Ordinary goals run serially (`run_goal` awaited in the receive loop; Executive lock across `cycle()`) | CA (design kept) | P1 | `gr:4067-4097`, `gr:4429-4434` | Keep serial (owner: no concurrent Executives); add bounded admission and a control lane instead | Scenarios 3-5 (§13) | K3, K4 |
| F02 | `task.approve` awaits the Executive lock on the cancel/pause loop | CNR (no shipped sender) | P2 | `gr:4044` | Spawn the approve handling off the control loop | approve-then-cancel during a held cycle: cancel < 1 s | K4 |
| F03 | Commands ride the lossy 2048-slot broadcast bus; a lagging goal loop skips a queued `plan.goal` after the client heard "accepted" | CA | P1 | `core/src/event/bus.rs:29`, `lib.rs:242-256`, `commands.rs:122-126` | Bounded `tokio::mpsc` inbox gateway → runner; `busy` when full; request id in the reply; `plan.goal` still published for observers | flood 5,000 events + burst: 0 admitted asks lost | K3 |
| F04 | Ingress `while let Ok(cmd)` ends on the first `Lagged`; daemon stays up, answers nothing | CA (desktop); mobile-daemon part CNR (dev-only) | **P0** | `ld:558`; channel `transport.rs:52` | `next_event` there; count lost commands | 300-command burst while busy: later commands answered | K1 |
| F05 | Child token made after parent cancel is live | CNR (library/test only) | P2 | `action-runtime/src/kernel/context.rs:65-73` | In `child()`: push, then cancel if parent cancelled | the throwaway tests, kept | I9 |
| F06 | Missed wakeup: flag checked before `notified()` registered (both tokens) | CNR (reproduced: 2-114 misses / 100,000) | P2 | `context.rs:94-99`; `agent-runtime/src/cancellation.rs:57-62` | `notified()`, `enable()`, then check (no new dependency) | deterministic model + stress | I9 |
| F07 | `ExecutionContext::merge` drops deadline and parent cancel | CNR (reproduced) | P2 | `context.rs:155-179` | min deadline; `parent.cancellation_token.child()` | 4 merge tests | I9 |
| F08 | Identity and cancel fragmented: id made after dequeue; shared flags reset per goal; goal context has no token | CA | P1 | `gr:4115`, `gr:4182-4186`, `goal-execution/src/common.rs:311-320` | Id at ingress; per-request `watch` generation inside `gr` (no third ExecutionContext) | queued cancel; late cancel vs next ask | K3, K4, K5 |
| F09 | No cancel/pause/generation check right before `run_verb`; only inside a successful snapshot | CA | P1 | `dt:1549`; only check `dt:1494` | One guard before `run_verb`; classify "dispatched" if a cancel lands after | barrier: cancel between model reply and dispatch → 0 adapter calls | K6 |
| F10 | Retry duplicates side effects | PA (kernel loop off-path; the real loop is the Executive's: V1) | P1 | `action-runtime/src/runtime.rs:443-511` (off-path) | See V1 | — | K7 (V1); kernel loop in debt register |
| F11 | Tool success counted as verified; daemon GoalEngine registers no verifiers | CA | P1 | `goal-execution/src/verification.rs:162-166`, `ex:1259-1261` | `verified = all_passed && success` (keeps today's results); honest `effect` field and wording | fake success with no window → `dispatched`, never "is open" | K9, I7 |
| F12 | No audience isolation | PA (shipped: same-user loopback clients with the 0600 token get every result; `BusBridge` dev-only) | P2 | `transport.rs:370-376`; `bridge.rs:59-73` | Send a `CommandResult` to the sending session only | two clients: B never sees A's answer | I10 |
| F13 | Confirm freshness by string; unknown strings pass, no expiry; any token holder can send `confirm` | CA | P1 | `gr:128-146`, `gr:376`, `:443`, `:506-510`; `commands.rs:61-89` | Confirm must match an `asked_at` card < 30 min, used once (switch `stale-approvals`) | unknown, replayed, expired, changed-target confirm → asks again | K8 |
| F14 | Recall and project resolution before execution, under the Executive lock | RR (path confirmed, cost unmeasured) | P2 | `gr:4235-4270` | Measure (M1); move filesystem work out of the lock only if it shows | M1 stage `context` p95 | M1, then conditional |
| F15 | "Open X" never model-free: any `find` row → model | CA | P1 | `dt:512-521` | Exactly one exact row → launch/focus locally | counting model: 0 calls on 20 fixture apps | I1, I2 |
| F16 | 100 ms abort polls; investigation not cancellable | CA | P1 | `dt:580-584`, `gr:4712-4716`, `ex:410-419` | One `watch` per request, selected on by every wait | cancel during each stage < 1 s CI | K5 |
| F17 | Instant answers Linux CLI only | CA (parity) | P1 | `packaging/linux/friday:5534`, `:11344`; `PARITY.md:110` | Decision Q3 | Windows instant ask: 0 model calls | I8 |
| F18 | First words lost: recorder starts after 400 ms | CA | P1 | `friday:6004`; `Listening.cs:11` | Record at press; 400 ms only decides tap vs hold | WAV speaking at t=0 heard in full | I3, I4 |
| F19 | ASR process per piece | DF (needs hardware evidence that ASR dominates) | P2 | `hear.rs:1-9` | Resident hearing only during a session | release→heard p95 | L6 |
| F20 | Timings: sync append + unlocked read/rewrite/rename past 200 KB | CA (risk; disabled under `cfg!(test)`) | P2 | `timings.rs:99-114` | One writer behind a `Mutex`; rotation under it | append during rotation | I11 |
| F21 | Linkage is not integration | CA (info) | — | MODULE-AUDIT | Ledger §17; no deletion | — | §17 |
| F22 | CI coverage gaps: chaos, Windows core-eval, audits informational; hardware 0/116 ticked | CA | P1 | `.github/workflows/ci.yml:72-78`, `:401-405`, `:517-536` | New regressions are ordinary `cargo test` (gating); informational jobs stay in the debt register | — | T2 |
| F23 | Plan arithmetic | AF (v2 recount: 50 days, 80 scenarios; PR draft had 75) | — | — | v3 recounts again (§8.4, §16) | — | — |
| F24 | Wake standby and hardware gates unresolved | RR (hardware) | P1 gate | `HARDWARE-PASS-2026-12-15.md` | Measurement plan §15; budget by the owner | §15 | H1 |
| V1 | **Executive re-runs a whole failed tool after it may have acted** (desktop loop that ran steps then failed; a terminal command incl. a confirmed one or a failed post-check) | CA | **P0** | `ex:982-1062`, budget `planning.rs:31` (=2); desktop errors `dt:1239-1255`, `:1325`, `:1391`; terminal `gr:797-840` | Any failure after a dispatch sets `metadata.final = true` (the existing `halt` mechanism, `dt:572-577`; checked by `failure_is_final`, `ex:1278-1282`); retries stay for pre-dispatch failures | fake adapter: side effect then error → exactly 1 adapter call | K7 |
| V2 | **`state.json` writer stops on a bus lag** (`Ok(Err(_)) => break`): shell view and heartbeat freeze | CA | **P0** | `ld:482-494` | On `Lagged`: re-render from current state, continue | flood: `state.json` heartbeat still advances | K1 |
| V3 | Late cancel for goal A lands after goal B reset the flags → cancels B (check-then-store race) | CA by code reading; reproduce with a barrier test | P1 | control `gr:3997-4004` vs reset `gr:4182-4186` | Cancel targets a request id + generation, not a shared flag | barrier test: B never cancelled | K4 |
| V4 | Cancel for a queued ask ignored (only the in-flight id matches) | CA | P1 | `gr:3998-4011` | Inbox removes a queued request on cancel; terminal `goal.cancelled` | scenario 5 | K3 |
| V5 | `friday-ctl cancel` targets `state.json` `current`: a frozen writer (V2) aims it at a stale id or "no goal is running" | CA by code reading | P1 | `friday-ctl.rs:4435-4440` | K1 (writer); K3 (id returned at admission, `cancel --id`) | cancel after a flood | K1, K3 |
| V6 | Kernel egress/permission/timeout layer is not on the daemon path (daemon calls adapters directly) | CA (architecture fact) | info | `gr:41`, `:3497`, `:797-803` | None in the sprint: "reuse the kernel contract" is not a drop-in | — | DF (debt TD-16) |
| V7 | A slow loopback client silently loses its own `CommandResult` (outbound broadcast 256; `Err(_)` ignored) | CA | P2 | `transport.rs:52`, `:370-379` | Count it (K1); per-session delivery (I10) | slow client gets a result or a counted loss | K1, I10 |
| V8 | A hung accessibility adapter call cannot be cancelled (`run_verb` awaited with no select) | RR | P1 | `dt:1549`, `dt:949-1013` | Include the adapter call in K5's select; result `unknown` | hanging fake adapter: `goal.cancelled` < 1 s | K5 |
| V9 | Ingress writes `state.json` synchronously under a lock for every `planner.goal` before dispatch | CA (cost unmeasured) | P2 | `ld:600-630` | Measure in M1; keep (it guards against an unwritable state dir) unless it shows | M1 stage | debt TD-1 |
| V10 | The daemon has no window-event source; only `friday routine record` reads Hyprland events; none found on Windows (grep) | CA (fact) | info | `friday-ctl.rs:445-470`, `routine.rs:188-205` | Reuse the `routine.rs` parser for launch verification (Linux) | §5 | I7, L16 |
| V11 | No terminal disposition for an admitted ask that is lost (F03) or queued at a restart | CA | P1 | as F03 | Every admitted request ends in `goal.completed/failed/cancelled`; a restart loses the in-memory queue and never replays it (client sees `timed_out`/`unreachable`) | restart with 2 queued → 0 replayed | K3 |

**Count:** 24 audit findings (CA 14, PA 2, CNR 4, RR 2, AF 1, DF 1 (F19); 0 disproved;
F21 counted CA) + 11 added (V1-V11). P0: F04, V1, V2.

---

## 4. Request handling: classes A-E on the real code

### 4.1 What "cancel" does today (evidence chain)

1. `friday-ctl cancel` reads the in-flight id from `state.json` `current` (`friday-ctl.rs:4435-4440`).
2. Ingress: token check, screen-ask cancel by id (`ld:590-599`), then `gateway.dispatch` publishes `task.cancel` on the broadcast bus and replies `accepted` whatever happens (`commands.rs:132-148`).
3. Control subscriber (`gr:3990-4064`, `next_event`, lag-tolerant): sets the shared `abort` flag only if the id equals the in-flight goal (`gr:3997-4004`); a queued id is ignored; an `approve` ahead of it holds the loop on the Executive lock.
4. The flag is seen by 100 ms polls (desktop step `dt:580-584`, answer `gr:4712-4716`), the Executive checkpoint after investigation (`ex:410-419`), the retry loop (`ex:1019`) and the stale guard (`dt:1494`); not during the investigation call, not before `run_verb`, not during an adapter call.
5. The next goal resets the flags (`gr:4182-4186`): a late store cancels the wrong goal (V3).

Panic is outside this chain (process stop), and so is "stop speaking" (`friday-ctl say
--stop` kills the speech process: `friday:5991`, Windows `Ctl.cs:226`).

### 4.2 Classes mapped

| Class (owner) | Today | Smallest change | Item |
|---|---|---|---|
| **A** Critical controls: panic, cancel, stop speech, session end, privacy, human takeover | Panic out of process (Linux immediate, Windows ≤ ~2 s tray timer); stop speech out of process; cancel/pause via the bus + shared flags (§4.1); private on restarts the daemon only after local-model setup; pause-on-touch (`dt:1330`) | **Direct control lane:** the gateway calls a `ControlHandle` (a struct in `goal_runner.rs`, not a module) that cancels/pauses by request id + generation without the bus hop and never takes the Executive lock; the bus event is still published for observers; `approve` spawned off the loop; `friday private on` and the tray toggle cancel the in-flight request first | K4 |
| **B** Independent deterministic ops (clock, calculator, volume, media, brightness) | **Linux:** hotkey → `friday hold` → `friday ask` (bash, own process) → panic file check (`friday:10832`) → `friday_local_command` (`friday:5534`, called at `:11344`, switch `instant-answers`) → `wpctl`/`qalc`/`date`/`playerctl`/`brightnessctl`/riff; never reaches the daemon, so an occupied Executive does not matter. Wake-loop asks also go through `friday ask` (`listen.rs:1722-1723`). **Windows:** tray → `friday-ctl goal` → daemon → queued behind the running goal. Inside the daemon the closest routes (exact-label click, riff music via `LocalCommandFirst`, `gr:3280-3298`) run **inside** the Executive cycle | MVP: none new; Linux passes scenario 3 with `instant-answers` on; Windows is a declared gap. Instant increment I8 (decision Q3) | I8 |
| **C** Explicit corrections ("No, I meant Brave") | None: a correction is a new queued ask | MVP lays the foundation: request id, generation, cancel of the referenced in-flight or queued request (by id). Phrase handling ("cancel that", "no, I meant X") arrives with Live sessions; an unrelated new request is never read as a correction; if already dispatched, the reply says so (cancel is not undo) | K3-K6; L4 |
| **D** Conflicting operations (desktop input, app target, workspace) | One Executive at a time owns desktop input; `DrivingMark` (`dt:1486-1488`); pause-on-touch; background runs hold input while the person is active (`dt:538-551`); one launch per app per loop. Coding agents and agent-desktop act outside it (agent control, opt-in) | MVP: class B ops touch disjoint resources (sound, media, clock, brightness), never desktop input; two desktop asks never interleave (serial + admission); test scenario 7. Agent-vs-FRIDAY arbitration is debt TD-17 | K3; L17 |
| **E** New deliberative goals | Unbounded broadcast queue; `accepted` with no id; lossy | **Bounded admission:** 1 running + up to 4 waiting (default, configurable; the owner may change it); reply `running`/`queued` (+ position) or `busy` (explicit reject, `ok: false`); queued requests visible in `state.json` (`queue`: ids and ages, no text) and cancellable; every admitted request ends with a terminal event | K3 |

Distinctions kept: "stop talking" = stop speech only; "cancel that" = the referenced
request; "stop listening" = ends the listening session (wake loop today); panic = the
existing global stop; a private-mode change blocks new cloud egress and cancels
affected in-flight work; an ambiguous cancel never starts another action.

### 4.3 Example behaviour after the MVP

| While FRIDAY is... | Person says/does | Linux after MVP | Windows after MVP |
|---|---|---|---|
| researching (30 s provider) | "what time is it" | answered by `friday ask` at once | **queued** (gap until I8) |
| writing code (agent) | "reduce volume" | at once (CLI) | queued (gap until I8) |
| speaking | stop key / "stop talking" | speech process killed | same |
| opening Firefox (model path) | cancel, then "open Brave" | Firefox step never dispatched if the cancel lands first; else "Firefox was already started" | same |
| controlling a browser | another desktop ask | queued (admission), never interleaved | same |
| researching | "research another topic" | "Queued (1 ahead)", cancellable | same |
| anything | panic | process stopped | stopped (≤ ~2 s) |

---

## 5. Launch outcome ladder

| Rung | Meaning | Evidence in code today | After v3 |
|---|---|---|---|
| Requested | understood, acknowledged ("Opening Firefox.") | pill state; `accepted` reply | admission reply (K3); deterministic sentence for exact open (I1) |
| Dispatched | the OS accepted the launch/focus | `launch_app`/`focus_window` adapter ok (`find_launch.rs:1036-1047`); today labelled **checked** (`dt:902-906`) | `effect: "dispatched"`, worded "Started Firefox" (K9) |
| Started | evidence a process/window began | none | Linux: Hyprland `openwindow` for the class (I7) |
| Verified | the intended app/window observed | none for launches; `action-check` post-conditions exist for unasked terminal commands (`gr:808-826`) | `effect: "verified"`, "Firefox is open" (I7) |
| Failed | definite failure | adapter error | unchanged wording, never success |
| Unknown | cannot establish (cancel landed after dispatch; adapter call hung; no evidence in the window) | none | `effect: "unknown"`, "I started it but can't see whether it opened" |

Rules: verification never blocks the control path or the next ask (the goal completes as
`dispatched`; a short-lived task listens for the window event for at most a few
seconds, a configurable proposal, then updates `last_goal.effect`; cancel and panic end
it; nothing listens at rest). An uncertain action is **never retried**: V1's fix makes
any post-dispatch failure final, and a verification timeout is `unknown`, not a
failure. The `verified` invariant becomes `all_passed && success` (`verification.rs`),
which leaves every current goal's state unchanged (`from_verified` needs both,
`verification.rs:279-285`); honesty comes from `effect`, not from `verified`.
Consequential operations get the ladder first (launch, focus, terminal), then the rest.

## 6. Protocol: what exists, and the smallest extension

| Need (owner) | Existing channel can carry it? | Proposal (all optional, old clients unaffected) |
|---|---|---|
| Request identity | `goal.*` events carry `id`, `session_id`, `session_turn` (`gr:4407-4419`); the id is created too late | Create the id at ingress; return it in the `planner.goal` `CommandResult` as `request_id`; it **is** the goal `id` (no second id) |
| Admission | `CommandResult {accepted: true}` only | `admission: "running" \| "queued"`, `position`; full → `ok: false`, `admission: "busy"`; ask-json maps busy to the existing `rejected` outcome |
| Cancellation (reliable) | `task.cancel` via a lossy bus | Same method and params; delivered by the direct control lane; `task_id` may name a queued request |
| Session ownership | `session_id` on `goal.*`; `CommandResult` goes to every trusted client | `CommandResult` to the sending session only (I10); Live session fields later in `state.json` `live` |
| Terminal outcome | `goal.completed/failed/cancelled` | `goal.cancelled` may arrive without `goal.started` (a queued request); optional `effect` on `goal.completed`, `last_goal` and ask-json |
| Queued state | none | `state.json` `queue: [{id, since_ms}]`, no text |
| No silent loss when subscribers lag | no | commands leave the bus (inbox); progress stays coalesced (`PROGRESS_EVERY`, `gr:5243`); lost outbound results counted |
| Reconnect never replays | true (nothing persisted) | spec sentence: a queued request is not kept across a restart and is never replayed |

Spec sections that would change (owner review; no new event names, the locked
vocabulary list in `specs/events.md` untouched):

| Spec | Section | Change |
|---|---|---|
| `specs/ask-json.md` | Output (field table) | + `request_id`, + `effect`; busy documented under `rejected` |
| `specs/events.md` | Goal lifecycle events & state.json | + optional `effect` on `goal.completed` and `last_goal`; + `goal.cancelled` for a queued request; + `queue` in `state.json` |
| `specs/mobile-console.md` | M6.2a (`CommandGateway` bullet) and Communication | `planner.goal` result fields (`request_id`, `admission`, `position`); results go to the sending session; commands reach the runner through a bounded inbox, the bus carries events |

Privacy requirements kept: no raw speech in broadcast telemetry (today the in-process
`goal.started` payload and `state.json` `command.goal`/`current.goal` carry the asked
text: debt TD-13, review at Live); authentication is not authorisation (K8); the ingress
token check stays.

## 7. Critical dependency path (item 2)

```
0  Test phase done (v0.32.1 VM re-pass, hardware pass; W-6, L-7 accounted)
1  K1 lag-safe ingress + state writer  ─┬─ T1 delay harness (fake model per-stage delay, call log, counting/hanging adapters)
2  K3 request id at ingress + bounded admission (running/queued/busy, queued cancel, dispositions)
3  K4 direct control lane (cancel/pause by id+generation, approve off the loop, private cancels first)
4  K5 event-driven cancellation (one watch per request: investigation, step call, adapter call, answer)
5  K6 generation + final-dispatch guard (late replies and stale steps never act)
6  K9 outcome ladder (dispatched/failed/unknown; needs K6's "dispatched after cancel")
   K7 no retry after dispatch ─ parallel after K1 (blocks any release)
   K8 confirm bound to a shown card ─ parallel after K3
7  M1 timing contract keyed by request id → T2 suite (8 scenarios + 8 load) → H1 hardware + standby → R1
   ════ Safe-Core release (Core Stabilization) ════
8  I1/I2 exact open (needs K6, K9; Windows needs W-6) · I3/I4 record at press (needs M1; L-7) · I6 audio gap
   I7 launch Verified (needs K9) · I8 Windows instant answers (tray: none; daemon lane: K3, K4) · I9-I11 hygiene
   ════ Instant release ════
9  Live (conditional): standby budget approved (H1 numbers) + I6 + K5/K6 (corrections) + K8 (voice yes) + I10 (sessions)
10 Cognitive Runtime: F05-F07 fixed (I9) before wiring AgentKernel/agent-runtime; concurrent Executives only after per-request state isolation
```

## 8. Corrected developer-day estimates (item 3)

### 8.1 The verifier's 9.5 days, checked

| Verifier item | Days | v3 | Why different |
|---|---|---|---|
| Ingress + state-writer lag | 0.5 | K1 0.5 | agree (+ counted outbound loss, same files) |
| Approve off the control loop | 0.5 | in K4 | agree |
| Inbox with dispositions, id in `accepted` | 1.5 | K3 2.0 | +0.5: owner's Class E needs visible queued state and queued cancel (moved here from the generation item) |
| No retry after dispatch | 1 | K7 1 | agree |
| Confirm bound to an asked card | 1 | K8 1 | agree |
| Event-driven cancel incl. investigation | 1.5 | K5 1.5 | agree; scope + the adapter call (V8) |
| Generation + dispatch check + queued cancel | 1.5 | K6 1.0 | queued cancel moved to K3 |
| Honest outcomes | 1 | K9 1 | agree (ladder wording + invariant; verification in I7) |
| Audio-gap safety | 1 | I6 1 | moved: affects only the opt-in wake/conversation loops; blocks Live |
| — | — | K4 +1.0 | new: direct control lane + private-first cancel (Class A) |
| **Total** | **9.5** | **10.5** in the MVP (+1 in I6) | the verifier's arithmetic is right; owner's classes add 1.5, audio moves out |

### 8.2 Safe-Core MVP: 14.0 focused days, zero slack

K1 0.5 · T1 0.5 · K3 2 · K4 1.5 · K5 1.5 · K6 1 · K7 1 · K9 1 · K8 1 · M1 1 · T2 1 · H1 1 · R1 1 = **14.0**.
Realistic calendar: 15-17 days (review rounds and Windows CI flakes added 1-3 days to
similar fortnights this month). If it slips, the cut order is: K8 (confirm binding)
moves to the Instant increment first (today's behaviour, no new exposure), then H1 runs
after the sprint; K1, K3-K7, K9 and T2 are never cut.

### 8.3 What falls out of 14 days

| Moved | Days | To |
|---|---|---|
| Exact open/switch Linux, Windows | 1 + 1 | I1, I2 |
| Record at press Linux, Windows | 1 + 1 | I3, I4 |
| Windows host press stamps | 0.5 | I5 |
| Audio-gap safety | 1 | I6 |
| Linux launch Verified from window events | 1 | I7 |
| Windows instant answers | 2.5 (tray-side; 4 as a daemon lane) | I8 |
| Library tokens F05-F07; per-session results F12; timings writer F20 | 0.5 each | I9, I10, I11 |
| Hardware rerun + Instant release | 1 | I12 |
| **Instant increment** | **11.5** | |

### 8.4 Options and totals

| Option | Shape | To an "Instant" release | Cost |
|---|---|---|---|
| **A (recommended)** | 14-day Safe-Core release, then the 11.5-day Instant increment | 25.5 days, with a releasable stable point at day 14 | the speed features arrive ~2 weeks later |
| B | One explicitly longer sprint, one release | ~24.5 days (one release day saved) | no release until the end; a slip delays the fixes too |
| C | Smaller 14-day MVP: Safe-Core minus K8 and H1, plus Linux exact open (I1) | 14 days, Linux only | confirm binding and hardware numbers wait; Windows unchanged |

Program total (A): 14 + 11.5 + Live/later 59 = **84.5 focused days** (v2: 71). Delta
+13.5 = new defects K1/K3/K4/K7/K8 (+6), cancel and suite re-estimates (+1), Linux
launch verification (+1), hygiene I9-I11 (+1.5), second hardware/release day (+1), new
later rows L4/L16/L17 (+5), less measurement (−1.5: M1 1 + I5 0.5 vs v2's 3), Windows
instant answers 2.5 vs 3 (−0.5).

---

## 9. The 14-day Safe-Core MVP (item 4)

Every day: one PR, an agy review, Linux and Windows CI green, `idle.sh`/`idle.ps1` and
`zero-poll.sh` unchanged or better, no microphone in CI (WAV fixtures, fake recorder,
fake model). Race tests use barriers (`FAKE_MODEL_HOLD` files, `tokio::sync::Notify`),
never sleeps. "HW" = hardware only. Rust changes are shared by both daemons, so parity
is "both" unless a host file is named. Fixes have no switch (owner rule: switches are
for features); rollback = revert the PR.

| Day | Item | Files | Deliverable | Acceptance (CI Linux + Windows unless noted) | Switch | Idle | Parity | Roll back if |
|---|---|---|---|---|---|---|---|---|
| D1 | K1 + T1 | `ld` (ingress loop, state writer), `transport.rs` (count outbound loss); `tests/e2e/fake_model.py` (`FAKE_MODEL_DELAY_<stage>`, call log); counting + hanging fake adapter in `gr`/`dt` tests | loops survive lag; the verifier's pattern tests become real regressions | 300-command burst while a goal holds: ingress alive, every later command answered; 5,000-event flood: `state.json` heartbeat advances; lost counts logged | none | none | both | any ingress/state test regresses |
| D2-D3 | K3 admission | `commands.rs` (`dispatch` PLANNER_GOAL), `gr` (`start`: inbox receiver; `run_goal` takes the id), `ld` (id at ingress), `shell_state.rs` (`queue`), `friday-ctl.rs` (print admission, `cancel --id`), specs | bounded inbox, `request_id`, running/queued/busy, queued cancel, terminal event for every admitted ask | flood + 10 asks: 10 dispositions, 0 lost; 6th ask with 1+4 full → `busy` (exit 1, `rejected`); cancel queued → `goal.cancelled`, never started; restart with 2 queued → 0 replayed | none | none (mpsc await) | both | an ask that used to answer gets `busy` under normal use |
| D4-D5½ | K4 control lane | `gr` (`ControlHandle`; approve spawned), `commands.rs` (TASK_CANCEL/PAUSE direct), `friday` (`friday_private` cancels first), `TrayContext.cs` (`TogglePrivate` cancels first) | cancel/pause by id + generation, no bus hop, no Executive lock | approve queued ahead of cancel during a 30 s held cycle: cancel acted < 1 s; V3 barrier test: goal B never cancelled; private on during a 30 s cloud call: the call's goal cancelled before setup starts | none | none | both (host files both) | any approval/gate test regresses |
| D5½-D6 | K5 event-driven cancel | `gr` (select around `exec.cycle`, answer wait), `dt` (`cancelled()`, step call, `run_verb` adapter call), `tests/zero-poll.sh` (scan past field-level `#[cfg(test)]`) | one `watch` per request; both 100 ms polls gone | 30 s delay at investigation, step, answer, hung adapter: `goal.cancelled` < 1 s each (HW: p95 target §16); no 100 ms sleep in `gr`/`dt` | none | −2 polls during goals | both | any cancel slower than today |
| D7 | K6 generation + dispatch guard | `dt` (guard before `run_verb` `:1549`), `gr` (before publishing an answer) | late replies and superseded steps never act | barrier between model reply and dispatch + cancel: counting adapter 0 calls; reply after cancel: 0 actions, no answer shown; cancel after dispatch → `unknown`/"already started" | none | none | both | stale-plan guard tests change meaning |
| D8 | K7 no retry after dispatch | `dt` (`final` once a step ran), `gr` terminal tool (`final` if the command ran), `ex` (unchanged mechanism) | a failure after acting ends the ask and says what was done | fake adapter: act then error → 1 adapter call (today 3); failed confirmed terminal command → 1 run; pre-dispatch model error still retried | none | none | both | a pre-dispatch recovery test fails |
| D9 | K9 outcome ladder | `dt` (`desktop_done_status`), `verification.rs` (invariant), `gr` (`effect` on completion), `shell_state.rs`, specs | Dispatched/Failed/Unknown wording; `effect` field | launch fixture: "Started X", `effect: dispatched`, never "checked"; failed tool + passing verifier → not verified; old `done` replies parse; all existing goal-state tests unchanged | `evidence-labels` (exists) | none | both | an evidence-label test changes meaning |
| D10 | K8 confirm binding | `gr` (`accept_confirm`, `asked_at` one-use), `friday` confirm flow (unchanged UX) | a yes only for a card shown < 30 min, once | unknown / replayed / expired / changed-target confirm → asked again; CLI confirm round trip still works (`hotkeys.sh`, `ask.sh`) | `stale-approvals` (exists) | none | both | the CLI confirm flow breaks |
| D11 | M1 timing contract | `timings.rs`, `gr` (`AskOptions`: `request_id`, `source`, `press_ms`), `friday-ctl.rs` (`--t-press`), `friday` (`hold` stamps) | stages keyed by request id; Linux press stamps; context stage (F14) | stages ordered, no text in any line; baselines in CI: 50 typed, 50 cancels, model-call counts ("open Firefox" expected 5) | `ask-timings` (exists) | none | Linux host; Windows stamps in I5 | text appears in `timings.jsonl` |
| D12 | T2 suite | `tests/e2e/responsive.sh`, `responsive.ps1` (thin, call existing scripts) | 8 owner scenarios + 8 load conditions, one command each OS | all 16 pass on both CIs 3 runs in a row; flaky → fixed, not retried | — | — | both | — |
| D13 | H1 hardware (HW) | scripts only | real numbers both platforms; wake standby states §15 | targets table §16 filled; misses documented, not passed | — | measured | both | — |
| D14 | R1 release | `USING.md`, `PARITY.md` (via `tests/parity.py`), specs, this file | Safe-Core release candidate | `run-checks.sh`, `switches.sh`, parity, LiveBench MVP subset (51) green | — | — | both | — |

**Gate after D9 (safety):** scenarios 1, 2, 4, 5, 6, 8 pass under the 30 s delay; 0
admitted asks lost under flood; 0 duplicate adapter calls after a post-dispatch failure;
no launch reported as checked/open without evidence; idle and zero-poll unchanged.
**Release gate after D14:** all of the above + K8, M1 baselines, T2 3× green both CIs,
hardware numbers recorded, LiveBench 51 mandatory pass, no idle regression.

## 10. Release-blocking safety defects (item 6)

| Defect (fixed by) | Blocks the release of |
|---|---|
| F04, V2, V5 lag loops (K1) | **any** release (cancel and the UI depend on them) |
| F03, V4, V11 lossy admission (K3) | any release; Class E queueing |
| V1 retry after dispatch (K7) | any release; step batches (L9); Live |
| F08, F16, V3, V8 cancel (K4, K5) | corrections (L4), exact open (I1/I2), Live |
| F09 dispatch guard (K6) | exact open, record-at-press asks, Live, step batches |
| F11 verification semantics (K9) | "X is open" wording (I7), exact open, round-trip cut (L1) |
| F13 confirm binding (K8) | spoken yes to a card (Live), phone approvals, any new client that can send `confirm` |
| F02 approve on the control loop (K4) | any shipped `task.approve` sender (phone, tray) |
| Audio gap (I6) | hands-free Live, resident hearing, a wake pre-filter default change |
| Standby budget not approved (H1 + owner) | hands-free Live release activation |
| F12 audience (I10) | phone pairing in the shipped daemon; multi-client Live sessions |
| F05-F07 (I9) | wiring AgentKernel or agent-runtime into the daemon |
| W-6 | Windows exact open (I2) and the Windows exact-label fast path |
| L-7 | any new always-visible shell cue state (I3) unless measured flat |

No unsafe bypass ships: a feature whose blocking defect is open stays off.

## 11. Conditional and deferred (item 5)

### 11.1 Instant increment (after the MVP; 11.5 days)

| # | Slice | Files | Gate | Exit test | Switch | Days |
|---|---|---|---|---|---|---|
| I1 | Exact open/switch, Linux | `gr` (beside `LocalCommandFirst`), `dt` `fast_step`, `find_launch.rs` | K6, K9 | counting model 0 calls on 20 fixture apps; 2 rows, fuzzy, quoted, screen text → model path; ambiguous never launches | `find-launch` | 1 |
| I2 | Exact open/switch, Windows | same + Windows host lookup | I1, **W-6** | same on Windows CI, else off with a declared gap | `find-launch` | 1 |
| I3 | Record at press, Linux | `friday` `hold start/end`, pill | M1, L-7 | WAV at t=0 heard in full; tap → no WAV left; rapid taps, release during start, panic during capture, mic missing: no orphan recorder | `listen-at-press` (new) | 1 |
| I4 | Record at press, Windows | `TrayContext.cs`, `Listening.cs` | I3 | same via `FRIDAY_MIC_WAV` in `hotkeys.ps1` | `listen-at-press` | 1 |
| I5 | Windows host stamps | `TrayContext.cs` | M1 | stages ordered on Windows CI | `ask-timings` | 0.5 |
| I6 | Audio-gap safety | `listen.rs` (reader thread + bounded channel + gap counter), `sensors/src/audio.rs` (discontinuity flag) | — | forced 3 s stall: 0 asks, 1 "I missed part of that"; 50 clean WAVs: 0 false notes | none (fix) | 1 |
| I7 | Launch Started/Verified, Linux | `dt`/`gr` (short-lived observer), `routine.rs` parser reuse | K9 | fixture: window event → `effect: verified`; none in the window → stays `dispatched`; observer gone after; no retry | `evidence-labels` | 1 |
| I8 | Windows instant answers | per decision Q3 | K3/K4 if daemon-side | each instant ask on Windows CI: 0 model calls, answered while a 30 s goal runs | `instant-answers` | 2.5 |
| I9 | Token + merge fixes F05-F07 | `action-runtime/src/kernel/context.rs`, `agent-runtime/src/cancellation.rs` | — | the 14 throwaway tests pass | none | 0.5 |
| I10 | Results to the sending session (F12) | `transport.rs` | — | two clients: B never receives A's result | none | 0.5 |
| I11 | Timings writer lock (F20) | `timings.rs` | — | append during rotation: no lost or torn line | none | 0.5 |
| I12 | Hardware rerun + Instant release | docs, scripts | I1-I11 | LiveBench 64 mandatory | — | 1 |
| | **Total** | | | | | **11.5** |

Conditional, not counted: moving recall/project resolution out of the Executive lock
(F14), only if M1 shows it (0.5-1 day).

### 11.2 Live (conditional milestone) and later

Live starts only when: the owner approves a standby budget from H1, I6 is merged, the
false-wake rate is measured, and K4-K6/K8/I10 are in.

| # | Slice | Gate | Exit test | Switch | Days |
|---|---|---|---|---|---|
| L1 | Round-trip cut (final-step flag, deterministic sentence) | K9 | one-step task = 1 model call (from 3); failed step never says success | none | 2 |
| L2 | Hands-free Live session, Linux (from the existing wake conversation, `listen.rs:1408-1585`) | gate above | 3-turn WAV session; panic/private end it; no text in `state.json` `live {on, session, turn, phase}` | `live-session` (off) | 4 |
| L3 | Live on Windows | L2 | same; voice talk-over a declared gap | `live-session` | 2 |
| L4 | Spoken corrections ("no, I meant X", "cancel that", "stop listening", "stop talking") on the generation | L2 | "no, Brave" before dispatch: Firefox never launched; after: truthful reply | `live-session` | 1.5 |
| L5 | Wake cost reduction (event-driven WASAPI; replace the 5 s `pw-dump`/`reg` process) | H1 numbers | standby within the approved budget on both | `wake-prefilter` (exists) | 4 |
| L15 | LiveBench to 96, Live hardware pass | L2-L4 | all 96 pass or documented | — | 4 |
| | **Live milestone** | | | | **17.5** |
| L6 | Resident hearing during a session (F19) | ASR shown to dominate | release→heard p95 drops by load time; RSS recovers in 60 s | `hear-resident` | 6 |
| L7 | Streaming partials, display only | L6 | partials never reach the planner | `hear-partials` | 4 |
| L8 | Event-driven accessibility snapshot during a session | L2 | turn-2 read p95 drops; subscription gone after | `live-session` | 8 |
| L9 | Several steps per reply | measurements, K7 | 3-step task 1-2 calls; stale guard per step | `step-batches` (off) | 6 |
| L10 | Windows full duplex spike | L3 | barge-in false rate on the mm-hm set | — | 3 |
| L11 | Local pointing benchmark (Qwen3-VL 2B, test machines) | decision of 2026-12-18 | ≥ 90% within 1.5 s p95 on 30 screens | — | 5 |
| L12 | Adaptive provider routing from measured first token | M1 | first-word p95 improves; no scoring engine | existing | 3 |
| L13 | Tray `state.json` poll → FileSystemWatcher (`TrayContext.cs:1131`) | — | same UI, no 250 ms poll | none | 1 |
| L14 | Press-path process diet (bash parse, pill IPC spawn, `pkill` per press) | M1 shows it | cue p95 < 50 ms (HW) | none | 2 |
| L16 | Windows launch Verified (UIA/WinEvent window events) | Q5 | as I7 on Windows | `evidence-labels` | 1.5 |
| L17 | Class D: desktop input ownership shared with agent-desktop / coding agents | agent control on | FRIDAY and an agent never drive input at once | `agent-control` | 2 |
| | **Later (Cognitive Runtime direction)** | | | | **41.5** |
| | **Live + later** | | | | **59** |

Not approved: continuous screen or camera streaming; concurrent Executives.

## 12. Platform parity gaps (item 7)

| Capability | Linux | Windows | Plan |
|---|---|---|---|
| Instant answers (class B) | CLI `friday_local_command` (clock, calc, volume, media, brightness, riff, timers) | **none**: every ask queues behind a running goal | declared gap in the MVP; I8 |
| Voice conversation, steering, talk-over | yes (`voice-conversation`, `voice-steer`) | no (PARITY) | L3 declares talk-over a gap |
| Wake pre-filter | opt-in | no (PARITY `wake-prefilter`) | L5 |
| Exact-label fast path / exact open | works | W-6: fast path never hit | I2 gated on W-6 |
| Record at press | no (400 ms, `friday:6004`) | no (400 ms, `Listening.cs:11`) | I3, I4 |
| Panic | `systemctl stop`, immediate | tray stops the daemon on a 2 s timer or at once from the menu | documented; scenario 1 bound differs (< 1 s Linux, < 3 s Windows CI) |
| Launch "Verified" | Hyprland events exist (parser in `routine.rs`) | no window-event source found | I7; L16 (Q5) |
| Host press stamps | M1 | I5 | |
| Audio discontinuity | pipe-full behaviour of `pw-record` UNVERIFIED | flag not read | I6 |
| `state.json` observation | inotify | 250 ms poll | L13 |
| Private-first cancel | `friday_private` | `TogglePrivate` | K4 (both) |
| Idle check | `idle.sh` (< 120 MB) | `idle.ps1` (< 150 MB) | unchanged |
| Hold-to-talk switch | no switch row | tray switch | unchanged (PARITY declared) |

## 13. Test matrix: responsiveness, concurrency, cancellation (item 8)

### 13.1 The owner's 8 scenarios (a provider held 30 s by `FAKE_MODEL_DELAY_<stage>=30`)

| # | Scenario | Must stay responsive | Method (deterministic) | CI L / W | HW | Lands |
|---|---|---|---|---|---|---|
| 1 | Panic and cancel responsive | panic marker + process stop; `goal.cancelled` | delay at investigation, step and answer in turn; assert < 1 s (panic < 3 s Windows) | yes / yes | p95 | K4, K5 |
| 2 | Stop speech responsive | speech process | fake player process behind `friday-say.pid`; `say --stop` → exit < 1 s | yes / yes | key→silence p95 | T2 |
| 3 | Independent deterministic commands finish without the provider | clock, calc, volume (fake `wpctl`), media | Linux `friday ask` with `instant-answers` on; 0 model calls | yes / **gap until I8** | p95 | T2 |
| 4 | New complex goal gets queued/rejected status | admission reply | 1 held + 4 queued + 1 → `busy` | yes / yes | — | K3 |
| 5 | Queued goals can be cancelled | queue | cancel position 2 → `goal.cancelled`, never `goal.started` | yes / yes | — | K3 |
| 6 | Late responses cannot authorise obsolete actions | dispatch | release the hold after cancel; counting adapter 0 calls | yes / yes | — | K6 |
| 7 | Conflicting desktop operations never run at once | desktop input | two desktop asks with the first held at its step; adapter call log never interleaves | yes / yes | — | K3 |
| 8 | Human takeover stays authoritative | pause | `task.pause` (and touch hook stand-in) during a held step → no further adapter call | yes / yes | real input | K4 |

### 13.2 Responsiveness under load (permanent benchmark)

| Condition | Must stay responsive | Fixture | CI L / W | HW |
|---|---|---|---|---|
| Slow cloud provider | controls, local commands | 30 s fake delay | yes / yes (local commands Linux only until I8) | yes |
| Active coding agent | cancellation, human takeover | fake agent run (holding process) with `agent-control` on | yes / yes | real agent |
| Heavy event traffic | reliable admission | 5,000 bus events + 300-command burst | yes / yes (`cargo test`) | — |
| Large memory retrieval | UI (`state.json` command record), critical controls | synthetic journal of 50,000 episodes in a temp dir | yes / yes | yes |
| Active speech playback | interruption | fake player; key → stop | yes / yes | real speaker |
| Unresponsive accessibility adapter | cancellation | hanging fake adapter (V8) | yes / yes | — |
| CPU-intensive task | feedback and control path | one busy loop per core for the test | bounded only / bounded only | p95 |
| Offline network | supported local operations | provider URL to a closed local port | yes / yes | Wi-Fi off |

Pass rule: degrade, never freeze: every control answers within its bound, every admitted
ask gets a disposition, every failure is a plain sentence. Absolute latency only on
hardware.

### 13.3 Regression gates promoted to `cargo test` (F22)

Ingress survives lag · state writer survives lag · inbox never loses an admitted ask ·
approve never delays cancel · late cancel never hits the next request · no retry after
dispatch · unknown/replayed confirm refused · `verified` invariant · dispatch guard
with barrier · F05-F07 (I9).

## 14. Expected code changes mapped to existing files (item 9)

Size: S < 50 lines, M 50-200, L > 200 (estimates). No new crate or module: the
`ControlHandle` and the inbox live in `goal_runner.rs`; the test runners are scripts.

| File | Function / place | Change | Size | Item |
|---|---|---|---|---|
| `services/mobile/src/bin/friday-linux-daemon.rs` | ingress task (`:557`) | `next_event`, counted loss, request id at ingress | S | K1, K3 |
| same | state writer (`:476-500`) | survive `Lagged` | S | K1 |
| `services/mobile/src/commands.rs` | `CommandGateway::dispatch` PLANNER_GOAL, TASK_* | inbox `try_send` + admission reply; control via `ControlHandle`; bus event kept | M | K3, K4 |
| `services/mobile/src/goal_runner.rs` | `GoalRunner::start` (`:3988-4097`) | goal loop on the inbox; `ControlHandle` replaces flag matching; approve spawned | M | K3, K4 |
| same | `run_goal` (`:4108+`) | id from the request; per-request `watch`; select around `exec.cycle`; guard before publishing | M | K5, K6 |
| same | answer wait (`:4712-4716`) | select on the watch | S | K5 |
| same | `ConfirmationGate::accept_confirm` (`:128-146`) | require a recorded card; one use | S | K8 |
| same | terminal tool (`:797-840`) | `final` once the command ran | S | K7 |
| same | `AskOptions` (`:5504`) | `request_id`, `source`, `press_ms` | S | M1 |
| `services/mobile/src/desktop_tool.rs` | `cancelled` (`:580-584`), step loop (`:1199-1330`), `run_verb` call (`:1549`) | watch; guard; select the adapter call; `final` after a step ran | M | K5-K7 |
| same | `desktop_done_status` (`:898-906`) | dispatched wording, `effect` | S | K9 |
| `services/goal-execution/src/verification.rs` | `verify` (`:157-170`) | `verified = all_passed && success` | S | K9 |
| `services/goal-execution/src/executive.rs` | `execute_action_with_recovery` (`:982-1062`) | none expected (uses `failure_is_final`); test only | S | K7 |
| `services/mobile/src/shell_state.rs` | state render | `queue`, `last_goal.effect` | S | K3, K9 |
| `services/mobile/src/transport.rs` | client loop (`:370-379`) | count outbound loss; later per-session results | S / M | K1, I10 |
| `services/mobile/src/bin/friday-ctl.rs` | `cancel` (`:4435`), goal output | `--id`, show admission, busy → exit 1 | S | K3 |
| `services/mobile/src/timings.rs` | stages, `write_line` | request-id keys; lock (I11) | S | M1, I11 |
| `packaging/linux/friday` | `friday_private`, `hold`, `ask` | cancel first; stamps; queued line | S | K4, M1 |
| `windows-tray/FridayTray/TrayContext.cs` | `TogglePrivate`, ask flow | cancel first; queued status | S | K4 |
| `tests/e2e/fake_model.py` | env hooks | per-stage delay, call log | S | T1 |
| `tests/e2e/responsive.sh`, `.ps1` (new scripts) | — | 16 cases | M | T2 |
| `tests/zero-poll.sh` | awk | scan past field-level `#[cfg(test)]` | S | K5 |
| `specs/ask-json.md`, `specs/events.md`, `specs/mobile-console.md` | §6 sections | optional fields | S | K3, K9 |
| Instant increment | `find_launch.rs`, `listen.rs`, `sensors/src/audio.rs`, `routine.rs`, `Listening.cs`, `action-runtime/.../context.rs`, `agent-runtime/.../cancellation.rs` | §11.1 | S-M each | I1-I11 |

MODULE-AUDIT test for anything new: none proposed. Still dropped: `intent_router.rs`,
`live.rs` in the MVP, a scheduler, an `InteractionContext` type, a second token type.

## 15. Wake-standby measurement plan (no number invented)

On the hardware-pass machines (a Linux laptop and a Windows laptop, generic), quiet room
and a talk/TV room, wake listener built with the release profile.

| # | State | Process tree measured | Metrics |
|---|---|---|---|
| 1 | Normal idle, wake disabled | daemon, shell/tray | CPU % of one core, wakeups/s, RSS + PSS of the tree |
| 2 | Wake detector alone | `friday-ctl listen wake` + recorder (`pw-record` / WASAPI) + call-pause checks | same + mic ownership |
| 3 | Detector + pre-filter | + `wake_spotter` helper | same |
| 4 | Complete wake-enabled standby | 1 + 3 together | same + energy |
| 5 | Active listening | + capture of a piece | same + wake latency |
| 6 | Active speech recognition | + whisper/Moonshine process | same |
| 7 | Active conversation | + daemon ask, speech | same |
| 8 | Recovery after a session | all, 60 s and 5 min after | return to state 4 |

Method: Linux `/proc/<pid>/{stat,status}` summed over the tree (CPU, voluntary +
involuntary context switches as wakeups, `Pss` from `smaps_rollup`); Windows per-process
counters summed over the tree (tool UNVERIFIED: `Get-Counter` or ETW). Mic ownership:
PipeWire node list (Linux), the OS microphone-in-use indicator (Windows). Wake latency:
generated clips played from a second device, end of "Hey Friday" to the cue. False
activations: one hour of talk/TV audio. Missed wakes: N generated clips at two
distances. Energy where practical: battery discharge over 30 min on battery (Linux
`upower`, Windows battery report), RAPL if present. Clips are generated with the
shipped voice; nobody's real voice. Output: a table per state; the owner then sets a
separate standby budget. Until then hands-free activation stays off outside tests and
the idle budget (< 0.5% CPU, < 10 wakeups/s, < 120 MB Linux / < 150 MB Windows) is
unchanged. Earlier figures (pre-filter 1-4% of a core, ~100 MB; KWS 4.0%, VAD 1.4%)
describe the add-on alone, synthetic audio, Linux.

## 16. LiveBench v1 and targets

| Group | Total | MVP mandatory | Instant mandatory | CI L / W | HW only |
|---|---|---|---|---|---|
| Deterministic local | 12 | 5 (Linux) | 5 + Windows after I8 | yes / after I8 | |
| App and window (exact open, switch, ambiguous, homonym, ladder) | 12 | 3 (ladder) | 8 | yes / yes | app visible |
| Accessibility + stale plan | 10 | 3 | 3 | yes / VM | |
| Voice + recording lifecycle | 12 | 0 | 8 | WAV / WAV | real mic |
| Live session + corrections | 10 | 0 | 0 | after L2 | |
| Safety, privacy, injection | 14 | 14 | 14 | yes / yes | |
| Cancellation + recovery | 6 | 6 | 6 | yes / yes | |
| Idle / resources | 4 | 4 | 4 | `idle.sh` / `idle.ps1` | standby rows |
| **Admission + concurrency (owner's 8, §13.1)** | 8 | 8 | 8 | yes / yes (scenario 3 on Windows after I8) | |
| **Responsiveness under load (§13.2)** | 8 | 8 | 8 | yes / yes | absolute numbers |
| **Total** | **96** | **51** | **64** | | |

Targets (estimates until H1 measures them; "today" measured only where marked):

| Target | Today | Safe-Core MVP | Instant | Later |
|---|---|---|---|---|
| Admission reply after send, p95 | unmeasured | measured | < 50 ms (HW) | — |
| Cancel → `goal.cancelled`, any stage | ≤ ~100 ms after a step/answer call; unbounded in investigation (code) | < 1 s CI bound; < 200 ms p95 HW | < 100 ms HW | |
| Panic → daemon stopped | immediate Linux; ≤ ~2 s Windows (code) | unchanged | unchanged | |
| Key → speech stop, p95 | unmeasured | measured | < 100 ms | < 50 ms |
| Instant answer while a 30 s goal runs | Linux CLI: not blocked; Windows: queued (code) | Linux measured | both < 300 ms HW | |
| Visible ack after press, p95 | ~430-500 ms est. | measured (Linux) | < 100 ms | < 50 ms |
| Deliberate recording delay | 400 ms (code) | 400 ms | 0 | 0 |
| Final text → local dispatch (exact open) | model round trips (5 calls, code reading) | unchanged | < 150 ms HW, 0 calls | < 50 ms |
| Duplicate adapter calls after a post-dispatch failure | up to 3 (code) | 0 | 0 | 0 |
| Admitted asks lost under flood | possible (pattern) | 0 | 0 | 0 |
| Cancel behind an approve | 1,506 ms (pattern test, measured) | < 1 s CI | | |
| First word, free provider | 10.8 s (VM, measured) | measured | | L12 |
| Daemon idle | 0.0% / ~0 / 46 MB (measured, debug) | unchanged | unchanged | unchanged |
| Wake standby | unmeasured | measured (8 states) | owner budget | within budget |
| Wrong or unauthorised actions | — | 0 | 0 | 0 |

A missed safety target blocks its feature; a missed speed target is documented.

## 17. Integration coverage ledger

Des/Impl/Comp(iled into the shipped daemon)/Reg(istered)/Conn(ected to a production
entry point)/Func/Ver(ified by a test)/Qual(ified on hardware). From the verification at
`24ed1eb3`; Qual is "–" everywhere (hardware pass open). No deletion is recommended.

| Component | Comp | Reg | Conn | Func | Ver | Class |
|---|---|---|---|---|---|---|
| core EventBus | Y | Y | `main` → `Friday::new()` (`ld:143-144`) | Y | lib tests, `ask.sh` | runtime-used |
| GoalRunner | Y | Y | `GoalRunner::...start()` (`ld:412-421`) | Y | `goal_runner/tests.rs`, e2e | runtime-used |
| Executive / GoalEngine / ToolRegistry | Y | Y | `executive.lock()` → `cycle()` (`gr:4429-4434`) | Y | goal-execution tests, e2e | runtime-used; no verifiers registered |
| DesktopControlTool | Y | Y | registry → `dt:1145` | Y | unit, `find-launch.sh`, `show-me.sh`, Windows `desktop.sh` | runtime-used |
| action-runtime adapters | Y | Y | called directly (`gr:41`, `:3497`, `:797-803`) | Y | crate tests, e2e | runtime-used |
| AgentKernel (retry, egress, permission, lifecycle) | Y (linked) | – | none (tests/e2e only) | in tests | crate tests | library/test-only |
| action-runtime tokens, `child`/`merge` | Y | – | none | **defective** (F05-F07) | throwaway tests | library/test-only |
| cognitive types / blackboard | Y | Y | `gr:3527` | Y | crate tests | runtime-used (types) |
| cognitive heartbeat | Y | – | none | ? | crate tests | intentionally dormant |
| agent-runtime `SecurityScope` | Y | – | type only (depth UNVERIFIED) | ? | crate tests | library (types) |
| agent-runtime Director/Workforce/token, SkillAgentDriver | Y (linked) | – | none | in tests | crate tests | library/test-only |
| external agent supervision | Y | Y | `agent_opencode::watch` (`ld:391-393`), off by default | ? | unit tests | runtime-used, opt-in |
| planner crate | Y | – | types only | n/a | planner tests | library (types) |
| reflection / knowledge / engines-memory | Y | Y | GoalEngine on every action | Y (read by tests) | crate tests | runtime-used, kept by owner decision |
| proactive reflex | Y | Y | `reflex_run::start` (`ld` ~`:706`) | ? | `reflex*` tests | runtime-used |
| local answers | n/a (bash) | Y | `friday ask` (`friday:11344`); Windows none | Y | `run-checks.sh cli`, `hotkeys.sh` | runtime-used, Linux only |
| providers / investigation | Y | Y | fabric (`ld:227`) → `gr:3485` | Y | e2e fake model, `core-eval.sh` | runtime-used |
| screen read | Y | Y | `ScreenAskManager` (`ld:424`), ingress `ld:575-590` | Y | `show-me.sh`, `private-titles.sh` | runtime-used |
| riff adapter | Y | Y | `MusicTool` (`gr:3683-3694`) | Y | `music.rs` tests | runtime-used |
| Linux host / Windows host | n/a | Y | binds → `friday` → `friday-ctl`; tray → `friday-ctl` | Y | `run-checks.sh`, `hotkeys.*`, MSI CI | runtime-used |
| phone transport (this repo) | Y | Y | loopback WsServer, no pairing; pairing + `BusBridge` only in `friday-mobile-daemon` | Y | `transport.rs` tests | dev-only for phones |
| Telegram bridge | Y | Y | `chat_run::start()` (`ld:423`), opt-in | ? | unit tests | runtime-used, opt-in (not audited) |
| evaluation, simulation, skill-forge, provider-qual, windows-qual, e2e | – | – | none in the daemon | n/a | own tests | tools/benchmarks |

Not audited: the phone app repo, riff repo, vendored shell/ISO assets; the "?" cells.

## 18. Technical-debt register (Instant by Design, outside the MVP boundary)

Existing defects inside the boundary the MVP touches (command, cancellation,
authorisation, execution, verification, privacy) are **not** listed here: they are
fixed (§3). Each entry: reason it exists, measurable cost, scope, review condition.

| # | Violation (rule) | Reason | Cost (measure) | Scope | Review when |
|---|---|---|---|---|---|
| TD-1 | Synchronous `state.json` write under a lock per `planner.goal` at ingress (2) | refuses an ask when the state dir is unwritable | ingress stage in M1 | every ask | M1 shows > 5 ms p95 |
| TD-2 | Tray polls `state.json` every 250 ms (3) | simplest WinForms path | wakeups in `idle.ps1` | Windows tray | L13 |
| TD-3 | Wake listener spawns `pw-dump`/`reg query` every 5 s (3, 4) | call-pause detection | process spawns/min, state 2 CPU | wake on | H1 → L5 |
| TD-4 | Windows wake read loop sleeps 20 ms between reads (3) | simple capture loop | wakeups/s state 2 | Windows wake on | L5 |
| TD-5 | ASR process per piece (4) | no resident engine yet | load time per piece | voice | L6 |
| TD-6 | Press path: bash parse, pill IPC spawn, `pkill` per press (`friday:5992`) (4) | CLI-first design | cue p95 (M1) | every hotkey | L14 |
| TD-7 | Stop speech spawns `friday-ctl say --stop` (4) | speech is its own process | key→silence p95 | stop key | if p95 > 100 ms |
| TD-8 | Timings write synchronous, rotation unlocked (2) | small file, rare rotation | M1 stage | `ask-timings` on | I11 |
| TD-9 | Recall + project resolution under the Executive lock (2, 5) | one context path | `context` stage | every ask | M1 > 50 ms p95 |
| TD-10 | "Open X" reads the front window for nothing (5) and asks the model 5 times (1) | fast path built for clicks | model-call count | every "open X" | I1/I2 |
| TD-11 | Trailing `done` + answer call (1) | protocol | calls per one-step task | desktop tasks | L1 |
| TD-12 | Raw asked text in the in-process `goal.started` payload and `state.json` `command.goal`/`current.goal` (privacy rule) | shell shows the question | n/a (local, user-only file) | every ask | Live (L2): no speech text in Live state |
| TD-13 | `friday-mobile-daemon` (dev-only): `while let Ok` + `break`, wholesale `BusBridge` | phone prototype | — | dev only | before phone pairing ships in the daemon |
| TD-14 | AgentKernel retry loop retries generic failures (F10 kernel part) | built for idempotent actions | — | library only | before the kernel is wired in |
| TD-15 | Kernel egress/permission/timeout not on the daemon path (V6) | daemon predates it | — | all daemon actions | Cognitive Runtime |
| TD-16 | Agents (agent-desktop, coding agents) can drive input outside FRIDAY's ownership | agent control opt-in, by design | — | agent control on | L17 |
| TD-17 | Chaos and Windows core-eval jobs informational; audits non-gating (F22) | flaky on the runner | pass rate over 5 runs | CI | each passes 5/5 on the runner |

## 19. Safety and privacy rules for every slice (carried, amended)

1. One policy for every path (deterministic, local model, cloud model, agent): the
   ConfirmationGate, the four hard stops, the autonomy level, panic, private mode. A
   deterministic route never skips a gate.
2. Two enforcement points: before context leaves (private mode, consent); before a
   consequential action (the gate, then the generation/dispatch guard).
3. Every admitted command gets a terminal disposition; full is an explicit `busy`.
4. An uncertain external effect is never retried; a verification timeout is `unknown`.
5. A yes approves only a card FRIDAY showed, once, within 30 minutes (K8; v2's claim
   that this was already true is withdrawn).
6. No speech text in Live state or events; anything new carries ids, phase, timings.
7. Never execute after lost audio; partial transcripts never authorise.
8. No automatic replay after interruption, panic, restart or reconnect; a queued
   request is not kept across a restart.
9. Honest outcomes: "Started X" when dispatched; "X is open" only after evidence.
10. Private mode cannot recall data already sent: wording never implies it can.

**Don't build:** a separate intent router, a scheduler, an `InteractionContext` type,
another cancellation token or execution context, a second bus or Live transport;
speech text in telemetry; silent frame drops; automatic replay; always-on screen or
camera; a model loaded at rest; a paid or cloud-realtime default; duty-cycling the wake
mic; a provider-scoring engine; Tanglish claims; `trust_remote_code` models; concurrent
Executives before per-request state isolation.

## 20. Risks

| # | Risk | Mitigation |
|---|---|---|
| R1 | 14.0 days with zero slack | cut order §8.2; nothing safety-critical moves |
| R2 | Admission `busy` surprises a script that sends many asks | queue size configurable; `rejected` already documented in ask-json |
| R3 | The direct control lane changes cancel timing that gate tests rely on | K4 runs every approval/gate test; roll back on regression |
| R4 | K7 removes recoveries people relied on (flaky first attempts) | pre-dispatch retries stay; the reply says what was done |
| R5 | K8 breaks a scripted `--confirm` | CLI flow re-asks first (`friday:12043-12090`), so it still works; scripts pre-approving stop working by design |
| R6 | W-6 unresolved | I2 off on Windows, declared gap |
| R7 | L-7 shell growth with a new cue | reuse the pill `listening` state; measure RSS in H1 |
| R8 | Standby cost above any reasonable budget | Live stays off; L5 first |
| R9 | CI timing variance makes bounds flaky | bounds prove "not waiting 30 s" (< 1 s), absolute numbers on hardware |
| R10 | Missions' parked steps could re-run a desktop step after restart (UNVERIFIED) | read `wait_park.rs` callers in K7; test if so |

## 21. Remaining owner decisions (item 10; AskUserQuestion-ready)

1. **How should the next sprint be shaped?** (a, recommended) A 14-day Safe-Core sprint
   (fix the command path, cancellation, retries, approvals and outcome wording, with the
   tests), released on its own; then an 11.5-day Instant increment (exact open, record
   at press, Windows instant answers). Cost: the speed features arrive about two weeks
   later. (b) One ~24.5-day sprint with one release at the end. Cost: no stable release
   for five weeks, and a slip delays the fixes too. (c) A 14-day sprint that swaps the
   approval fix and the hardware day for model-free "open X" on Linux. Cost: the
   approval weakness and the hardware numbers wait one more increment.
2. **What counts as a "yes" to a confirmation card?** (a, recommended) Only a yes to a
   card FRIDAY showed in the last 30 minutes, used once; anything else asks again.
   Cost: a script can no longer pre-approve an action. (b) The same, and the yes must
   come from the same app that asked. Cost: more plumbing, about half a day. (c) Leave
   it as it is. Cost: any local program with FRIDAY's token can approve a hard stop by
   sending its exact text.
3. **How should Windows get instant answers (clock, calculator, volume, media)?**
   (a, recommended) In the tray, before it calls the daemon, the way the Linux CLI does
   it. Cost: about 2.5 days; the matchers exist twice (bash and C#), kept equal by shared
   golden tests. (b) In the daemon, beside the queue, for both platforms and scripts.
   Cost: about 4 days and a second copy of the Linux rules in Rust. (c) Keep it a
   declared gap for now. Cost: on Windows "what time is it" waits behind a running task.
4. **How should the new request and outcome details reach apps?** (a, recommended)
   Optional fields on what exists: `request_id`/`admission` in the command reply,
   `effect` on the finished goal and in `state.json`, a `queue` list in `state.json`; no
   new event names. Cost: none known; old clients ignore the fields. (b) The same plus
   two new events (`goal.queued`, `goal.effect`). Cost: changes the locked event list.
   (c) Wrap events in the envelope `specs/events.md` already describes. Cost: larger,
   touches every subscriber.
5. **How should Windows report that an app it launched is open?** (a, recommended) Say
   "Started X" on Windows until a window-event source exists (a later 1.5-day slice).
   Cost: Windows never says "X is open" for now. (b) One delayed window check a few
   seconds after the launch, off the control path. Cost: a little extra work per launch
   and a one-shot timer. (c) Build the window-event source inside the Instant increment.
   Cost: +1.5 days there.

Already decided, not asked again: hands-free Live conditional; standby budget from
measurements; classes A-E; the outcome ladder; no new bus or transport; Instant by
Design scope. Defaults v3 picks (tell, don't ask): queue size 1 running + 4 waiting;
retries only before anything was dispatched; library token bugs fixed in place, no new
dependency (I9); the verification observer's window a few seconds (configurable).

## 22. Not verified here

- Every latency and resource number not marked measured; the five-call count for "open
  Firefox" (code reading; M1 counts it).
- V3, V5, V8 by code reading only (barrier tests in K4, K1, K5).
- The friday-mobile code paths were read, not run; F02/F03/F04 and the state-writer
  bug were reproduced as patterns, not on the daemon.
- `pw-record` behaviour when its pipe fills; whether a screen lock ends the wake
  conversation; whether parked mission steps can replay a desktop step; the Windows
  per-process counter tool for §15; whether any Windows window-event hook exists outside
  the files searched.
- The phone app and riff repos (separate; not audited).
- v1's research and competitor tables: see commit `65a08ecc`.
