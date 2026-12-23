# Events Specification (locked)

The event vocabulary is the contract every subsystem speaks. It is **frozen**: do
not edit event names or payloads. New subsystems consume and produce these events;
they do not invent parallel vocabularies.

## Vocabulary

Defined in `friday-planner/src/events.rs`. All events are bus messages.

```
goal.raw            — raw user input arrives (produced by UI/ingress)
intent.created       — Intent engine classified the goal into an intent
plan.created         — Planning engine produced a TaskGraph
task.started         — a task node began execution
task.completed       — a task node finished successfully
task.failed          — a task node failed
task.retry           — a task node is being retried
exec.action          — kernel dispatches an action to a service
exec.result          — service returned an ActionResult
verification.started — Verification engine began checking a result
verification.passed  — result satisfied the goal/constraints
verification.failed  — result did not satisfy the goal/constraints
```

## Rules

- A subsystem must declare, in its spec, which events it **consumes** and which it
  **produces**.
- `exec.action` / `exec.result` are the only execution boundary events; everything
  between `plan.created` and `task.*` is planner-internal.
- `task.failed` must be followed by `task.retry` or `task.completed`/`task.failed`
  terminal; the kernel owns retry policy (`DEFAULT_MAX_RETRIES`).

## Event envelope (deferred, non-breaking)

Rather than retrofitting `execution_id` / `trace_id` onto every frozen type, future
work wraps events in:

```
EventEnvelope<T> {
    event_id: String,
    execution_id: String,
    trace_id: String,
    timestamp: DateTime<Utc>,
    payload: T,
}
```

The inner payload schema is unchanged; the envelope adds distributed tracing,
replay, and correlation. This is the preferred path over editing locked event
types, and is how the Simulation `report` (M4.7) and Context Builder (M4.10) attach
correlation without breaking the contract.

## Goal lifecycle events & state.json

The daemon publishes goal lifecycle events (`goal.started`, `goal.progress`, `goal.completed`,
`goal.failed`, `goal.cancelled`, `goal.paused`, `goal.recoverable`) and reflects the finished
goal in `state.json` (`last_goal`).

### `served_by` attribution (optional)

When a goal completes with an answer served by an AI provider/model, the `goal.completed`
event payload and `last_goal` in `state.json` carry an optional `served_by` object:

```json
"served_by": {
  "provider": "opencode-zen",
  "model": "inclusionai/ling-3.0-flash:free",
  "ms": 2300
}
```

- `provider`: provider identifier string (e.g. `opencode-zen`, `kilo`, `claude-code`, `codex`, `antigravity`, `cline`, `llamacpp`)
- `model`: vendor model identifier string
- `ms`: total answer elapsed time in milliseconds

Absent when unknown (heuristic answer, local action). Never includes keys or URLs with secrets.

### `local` answer (optional)

A `goal.completed` payload and `last_goal` in `state.json` carry `"local": true` when a tool
answered by itself and no model was asked (a music command done by riff, an exact-label click).
Absent otherwise. The answer log marks such an answer as kept on this computer.

### `masked` secret count (optional)

When one or more secrets (private keys, bearer tokens, passwords in connection strings,
credential assignments, or well-known API keys) are masked in the goal text before
sending to the AI provider, the `goal.completed` and `goal.failed` event payloads and
`last_goal` in `state.json` carry an optional `masked` count:

```json
"masked": 1
```

- `masked`: integer count of secrets masked before planning and model inference

Absent when no secrets were masked (count is 0). Raw secrets are replaced with
`[secret masked]` and never leave the machine, appear in logs, or persist in state.json.

### `lag` counters (optional)

When the state writer had to skip bus events because it fell behind the bus
broadcast channel, the root of `state.json` carries an optional `lag` object:

```json
"lag": { "events": 12 }
```

- `events`: bus events the state writer missed (it keeps writing). `current` and
  `queue` are rebuilt from the runner's request table, so they are what the runner
  says even when the events that changed them were missed; a goal whose terminal event
  was missed is closed in `last_goal` with the table's outcome but without its answer
  text. (A writer with no request table, such as a test's, marks the active goal's
  `current.phase` `unknown` until its next event.)

