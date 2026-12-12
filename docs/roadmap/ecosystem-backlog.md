# Ecosystem backlog (parked)

> Parked on 2026-11-04. This was the 20-capability, 5-wave roadmap in
> `AGENTS.md`. It is kept for reference, not as the plan: see "Current plan"
> in `AGENTS.md`. Pull an item from here only once the first-hour
> experience is solid and the item serves the core use case.


Project FRIDAY incorporates 20 high-value capabilities curated from starred repositories into a unified 5-wave implementation roadmap:

```mermaid
graph TD
  W1["Wave 1: Native Bridges & System Foundations<br/>Linux-Link • my-quickshell • xencode • llmfit"]
  W2["Wave 2: Desktop Shell & Visual Intelligence<br/>quickshell-overview • thuki • NibrasShell • skwd-wall • caelestia"]
  W3["Wave 3: Local Voice & Audio Subsystem<br/>KittenTTS • OpenVoice/VoiceStudio • meetily"]
  W4["Wave 4: Web Autonomy & Agent Tooling<br/>browser-use • Agent-Reach • CLI-Anything • page-agent • awesome-skills"]
  W5["Wave 5: Gateway & Developer Ecosystem<br/>OmniRoute • crush • avante.nvim"]

  W1 --> W2 --> W3 --> W4 --> W5
```

### Wave 1 — Native Bridges & Hardware Adaptation
- **`sreevarshan-xenoz/Linux-Link`**: Remote desktop and phone pairing over Tailscale (Wayland streaming, clipboard sync, remote input).
- **`sreevarshan-xenoz/my-quickshell-config`**: Integration of the user's custom Quickshell QML shell and UPGRADE_ROADMAP modules.
- **`sreevarshan-xenoz/xencode`**: Local offline-first agentic coding companion integrated into the terminal/daemon.
- **`AlexsJones/llmfit`**: First-boot hardware profiler that evaluates CPU/GPU/VRAM to auto-configure optimal Ollama models.

### Wave 2 — Wayland Desktop Shell & Visual Intelligence
- **`Shanu-Kumawat/quickshell-overview`**: Interactive drag-and-drop workspace overview for Hyprland.
- **`quiet-node/thuki`**: Lightweight context-aware floating AI companion widget for desktop tasks.
- **`AhmedSaadi0/NibrasShell`**: Native AI prompt and response UI widgets in Quickshell.
- **`liixini/skwd-wall`**: Aesthetics-first wallpaper and video background selector in Rust.
- **`caelestia-dots/shell`**: Alternative morphing shell option in the Friday installer.

### Wave 3 — Voice, Speech & Iron Man Persona
- **`KittenML/KittenTTS`**: Ultra-fast on-device TTS under 25MB for sub-second spoken replies.
- **`myshell-ai/OpenVoice` / `debpalash/VoiceStudio`**: Friday / Jarvis voice cloning and expressive speech profiles.
- **`Zackriya-Solutions/meetily`**: 100% local meeting notes, live Whisper transcription, and audio processing.

### Wave 4 — Autonomous Browser & Universal System Control
- **`browser-use/browser-use`**: Full browser automation agent for `friday goal` web tasks.
- **`Panniantong/Agent-Reach`**: Zero-cost internet search and article scraping for agent awareness.
- **`HKUDS/CLI-Anything`**: Universal translation layer making any installed Linux CLI agent-native.
- **`alibaba/page-agent`**: Natural language DOM operator for GUI web pages.
- **`sickn33/agentic-awesome-skills`**: Pre-built skill catalog integration into `friday-skill-forge`.

### Wave 5 — Gateway & Developer Power Tools
- **`diegosouzapw/OmniRoute`**: Local-first multi-model AI gateway with token compression.
- **`charmbracelet/crush`**: Beautiful terminal agent for interactive coding.
- **`avante-corp/avante.nvim`**: Cursor AI-like Neovim configuration pre-bundled in default skeleton.

### Watch only
- **`trymirai/uzu`**: on-device inference engine; watch for a Rust-embeddable local model route.
- **`NourMtir0722/echo-ui`**: React design system with an agent check; ideas taken in `echo-ui-ideas.md`, no code.
- **`RealDealCPA-VR/Iron-Jarvis`**: Windows AI control plane (Apache-2.0 + Commons Clause, so not open source); ideas taken in `iron-jarvis-ideas.md`, no code.
- **`wrong-nebula/forma`**: pure-Rust headless 3D modeling engine with an MCP server (GPL-3.0-or-later, created 2026-12-02, one squashed commit); a possible optional "3D" recipe run as a separate pinned process, revisit in about a month if it is still maintained.
- **`Jakubantalik/thinking-orbs`**: MIT dotted-orb "what the agent is doing" indicators (new, July 2026); ideas taken in `thinking-orbs-ideas.md`, nothing vendored.
- **`rlaope/oh-my-hermes`**: MIT multi-agent coding harness for Hermes (June 2026, about 6k stars); ideas taken in `oh-my-hermes-ideas.md`, no code.
- **`codeWithNitish01/OpenUltron`**: Windows-first Python voice assistant on Stanford's OpenJarvis (Apache-2.0, created 2026-11-28); ideas taken in `openultron-ideas-2026-12-12.md`, no code.
- **`higurashi-ai/Haru`**: Apache-2.0 full-duplex spoken dialogue model (Haru-4B needs about a 12 GB NVIDIA GPU; a 122B preview needs far more); listens and speaks at once in 133 ms frames, so it handles barge-in and backchannel natively. A research base model that does not follow instructions or call tools, and it can imitate any reference voice, so not an assistant brain and not for FRIDAY's default. Watch as a possible optional "talk mode" engine on a GPU machine; for now only its ideas (barge-in, turn-taking) inform the voice items.
- **Boson AI Higgs TTS 3.1** (hosted API, announced 2026-12-02; vendor benchmarks only, not open weights as far as the post says): streaming text-to-speech for voice agents, 197 languages, 76 ms to first sound after the last word. Not for FRIDAY: it is a cloud service, so every spoken answer would leave the machine (FRIDAY keeps speech local). One idea taken: it sends back a timestamp for each spoken word, so when the person cuts in the agent knows the reply was heard up to that word. FRIDAY's version, for the turn-taking work: when an answer is cut off by the person speaking, record how much had been spoken (by sentence) and give the follow-up that context ("you heard up to ..."); no new engine needed.

---
- **`openvetta/open-vetta`** (Apache-2.0, TypeScript/Electron desktop agent for real work; created 2026-08, about 570 stars, releases almost daily): projects and sessions, MCP and skills, a git panel with per-turn review, remote SSH projects, batch tasks and automations, an IM gateway and a mobile client. It overlaps FRIDAY's agent side but is a heavy windowed app; we borrow ideas, not code (see `docs/roadmap/open-vetta-ideas.md`). Read from its README on 2026-12-05; its code was not read.
