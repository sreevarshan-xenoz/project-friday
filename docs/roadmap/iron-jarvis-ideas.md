# Ideas taken from Iron Jarvis (2026-12-03)

Iron Jarvis is a Windows "AI control plane" (one app for coding agents, models, MCP tools, memory and automations). It is licensed Apache-2.0 plus the Commons Clause, which forbids selling the software: that is not open source and does not mix with FRIDAY's AGPL. We take **ideas only**, never code, and tinker them for FRIDAY.

| # | Idea | FRIDAY version | Size |
|---|---|---|---|
| 1 | **No cloud by fallback.** If a local model is down it says so by name instead of quietly sending the chat to a hosted model. | The chaos test showed FRIDAY falls back to hosted free models when the local one is down. Fine by default; for someone who chose a local model it is a privacy surprise. Add a visible "local only" choice: when the person picked a local model, a failure is named and asks before anything goes to the internet. Check first what the fallback qualification design (docs/design/R5-2-3-2-FALLBACK-QUALIFICATION.md) already says. | small |
| 2 | **"Not armed" refusals.** A tool the turn was not given is refused and logged, never quietly run. | The gate already refuses; list those refusals in the ledger and the brief so they are visible. | small |
| 3 | **Hidden-instruction screening.** Files, pages and tool results are scanned for planted instructions before a model sees them; flagged work runs with fewer powers. | We have the `quoted` taint and the injection replay test. Add a cheap scanner that flags likely planted instructions in page and file text and keeps the goal at "ask first". | medium |
| 4 | **Night shift.** Queued jobs run overnight, each on its own git branch; file edits and commands run unasked, anything else waits and is declined if nobody answers. | Matches the hard stops and the mission plans: run agent missions on their own branch or worktree, ask nothing at night, decline what needs a person, report in the morning brief. | medium |
| 5 | **Per-agent monthly budget** that pauses the agent when spent. | The planned spending allowance (A6). | medium |
| 6 | **Keep the earlier answer** (1 / 2) when a question is retried. | Keep the previous answer one step back in the answer pill. | small |

Not taken: the dashboard, the creative studio, the visual workflow canvas, the 3D memory graph (a heavy Windows app is not FRIDAY's shape).