Absent while nothing has been lost. Readers must ignore it, and any field in it,
if they do not know it. (An earlier build also had `commands`; commands no longer
lag: a full command queue answers `busy`, see `mobile-console.md`.)

### `cancel` and `released_ms` on a cancelled goal (optional, K5)

`goal.cancelled` for a goal that ran carries `cancel`, what became of its work from what
was observed: `terminating` (an action sent to the desktop adapter is still running and
cannot be stopped from here, and this goal sent it; the event also has `"terminating": true`), `dispatched` (an
action had been handed to the OS or to a shell; the event also has `"dispatched": true`;
a running terminal command is killed), `unknown` (a tool the runner does not track had
begun, so what it did cannot be told) or `prevented` (nothing had been sent). A goal
cancelled while it waited carries `"cancel": "prevented"`. `last_goal` in `state.json`
carries the same `cancel`. None of these says an effect was reversed.

When a `terminating` action returns, the runner publishes one more `goal.cancelled` for
the same `id` with `"late": true`, `"cancel": "dispatched"` and `released_ms` (milliseconds
from the goal's own `goal.cancelled` to the return; the desktop is free again). It changes nothing but
`last_goal` (`released_ms`, `cancel`) and ends no goal; a reader that does not know `late`
should ignore such an event. `released_ms` is absent while the action runs.


### A launch seen later: `goal.observed` (optional, I7)

An exact open ("open Firefox", Linux with Hyprland or Windows, `evidence-labels` on, not private) ends as
always: `goal.completed` with `effect: dispatched` and "Requested the launch of Firefox.".
When the compositor's event socket (Windows: the host's window watch, I13: a new normal window of the
started program, or of another process with the same program file) then shows a new window of that app (Linux: class equal, ignoring
case, to the entry's `StartupWMClass`, else its desktop id) within the bound (8 s;
`FRIDAY_LAUNCH_SEEN_SECS`, 0.1 to 10, for a diagnosis), the daemon publishes one internal event,
`goal.observed`, with the same `id`, `"effect": "verified"`, `"result": "<Name> opened."` and
`"evidence": "checked: a new window of <Name> opened"`. It is **not** a second `goal.completed`
and it is **not forwarded** to any phone or WebSocket client (the bridge drops it), so no
client gets a second message and no other session sees its text. Only the state writer takes
it: it moves the goal of that `id` in `last_goal` and `recent` of `state.json` from `dispatched`
to `verified` (never backwards, never a goal that did not complete as `dispatched`), and
sets its `result` and `evidence`. Anything reading `state.json` (the shell, `friday-ctl result
<id>`) sees `verified` after the window and `dispatched` before; `friday-ctl --wait` returns when it
reads the goal ended (it polls `state.json`), so it usually shows `dispatched`, but a watch that was
quick (a window seen within milliseconds) may already have updated it, and then it shows `verified`. Nothing is published when no window was seen, for an
app that only raised an old window, for a window of another class, after a cancel naming that
request, when a newer launch replaced the watch, or once the private or panic marker exists
(those two are not pushed to an open watch: both are read whenever an event arrives and before the
update, and the socket closes at the latest when the bound runs out). Window titles and
addresses are never read, logged, timed or written to state. There is no `started` on Linux:
the compositor reports no process start and nothing that tells a splash from a window.

### The final dispatch check and `dispatched` precision (K6)

