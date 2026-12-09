# Live voice: a human voice you can talk with

Owner ask (2026-12-01): "a humanly voice for friday, for live conversation".
Tiny voca sounds robotic; Pocket sounded natural but slow; the pace should
follow the moment, like a conversation.

## What the research found

Speed and memory are measured here (i5-1035G1, 2 threads, same text) except
where marked; naturalness is from public
benchmarks (Picovoice 2026-08, tts-bench; naturalness is the listener-trained
NAQ score, out of 100):

| Voice | Naturalness | Speed on this laptop | Memory | Licence |
|---|---|---|---|---|
| Phonon 31m | 78 | 9x faster than it plays, first audio ~130 ms | 284 MB | Apache-2.0 |
| Kokoro | 81 | 0.7x (slower than real time) | 324 MB | Apache-2.0 |
| Supertonic 3 | 71 | ~3.7x | 280 MB | MIT + OpenRAIL-M |
| Pocket TTS | 65 | 2.7x | 570 MB | CC-BY-4.0 weights |
| Soprano 1.1 | 63 | not measured here (needs PyTorch; ~3x in tts-bench) | ~1.2 GB (tts-bench) | Apache-2.0 |
| Kitten nano | 49 | 2.8x | 142 MB | Apache-2.0 |
| tiny voca | not scored (heard as robotic) | ~7x | 135 MB | Apache-2.0 |
| Piper | 26 | 15x | 202 MB | GPL-3.0 |

Phonon 31m (Gradium) is the best fit for a laptop: natural, fast enough to
stream, small, and it takes a pace setting on every sentence. Kokoro scores a
little higher but makes speech slower than it plays on this class of CPU, so
it cannot keep up with a conversation.
Chatterbox, Orpheus, NeuTTS and Qwen3-TTS need a GPU or several GB.

## Built

- `friday voice speak setup phonon` (six voices) and `setup pocket`.
- Dynamic pace (`voice-dynamic-pace`): per sentence, quick for a short yes,
  slower for long or number-heavy sentences, a little slower for questions,
  quicker for excitement, drifting toward the person's own words a second
  (only that number is kept).
- Conversation mode (`friday voice conversation on`): twelve seconds to
  answer after a spoken answer, no chime.

- Voice for a running task (2026-12-09, `voice_task.rs`): "cancel that",
  "no, I meant X" (a note for the running agent run or mission) and "resume"
  by voice; a one-sentence spoken summary when an agent run ends; optional
  progress notes during long runs. Linux only, each behind its own switch
  (`voice-steer`, `voice-done-summary`, `voice-progress-notes`). Not done: a
  goal cannot be resumed after a cancel, a coding agent run cannot be
  cancelled by voice, goals and missions do not get spoken progress notes.

## Next, in order

