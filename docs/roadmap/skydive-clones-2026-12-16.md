# Ideas from the six "Skydive alternative" repos, 2026-12-16

Status: notes, nothing built. Source: a post listing six free open-source clones
of OpenAI's "Skydive" desktop agent, all created 14 or 15 December 2026. Each
repo's metadata, README and file list were read through the GitHub API; nothing
was installed or run. Every number below is the authors' own claim, measured on
their machines, and all six projects are two to three days old (Opensky's 1,654
stars in two days is launch hype, not a quality signal). Freefall was reviewed
separately: `freefall-ideas-2026-12-15.md`.

## The six

| Repo | What it is | Platforms, licence |
|---|---|---|
| Opensky (saadkamal) | Electron app; voice or text; ChatGPT via Codex, Gemini Live, OpenRouter, Ollama + Whisper; reads controls through accessibility on Mac, Windows and Linux; every click goes to a review step | Mac, Windows, Linux; MIT |
| localdive (EschatiaLabs) | Fully local: a decision model scores a short list of labeled actions in one pass, "Deixis" (0.8B) points and clicks, optional local voice; runs as an MCP server for other agents | Mac, Windows, Linux; Apache-2.0 (model weights have their own licences) |
| Opendive (BOT-HARI-01) | Electron; voice and screen; acts through the XDG ScreenCast and RemoteDesktop portals with a visible beacon cursor and numbered AT-SPI badges | GNOME Wayland validated; MIT |
| OpenSkydive (nafisfaysal) | Swift; Guide, Review and Assist modes; matches a typed or spoken label to a visible label locally, shows the click, asks "Allow once", re-checks the target | Mac only; MIT |
| Altitude (carbongotfound) | Swift; draws arrows, circles and checklists over your apps; uses Claude Code or Codex CLI as the brain | Mac only; Apache-2.0 |
| Freefall | see the earlier note | Mac only; MIT |

## What is worth taking (best first)

| # | Idea | Where it came from | What it would be in FRIDAY | Size |
|---|---|---|---|---|
| 1 | **An exact-label fast path with no model.** "Click Downloads" with one unique match in the visible controls is done locally; the model is only asked when the label is missing or ambiguous | OpenSkydive measured a median 65 to 88 ms for a unique label against 2.49 s through a planner; Opensky has "local commands" that skip the model; localdive reads the accessibility tree first | `click <label>` and `open <label>` over the control list FRIDAY already reads for `where`, through the stale-plan guard and the usual confirmation levels, so it also works offline and in private mode with no AI. Sibling of find-launch | M |
| 2 | **Show, then ask "Allow once", then check the target is still there** | OpenSkydive Review mode (default), Guide mode (point only, never click) and Assist mode (navigate freely, clicks and typing ask) | "Show where then do" from the Freefall note, using the ring and the existing confirmation card; map the three modes onto FRIDAY's trust levels instead of adding a new setting | S to M |
| 3 | **FRIDAY as an MCP server** with find, launch, where, and click-by-label as tools | localdive's "use it from your agent" (Hermes, Claude Desktop, Cursor, Codex, OpenCode) and Opensky; the demand is the lesson | The planned AGT-7 (`after-0.8.2.md`), starting with the find-launch pair once it is merged; each tool keeps the hard stops, panic and private mode, and agent control (opt-in) is not required to serve it | M |
| 4 | **Numbered badges on ambiguous matches** | Opendive draws numbered AT-SPI badges on controls | When `where` finds two "Apply" buttons, draw 1 and 2 with the ring and ask which one, instead of a text answer | S |
| 5 | **Local vision pointing for apps with no accessibility tree** | Opensky's benchmark: Qwen3-VL 2B pointed inside the right control on 7 of 7 test controls at 1.14 s median, Gemma 3 4B 1 of 7; localdive's Deixis is a 0.8B pointer | A fallback for Electron, games and remote desktops where `where` finds nothing: a small local vision model proposes a point, which is checked against the screen text before the ring is drawn. Needs per-use screen consent and our own benchmark before any promise | L |
| 6 | **Score the choices instead of generating text** | localdive: the decision model reads probabilities of the first answer token over a short labeled list and acts only above a confidence threshold, otherwise asks | A research item for tiny local models picking among `find` rows or controls; related to the confidence gate switch (off) | M, research |
| 7 | **Wayland input through the desktop portals** | Opendive: one-time consent, a restore token (file mode 0600), no root and no ydotool | A possible Linux backend for apps with no accessibility, instead of compositor-specific commands; also tells FRIDAY which input is its own, which pause-on-touch cannot do on Linux today | L |

## Not taking

- Electron or Node stacks, and cloud realtime models as the default (they stream
  screen and audio to a provider). FRIDAY keeps screen capture on per-use
  consent and private mode first.
- Altitude's checklist overlays for now (the ring covers pointing; drawing
  guides can wait until the fast path and show-then-do exist).
- A speed or accuracy claim of ours until our own benchmark exists (their
  tables are on Apple hardware with Apple Vision text recognition).

## Positioning note

All six describe themselves as "the free alternative to Skydive" with a
comparison table and FAQ. FRIDAY's difference is real and checkable: an
installed assistant on both Linux and Windows, four hard stops that always ask,
private mode and panic that always win, an agent firewall, and a goal-taking,
initiative-taking direction (`autonomy.md`). A short comparison page is the
owner's call.

## Suggested order

1 (fast path) after find-launch merges, then 2 (show-then-do) and 4 (badges)
together, then 3 (MCP server). 5, 6 and 7 stay research until the owner asks.