Right before the desktop, the terminal or music acts on the world, the step passes one
check on the request table's lock, the same lock a cancel takes. It passes only if the
request is still the one running (same id and generation), was not cancelled or paused,
and private mode was not turned on after the ask began (the ticket is taken when the
request starts; private is the runner's startup flag, `FRIDAY_PRIVATE`, or the marker in
`friday.env` read live (K10, below): open, `fstat` and close, the text read only when it changed). A step that needs the desktop is also refused while an earlier desktop action is
still running; a command, a file write, a browser action or music is not held up by that.
Passing marks the request dispatched in the same critical section (the desktop also takes
its hold there), so a cancel lands either before the check (nothing is sent, `prevented`)
or after it (`dispatched`, or `terminating` while the call runs), never between. A step
that only looks (listing windows, reading a control, now playing) is checked but not
marked. A call whose program was not there to take it (riff not running) is un-marked,
unless a cancel was already answered; a failure after a send that cannot be told apart
(a shell that would not take a command) stays `dispatched`, because an uncertain effect is
never reported as `prevented`. A pause refuses the step and the goal ends as
`goal.paused`; it does not wait, because nothing resumes a paused goal (there is no
`task.resume`). The MCP tool call a goal makes after its cycle passes the same check and
counts as sent when it does. The other tools that change something (opening an app or
URL, a system or agent run, a file write, asking a web assistant) are checked once when the
tool starts and are not marked: what they did after that cannot be told, so a cancel then
is still `unknown` (as in K5), and so is one after an evidence action that is not
read-only (a web assistant), until each of their adapter calls has its own check. A tool
that only reads is `prevented`. A cancel seen by a desktop or terminal fast path is
written down like the check's refusal (`not_started`, why `it was cancelled`); the desktop
loop keeps its richer "Stopped after these steps" text for the goal's own answer.

A refused step ends with one plain sentence, `Stopped before acting: <reason>.`, and a
`not_started` line in `actions.jsonl` (`tool`, `action`, `why`, no content). The reasons:
`this ask is no longer the one running`, `it was cancelled`, `it was paused`, `private
mode was turned on`, `the last action hasn't finished`. A cancel reply for a running ask
that already passed the check is `"cancel": "dispatched"` with `"dispatched": true`.
No new field is required: `cancel` and `dispatched` are as in K5. The approval (K8) and the
private-mode epoch (K10) are in the check; the target fingerprint stays with the desktop
loop's stale-plan guard.

### Private mode that starts while the daemon runs (K10)

