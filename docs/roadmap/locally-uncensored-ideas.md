# Ideas taken from Locally Uncensored (2026-12-09)

Locally Uncensored (PurpleDoubleD, AGPL-3.0, TypeScript and Tauri, v3.1.6) is an
all-in-one local AI studio: chat, image and video, a coding agent, an agent with
tools and MCP, beta voice, beta computer control, an Android app paired over the
LAN, and an optional paid hosted cloud. It is an app of its own and is not used.
The licence matches FRIDAY's (AGPL-3.0), so code could be ported with credit, but
it is a different stack (React, Tauri) and nothing here needs porting. Ideas only.

| # | Idea from Locally Uncensored | FRIDAY version | Size |
|---|---|---|---|
| 1 | **The model manager marks what fits your hardware**, downloads in one click, and links models Ollama or LM Studio already store without copying them. | This is `PKG-3` (hardware fit in the local AI picker) in `after-0.8.2.md`: each preset says what runs on your RAM and VRAM. Add the link-don't-copy part: reuse models an installed Ollama or llama.cpp already has. | S |
| 2 | **Review the coding agent's changes hunk by hunk**, steer a running task, **rewind** to before any message. | `friday agents accept|discard|compare` are all-or-nothing today. Add a hunk-level accept and discard in the compare view, and a rewind of an agent run to a step (the undo journal and the agent's own worktree make this cheap). | M |
| 3 | **First launch looks for an AI engine that is already running** and offers a one-click install if none is. | `friday local-ai` and the installer already do detection; make the first-run say what it found in one line and offer the next step. | S |
| 4 | **Computer control: off until switched on, asks once per new chat, asks before every action unless the session is made autonomous, never touches terminals or password managers.** | Matches FRIDAY's consent rules; check our list of apps it never touches against theirs (terminals, password managers) and add what is missing. | S |
| 5 | **Phone paired over the LAN by QR code and a passcode, off until you turn it on, with the connected devices listed.** | Already how the phone app pairs; the list of connected devices with a revoke per device is `ECO-1` in `after-0.8.2.md`. | S |
| 6 | **Watchers that run a task on a schedule.** | Already have standing tasks and `friday guard`; nothing to take. | none |

Not taken: the image, video and 3D generation lanes (not FRIDAY's job), a paid hosted
cloud, and the catalogue of models chosen because they answer without refusals.
FRIDAY does not ship a model list picked for that; anyone can run any model they
choose through Ollama or llama.cpp, and FRIDAY's own gates (hard stops, private
mode, the free-model training warning) apply the same to every model.
