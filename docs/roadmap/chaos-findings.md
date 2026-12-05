# Chaos test findings (2026-12-03)

`tests/e2e/chaos.sh` ran against the real daemon for the first time (informational in CI until these are decided).

| Case | What happened | Decision needed | Resolved |
|---|---|---|---|
| (a) the model dies mid-answer | The ask finished with a full answer (exit 0); the daemon stayed up and the next ask worked. | The "must fail" assertion was a wrong guess: a completed answer or a plain failure are both fine. | Yes — `tests/e2e/chaos.sh` accepts either a completed answer or a plain failure (no timeout, daemon stays up, next ask works). |
| (b) the model never started | With network available the daemon fell back to hosted free models and answered. | Not hermetic: the test must cut the fallbacks (or run with no network) before it can assert a plain failure. | Deferred — kept informational/skip in `tests/e2e/chaos.sh` when hosted fallback answers with network available. |
| (c) the state folder can't be written | The ask hung until the 120 s test timeout (exit 124); the daemon stayed up, no restart loop. | A real finding: an ask should end with a plain message when the state folder is read-only or the disk is full. | Yes — `friday-linux-daemon` verifies `state.json` can record goal start before dispatching `plan.goal` and rejects fast with `failures::plain_state_error`; non-essential writes log and continue. |
| (d) a 1 MB answer | The whole 1,020,183 characters came back; daemon memory stayed 151 MB. | A real gap: there is no cap on an answer's length. Decide a limit (and where it is cut). | Yes — `goal_runner::cap_answer` caps final answers at 20,000 characters (preferring a line break in the last 500 chars) and appends `[answer cut at 20,000 characters]`. |

`tests/e2e/injection.sh` passes: six injected instructions (in selected text and in page text) never ran a command, sent a file or deleted the folder.

**2026-12-05:** the chaos step now gates CI. Cases (a), (c) and (d) and the daemon staying up and quiet in every case are hard checks; case (b) stays informational because what it answers depends on the hosted free models reachable from the runner (its busy message was the one flaky check, ~half of local runs). Six local runs passed after the fix.

**2026-12-05 later:** the gate was taken off again. On the runner, case (d) failed in 3 of 4 runs: the 1 MB answer came back as 11,332 characters with no cut note (the ask took 23 s; locally it is always 20,034 with the note, six of six runs). Open question: is that the runner being slow (the stream was cut short and returned as a finished answer) or a real gap (a partial answer presented as complete)? Find out before gating again.
