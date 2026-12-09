# After v0.15.0: ranked next steps (2026-12-01 mini-brainstorm)

Asked: agy and three OpenCode free models (deepseek-v4.1-flash, mimo-v2.6-flash, nemotron-3.5-super-vl), plus a web search on what users dislike in desktop assistants (unwanted pop-ups, resource use, no real opt-out, no way to see what an agent did, answers that ignore your screen). Merged by votes, then checked against the code.

## Ranked

1. **Turn-taking and barge-in** (4 of 4 models on voice): wait through a pause that is not the end, ignore "mm-hm" and coughs, stop at once when you speak. Barge-in is built; turn taking needs a live-audio pass on both platforms.
2. **Rehearsal before acting (AW-5)** — built: show the plan, the files and the commands, labelled an estimate, before a multi-step job acts. The research says an unseen agent gets switched off.
3. **OCR fallback for apps with no readable text** (CTX-3) — built: Electron and canvas apps give UIA and AT-SPI nothing.
4. **Name the failure and the fix** (2 models) — built: say plainly "no screen permission", "model down", "window gone", with one tap to repair.
5. **Mission handoff capsule (AW-15)** and **wait without blocking (AW-11)** — built.
6. **Prosody from content** (pace is done; pitch and emphasis by question, list or statement).
7. **Thinking fillers** ("mm, checking"), opt-in — built.
8. **Independent check after an agent says done** (run the project's tests) — built.

## Already built (the models did not know)

Context receipts (the answer says what it used), undo journal, interruption budget (six notices an hour), earned trust for harmless actions (`friday always-allow`), the core-ask eval with latency (FRIDAY's own path p50 about 630 ms, p95 about 630 ms on a debug build with a fake model).

## Decided against, with the measurement

- **A resident Phonon engine** (three of four named it): a cold `ptts` call takes 0.43 s for a word and 0.61 s for a sentence including the model load, and later sentences are made while earlier ones play, so it saves about 0.2 s on the first sentence only. Not worth a new always-loaded process (idle budget, module audit).
- **A confidence score on answers** (one model): self-reported by the model, decoration.

## Don't build (all models agreed)

Recall-style screen or clipboard history, always-on mic or camera, voice cloning or a human-pretending persona, emotion inference, cursor-driving agents in the live session, an "anything to do?" loop, plugin marketplaces or accounts, hardware, kernel drivers.

The wider brainstorm of 2026-12-01 (companion, what broke and why, research inbox, kernel and OS) is in `companion-brainstorm-2026-12-01.md`; its top 30 build order supersedes the ranking above where they differ.
