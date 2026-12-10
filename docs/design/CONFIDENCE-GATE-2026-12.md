# Confidence gate (AW-20, small items) — design note, 2026-12

Status: **built (2026-12-10), behind the `confidence-gate` switch, off by
default** (the owner changed "default on" to opt-in on 2026-12-10). The owner
asked for a note first and answered its three questions: four signals (the
"started by a mission or standing task" signal is dropped), threshold 0.25,
and a one-plain-line reason on the approval card. With the switch off, or
below the threshold, nothing changes. Code: `services/mobile/src/confidence.rs`
(the score), the "did without asking" branch and `check_doubt` in
`goal_runner.rs`, window facts in `desktop_tool.rs`; `friday autonomy why`
shows the last held step. Built as designed, with these small differences:
"failed once" counts steps of this goal that failed (a step the gate let
run, or a window step), "past most of its step budget" is a mission's step
limit or the desktop tool's own eight-step loop (a plain goal has no budget,
so no signal), and the "guessed target" signal is a window the ask never
named, a new file with no name in the ask, or an app with no name.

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
| irreversibility | `has_inverse_or_reads` | only reads 0.1, has an inverse 0.5, no inverse 1.0 |
| uncertainty | step facts, below | no signal 0.1, one signal 0.5, two or more 1.0 |

A step with **no inverse already asks** today at `act` (`no-inverse-asks`), so
the gate adds nothing there. Its job is the middle case: a step that *can* be
undone (irreversibility 0.5) but where FRIDAY is unsure and the action is a
risky kind. That is why a reversible step is 0.5 and not 0.1: reads stay at
0.1 and never ask, and an inverse still costs something (you have to notice
and undo).

Uncertainty signals (each a plain yes/no the code already knows): the target
was matched fuzzily rather than exactly; this step already failed once in
this run; the run is past most of its step budget; the model named no target
and the tool had to guess. A typed ask on an exact target has none. (A
mission or standing task is deliberately **not** a signal: unattended work is
already limited by `standing-reversible` and the mission card, and treating
it as doubtful would make it ask more than a typed ask for the same step.)

Threshold: **0.25**, fixed. No knob. Worked examples (reversible steps):

- safe read, one signal: 0.1 x 0.5 x 0.1 = 0.005, runs.
- watched click, one signal: 0.4 x 0.5 x 0.5 = 0.10, runs.
- watched click, two signals (fuzzy target that already failed once):
  0.4 x 1.0 x 0.5 = 0.20, runs.
- ask-level action, one signal: 0.8 x 0.5 x 0.5 = 0.20, runs.
- ask-level action, two signals: 0.8 x 1.0 x 0.5 = **0.40, asks**.

So in practice it asks for risky-kind actions when FRIDAY has two reasons to
doubt itself, and stays out of the way otherwise.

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

One switch, `confidence-gate`, **default off** (opt-in, owner 2026-12-10), on the Features page. Off is
exactly today's behaviour.

Tests (all in `friday-mobile`, temp state dirs, fake clock):

1. The score function as a table: every `risk_table` row crossed with the
   uncertainty signals; safe rows never reach the threshold.
2. Gate at `act`: a reversible step on an exact target runs; the same step
   at ask-level risk with two signals (for example a fuzzy match after one failure), asks with
   `why: "not sure"`.
3. Hard stops, `confirm`, `standing-reversible`, `ask-all` and `ask-risky`
   behave as before with the switch on and off.
4. Switch off reproduces the current "did without asking" path byte for byte
   in the action log.

## Cost to you

More questions after failures and on fuzzy targets, none on plain typed asks with
a clear target. If it is noisy, turn the switch off; the threshold is one
constant to change.

## Decisions (owner, 2026-12-06)

1. Signals: four, without the mission or standing-task signal.
2. Threshold: 0.25, fixed.
3. The approval card shows one plain reason line ("I'm not sure this is the
   right window."), so you can see why it stopped and judge whether the gate
   is too noisy. The reason is also written to the action log.
