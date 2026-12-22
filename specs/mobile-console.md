# FRIDAY Mobile Console — M6

**Status:** 🟢 M6.1 done · M6.2a done · M6.2b client **builds + lints green**
(protocol `1.0`, explicit connection states) · **Client Qualification pending**
(on-device Demo 001)
**Owner:** Reliability Engineering
**Rule:** Evidence-based. The phone is a *remote terminal* for FRIDAY running on
Windows — **never** a second AI. The J7 is display + microphone + speaker +
camera + notifications. All intelligence stays on the PC. The Mobile Protocol is
now a **versioned API** (`clients/README.md`); clients are qualified like any
other subsystem (`specs/client-qualification.md`).

## Why now

Every subsystem so far has been *built*. The mobile console is the **first real
client** of FRIDAY: it exercises the Planner, AgentKernel, Windows Bridge,
Inference Fabric, Memory, telemetry and recovery **every day**. That usage is the
strongest qualification signal we have.

## Architecture

```
          Windows PC — FRIDAY daemon
   ┌──────────────────────────────────────┐
   │ Planner · AgentKernel · Windows Bridge│
   │ Inference Fabric · Memory · Recovery   │
   │            services/mobile  ◄──────────┤  WebSocket + HTTPS
   └──────────────────┬───────────────────┘
                       │  (mobile service is the ONLY phone-facing surface)
              WebSocket (realtime) + REST (login/config)
                       │
              ┌────────▼─────────┐
              │  Samsung J7       │
              │ FRIDAY Launcher   │
              │ Dashboard/Tasks/  │
              │ Terminal/Files    │
              └──────────────────┘
```

The phone talks **only** to `services/mobile`. It never touches the Planner
directly. The mobile service relays commands inward and events/telemetry
outward, reusing `friday-capabilities` `ServiceStatus` / `Telemetry` and the
core event bus for the dashboard.

## Communication

- **WebSocket** for realtime: tasks, logs, streaming, notifications, telemetry,
  auth handshake, command/result.
- **REST** only for: login, config download, asset downloads.
- JSON wire protocol (`protocol.rs`), tagged `type` for routing.

### Command admission: two bounded queues, `busy`

A command a client sends (`type: "command"`) waits in one of two bounded queues
until the daemon takes it. Admission never waits for room (`try_send`) and never
drops a command without telling the sender:

- **control** (64 slots): `task.cancel`, `task.pause`. Its own consumer, so a cancel
  never waits behind ordinary commands.
- **ordinary** (256 slots): every other method, taken one at a time.

When the command's queue is full the sender is told at once, on its own
connection, with an ordinary `command_result` that carries the new optional
`admission` field (old clients ignore unknown fields and still see `ok: false`
and the `error` text they already show). The frame itself still waits for that
client's own socket, like any message to it:

```json
{ "type": "command_result", "id": "<the command's id>", "ok": false,
  "result": { "admission": "busy",
              "error": "busy: too many commands are waiting, try again in a moment" } }
```

`busy` means the command was **not** taken and nothing was done; asking again is
safe. A command that was taken is answered later as before, through the shared
outbound channel: `ok: true` with its result, or `ok: false` for what the daemon
refuses once it has it (bad token, unknown method, a `state.json` write failure,
a screen ask already running or cancelled). That channel is bounded and a client
that falls far behind can miss results; a result goes only to the connection that sent the
command (K11, below). `pet_touch` (no id) gets
`{ "type": "error", "code": "busy", "message": "..." }` instead. If nothing is
consuming the queues (the daemon is going away) the answer is the existing
`error` message `internal` / `command channel closed`.

### `planner.goal`: a request id before acceptance, running, queued or busy

The daemon works one goal at a time. An ask is **admitted** into the runner's request
table before the sender is told it was accepted: it gets a request id (`goal-<uuid>`)
that it keeps from then on (it is the `id` in `goal.started` and the terminal events,
and the `task_id` of `task.cancel` / `task.pause`). The table holds 1 running and 4
waiting asks (`FRIDAY_GOAL_QUEUE` sets the waiting places, 0 to 64). The reply carries
four new optional fields next to `accepted`:

```json
{ "type": "command_result", "id": "<the command's id>", "ok": true,
  "result": { "accepted": true, "request_id": "goal-3f9c...",
              "admission": "queued", "position": 2, "generation": 7 } }
```

