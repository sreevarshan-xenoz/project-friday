# Ideas taken from oh-my-hermes (2026-12-03)

oh-my-hermes is an MIT-licensed "operating layer" for the Hermes coding agent: one goal becomes a graph of small nodes that run in parallel, each on a model chosen for its kind of work, with a verifier node and written evidence before anything is called done. It is a different product (a multi-agent coding harness with a desktop app), created in June 2026, about 6,000 stars. We take **ideas only**, no code.

| # | Idea | FRIDAY version | Size |
|---|---|---|---|
| 1 | **Evidence before "done".** Every status names its stage and how sure it is: `Plan · not run`, `Code · reported done`, `Test · verified`. A run counts as verified only when a test, review or gate actually passed. | Missions, agent runs and the evening report say "done" in plain words today. Add the stage and the proof to each line ("reported done by the agent; no test ran"), and call a mission verified only when a check passed. Fits the trust page and the ledger. | small |
| 2 | **A model chain per kind of work**, with the chain moving to the next model when a provider rejects one, never a silent downgrade. | The ladder already falls back; add a per-kind choice (a quick lookup vs a careful rewrite) and show, in the receipt, when a fallback model answered. | medium |
| 3 | **Memory candidates are kept, refused or deferred, each with a written reason**, and the next session gets a recall pack cut to a token budget. | FRIDAY memory has provenance and Forget. Show the refused and deferred ones too, with the reason, so people see why something was not remembered. | small |
| 4 | **Parallel lanes never share a write scope; a separate node checks the goal; failed nodes are repaired before the report.** | Missions that run steps in parallel should refuse two steps writing the same file or folder, and end with an independent check step. | medium |
| 5 | **An INSTALL_FOR_AGENTS.md** that lets a person tell their coding agent "install this" and have it do the steps safely. | A short file in the repo: the exact install commands per system, what to check (`friday doctor`), and what it must ask the person before running (sudo, enabling a service). Cheap, and it helps adoption. | small |
| 6 | **README in ten languages and a docs site**, one wordmark, one install line, one big promise. | Not now. A few translations of the README (start with the languages of the people who ask) would widen reach once the English README settles. | later |

Not taken: the LSP-in-the-loop refactoring tools, the desktop app that gathers bots and terminals in one window, the hundred-plus specialist skills, and the Hermes-specific plumbing.
