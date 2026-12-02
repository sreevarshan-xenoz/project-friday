# Ideas taken from echo-ui (2026-12-02)

echo-ui (MIT, React component library with an agent-facing design check) is not code we can use:
FRIDAY Shell is QML and the Windows tray is WPF. We take the ideas only, and tinker them for FRIDAY.

| # | Idea from echo-ui | FRIDAY version | Size |
|---|---|---|---|
| 1 | **Locked grammar, free vocabulary.** The feel (light, motion, sound, accessibility floor) can't be turned off; colour, shape and density are the person's. | Write it down as a rule for FRIDAY themes: every palette and every ported rice may change looks, none may drop the contrast floor, reduced-motion, or focus rings. | doc |
| 2 | **A check that keeps the floor.** `check` flags unnamed controls, no keyboard path, removed focus rings, low contrast. | A test over the palette files: every text/background pair in each palette meets WCAG AA (4.5:1), run in CI. Then the same check as a `friday ui-check` over the QML for controls with no accessible name (feeds the answer-pill names item). | small, then medium |
| 3 | **Updates keep your edits.** Every installed file's hash is recorded; `diff` says what changed; `update` merges and, on a clash, shows it and changes nothing. | Same for FRIDAY's own config and shell files a person has edited: hash at install, `friday diff` lists edited files, package updates never overwrite an edited file (write `.new` beside it). Fits the rollback / shadow-update item. | medium |
| 4 | **Motion and sound as tokens**, not per-component numbers. | One `Motion` singleton in the shell (durations, easing, springs) and one switch for reduced motion; sounds the same. Audit the shell for hard-coded durations first. | medium |
| 5 | **A stop gate for agents**: when an agent says done, run the checks on the files it changed until they pass. | Already have `friday agents check` (tests after an agent run). Add changed-files-only scope and a retry note. No hooks installed on the person's tools. | small |
| 6 | **"What you can count on" README section**: updates keep edits, no CSS touched, first-party code only. | Use the same shape in the one-screen README (new list, trust and reach). | doc |

Not taken: the components, the theme engine, the registry/CLI, the design-eye style library.
