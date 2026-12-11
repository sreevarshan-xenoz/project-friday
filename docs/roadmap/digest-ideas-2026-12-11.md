# Ideas from the AI news digest, 2026-12-11

Status: notes, nothing built. Source: a pasted overnight news digest and a
review of FRIDAY written from the AUR page only (it could not read the repo,
so most of its suggestions already exist). The owner said "take the useful
ones". Every model or tool below is named as the digest named it: check its
licence, size and real numbers before any of it ships, and every new engine or
model stays opt-in behind its own switch (`friday feature`).

## Take

| # | Idea | Why it helps FRIDAY | What exists today | Size |
|---|---|---|---|---|
| 1 | **Smaller screenshots for screen asks** | A screen ask sends the full-resolution PNG (`services/context-collector/src/collector.rs`, `grim -`). On a 4K screen that is megabytes of base64 per ask: slower upload, more tokens, and some free providers refuse it. Scale the long side to about 1568 px (the size most vision models resize to anyway) and send JPEG/WebP when it is smaller. | Nothing scales the capture. | S |
| 2 | **A tiny local vision model tier** (VisionPsy2 490M/850M, Apache 2.0, the digest says) | A screen or photo ask that runs offline on a low-end laptop, for private mode and no-network asks. Fits the planned sub-1 GB tier. | Local AI presets start at 2 GB; `tiny-model-tier` is planned. | M |
| 3 | **Small on-device text and agent models** for the local presets (Nanbeige4.3-3B, MiniCPM5-15B-A2.5B MoE) | Better local answers at the same RAM; the MoE runs with about 2.5B active. Add to the weekly model check, not as defaults. | Local AI presets, weekly model check. | S |
| 4 | **CPU OCR model** (LlamaIndex OCRia-nano-1.5, 32M, the digest says 26 pages/s on CPU) | Screen text and selection OCR today use tesseract; a better small model would read UI text and code more reliably. Opt-in engine, tesseract stays the fallback. | tesseract. | M |
| 5 | **Small speech-to-text** (Tether TranscribePsy2 0.6B, 25 European languages, GGUF) | A candidate for hearing on machines where whisper is slow. Benchmark against what we ship before anything else. | whisper, parakeet, moonshine, sherpa. | S to benchmark |
| 6 | **A judge model for "did the agent do what was asked"** (Grafana Gavel-1; Perplexity Decider returns probabilities) | The confidence gate and mission verification could ask a small local judge instead of the main model. Only if it runs locally and is cheap. | Confidence gate (behind its switch), mission evidence. | M, research first |
| 7 | **Keep tool output out of the agent's context** (the context-mode idea) | Long command output fills the context of FRIDAY's own goal runner; keep a short summary in context and the full output in a file the model can ask for. | Goal runner trims some output. | M |
| 8 | **Model sources for the weekly free-model check** (the 458-model free list, freelane) | More free providers to test, read as data only. Any new free provider still follows the free-tiers decision: opt-in, a red warning, typed asks only. | Weekly model check, free-tier list. | S |
| 9 | **Spread a big local model across GPU, RAM and SSD** (Magnitude) | Would let a 16 GB laptop run a larger local model. Opt-in engine next to Ollama and llama.cpp, only after a real benchmark. | Ollama, llama.cpp engines. | M, research first |
| 10 | **On-device Android UI agent** (Microsoft Sico-GUI-0.8B, MIT) | For friday-mobile: act inside phone apps with a local model. Goes to that repo's plan, not this one. | Nothing. | research |

## Owed now (not a new feature)

- The AUR `friday` package is still at 0.21.0. After a release, run
  `bash packaging/arch/aur-bump.sh X.Y.Z` (it needs the owner's AUR key).

## Already in FRIDAY (the review assumed not)

Streaming answers, `friday doctor`, ask history, any OpenAI-compatible
provider plus local models and routing, the agent sandbox and firewall,
receipts and evidence for missions, Hyprland binds out of the box, voice with
local speech-to-text, encrypted sync, MCP, and `cargo audit` in CI
(non-gating).

## Don't build

- **Agents that run all night on your subscriptions with edits and shell
  commands auto-accepted** (sleepytoken): against the hard stops.
- **"Runs forever" agent companies** (Omega, Orca fleets): FRIDAY's missions
  stay bounded by budgets, steps and approvals.
- **A plugin store, an Electron or web UI, a hosted cloud**: already in
  "don't build" in `everywhere.md` and AGENTS.md.
- **Brain-signal, robotics, crash-physics, protein and video-avatar models**:
  not FRIDAY's job.
