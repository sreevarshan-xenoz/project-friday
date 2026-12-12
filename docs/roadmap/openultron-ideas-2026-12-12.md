# Ideas taken from OpenUltron (2026-12-12)

OpenUltron (`codeWithNitish01/OpenUltron`, Apache-2.0, created 2026-11-28) is a Windows-first Python voice assistant built on Stanford's OpenJarvis. Ideas only: no code was copied, and the credit is here.

**FRIDAY already had:** instant local commands (`friday_local_command()`: volume, mute, do not disturb, battery, timers, arithmetic), speech one sentence at a time (`services/mobile/src/speech.rs`), secret masking with the `friday sent` egress log, and a security document (`docs/Security.md`).

**Taken**

| # | Idea | Where it went |
|---|---|---|
| 1 | More commands answered at once with no model | Time and date, media (`playerctl`: play, pause, play/pause, next, previous, "stop the music") and brightness (`brightnessctl`: "brightness 40%", up and down by 10 points, never below 5%) in `friday_local_command()`, under the existing `instant-answers` switch. Brightness has an undo entry. With the tool or a player missing they fall through to the model. No lock, power or other hard stop, and nothing on the network. |
| 2 | Say plainly what leaves the machine | A table of every data flow, and the list of what never leaves, in `docs/Security.md` ("What leaves this machine"). Rows not read to the end say "not verified". |
| 3 | Keep the person's name out of prompts | The check is below. Built: the login name, computer name and home folder are masked in what the troubleshooting tool shows the model ("my wifi keeps dropping") (`services/mobile/src/diagnose.rs`, put back in the answer here), and an explained error's folder is sent as `~/...` (`friday_home_tilde`). |

**Name check, what was found and left alone.** Nothing puts the name in the fixed system prompt or the machine facts. Real paths: troubleshooting output (`ps aux`, `uname`, `hostname`, `whoami`, journal lines) and the error folder, both now masked. Left as they are: the name you give `friday know` ("What should I call you?") goes with every ask as a `memory.md` fact, which is what it is for (`friday memory` shows it; private mode keeps it local); and `/home/<name>` inside tool output or file listings, which has no single place to mask and swap back that is safe when a reply drives an action.

**Skipped**

- A third-party free router and free-tier models by default: FRIDAY keeps public free tiers opt-in with a red warning. One exception exists today and deserves a second look: apisfreellm.com is the last-resort fallback and is on by default for a plain typed question only (`docs/USING.md`).
- The Windows-first stack (Python, Windows-only hooks): FRIDAY's hosts are per-platform and its core is Rust.