`friday private on` (and the Windows tray's Private mode toggle) writes `FRIDAY_PRIVATE=1`
to `friday.env` first, then cancels the ask in flight, then sets up (Linux: install and pull a
model, minutes) and restarts the daemon. A daemon that started without private mode reads
that marker live, with the same fail-closed reader as everywhere else
(`find_launch::private_live_in`: `FRIDAY_PRIVATE`, else `friday.env`, an unreadable file
counts as on), at these boundaries, so no new prohibited egress leaves from the marker on:

- before every provider request: the fabric asks once per request and, when private, offers
  local models only (no cloud model, no hedge); with none running the request fails with
  "Private mode is turning on, so nothing was sent to a cloud model, and no local model is
  running yet";
- the web and web-agent tools, a page read and the web fallbacks (`NothingOutInPrivate`,
  `outbound_refusal`): "Private mode is turning on, so FRIDAY didn't ...; nothing new leaves
  this computer." (when the daemon itself started private it says "is on", as before);
- the screen ask: the screenshot reaches a model only through the fabric, so a cloud model
  never gets it; a point ask without a local model is refused as before;
- the final dispatch check (K6): a step whose request began before the marker is refused
  (`private mode was turned on`).

The read costs an open, an `fstat` and a close of `friday.env` per boundary (once per request, not per token); the
file is read again only when its stamp (modified time, size, inode) changed. No timer, no
watch. The approval epoch (K8) moves at the first of these boundaries that sees the change,
the control lane's cancel included (`friday private on` cancels right after the marker), not
only at the next card. If setup fails, the marker STAYS: cloud asks stay blocked until
`friday private off` (or the tray toggle off), and the command says "Private mode setup failed:
<why>. Cloud asks stay blocked until you run: friday private off". The fabric also asks again
before each next cloud candidate and before a delayed hedge fires, so a marker that appears
in the middle of a request stops the next cloud send (a send already out is not recalled).
Limits: a request already sent cannot be recalled, and nothing says it was; `state.json`'s
`private` flag and the pet's and tray's own looks follow the restart, not the marker; a file
rewritten in place with the same size within one timestamp tick of a read is seen at the
next change (the CLI and tray write a new file and rename it, which changes the inode).
No new field or event.

Readers must ignore these fields if they do not know them.

### Retry safety: `metadata.dispatch` and `retry_withheld` (K7)

The Executive tries a failed goal action again (re-observing first, at most two more times)
only when the failure proves nothing happened or the tool only reads. Every tool result
may say which, in an optional `metadata.dispatch` string of the tool result:

| `dispatch` | Meaning | Tried again |
|---|---|---|
| `pre_dispatch` | refused or failed before anything was sent (a hard stop, a confirmation, a model error before the first step) | yes, bounded |
| `read_only` | the tool only reads (search, fetch, recall, list, read, diagnose) | yes, bounded |
| `dispatched` | the call was made (a write, a command handed to the shell, an app opened, a note remembered, an agent started) | no |
| `partial` | steps ran and the task then stopped (the desktop loop; `metadata.steps_ran` lists the verbs sent, and the answer names them) | no |
| `uncertain` | unknown whether it acted (a timeout) | no |

A failure with no `dispatch` is `uncertain`: a tool nobody classified is never retried,
and a registry test fails when a registered tool declares no class. A timeout or an adapter
error never proves that nothing happened. When the final dispatch check (K6) let a call
through during an attempt, a `pre_dispatch` failure of that attempt counts as `dispatched`.
The existing `metadata.final` still ends the retries on its own.

Action adapters (`ActionResult.metadata.dispatch`) use the same strings: the terminal
adapter says `pre_dispatch` for what it refused before writing to the shell (the blocklist,
no shell to start), `dispatched` once the command was written, and `uncertain` for a timeout.

When a failure is not retried because it may already have acted, `goal.failed` carries
`"retry_withheld": "<class>"` (optional) and its `error` ends with `It may already have
run; I did not retry it.` after the tool's own sentence. It does not say the action
succeeded or that it did not run: only what was observed. Such a failure carries no
`recoverable`. A read-only or `pre_dispatch` failure that exhausts its retries is as
before: `"recoverable": true`. `last_goal` in `state.json` carries the same `retry_withheld`. A
desktop stop on purpose (`metadata.final`) after a step went out is withheld the same way.
Readers must ignore these fields if they do not know them.

### Confirmations: `approval_id` on `needs_confirmation` (optional, K8)

When a step stops for a yes, `goal.failed` carries `needs_confirmation` (`tool`, `action`,
`preview`, `quoted`, `stop`) and now `approval_id`: the id of the card FRIDAY issued for
that question (128-bit random, 32 hex digits). `last_goal.needs_confirmation` in
`state.json` carries it too. A yes counts only when it presents that id
(`planner.goal` `confirm_id`, see `mobile-console.md`, "`planner.goal` confirmations:
an issued approval"). When a yes was refused, `error` starts with the plain reason and
the new question follows (`Confirm to run: ...`), and `needs_confirmation` carries a new
card with a new id. Readers must ignore these fields if they do not know them. The id is
removed from the `plan.goal` event that observers see.

### What the action did: `effect` (optional, K9)

`goal.completed` and `goal.failed` (and `last_goal` in `state.json`, and the ask JSON of
`friday ask --json`) may carry `"effect": "<rung>"`, what the goal's action did to the world
as far as FRIDAY observed it:

| `effect` | Meaning | May be worded as |
|---|---|---|
| `dispatched` | the call was made and succeeded; nothing independent showed the effect | "Launch requested", "Started the launch of Firefox" |
| `verified` | an independent check passed (the file was read back and its content matched, up to 1 MiB, larger only by size; the package database agrees; a state read after the command) | what the check showed |
| `partial` | some steps ran and the task then stopped, or finished with a step that failed on the way | what ran and what did not |
| `failed` | a definite failure (a command's non-zero exit status, a refused call, a check that failed) | a plain failure |
| `unknown` | cannot be established (a timeout, a failure no tool classified) | "I can't tell whether it ran" |

`verified` for an exact open is also produced later, on Linux (Hyprland), when a new window of
the app was seen (I7): see "A launch seen later" above. `started` is not produced. A tool that only reads (search, list, recall) has no
effect when it succeeds: the field is absent. When it fails the effect is `failed`, since a
definite failure is worth saying; a package job the database disagrees with afterwards is
`partial`. The field is also absent for an ask that acted on nothing and in anything
written before it existed. A reader must treat a missing `effect` as "no claim", and ignore
a value it does not know.

`effect` is the only claim of an effect. `verified`, which a tool's plain success also
sets, is not one: it stays inside the goal engine, and nothing shown to a person reads it.
The evidence label says `checked: ...` only with `verified`; a goal that is `dispatched`
reads `reported done by the agent, nothing checked it`. `channels[]` on `goal.completed` gains
`"independent"` (optional, boolean), and `evidence_verified` now counts the channels where
it is true. The terminal tool reports a command's exit status (unix): non-zero fails the
tool call (`effect: failed`, `retry_withheld: dispatched`, the code in the answer), and the
tool result's `metadata.exit_code` carries it; on Windows no status is read yet. A shell that
ends mid-command (`exit`) is a failure with no code that says the command may have run; a
command that swallows the end marker (a trailing backslash, an unclosed quote) times out as
`unknown`.
Readers must ignore these fields if they do not know them.

### `queue` (optional)

Asks admitted behind the goal that is running (see `mobile-console.md`, "`planner.goal`:
a request id before acceptance"), oldest first:

```json
"queue": [ { "id": "goal-3f9c...", "age_ms": 1840 }, { "id": "goal-77d1...", "age_ms": 420 } ]
```

- `id`: the request id the ask's reply carried; `age_ms`: how long it has waited, at
  the time of this write. The goal text is never in the queue.
- An ask leaves the queue when its `goal.started` arrives (it becomes `current`) or when
  it is cancelled while it waits. The cancelled one ends as `goal.cancelled` with
  `"started": false` and **no** `goal.started`; it becomes `last_goal` with `outcome:
  "cancelled"` and no `started_ms`, and the goal running is not touched. The same
  `"started": false` marks a `goal.failed` for an ask turned away before it was
  admitted (a spoken turn while the runner is full).
- At most 5 asks are in the table (1 running + 4 waiting by default), so at most 4 are
  here. Absent while nothing waits. A restart empties it; nothing is replayed.

Readers must ignore it, and any field in it, if they do not know it.

### `recent` (optional, K11)

The asks that ended most recently, so each asker finds its own answer by request id after
`last_goal` has moved on to a newer one:

```json
"recent": [ { "id": "goal-3f9c...", "goal": "...", "outcome": "completed",
              "completed_ms": 1797851433758, "result": "the answer text",
              "effect": "verified", "cancel": "prevented" } ]
```

- Each entry is the record `last_goal` has for that ask (same fields: `outcome`, `result`,
  `error`, `effect`, `cancel`, `needs_confirmation`, `served_by`, ...), oldest first,
  including the ask that is also `last_goal`. A cancelled waiting ask is here too.
- The last `waiting + 1` asks (5 by default; `FRIDAY_GOAL_QUEUE` sets the waiting places),
  for at most ten minutes each (counted from `completed_ms`, by the document's own clock),
  with at most 64 KiB of `result` or `error` text each (`last_goal` keeps its own whole).
  Absent while there are none.
- In memory only: a restart empties it. An id that is not in `current`, `queue`,
  `last_goal` or `recent` is one FRIDAY has no record of (never admitted, pushed out, older
  than ten minutes, or from before a restart): whether it finished is not known, and it is
  never sent again. A reader must not conclude that right after sending an ask: the
  document is written a moment after the ask is admitted. `friday-ctl` takes an id's
  absence as unknown at once only when `token` has changed (the daemon restarted), and
  otherwise after ten seconds.
- An ask that ended while the writer was lagging (its events lost; also one that waited,
  started and ended inside the lag) is here with the request table's outcome and no
  answer text.
- It sits in the 0600 `state.json` and nowhere else: nothing of it is put on the bus,
  `telemetry` or any broadcast. Private-mode answers are kept as `last_goal` keeps them
  (local, never sent). The file is readable by every process of the same user, so this is
  not access limited to the session that asked.

Readers must ignore it, and any field in it, if they do not know it.

### `private` mode flag

The root of `state.json` carries a boolean `private` field (`true` | `false`) indicating
whether FRIDAY is operating in private mode (`FRIDAY_PRIVATE=1|true`). When `true`, FRIDAY
uses local models exclusively and answers stay on the machine.

```json
"private": true
```

## Egress Log: egress.jsonl

The daemon maintains a local audit log of outbound AI requests at `<state dir>/egress.jsonl`
(`~/.local/state/friday/egress.jsonl` on Linux, `%LOCALAPPDATA%\friday\egress.jsonl` on Windows,
or `FRIDAY_EGRESS_FILE`), allowing the person to see exactly which AI provider received
what kind of data from each ask — never the content itself.

### Privacy Guarantee
`egress.jsonl` records metadata and counts only. It **NEVER** records:
- The prompt, question text, or selected text
- The model answer or output text
- API keys, credentials, or secrets
- URLs with query parameters or secrets
- Any raw user or system content

### Fields
Each line is a JSON object appended whenever a request attempt is made to a provider
(including fallbacks and failures):

```json
{
  "ts": "2026-11-14T18:00:00Z",
  "goal_id": "goal-b1a9c3d4",
  "provider": "opencode",
  "model": "inclusionai/ling-3.0-flash:free",
  "kinds": ["text"],
  "text_chars": 1240,
  "image_bytes": 0,
  "masked": 0,
  "outcome": "ok"
}
```

- `ts`: RFC 3339 UTC timestamp of the attempt
- `goal_id`: goal identifier string if known (omitted when unknown)
- `provider`: provider identifier string (e.g. `opencode`, `kilo`, `claude-code`, `codex`, `antigravity`, `cline`, `ollama`, `llamacpp`, or search backends `searxng`, `brave`, `duckduckgo`, `wikipedia`)
- `model`: vendor model identifier string
- `kinds`: array of payload content kinds: `["text"]`, `["text", "image"]`, or `["search"]`
- `text_chars`: count of text characters sent
- `image_bytes`: count of image bytes sent (0 if none)
- `masked`: secrets masked in that ask before transmission (integer count if known, omitted when unknown)
- `outcome`: `"ok"` if the attempt succeeded, `"error"` if it failed or timed out
- `local`: `true` for local providers (llama.cpp/Ollama on localhost, or local SearXNG); omitted for cloud providers

Agent CLI providers (`claude-code`, `codex`, `antigravity`, `cline`) count as sent.

### Bounding and Permissions
- **File size bounds**: The file is bounded to ~1 MB (`DEFAULT_MAX_EGRESS_BYTES = 1,048,576`). When it exceeds this bound, the newest half of the lines is kept and atomically written.
- **File mode**: Created with mode `0600` (`-rw-------`) on Unix so only the owning user can read it.
- **Non-failing writes**: Writing to `egress.jsonl` must never fail an ask (any I/O error is logged as a warning and execution continues).

### `web` search request flag (optional)

On goal ingress commands (`planner.goal`) and bus intake events (`plan.goal`), an optional
boolean `web` requests web search augmentation:

```json
{
  "goal": "what is the latest stable Rust version",
  "web": true
}
```

- `web`: boolean (`true` queries an ordered chain of search backends — SearXNG, Brave Search API, DuckDuckGo HTML, Wikipedia API — uses the first returning results, injects them into the prompt as numbered sources with citation instructions, and appends a verified `Sources (<Backend>):` list to the final answer; absent or `false` leaves web search disabled).
- Privacy: web searches happen ONLY on explicit user request (`friday ask --web`, `friday-ctl goal --web`, or explicit prefixes like "search " / "search the web for " / "look up "). Never automatically. Egress log records provider as the backend contacted with `kinds: ["search"]`, one entry per attempted backend.

### `thorough` and `avoid` goal fields (optional)

On the same goal ingress commands and `plan.goal` events, an optional boolean `thorough` asks for a second, more careful answer (the answer pill's "Try another model"), and an optional object `avoid` names the model that gave the answer being retried:

```json
{ "goal": "explain E0308", "thorough": true, "avoid": { "provider": "opencode", "model": "big-pickle" } }
```

- `thorough`: the answer step ranks models for quality (a connected account, then a provider with the person's own key, then free reasoning-tier models, then the rest), puts a take-more-care note first in the prompt, and routes by the same privacy rules as any ask (private mode stays local).
- `avoid`: `{provider, model}`, both required. That model is tried last, never excluded, so a single-model setup still answers. FRIDAY has no model quality ratings, so "another model" is the honest claim; the order is a preference, not a measurement.