`generation` is a number this daemon run gives each admitted ask and never uses
twice (K4). `task.cancel` / `task.pause` may send it next to the id, so that a late
control for one ask can never be taken for another.

- `admission: "running"`: nothing was ahead; it starts next (no `position`).
- `admission: "queued"`: `position` asks are ahead of it (1 = it runs after the one
  now running). It is visible in `state.json` `queue` and can be cancelled by its id.
- `admission: "busy"` (with `ok: false`, same shape as the transport's `busy`): the
  running ask and every waiting place are taken. Nothing was admitted, so there is no
  `request_id`; asking again later is safe. `friday-ctl goal` exits 1.

`task.cancel` with a waiting ask's id removes it: it ends as `goal.cancelled`
(`"started": false`, never a `goal.started`) and never reaches the model. With the
running ask's id it stops it as before. The table is in memory: after a restart nothing
waiting is replayed, and old ids mean nothing. `plan.goal` is still published on the
bus for observers, now with `request_id`, `admission` and `position`.

### Results go to the session that sent the ask (K11)

A result is for the connection that sent the command, not for every connected client:

- A `command_result` is sent only to the connection that sent the command. The command id
  is the client's to choose and is only its own: inside the server the sending session's id
  is put in front of it and taken off again when the result goes out, so two connections that
  use the same id never receive each other's result, and a result for a connection that has
  closed reaches nobody. A result with no `id` (the pet's touch) goes to all.
- `context.progress` (a screen ask's answer so far and its receipt) carries the command's
  `id` and goes to that connection only.
- The bus bridge (`friday-mobile-daemon`) sends an ask's answer to the session that sent it,
  found from the `reply_to` its `plan.goal` carries (the sender's transport session id; it
  is removed before the event leaves the bridge): `goal.progress` (the answer so far) only
  to that session; the terminal `goal.completed` / `failed` / `cancelled` / `paused` /
  `recoverable` in full to that session, and to every other session the same event without
  the answer text (`result`, `error`, `reason`, `failed_reason`, `last_observed_state`,
  `evidence`, `needs_confirmation`, `used`, `sent`, `memories`). The two copies carry `_to` and `_except` (the session id) while inside the
  server; a client never sees either. `goal.started`, `plan.goal` and every other event stay
  for all. An ask nobody on this socket sent (a spoken turn, a standing task) has no sender
  and is for all, as before.
- A client that needs an answer it did not ask for reads `state.json` (`last_goal`,
  `recent`), as the shell and the tray do. Nothing here adds answer text to any broadcast.

An ask's answer is found by its request id (`state.json` `recent`, see `events.md`). After a
restart the queue, the request table and `recent` are gone: an id asked about then is
unknown ("FRIDAY restarted; I don't know whether it finished"), and nothing is re-sent
(no replay after a reconnect, a crash or a restart).

### `planner.goal` timings: the press stamp (I0)

Two more optional params, for the timing contract (`ask-timings`, `timings.jsonl`):

| Param | Meaning |
|---|---|
| `press_boot_ms` | when the host handed the ask on, in milliseconds since boot on a clock that never goes back and that the daemon reads too: Linux CLOCK_BOOTTIME (`friday ask` with its words in hand; `friday-ctl` passes `FRIDAY_PRESS_BOOT_MS`; the shell reads `/proc/uptime`), Windows `GetTickCount64` (the tray reads `Environment.TickCount64`, the same call, to the system timer's 10 to 16 ms; it counts time asleep, so a short sleep before the daemon's reading adds to the age). The Windows tray stamps the talk key's words, a question typed into the pet's box and a confirmed pet drop, after its own file and guide lookups. The daemon records `press` (the age of that stamp when the ask arrived) and ignores a stamp from the future or older than a minute. Hosts without a stamp, and old hosts, send nothing: the `press` stage is then absent, never invented. Typing time in an ask box is not FRIDAY's, so a box ask, a screen ask, a standing task, a confirmation and a retry carry none |
| `shown_boot_ms` | when the call that shows the host's first card for the ask returned (the tray's "Thinking" card; not the pixel), on the same clock (`FRIDAY_SHOWN_BOOT_MS`). Only with a `press_boot_ms`: the daemon records `react`, the milliseconds from the press to this stamp, when both are of now and the card is not before the press; otherwise nothing. A Linux host could send the same from the shell's first draw (`/proc/uptime` when the pill appears, passed to `friday ask`); not built |

The daemon times an admitted ask by its `request_id` in `timings.jsonl` (beside `state.json`;
local, never sent anywhere): one line `{ts, goal_id, stage, ms}` per stage, plus `at` (ms since
the daemon got the ask) for the stages on the ask's own clock. Stages: `press`, `react` (the host's press stamp to its first card's show call, when it sent both), `admission`,
`context`, `feedback` (the first acknowledgement a host can show, `goal.started`), `dispatch`
(the first action the final dispatch check let through), `verification` (from that dispatch to
the end of the cycle), and, from the moment a cancel was accepted, `cancel_ack`, `termination` and
`release`. Durations are monotonic; `ts` only picks the days. No line has any text (the two
context booleans `screen` and `selection` aside; a `hedge:first|second:<provider>` stage label
carries the provider's name, never text). An ask turned away as `busy` has no stages, and
nothing is recorded in private mode (the marker `friday private on` writes counts at once).
`verification` is what remained of the cycle after the first action was sent: the call's running
time and its checking together, not a separate check. The screen capture's `capture` line is
attributed to the id the client gave the ask, as it always was. `ask-timings` off stops new
asks being recorded within about 2 seconds; an ask already being timed finishes.
`friday-ctl timings` shows them.

### `planner.goal` confirmations: an issued approval (K8)

A yes is not a matching string. Every question FRIDAY stops on (the four hard stops, text
from outside, a first send, an ask-all question, a screen that changed under a step) is
an **approval record** in the daemon's table, and `goal.failed`'s `needs_confirmation`
carries its `approval_id` (optional field). A confirming ask is `planner.goal` with the
same goal and three more optional params:

| Param | Meaning |
|---|---|
| `confirm` | the action text of the card (as before) |
| `confirm_id` | the card's `approval_id` (up to 64 characters) |
| `confirm_by` | `"act"` when the host answered by itself at the owner's "act" level; absent for a person's yes |

**The record:** `approval_id`; origin (the request id and session that raised the card);
action (tool and the exact action text); target (what the card is bound to, where
something can be read: the app in front for a desktop step, the shell's working folder
for a terminal command; a file path and a first send's host are in the action text itself,
and where nothing could be read the card is bound by its text alone: on Windows the
terminal's working folder cannot be read, so a Windows terminal card is bound by its text
only); authority (why it
asked: the hard stop, text from outside, a first send, the autonomy level; and who may
answer: a person always, the "act" level only for a step that is none of those); epoch;
time on a monotonic clock (the wall clock too, which keeps counting while the machine
sleeps); state (`issued`, claimed by the request that carries the yes, `consumed`, or
withdrawn). The table holds 256 records (the oldest go first) and lives in memory only.

**Accepted only if** the id is known, unused, at most 30 minutes old, from the same epoch,
asked in the same conversation (`conversation`, else the connection's own session: a yes
from another conversation is refused), the words presented equal the card's action, and
the answerer is allowed. `friday-ctl` keeps the conversation that asked when it answers a
card (`--confirm-id`), however long the card sat, so a card shown for 20 minutes can still
be answered. The yes is for the tool the card was issued for: the same words asked of
another tool are another question. The epoch moves
when panic, private mode or the autonomy level changes (the daemon sees it when a card is
issued and when a yes arrives, and, since K10, at the first boundary that reads the private marker: the final dispatch check and the control lane's cancel). The target must
still match right before the step acts (the desktop and the terminal check it; a mismatch
withdraws the card and asks again with a new one).

**Used up where the step is really sent.** For the terminal and the desktop that is the
final dispatch check (K6, `events.md`): the yes a request carries is consumed in the same
critical section that marks an action sent, after every other refusal. Every other tool
(a file write, the Windows host, the browser, system packages, agents, MCP tools) uses it
up at its own gate, where it accepts the yes for the very action and tool the card was
issued for, and (for the tools behind the dispatch wrapper) gives it back if the tool then
refuses and says nothing was sent (`pre_dispatch`); the wrapper that checks such a tool as a whole at its start does not use
it. So a cancel, a pause, a private-mode refusal, a busy desktop or a refusal behind the
gate never burns a good yes; a request that ends without sending anything hands its claim back and the same card
can be answered again (within the 30 minutes). A yes that has expired or whose epoch has
moved on by then is refused at that check and nothing is sent. A call that passed the
check and then turned out never to have been sent (the program was not there; the terminal
and the desktop) has still used the yes. The send of a first request to a new provider host is its own dispatch.

**Refusals** (the action is asked again with a new card; the reason is in `error`):

| Why | Said |
|---|---|
| no id (a bare confirm string) | That yes did not come with the question it answers, so I did not do it. |
| unknown id (also: any id from before a restart) | I have no question with that id (FRIDAY may have restarted since), so I did not do it. |
| already used | That question was already answered once, so I did not do it again. |
| older than 30 minutes | That question is from N minutes ago, so I did not do it. Ask again if you still want it. |
| other words | That yes was for a different action than the one now asked, so I did not do it. |
| other epoch | Panic, private mode or your autonomy level changed since I asked, so I did not do it. |
| `confirm_by: "act"` for a hard stop | This needs your own yes (why); an automatic OK can't answer it. |
| `confirm_by: "act"` for text from outside or a first send | This one always needs your own yes; an automatic OK can't answer it. |
| `confirm_by: "act"` for a changed plan, a step with no undo at the act level, or a step the confidence gate is not sure about | This needs your own yes (why); an automatic OK can't answer it. |
| another conversation | That question was asked in another conversation, so I did not do it. |
| the window or folder changed | What it was about is not the same any more, so I did not do it. |

Cross-device answers that go through the host's card (the phone or the pet answering the
CLI's waiting card, a spoken or typed yes) stay as they are: the host presents the id when
it sends the confirming ask. `friday-ctl goal` takes `--confirm-id` and `--confirm-by`.
A host that cannot present the id has no way to say yes: its confirm is a bare string and
is asked again (never a silent pass).

**Trust boundary.** The id proves "a card FRIDAY issued, unused, unexpired and unchanged",
not that a person pressed yes. Any process of the same user that holds the 0600 ingress
token and can read `state.json` can read an issued id and present it. If an operation
cannot be bound this way, it stays off until it can. The `conversation` a yes is bound to
is supplied by the caller and not authenticated (it is readable from the `conversation`
file next to `state.json` and from `conversations.json`), so the binding prevents an
accidental confirm from another conversation, not a malicious process of the same user.
The `stale-approvals` switch no
longer turns the binding off: it keeps only its wording.

### `task.cancel` / `task.pause`: by id and generation, answered at once (K4)

Both go in the control queue, and the daemon acts on them right away, in the control
consumer, by request id (and `generation`, when the sender sends it): it never waits
for the ordinary queue, the runner, the Executive or a `state.json` write, so the
answer comes while a goal is held at the model. The `command_result` keeps
`accepted: true` and `ok: true`, and carries new optional fields, `request_id`, the
`generation` it was admitted under, and the state in `cancel` (or `pause`):

```json
{ "type": "command_result", "id": "<the command's id>", "ok": true,
  "result": { "accepted": true, "request_id": "goal-3f9c...", "generation": 7,
              "cancel": "acknowledged" } }
```

| `cancel` | Meaning |
|---|---|
| `acknowledged` | It is the running ask and has been told to stop (K5: its watch is set, so a step held at the investigation, a desktop step or the answer ends at once, not at the next boundary); it ends as `goal.cancelled`. Nothing had been sent: the final dispatch check (K6) now refuses every step after this, so the end is `prevented`. |
| `dispatched` | As `acknowledged`, and a step of it had already passed the final dispatch check (K6): the action reached the OS or app (`"dispatched": true`). Cancel is not undo; nothing says it was reversed. |
| `terminating` | As `acknowledged`, and an action already sent to the desktop adapter is still running and cannot be stopped from here (`"terminating": true`, `"dispatched": true`). The desktop stays held until it returns; the next ask's first desktop step waits for that, up to 5 s, and is refused with "the last action hasn't finished; I didn't act" when it does not come. Cancel is not undo. |
| `prevented` | It was waiting: it is gone, never starts, ends as `goal.cancelled` with `"started": false`. |
| `finished` | It had already ended; `outcome` says how (`completed`, `failed`, `cancelled`, ...). Nothing was touched. |
| `unknown` | Not the running or a waiting ask: never admitted, from before a restart, expired, or another generation than the one named. Nothing was touched. |

`pause` answers `acknowledged` (the running ask will stop at its next boundary and end
as `goal.paused`), `queued` (it has not started: nothing to pause), `finished` (with
`outcome`) or `unknown`. A cancel or pause never touches a request other than the one it
names: a late one for an ask that ended is `finished`, never applied to the next ask.
What became of a cancelled ask's work is in `state.json` `last_goal.cancel` (see
`events.md`, including the final dispatch check that makes `prevented` exact). A screen ask (`context.read`) is cancelled by its command id and answers on
its own `command_result`, so a `task.cancel` for it reads `unknown` here.

`task.approve` (it approves a held memory episode) is taken on the ordinary queue and
waits for the Executive on its own task, for at most two minutes, and at most 8 wait at
once; one that does not fit, or that waits out the two minutes, is dropped (the episode
stays held; send it again). It never delays a cancel or a pause. Its
reply is `{ "accepted": true }`, as before.

The bus `task.cancel` / `task.pause` event is still published for observers, with
`generation` when the client sent it.

## Authentication (Alpha = pairing code)

```
Code on the PC  →  Type it on the phone  →  Save Token  →  Reconnect
```

1. The PC shows a short `pairing_code` (8 digits, valid 2 minutes). It is shown
   on the PC only: the server never sends it to a phone.
2. An unpaired phone sends `Hello`; the server answers `AuthChallenge { challenge }`,
   a fresh random challenge for that connection.
3. The user types the code on the phone, which sends `AuthResponse { code, signature }`
   where `signature = sha256(challenge + code)`.
4. Server validates, issues a `token` (uuid), phone persists it.
5. Reconnect sends `Hello { token }`; server validates and skips pairing.

Five wrong answers discard every pending code and block new ones for five
minutes, so the short code can't be guessed online.

> Alpha note: the link is a plain WebSocket, not encrypted, and the phone sends
> the code across it. Someone who can watch the network (shared Wi-Fi) can read
> the code while you pair. Pair at home or on a network you trust until the link
> is encrypted (a TLS or key-exchange follow-up, not Alpha).

## M6 roadmap

### M6.1 — Mobile Transport (this slice)
- `services/mobile` crate: WebSocket server, framed JSON protocol, QR-pair auth,
  heartbeat, notification/event broadcast, command ingress.
- Unit + integration tests (spin a local WS server, full auth handshake, command
  round-trip, event broadcast).
- Reuses `friday-capabilities::orchestrator::{ServiceStatus, Telemetry}` and
  `friday_capabilities::model::Health` for the dashboard payloads.

### M6.2 — FRIDAY Launcher (split into disciplined slices)

#### M6.2a — Live daemon integration ✅ DONE
- `MobileSession` abstraction (`session.rs`): `phone_id`, `authenticated`,
  `connected`, `subscribed_events`, `pending_approvals`, `active_tasks`,
  `capabilities{voice,camera,notifications,speaker,microphone}`. `SessionRegistry`.
- `BusBridge` (`bridge.rs`): subscribes the core `EventBus` and forwards every
  event as a `ServerMessage::Event` (grouped topic: `tasks`/`plans`/`notifications`
  etc.), `translate()` maps planner kinds → friendly topics. Never polls.
- `SystemProbe` (`probe.rs`): real host CPU/RAM/Disk telemetry via `sysinfo`,
  published onto the bus (no fake numbers).
- `CommandGateway` (`commands.rs`): structured commands
  (`planner.goal` with optional `web: true`, `task.cancel`, `task.pause`, `task.approve`, `system.info`)
  → real bus `Event`s, not stubs.
- `WsServer` now carries `sessions: Arc<SessionRegistry>`; inserts/updates/removes
  sessions on connect/auth/command/disconnect; tracks `active_tasks` /
  `pending_approvals`.
- `bin/friday-mobile-daemon.rs`: wires `Friday` runtime → bus → probe + bridge +
  command gateway + WS server.
- **End-to-end test** `live_integration_real_telemetry_and_command` proves: real
  `telemetry.system` from the bus reaches the phone, and a `planner.goal` command
  round-trips back onto the bus and a `CommandResult` returns to the phone.

#### M6.2b — Android Launcher (scaffold) ✅ BUILDS + LINTS GREEN (APK produced)
- Kotlin + Compose client under `clients/android/`. Architecture split into
  `protocol/ network/ data/ domain/ ui/ notifications/` — only protocol DTOs,
  never FRIDAY internals. Covers M6.2b.1–b.5 + launcher + lock screen + M6.2.6
  notifications. See `clients/android/README.md`.
- **Protocol `1.0`**: handshake exchanges `protocol` in `Hello` + `Welcome`
  (`PROTOCOL_VERSION` in `protocol.rs`); clients announce version, server rejects/
  negotiates incompatible ones. Versioned deliberately, never broken casually.
- **Explicit connection states**: `Disconnected · Connecting · Authenticating ·
  Connected · Degraded · Reconnecting`. Failures move to `Reconnecting` (bounded
  auto-retry). The launcher never guesses connection state.
- **Task detail reordered chronologically**: Goal → Planner → Execution →
  Recovery → Evidence → Logs (Evidence outranks raw Logs).
- **Build-verified 2026-07-15**: `assembleDebug` BUILD SUCCESSFUL (Gradle 8.2 +
  JDK 17 + SDK platform-34/build-tools 34.0.0), `app-debug.apk` produced,
  `lintDebug` 0 errors. Compose enabled via
  `composeOptions { kotlinCompilerExtensionVersion = "1.5.10" }` (the
  `org.jetbrains.kotlin.plugin.compose` plugin only exists from Kotlin 2.0). See
  `specs/client-qualification.md` for the full verification record.
- **Qualification**: gated by `specs/client-qualification.md` (Build · APK · Lint ·
  Instrumentation · Protocol · Manual Demo) and **Demo 001**. Not merged until the
  five merge verifications pass on real hardware.

#### M6.2c — Live command execution
- Wire launcher buttons (pause/cancel/approve/goal) to real gateway commands.

#### M6.2d — Notifications
- `notification.*` events surfaced on the phone; phone notification shade bridge.

#### M6.2e — Approval dialogs
- `task.approve` request/response UI; pending_approvals tracked in session.

#### M6.2.6 — Notification actions
- Failed-task notification with [Open]/[Retry]/[Ignore] emitting real protocol
  commands (already scaffolded in the client; wired to `M6.2c`/`M6.2e` methods).

#### M6.2.7 — Session Transfer (pre-voice)
- Task in flight on Desktop continues seamlessly on Phone and back. Makes FRIDAY
  feel like one system. A protocol capability (`session.transfer`), not client
  logic. Logged before M6.3.

### M6.3 — Voice Remote
- Push-to-talk; record on J7, stream audio to PC; PC runs Whisper + VAD + LLM.

### M6.4 — Vision Remote
- Camera streaming / screenshot → PC vision model → Planner.

### M6.5 — Remote Control
- Approvals, Terminal (persistent TerminalAdapter session), Files (Filesystem
  Adapter), Recovery, Benchmarks.

## What NOT to do

- Do **not** run AI / STT / vision on the J7. It is a thin client.
- Do **not** expose Android to the user (launcher = "FRIDAY OS" skin).
- Do **not** let the phone call Planner/Inference directly — everything via
  `services/mobile`.

## Acceptance criteria (M6.1 exit)

- [x] `friday-mobile` builds clean (fmt / clippy `-D warnings` / tests).
- [x] Wire protocol documented (this file + `protocol.rs` doc-comments).
- [x] Full QR-pair handshake testable without a phone (integration test).
- [x] Command ingress + event broadcast round-trip verified by test.
- [x] Server degrades gracefully when a client disconnects / sends garbage.

## Acceptance criteria (M6.2a exit)

- [x] `services/mobile` subscribes the real core `EventBus` (no polling).
- [x] Real `telemetry.system` (sysinfo) reaches a connected phone via the bridge.
- [x] Structured commands (`planner.goal`, `task.*`, `system.info`) emit real bus
      events through `CommandGateway`.
- [x] `MobileSession` lifecycle tracked in `SessionRegistry` across connect/auth/
       command/disconnect.
- [x] End-to-end test proves telemetry-in + command-round-trip without a phone.

## Acceptance criteria (M6.2b exit → 🟢 Client Qualified)

- [x] Android project builds clean (`assembleDebug` BUILD SUCCESSFUL; release not
       yet configured).
- [x] `./gradlew lint` clean (errors zero).
- [ ] At least one instrumentation/smoke test exercises launch + handshake.
- [x] Client DTOs verified against `services/mobile/src/protocol.rs` (protocol `1.0`).
- [ ] **Demo 001** performed on the J7 against `friday-mobile-daemon`.
- [ ] The five merge verifications recorded: APK builds · QR pairing works · live
       telemetry updates · `Open Notepad` works · notification `Retry` executes.
- [ ] Client UI frozen after Demo 001 (no new screens until desktop matures).

See `specs/client-qualification.md` and `clients/README.md`.
