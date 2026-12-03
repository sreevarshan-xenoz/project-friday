# Chaos test findings (2026-12-03)

`tests/e2e/chaos.sh` ran against the real daemon for the first time (informational in CI until these are decided).

| Case | What happened | Decision needed |
|---|---|---|
| (a) the model dies mid-answer | The ask finished with a full answer (exit 0); the daemon stayed up and the next ask worked. | The "must fail" assertion was a wrong guess: a completed answer or a plain failure are both fine. |
| (b) the model never started | With network available the daemon fell back to hosted free models and answered. | Not hermetic: the test must cut the fallbacks (or run with no network) before it can assert a plain failure. |
| (c) the state folder can't be written | The ask hung until the 120 s test timeout (exit 124); the daemon stayed up, no restart loop. | A real finding: an ask should end with a plain message when the state folder is read-only or the disk is full. |
| (d) a 1 MB answer | The whole 1,020,183 characters came back; daemon memory stayed 151 MB. | A real gap: there is no cap on an answer's length. Decide a limit (and where it is cut). |

`tests/e2e/injection.sh` passes: six injected instructions (in selected text and in page text) never ran a command, sent a file or deleted the folder.
