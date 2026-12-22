# `friday ask --json`: asking FRIDAY from a script

The stable way for a script to ask FRIDAY a question and read the answer.
The output and exit codes below are a contract: they change only with a
new major version.

```sh
friday ask --json "What does the Rust error E0308 mean?"    # Linux
friday-ctl goal --json "What does the Rust error E0308 mean?" # either OS
```

`friday ask --json` takes `--web` (search the web, cite sources) and `--new`
(start a new conversation), before the question. It never opens a window,
shows a notification, or reads the screen or the selection. Those need a
person, so `--screen`, `--selection`, `--region` and `--follow-up` with `--json` exit 2.
On Windows, call `friday-ctl.exe` (in FRIDAY's install folder) with the same
arguments; `--new` is `--new-conversation` there.

## Output

One JSON object on one line, on stdout, when the ask ends (`--stream` is
ignored with `--json`). Nothing else goes to stdout. Messages for people go
to stderr. Stdout stays empty only on a usage error (exit 2).

| Field | Always | Meaning |
|---|---|---|
| `outcome` | yes | `completed`, `failed`, `rejected`, `timed_out`, `unreachable` or `unknown` |
| `result` | yes | the answer (a string) when completed, else `null` |
| `error` | yes | why it didn't complete, in plain words, else `null` |
| `request_id` | no | the id FRIDAY gave the ask when it admitted it (`goal-...`); the answer is found by it, not by the words, so two asks with the same words never mix |
| `needs_confirmation` | no | the action FRIDAY wants a yes for (`tool`, `action`, and `approval_id`, the id of the card FRIDAY issued for it) |
| `served_by` | no | which model answered (`provider`, `model`, `ms`) |
| `used` | no | what FRIDAY drew on beyond the question (labels) |
| `masked` | no | how many key-like secrets were masked before sending |
| `effect` | no | what the action did, as observed: `dispatched` (requested; nothing checked the result), `verified` (a check passed, or a launch later seen opening in Hyprland's window events: `friday-ctl result <id>` shows it once seen), `partial`, `failed` or `unknown`; absent when the ask acted on nothing (see `events.md`, "What the action did") |
| `cancel` | no | for an ask that was cancelled: what became of its work (`prevented`, `dispatched`, `terminating`, `unknown`; see `events.md`) |
| `local` | no | `true` when a tool answered by itself and no model was asked (a music command in riff, an exact-label click) |

New optional fields may be added. Scripts should ignore fields they don't know.

## Saying yes to a held action

Exit 3 means FRIDAY stopped for a yes and did nothing. To say yes, ask the same
question again with the action and the card's id from `needs_confirmation`:

```sh
friday-ctl goal --json --confirm "$(jq -r .needs_confirmation.action <<<"$out")" \
  --confirm-id "$(jq -r .needs_confirmation.approval_id <<<"$out")" "the same question"
```

The id proves "a card FRIDAY issued, unused, unexpired and unchanged"; it counts once, for
at most 30 minutes, for those words only. A `--confirm` with no `--confirm-id` (a bare
string), an unknown or already used id, other words, or an id from before FRIDAY
restarted is not a yes: nothing runs, the exit is 3 again, `error` says why in plain
words and `needs_confirmation` has a new card to answer. `--confirm-by act` says the
answer is the host's own automatic "act" answer, not a person's: it is never accepted
for spending, sending as you, deleting or overwriting, or installing (the daemon refuses
it), nor for text from outside or a first send. See `mobile-console.md`.

## Exit codes

| Code | `outcome` | Meaning |
|---|---|---|
| 0 | `completed` | answered; the answer is `result` |
| 1 | `failed` or `rejected` | FRIDAY tried and couldn't (no model reachable, the action failed), or refused the request |
| 2 | (none) | usage: no question, a flag `--json` doesn't take, or `--json` on anything but `goal` |
| 3 | `failed` | it needs a confirmation first (`needs_confirmation`); FRIDAY did nothing |
| 4 | `timed_out` | no answer within `FRIDAY_CTL_WAIT_SECS` seconds (default 180): the ask may still finish, or FRIDAY stopped while answering |
| 5 | `unreachable` | FRIDAY isn't running, friday-ctl couldn't reach it (or it didn't say it took the ask within 10 s), or friday-ctl isn't installed |
| 6 | `unknown` | FRIDAY has no record of the ask's id: it restarted while the ask was waited on, or the ask is older than the last five it keeps (the default: the waiting places plus one) or ten minutes. Whether it finished is not known; `error` says so and the ask is **never sent again**. `--wait` that sees a new daemon says "FRIDAY restarted; I don't know whether it finished."; `friday-ctl result <id>` or an aged-out id says "FRIDAY no longer has a record of that ask; I don't know whether it finished." |

## Reading an ask's result by its id

`friday-ctl goal --json` prints the `request_id` with the result. Later, or from another
process, `friday-ctl result <request_id> [--json]` reads that ask's standing once from
`state.json` and prints the same object: `outcome` is `queued` or `running` (exit 0) while it
has not ended, the ask's own outcome and answer once it has, and `unknown` (exit 6) for an id
FRIDAY has no record of. FRIDAY keeps the last five ended asks by default (waiting places plus one) for ten
minutes, in memory only.

## Example

```sh
if out=$(friday ask --json "Summarise: $(cat notes.txt)"); then
  jq -r .result <<<"$out"
else
  echo "FRIDAY: $(jq -r .error <<<"$out")" >&2
fi
```

Covered by `tests/e2e/ask.sh` ("for scripts (--json)") and
`iso/friday/test/checks/cli.sh` ("friday ask --json").
