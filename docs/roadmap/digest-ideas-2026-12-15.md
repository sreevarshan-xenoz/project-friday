# Ideas from the AI news digest, 2026-12-15

Status: notes, nothing built. Source: a pasted chatbot digest of the last few
days (Dec 13 to 15). Most of it was not for FRIDAY; this keeps the few things
worth remembering. As in `digest-ideas-2026-12-11.md`, every name below is
written as the digest named it: check its licence, size and real numbers before
any of it ships, and any new engine or model stays opt-in behind its own
switch (`friday feature`).

## Take

| # | Idea | Why it helps FRIDAY | What exists today | Size |
|---|---|---|---|---|
| 1 | **OmniVoice (k2-fsa), a zero-shot voice model for 600+ languages, about 0.6B parameters** | A candidate opt-in voice for languages Linnet does not cover (Hindi and Tamil were left open by the speech research). Linnet stays the default. | Linnet, Kokoro, Kitten TTS 2 (researched). | research first |

Before any work on OmniVoice: read the licence file in the official repo (the
model card says Apache-2.0, but a mirror says the weights are CC-BY-NC because
of the training data: unconfirmed), read its use terms (it forbids voice
impersonation: no voice-cloning feature in FRIDAY), measure size, first-audio
time and RAM on the laptop against Linnet, and listen blind to a few Hindi and
Tamil lines. If the weights are non-commercial, it can still be an opt-in
download the user chooses, never bundled or shipped by FRIDAY.

## Keep in mind

- **WhatsApp Business API rule.** Meta bans general-purpose AI assistants from
  the WhatsApp Business API (in force since January 2026 for existing users).
  FRIDAY is not affected: it only warns when text comes from a WhatsApp window
  (`docs/REFERENCE.md`), and `integrations.md` already forbids unofficial
  WhatsApp clients. If a WhatsApp Business channel is ever proposed for the
  integrations plan, check the current terms first.
- **Checking web answers against their sources.** A small "supported, partly
  supported, not supported" claim checker could grade FRIDAY's live-web answers
  against the pages it fetched. No model with graded labels was found when
  searched; small Qwen3-based fact-checkers exist but give yes or no. Revisit
  only when a small local one with a clear licence appears.

## Already on a list or not for FRIDAY

- **TokenEconomizer (Microsoft), context-mode:** token savers for Claude Code,
  Codex and Copilot CLI sessions. The part that applies to FRIDAY's own goal
  runner (keep long tool output out of the model's context) is row 7 of
  `digest-ideas-2026-12-11.md`.
- **AutoRAG ("personal librarian" for your files):** not checked. Look at it
  when Cairn's search index is built, not before.
- **Bienenelfe-Mini, Solon, Defender 27B, Qwen4-35B-A3B, project-maya, the
  GPT-6.3 and accounting benchmark stories:** wrong languages, too big for the
  2 GB local floor, or not FRIDAY's job.
- **Release rumours (new Claude or OpenAI models):** unverified; no plan
  changes on rumours.
