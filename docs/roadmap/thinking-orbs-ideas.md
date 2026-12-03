# Ideas taken from thinking-orbs (2026-12-03)

thinking-orbs is a small MIT-licensed React component: nine animated dotted-sphere "what the agent is doing" indicators (working, searching, solving, listening, connecting, weaving, composing, breathing, shaping), each tuned at 64 and 20 pixels, drawn with plain 2D canvas arcs. It appeared in July 2026, so it is new. MIT would allow porting with its notice, but we take the **idea** and draw our own; nothing is vendored.

| # | Idea | FRIDAY version | Size |
|---|---|---|---|
| 1 | **A state per verb.** The indicator shows what the agent is actually doing, not one generic spinner. | The answer pill and the pets already show "thinking". Map FRIDAY's real phases to a few distinct looks: thinking, searching the web, listening (voice), connecting (provider or phone), waiting for your OK. People then see why it is taking time. | small |
| 2 | **Two purpose-tuned sizes, not a scale factor.** A large one for the card, a small one that reads inline. | One look for the answer card, one for the bar and tray, drawn separately. | small |
| 3 | **Frozen-time golden test.** Each animation is a pure function of time, and a JSON spec of dot positions at fixed timestamps is compared across ports. | If we ever draw the same indicator in QML (Linux) and WPF (Windows), keep the maths in one small spec and test both against it, so the two apps cannot drift. | small |
| 4 | **Pause when hidden, shared clock, reduced motion shows one still frame.** | We already have the shell resource rules (no always-redrawing layers, count frames) and a reduced-motion switch; hold any new indicator to them: it must cost nothing when not on screen. | none (rule) |

Not taken: the npm package and the React or React Native ports (FRIDAY's shell is QML and its tray is WPF), and the monochrome-only look (FRIDAY's palettes carry colour).