1. **The default voice.** Linnet is the default (`speech.rs`, PR #781).
2. **Warm engine.** `ptts` is started per sentence (about 0.3 s to load 64 MB).
   Tried 2026-12-03 and **parked**: the `ptts` program has no server mode (text
   in, one WAV out), so a resident engine means linking the `ptts` library into
   a worker. A prototype (about 1,600 lines, the library with 75 new crates, a
   resident worker unloaded after 60 s idle) built and passed its fake-engine
   tests, but it never produced a measured first-audio time, and the library's
   `hf` feature downloads models from Hugging Face at run time, which FRIDAY
   must not do without consent (it would need to be built without it). Not
   worth that weight for 0.3 s a sentence until it is measured. Before trying
   again: measure the cold first-audio time here, ask Gradium for a `ptts
   serve` mode or a small C library (`ptts-ffi`), and keep the library out of
   the daemon (a separate small worker program).
3. **Hear it think.** Built as `thinking-filler`: a short "mm, checking" when
   the first words take about 3 seconds, off until you turn it on.
4. **Barge-in.** Built: talk-over with echo cancellation stops a spoken answer
   and listens (`friday voice talk-over on`).
5. **Turn taking.** A small end-of-turn model (Silero VAD plus a smart-turn
   check) so FRIDAY waits through a pause but not through a finished sentence.
6. **Windows.** The same engine runs there (`ptts.exe`); the install, the pace
   and the conversation loop need a pass on the tray app.
7. **A GPU voice: Orpheus, opt-in only, parked (2026-12-09).** Orpheus TTS
   (canopyai, Apache-2.0 code; the English 3B model is Apache-2.0 on top of
   Llama-3.2-3B, behind an accept-terms click on Hugging Face) is a very natural
   voice with emotion tags (laugh, sigh) and about 200 ms to first audio on a
   GPU, but a 3B model needs a GPU to keep up (about 2 GB at Q4), so it is never
   the default and never installed unasked. Rules if it is ever built: a
   `friday voice speak setup orpheus` that only a person runs, on a machine where
   a GPU is found, after they accept the model's terms themselves (FRIDAY does not
   click through for them), with the file sha256-pinned like the other voices; run
   through the local AI engine FRIDAY already has (a community GGUF in llama.cpp)
   with the audio decoder in Rust through `ort`, not a Python or vLLM stack; the
   cloning feature is not exposed (see Not building); its own switch, off. First
   step before any code: a spike that measures it here (tokens per second, first
   audio, the decoder through `ort`) and says whether the decoder route works.
   Idea that can be used sooner with any voice that supports it: emotion and
   pause tags in the spoken text.
8. **Dictation ideas from Handy (2026-12-09).** Handy (cjpais/Handy, MIT, Rust and
   Tauri, offline dictation for Windows, macOS and Linux) is an app of its own and
   is not used; its ideas fit the dictation items already queued in
   `after-0.8.2.md`: hold or tap-to-toggle recording (VOI-8), a searchable
   transcript history and a dictionary you manage (VOI-12), cleanup levels from
   none to light to medium (BetterWispr idea 2), and a model picker that suggests
   the engine and size for the machine and uses a GPU when there is one.
   Its engine library `transcribe-rs` (MIT) is a reference for engines FRIDAY
   does not offer (SenseVoice, GigaAM, Canary); not adopted: its 0.3.0 API is
   still settling and its ONNX engines bring their own ONNX Runtime, which has to
   be tested against the `ort` version FRIDAY pins first.
9. **Turn-taking measured, not guessed (from Sophon-Realtime, 2026-12-09).** For
   item 5, use the public Full-Duplex-Bench tasks as FRIDAY's own test: how often
   it takes over on a bare "mm-hm" (target 0), on a plain pause (low), how often
   it stops when interrupted (target 100%), and time from your last word to its
   first. Sophon v2 reports 0%, 3.2%, 100% and 0.25 s on a GPU, which is the bar
   to compare with on this laptop's CPU path.
10. **Candidate opt-in engines and voices (whole projects), each a spike before
    any code, none ever the default, none installed unasked:**
    - **speech.cpp** (MIT, C++ on ggml, Windows and Linux builds): an opt-in local
      engine through its OpenAI-compatible server on loopback, for streaming
      recognition, speaker diarization (who said what in call notes) and noise
      removal. Measured in the 2026-12-09 spike (report to follow).
    - **Orpheus** (item 7): an opt-in GPU voice.
    - **Sophon-Realtime v2** (adventists-ai, Apache-2.0, a 29B speech-to-speech
      model that needs 32 GB of GPU memory at 4 bits): not for the laptop. As an
      opt-in for people who run it on their own GPU server, FRIDAY could be the
      backend behind its voice: it speaks the OpenAI Realtime and GPT-Live
      protocol, says "let me check", hands the task to a backend
      (`session.delegation.created`) and speaks the backend's reply
      (`session.commentary.append`). FRIDAY would answer those events by running
      the goal at the person's trust level, with the hard stops unchanged, and
      send the result back. Only to a server the person names; never a hosted
      trial by default; voice cloning not used (Not building).

## Not building

Cloning anyone's voice, emotion detection from the voice, an always-on
microphone without the wake word's consent, cloud-only voices.
