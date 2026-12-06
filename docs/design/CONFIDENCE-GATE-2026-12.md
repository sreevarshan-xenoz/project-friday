# Confidence gate (AW-20, small items) — design note, 2026-12

Status: **proposal, nothing built.** The owner asked for a note first
(2026-12-06). It changes when FRIDAY asks, so it needs a yes before any code.

## The gap

At `friday autonomy act` (the default) FRIDAY runs what can be taken back and
tells you (`ConfirmationGate::check_or_record_with_stop`,
`services/mobile/src/goal_runner.rs`, the "did without asking" branch). That
branch looks at two things only: is it one of the four hard stops, and does
the step have an inverse (`autonomy::has_inverse_or_reads`). It never asks
"how sure am I this is the right thing?". A reversible step on a wrongly
guessed target (the wrong window, a fuzzy app match, a step that already
failed twice) still runs and is merely undoable afterwards.

## What it adds

One deterministic score for a step, computed only from facts the daemon
already has, no model call:

    score = risk × uncertainty × irreversibility      (each 0.0 to 1.0)

If the score is above one fixed threshold, the step asks like any other ask,
with the reason in plain words ("I'm not sure this is the right window").
Below it, nothing changes.

| Factor | Source today | Values |
|---|---|---|
| risk | `risk_table` level of the action | safe 0.1, watched 0.4, ask 0.8 (block never reaches the gate) |
| irreversibility | `has_inverse_or_reads` | has an inverse or only reads 0.1, otherwise 1.0 |
| uncertainty | step facts, below | 0.1 to 1.0 |

Uncertainty signals (each a plain yes/no the code already knows; the largest
applies): the target was matched fuzzily rather than exactly; this step
already failed once in this run; the run is past most of its step budget; the
goal came from a standing task or mission rather than a typed ask; the model
named no target and the tool had to guess. A typed ask on an exact target is
0.1.

Threshold: **0.25**, fixed. No knob. Example scores: a safe read on an exact
target 0.1 × 0.1 × 0.1 = 0.001 (runs); a reversible click on a fuzzy match in
a mission 0.4 × 1.0 × 0.1 = 0.04 ... but the same step with no inverse is
0.4 × 1.0 × 1.0 = 0.4 (asks).

## Where it plugs in

`check_or_record_with_stop`, immediately before the "did without asking"
branch (the `act` branch). It is a **narrowing check only**: it may turn "do
and tell" into "ask". The ask then follows the existing path (the same card,
the same `asked` log line with `why: "not sure"`).

## What it can never do

- Turn an ask into a run. Hard stops (spend, send as you, delete or
  overwrite, install or sudo) are checked first and stay asks.
- Override `confirm` (an exact approved action), the `standing-reversible`
  block, `ask-all` or `ask-risky` (they already ask), or private mode and
  `friday panic`.
- Learn, promote or demote anything from your answers. (Your earlier
  decision: no demotion. The threshold never moves by itself.)
- Call a model, read the screen, or log text. It uses counts and kinds only.

## Switch and tests

One switch, `confidence-gate`, default on, on the Features page. Off is
exactly today's behaviour.

Tests (all in `friday-mobile`, temp state dirs, fake clock):

1. The score function as a table: every `risk_table` row crossed with the
   uncertainty signals; safe rows never reach the threshold.
2. Gate at `act`: a reversible step on an exact target runs; the same step
   after one failure, or on a fuzzy match inside a mission, asks with
   `why: "not sure"`.
3. Hard stops, `confirm`, `standing-reversible`, `ask-all` and `ask-risky`
   behave as before with the switch on and off.
4. Switch off reproduces the current "did without asking" path byte for byte
   in the action log.

## Cost to you

More questions in missions and after failures, none on plain typed asks with
a clear target. If it is noisy, turn the switch off; the threshold is one
constant to change.

## Questions for you

1. Are the five uncertainty signals right, or should one go (the
   "standing task or mission" signal makes every unattended step a bit more
   likely to ask)?
2. Threshold 0.25: stricter (0.15) or looser (0.35)?
3. Should the ask card show the reason line, or stay as it is today?
