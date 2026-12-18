# FRIDAY Live: plan (draft for the owner; becomes docs/roadmap/friday-live.md once approved)

Status: plan only, owner decisions recorded in section 9 (2026-12-18). Nothing here is built and nothing starts before the test phase is
done (the v0.32.1 VM re-pass, then the real-hardware pass in
`docs/HARDWARE-PASS-2026-12-15.md`). Code was read at dev `bc326268` (v0.32.1). The
pasted research cites dev `8e2203f`. Line numbers below are for `bc326268`.
Third-party facts come from their public README pages and model cards only. Nothing
of theirs was downloaded or run.

## One-page summary

**What the research gets right.** The six bottlenecks are in the code, with roughly
the values it gives: the 400 ms tap-or-hold wait on both platforms, recording that has
to finish before speech-to-text starts, 100 ms frames, a JSON round trip to the model
before each desktop step with `MAX_STEPS = 8`, perception only when asked for,
`PROGRESS_EVERY` 150 ms, the shell's 300 ms / 3 s re-read, and a 100 ms poll of the
abort flag. The status table is mostly fair.

**What it gets wrong or misses.**
1. **The biggest delays are not the ones it ranks first.** A plain "open Firefox"
   today goes through the model about four times: the investigation, the step, a
   final "done" reply, then the answer wording. The fast path deliberately does not
   handle it (`desktop_tool.rs:516-523`). On the free default provider the VM pass
   measured 10.8 s to the first word. Against that, the 400 ms wait and the 100 ms
   frames are small.
2. **The 400 ms costs speech, not only time.** Recording starts only after the
   delay, on both platforms (`friday:6007-6015`, `TrayContext.cs:878`). Anything said
   in the first ~0.4 s plus recorder start-up is lost. The press shows nothing on
   screen until then.
3. **The endpointing numbers don't apply to the main path.** The 600-800 ms
   silence settings are not used by hold-to-talk, which ends on key release. They
   apply to the spoken answer, wake word, barge-in and captions. Those paths also
   spend **1 s calibrating** each time the mic opens (`CALIBRATE = 10`).
4. **The state.json "polling" is a fallback, not the update path.** Shell updates
   come through inotify. The 300 ms / 3 s timer only covers a dropped watch. The real
   lag from polling is on **Windows**, where the tray re-reads state.json every
   250 ms during an ask (`TrayContext.cs:1131`).
5. **Missed: features FRIDAY already has.** An authenticated loopback WebSocket that
   already broadcasts events. Instant answers on Linux (calculator, clock, media,
   brightness, riff). Talk-over barge-in with echo cancellation. Natural turns, voice
   steering, pause-on-touch, the stale-plan guard, find-launch, the exact-label fast
   path, hedged first answers, `friday trace` and `timings.jsonl`. Moonshine hearing
   through sherpa-onnx 2.0.4, and a measured wake-word pre-filter spike.
6. **Missed: Windows gaps.** Windows has no instant answers (PARITY.md:110). The fast
   path never hit on Windows in the VM pass (W-6, still open).

**What we build first, after the test phase.**
- **Phase 0, measure (3 days):** per-stage clocks from key press to visible result.
  Host timestamps are passed to the daemon on the ask; no new IPC. CI covers Linux
  and Windows, using recorded WAV files instead of a microphone.
- **Phase 1, cheap wins (5 days):** record from the key press and keep only a hold,
  with an instant on-screen cue. Open or switch to an app with no model when one
  `find` row matches exactly. Let a desktop step carry "this is the last step" so the
  extra "done" reply is skipped. Bring instant answers to Windows.
- **Stop and measure.** Only then build the rest: a resident hearing engine during a
  hold (6 days), a hands-free Live session (6), several steps per model reply (6),
  focus and window events during a Live session (8), and a local pointing benchmark
  (5).

**How long.** Phases 0-1: about 8 focused days. The whole plan to "Live, hardened":
**about 47 days**, against the research's 48-92. It is smaller because about half of
what it proposes to build already exists. LiveBench v0 is included.

**What it costs to run.** At rest, nothing changes. Every new piece runs only while
a key is held or a Live session is on, and the idle budget (`tests/e2e/idle.sh`:
< 0.5% CPU, < 10 wakeups/s, < 120 MB, measured today at 0.0% / ~0 / 46 MB) is a gate
on every phase. During a Live session: about 150-450 MB of RAM for the hearing model,
and roughly one core while someone is speaking. There is no GPU use unless the owner
opts into the visual model benchmark.

**The owner decided (section 9, 2026-12-18):** the mic opens at the key press, a Live
session starts with the wake word ("Hey Friday", opt-in), "open X" runs without a model
when exactly one installed app matches, several steps per reply wait for the Phase 0
numbers (off by default), Qwen3-VL 2B may be downloaded on the VM and hardware-pass
machine only, and Tanglish is documented as untested (English-only claims).

---

## 1. The research checked against the code

### 1.1 The six bottlenecks

| # | Claim | Verdict | What the code says (bc326268) |
|---|---|---|---|
| 1 | Hold-to-talk waits 400 ms (`FRIDAY_HOLD_DELAY` 0.4; Windows `Listening.cs` ~12) | **TRUE, and worse than stated** | `packaging/linux/friday:6004` sets `delay="${FRIDAY_HOLD_DELAY:-0.4}"`. The subshell sleeps, then shows the pill (`:6011-6013`, `pill` is a new `bash "$0" shell ipc` each time), plays the cue, then starts `pw-record` (`:6015`). Windows: `Listening.cs:12` `HoldDelay = 400 ms`, `TrayContext.cs:878` `await Task.Delay(Listening.HoldDelay)`, then `TalkAsync` (`:933`) starts `friday-ctl listen hold`, which opens the mic. **On both platforms nothing is recorded during the first 0.4 s, nor while the recorder starts.** The press runs `exec friday hold start`, a 13,341-line bash script (parse alone measured at 26-38 ms with `bash -n` here). The pet's own press already uses `FRIDAY_HOLD_DELAY=0` (`shell/desktop/Pet.qml:1708`). |
| 2 | Recording finishes before transcription; temp WAV; `friday-ctl listen file`; Windows `listen hold`; `hear.rs` runs Moonshine/Whisper/Parakeet as external programs | **TRUE** | `friday:6033-6044`: on release, TERM `pw-record` and wait up to 1 s in 50 ms steps. Then `friday_voice_silent` (a second process, the whisper VAD tool, `:5678-5684`), then `friday-ctl listen file`, with whisper-cli as the fallback. `hear.rs:1-9` and `:97-99`: every piece is handed to a **new `sherpa-onnx-offline` process that loads the model each time**. Windows `listen.rs:986-1018` `run_hold` records until stdin closes, then `transcribe`. |
| 3 | `FRAME = RATE/10` = 100 ms; `Segmenter::new(6,40)/(8,150)/(8,50)` gives ~600-800 ms endpointing | **PARTLY** | `listen.rs:18` FRAME = 100 ms is true. The segmenters are `(6,40)` answer `:1033` (600 ms hang, 4 s max), `(8,150)` barge-in `:1176`, `(6,80)` captions `:1352`, and `(8,50)` wake word `:1417`. **Hold-to-talk uses none of them: key release ends it.** Missed costs: each new segmenter spends 1 s calibrating (`CALIBRATE = 10`, `:44`, `:113-120`). Barge-in needs 0.4 s of loud frames (`BARGE_FRAMES = 4`, `:1167`). With `natural-turns`, a pause waits up to 2 s (`CONTINUE_WAIT_FRAMES = 20`, `:1022`). |
| 4 | `desktop_tool.rs` ~1190-1253 runs `complete_json` per action, `MAX_STEPS = 8` | **TRUE, and worse than stated** | `desktop_tool.rs:30` `MAX_STEPS = 8`. Loop at `:1199`, `self.model.complete_json(&prompt)` at `:1229` (45 s timeout, `:31`). The stale-plan fingerprint is taken in parallel with the model call (`:1209-1216`). **Missed:** a task ends only when the model replies `{"done":…}` (`:1265`), so a one-step task costs **two** step calls. The goal path adds the investigation call (skipped only for click commands: `LocalCommandFirst`, `goal_runner.rs:3278-3291`) and the answer call (skipped only for a fast-path hit: `local_answer`, `desktop_tool.rs:1572`, `goal_runner.rs:4687`). |
| 5 | Perception only on request | **TRUE** | Controls are read when asked: `show_me.rs`, `stale_plan.rs` (`Fingerprint::take`), `label_fast_path` (`fast_step`, `desktop_tool.rs:480`). Screen capture goes through `grim` or the Windows host, per use (`context_read.rs:2251`, `:2465`). There is no AT-SPI or UIA event subscription anywhere in `services/` or `windows-host/`. |
| 6 | `PROGRESS_EVERY` 150 ms; `Friday.qml` 300 ms / 3 s; abort flag polled every 100 ms | **TRUE values, PARTLY right as a bottleneck** | `goal_runner.rs:5210` `PROGRESS_EVERY = 150 ms` (`forward_progress` `:5214-5242`). `shell/link/Friday.qml:27-41` is an inotify `FileView` (`watchChanges: true`). The `Timer` at `:46-51` (300 ms working, 3 s idle) only re-reads in case an atomic rename dropped the watch. **Missed:** `sayFile` is re-read every 500 ms (`:73-78`). The Windows tray re-reads state.json every 250 ms during an ask (`TrayContext.cs:1131`) and every 2 s otherwise (`:24`). Abort polls: `desktop_tool.rs:579-583` and `goal_runner.rs:4692-4697`, both 100 ms, and only while a goal runs. The daemon's own idle state.json heartbeat is 30 s (`friday-linux-daemon.rs:481`). |

### 1.2 The status table

| Research says | Verdict | Notes |
|---|---|---|
| Built: daemon, event bus, WebSocket, streaming answers, local ASR/TTS, wake word, accessibility, exact-label click, stale-plan, desktop actions, browser, agent supervision, pets | **TRUE** | The WebSocket is `WsServer` at 127.0.0.1:18432, loopback and token-gated, and it already broadcasts `ServerMessage`s to paired clients (`transport.rs:1-9`, `friday-linux-daemon.rs:40`, `:180`). The shell does not use it; it reads state.json. |
| Partial: voice interruption | **PARTLY** | Talk-over barge-in with PipeWire echo cancellation exists on Linux (`listen.rs:1142-1250`), backchannel filtering too (`is_backchannel`, `BARGE_STOP`). The key stops speech at once (`friday:5991`). Voice steering exists: "cancel that", "no, I meant X" (`voice_task.rs`, Linux only). Windows has no talk-over. |
| Partial: human takeover | **TRUE (opt-in)** | `pause-on-touch` (`desktop_tool.rs:36-60`, PARITY yes/yes). |
| Partial: latency benchmarks | **TRUE** | `timings.rs` covers context, capture, first_word, answer and hedge only. Its header says outright that the key press and drawing happen in the hosts and are not covered (`timings.rs:1-7`). |
| Missing: three-way voice+vision+action streaming | **TRUE** | |

### 1.3 What exists that the research missed or misstated

| Exists | Where | Relevance to Live |
|---|---|---|
| Instant answers with no model (calculator, clock, media, brightness, riff, volume) | `friday:5590-5640`, switch `instant-answers`; **Linux only** (PARITY.md:110) | This is path A on Linux already. Windows needs it. |
| Plain riff music commands with no model; private mode and panic keep riff local | `music.rs:1-13`; #1042 (R-8, R-9) | Path A. |
| Exact-label fast path, and `LocalCommandFirst` skipping the investigation for clicks | `label_fast_path.rs`, `goal_runner.rs:3278` | Path A for clicks. "Open X" is deliberately sent to the model when `find` has a row (`desktop_tool.rs:516-523`). Windows never hit (W-6, window read 112-501 ms). |
| find-launch (one ranked index, keys only, ~2 ms index) | `find_launch.rs`, `docs/roadmap/find-launch.md:173-180` | Path A's app launch and focus, if one exact row is allowed to act without the model. |
| Stale-plan guard, ui-recovery, pause-on-touch | `stale_plan.rs`, `desktop_tool.rs` | The safety core of any streamed step. |
| Talk-over, natural turns, conversation mode (12 s), voice follow-up, voice Run/Cancel, thinking filler, speak-as-it-comes, dynamic pace | `listen.rs`, `speech.rs`, `docs/roadmap/live-voice.md` | Most of the "feel alive" voice behaviour. |
| Wake word with call pause and an opt-in sherpa keyword pre-filter | `listen.rs:1408+`, `wake_spotter.rs`, switch `wake-prefilter` | The hands-free entry point. The spike measured the pre-filter at 1.4-4% of a core always on. |
| Hearing engines: Moonshine base/tiny (default), Parakeet 110M opt-in, whisper.cpp fallback, sherpa-onnx 2.0.4 no-TTS pinned | `hear.rs:26-73` | Engines exist; the process per piece is the slow part. |
| Hedged first answer, `timings.jsonl`, `friday trace`, egress log with `first_ms` | `timings.rs`, `trace.rs` | Phase 0 extends these instead of adding a metrics module. |
| Fixture app with real accessibility, plus the hotkey, core-eval, idle and zero-poll tests | `tests/e2e/fixture-linux.sh`, `hotkeys.sh` (2.5 s box / 15 s first-word budgets, `:186-189`), `core-eval.sh`, `idle.sh`, `tests/zero-poll.sh` | LiveBench v0 is built on these. |
| Live-voice roadmap (warm TTS parked, turn-taking via Silero + smart-turn, Full-Duplex-Bench style tests) | `docs/roadmap/live-voice.md` items 2, 5, 9 | Phase 3 follows it rather than restating it. |
| Freefall ideas 5-7 (overlapped safety checks, run each step as it is written, more clocks per UI action) | `docs/roadmap/freefall-ideas-2026-12-15.md` | The owner has already seen and filed the streaming-step idea. The note says "measure first". |

### 1.4 Numbers we already have (measured, not estimated)

| What | Value | Source |
|---|---|---|
| Daemon at rest | 0.0% CPU, ~0 wakeups/s, 46 MB (debug) | `tests/e2e/idle.sh` header |
| Daemon ask path with a fake model (32 asks) | p50 347 ms, p95 614 ms | VM pass R2 (core-eval) |
| Real ask, free default provider, in the VM | first word 10.8 s, whole answer 11.1 s | VM pass A2.1 |
| Moonshine base vs whisper base.en, per piece (offline clips, 2 threads) | 1.06 s vs 3.22 s; WER 3.8% vs 5.2% | speech research note, 2026-12-13 |
| find-launch `find` end to end | 13-14 ms warm, ~12 ms of it process start-up | find-launch.md:173-180 |
| Fast-path window read on Windows (VM) | 112-501 ms, one 0.58 s match | W-6 |
| Linnet TTS first audio | ~18 ms | speech research note |
| Wake pre-filter, always on | 1.4-4% of a core, ~100 MB | sherpa spike note |

### 1.5 Estimated budgets today (read from the code; nothing timed end to end)

- **Press to first visible feedback, Linux:** about 0.43-0.5 s. That is the 0.4 s
  delay, plus the pill's `bash … shell ipc` spawn and parse, plus Quickshell
  drawing. A tap opens the fuzzel box instead (the CI budget is 2.5 s, `hotkeys.sh:186`).
  **Windows:** 0.4 s, then a tray icon tooltip and cue (`TrayContext.cs:942-943`).
- **Release to the daemon getting a spoken command, Linux:** recorder stop (up to
  1 s, usually under 0.1 s), plus a VAD process, plus one `sherpa-onnx-offline`
  process with a model load and decode (about 1 s measured offline for a short ask),
  plus `exec bash friday ask` (about 30 ms parse), plus `friday-ctl`. Estimate:
  **1.2-1.6 s**.
- **Daemon to first action for "open Firefox" with a cloud model:** investigation
  call, then step call 1. That is two provider round trips before anything happens,
  usually 2-10 s on free providers. With a fast-path hit the action comes after one
  window read (tens of ms on Linux, 112-501 ms on Windows).

---

## 2. Phase 0: measurement harness

**Goal:** every stage between a key press and a visible result is a line in
`timings.jsonl`, shown by `friday-ctl timings` and `friday trace`, so each later
phase is judged by numbers.

**Stages to add.** Same file and schema `{ts, goal_id, stage, ms}`. Stages are
relative to the press when there was one, otherwise to the ask:

| Stage | Stamped where |
|---|---|
| `press` (t0, wall-clock ms) | Linux: `friday hold start` writes `date +%s%3N` to `$d/pressed-at`. Windows: the tray at key-down. |
| `cue` (listening cue shown) | Linux: in `friday hold start` after the pill call. Windows: after `Cue("listening")`. |
| `rec_start`, `release`, `heard` (text ready) | hold start and hold end, `TalkAsync`, `listen.rs run_hold` |
| `ask` (daemon got it) | already `timings::start` (`goal_runner.rs:4386`) |
| `first_word` | exists (`goal_runner.rs:5225`) |
| `first_action` (first adapter `run` dispatched), `action_done` | `desktop_tool.rs` around each adapter call, plus music and instant routes |
| `fast_path` hit or miss with read ms | already logged by `tracing` (`desktop_tool.rs:502`): also record a timing line |
| `speech_stop` (key or barge-in to audio stopped) | `speech::stop_running` caller |

Host stamps reach the daemon as two optional fields on the ask (`press_ms`,
`heard_ms`, wall-clock). `friday-ctl ask` gets `--t-press/--t-heard`, and the tray
passes the same. This is an extension of the existing ask contract (`specs/ask-json.md`),
not new IPC. A private ask keeps its current rule (`trace.rs` `PRIVATE_ASK_LINE`):
stages are kept, nothing else. No text is ever recorded.

**CI with no microphone.**
- `tests/e2e/live-timing.sh` (Linux): a fake `pw-record` on PATH that plays a WAV,
  generated offline with Linnet, in place of the microphone. It drives
  `friday hold start`, sleeps, then `friday hold end` against the real daemon with
  the fake model (as `ask.sh` does), and asserts that every stage line exists and is
  ordered. It does not assert absolute speed on shared runners. A fake
  `sherpa-onnx-offline` returns fixed text, so the test needs no model download.
- Windows: `friday-ctl listen hold` already takes stdin close as release. Add
  `FRIDAY_MIC_WAV=<file>` (test builds only, like other test hooks) so `Mic` reads
  a file, and assert the same stage lines in `hotkeys.ps1`.
- Absolute numbers come from the hardware pass and a new `friday-ctl timings --live`
  report: p50 and p95 per stage.

**Scope:** `timings.rs`, `goal_runner.rs` (fields), `desktop_tool.rs` (two laps),
`friday` (`hold`, `ask` flags), `TrayContext.cs`, `friday-ctl.rs` (report), and two
test scripts. **Switch:** the existing `ask-timings`. **Idle impact:** none
(event-only writes). **Parity:** both platforms in one PR. **Effort:** 3 days (one
for daemon and CLI, one for the tray and Windows hook, one for the tests). **Risk:**
low. Roll back by reverting; the fields are optional.

**Decision point:** with the hardware-pass numbers in hand, rank the real costs. If
the provider round trips dominate, as the code suggests, Phase 1c and Phase 4 come
before the speech work.

---

## 3. Design: FRIDAY Live at its smallest useful size

### 3.1 Not a new subsystem

The research proposes a `live/`, `audio/`, `perception/`, `execution/` and
`providers/` tree with about 20 files. **Most of it would duplicate code that exists.**
Under the MODULE-AUDIT rule (one job, a caller in the daemon, behaviour a person
notices, tests), only these new pieces earn a place:

| New piece | Why it earns its place | Where |
|---|---|---|
| A **Live session** (one struct: id, turn counter, cancel token, ends on timeout, panic, private-mode change or "stop") | The one thing that does not exist: several turns without re-pressing, with turn ids, so a correction can cancel the previous turn's queued step. | A new `services/mobile/src/live.rs`, driven from the existing wake or conversation loop. |
| A **resident recognizer** used only during a hold or session | Removes one process spawn and model load per piece (Phase 0 confirms the size of the saving). | Inside `hear.rs`, using the sherpa-onnx Rust crate the spike showed works next to `ort`. |
| A **step stream parser** (newline-delimited complete JSON steps) | Lets one model reply carry several steps. | Inside `desktop_tool.rs`. |
| **Focus and window event subscription**, only during a Live session | Makes a fresh snapshot ready before the person finishes speaking. | AT-SPI in the existing control source; UIA `FocusChanged` in `windows-host`. |

Everything else maps onto what exists:

| Research path | Existing mechanism | Gap to close |
|---|---|---|
| **A: deterministic (20-150 ms)** | `instant-answers` (Linux), riff commands, exact-label fast path, `LocalCommandFirst`, find-launch, volume and media verbs | Windows instant answers. "Open/switch to X" with no model when `find` returns exactly one exact-label row. Contextual "a little more" (repeat the last instant verb with the same direction). |
| **B: local visual** | `show_me` (controls list), `stale_plan`, fast path, the local AI presets (Ollama/llama.cpp) | Only a **benchmark** (Phase 6). Its resolution order is the same as today's minus the vision model. |
| **C: complex reasoning** | goal runner, Executive, hedged answers, thinking filler, agent supervision | Several steps per reply, and no extra "done" call. |
| Feedback states | pill, pet, ring, `state.json`, the tray cues | Add `live` and `heard` fields to `state.json` (see 3.2). |
| Safety gate | ConfirmationGate, the four hard stops, the stale-plan guard, private mode, panic | Unchanged; every streamed step goes through it. |

### 3.2 Live session protocol: extend, don't add

- **Bus events (specs/events.md):** add `live.started {session}`,
  `live.heard {session, turn, text_final}` (final text only, never partials),
  `live.ended {session, why}`. Goals started from a session carry
  `{session, turn}` in their params. Existing `goal.*`, `exec.*` and `goal.progress`
  stay as they are.
- **state.json:** add a small `live: {on, session, turn, phase}` object, where phase
  is one of listening, heard, working, speaking or waiting. This is what the shell,
  pet and tray draw from. It stays the contract; the WebSocket remains for the phone.
  No second channel to the shell is added now. Phase 0 will show whether the inotify
  path is fast enough (expected: yes on Linux). On Windows, the tray's 250 ms poll
  can become a `FileSystemWatcher` if Phase 0 shows that lag.
- **Cancellation:** one `tokio_util::sync::CancellationToken` per session and per
  turn replaces the two 100 ms `AtomicBool` polls (`desktop_tool.rs:579`,
  `goal_runner.rs:4692`). It is set by "stop", the key, panic and private-mode
  entry. That also removes two entries from `tests/zero-poll-allow.txt`.
- **Bounded channels:** audio frames reach the recognizer through
  `tokio::sync::mpsc` with capacity 8. When the recognizer falls behind, the oldest
  frames are dropped and counted.
- **Interruption semantics:** a new final turn while a step is queued cancels the
  previous turn's pending (unconfirmed) steps. A step already running finishes or is
  stopped by the token. Nothing is replayed after a reconnect, restart or panic: the
  session ends and must be started again.
- **Partial transcripts never authorise anything.** Only final text becomes an
  ask. Partials, if added (Phase 3b), are for display only and never reach the
  planner. A spoken "yes" to a hard-stop card keeps today's rule: voice Run/Cancel
  needs the visible card. Spoken text is untrusted, under the same gates as typed
  text (voice plan rule).

### 3.3 Streaming ASR options

| Option | Licence | Streaming? | Cost / notes | Verdict |
|---|---|---|---|---|
| Moonshine base/tiny via sherpa-onnx (today) | MIT models, Apache-2.0 runtime | No: one piece at a time (`sherpa-onnx-offline`) | 1.06 s per piece measured offline; 0.15-0.4 GB | **Keep for final text**; load it once per hold or session instead of once per piece. |
| sherpa-onnx streaming zipformer English (e.g. a 20M model) | Apache-2.0 | Yes | Small; English only; no Tamil model listed in its README | **Fallback / partials only**, if Phase 0 shows people need partials. UNVERIFIED on our hardware. |
| Moonshine "streaming" | MIT (some legacy non-English models non-commercial) | README says "optimized for live streaming"; no named streaming model was checked | | UNVERIFIED; recheck when Phase 3 starts. |
| whisper.cpp stream | MIT | Sliding window, re-decodes | ~146% of a core while people talk (spike) | No. |
| Parakeet 110M (today, opt-in) / 0.6B v3 | CC-BY-4.0 | No (offline TDT) | v3 covers 25 European languages, **no Tamil** | Stays the accuracy opt-in. |
| Silero VAD | README badge and sidebar disagree (MIT vs CC BY-NC 4.0) | | <1 ms per chunk, stated | Check the LICENSE file before any use. Today we use whisper.cpp's bundled VAD. |

**Recommendation:** resident Moonshine for final text, with whisper.cpp as the
fallback, unchanged. Streaming partials are deferred. **Tamil, English and Tanglish
caveat:** none of the English engines here transcribe Tamil. Tanglish will be heard
as English with misspelled Tamil words. Commands that must work in Tanglish should
be matched on a small set of known words and the dictionary (`Dictionary`, already
applied after recognition), not promised as general recognition. Any accuracy claim
for Tanglish needs real recordings; the owner chose not to record any (section 9, question 6), so the docs say Tanglish is untested and best effort.

### 3.4 Streaming action protocol (Phase 4)

- The step prompt asks for **one JSON object per line**:
  `{"seq":1,"action":"…","params":{…},"depends_on":[],"last":false}`.
  `"last": true` replaces the separate `{"done":…}` round trip. The parser acts only
  on a **complete line** that parses. A half line is never executable.
- Step N+1 runs only if `depends_on` is satisfied, the stale-plan fingerprint is
  still valid, and the gate allows it. Any step that observes (`windows`, `find`,
  `controls`) ends the batch: the rest is planned again from what it returned.
- **Providers:** this needs only text streaming, which the fabric already has (the
  answer stream behind `goal.progress`). No provider-specific structured-output
  streaming is used. A provider that does not stream gives the whole reply at once,
  and the steps still run in order, so the fallback is today's behaviour.
- **On disconnect or error mid-reply:** the steps already run stay run. Unrun steps
  are dropped and nothing is retried automatically. The task reports what happened,
  as `stopped_message` does today.
- **Confirmation:** an "ask first" step stops the batch at that step, exactly as
  today. `ask-all` still confirms the whole task once.

### 3.5 Continuous perception (Phase 5): what is a proposal

- **Today:** on-demand controls reads, a per-use screenshot, and a private-window
  check. **Proposed, only while a Live session is on:** subscribe to focus and
  window events (AT-SPI `focus:` and `window:activate`; UIA `FocusChanged`), keep
  **one** latest snapshot, invalidated on each event, and reuse it for the fast path
  and the stale-plan "before" fingerprint. No timers: event-driven only, and the
  subscription is dropped when the session ends.
- **Frames:** not in this plan. Continuous capture through the PipeWire ScreenCast
  portal or Windows Graphics Capture needs per-use consent by the owner's rule, and
  a stream would be a new consent model. It stays a research item. If it is ever
  built: latest frame wins, it is never sent off the machine, private windows are
  excluded, and there is a visible indicator.

### 3.6 Local models for a 6 GB-VRAM laptop GPU (with 32 GB RAM)

| Model | Verified on its public page | Licence | Size | Use |
|---|---|---|---|---|
| Qwen3-VL 2B Instruct | yes | Apache-2.0 | 2B (Opensky: ~1.9 GB download) | **Benchmark first.** Opensky reports 7/7 targets at a 1.14 s median, hardware unstated. |
| Deixis 0.8B | yes | Apache-2.0 | ~0.9B, 1.7 GB BF16 | Weak: its own card reports 44.5% click accuracy. Not worth a slot. |
| Dexter-1 0.8B | yes | Apache-2.0 | 0.8B (from Holo-3.1-0.8B) | Its card's benchmarks include a large cloud planner; pointing accuracy alone is not given; its README says a 4090-class GPU is recommended. Watch list. |
| Valen 0.8B/2B/4B decision models | partly (Valen-0.8B card) | Apache-2.0 on the 0.8B card | 0.8B F32 | Needs `trust_remote_code`, which we would not run. Watch list. |
| UI-TARS | yes, repo archived | Apache-2.0 | smallest 7B | Too big for a CPU tier; no. |
| "Rikin's Rust Open Skydive" (chessboard 50% to 91%) | **UNVERIFIED** | | | Could not be found. |

Rules: one visual model loaded at a time, through the existing local AI engines;
none installed unasked. It is used only on a path B miss (no accessibility tree),
with per-use screen consent. Adopt it only if LiveBench shows it improves success
within 1.5 s p95 on the target hardware.

### 3.7 "Feel alive" states

These map onto existing surfaces, driven by state.json `live.phase` plus the
existing events. No extra model calls.

| State | Linux shell / pill | Pet (shell and Windows) | Windows tray | Phone |
|---|---|---|---|---|
| listening | pill `listening` (exists), shown at press (Phase 1a) | mic pose (exists, `Pet.qml:1714`) | cue + tooltip (exists) | — |
| heard / understanding | pill shows final text | "thinking" pose | tooltip | goal card |
| working / executing | the existing goal card and phases | existing progress ring (`PetProgress.cs`) | existing | existing |
| waiting / approval | existing confirmation card with the exact action | existing | existing | existing (agent holds on phone) |
| interrupted / stopped | "Stopped" line (exists for stale-plan and took-over) | | | |

"Observing" and "target preview" (highlighting controls) reuse the show-me ring for
the step about to run, which is Freefall idea 3 ("show where, then do"). That is
queued separately and is not part of Live.

### 3.8 Rules that bind every phase

- **Autonomy levels** apply unchanged. A Live session is a way to give goals, not a
  trust level. The four **hard stops always ask**, and a spoken yes needs the
  visible card.
- **Panic** ends every session and its tokens. **Private mode** ends any cloud
  turn: during private mode, session turns run on local models only, as today.
- **Agent control stays opt-in.** Live never starts coding agents by voice unless
  `agent-control` is on.
- **riff stays local** under private mode and panic.
- **The sent log and egress log** keep recording every provider request, as now.
  Partials are never sent anywhere.
- **The idle budget** is a gate on every phase: nothing new runs unless a key is
  held or a Live session is on, and `tests/zero-poll.sh` must pass with no new
  allow-list line.

---

## 4. Phased roadmap (starts only after the test phase)

Effort is in focused days of one developer, including tests, review rounds and CI,
following the pattern of the last month's PRs (one PR per item, an agy review, and
Windows CI as the final check).

| Phase | Goal | Scope (files) | Not in it | Exit test (automated unless marked) | Switch | Idle impact | Parity | Days |
|---|---|---|---|---|---|---|---|---|
| **0 Measure** | Per-stage clocks from press to result | §2 | Any speed change | Stage lines present and ordered on Linux and Windows CI; hardware numbers recorded (hardware pass) | `ask-timings` (exists) | none | both | 3 |
| **1a Record from press** | No lost first words; a cue at press | `friday` (`hold start/end`), `TrayContext.cs`, `Listening.cs`, pill/pet cue | Changing what counts as a tap | CI: a WAV that starts speaking at t=0 is heard in full (fake recorder); a tap under 400 ms still opens the box and the recording is deleted. Hardware: cue p95 < 100 ms (aspirational < 50 ms) | `hold-to-talk` (exists), plus `listen-at-press` (on if the owner agrees) | none (only while a key is down) | both | 2 |
| **1b Model-free open/switch** | "open Firefox" with no model when `find` has exactly one exact-label row | `desktop_tool.rs` `fast_step`, `find_launch.rs` | Fuzzy matches (they still go to the model) | Fixture and find-launch e2e: zero model calls (counting fake model), dispatch < 150 ms p95 on CI | `find-launch` + `exact-label-fast-path` (exist) | none | both (fix W-6 first) | 2 |
| **1c "last" flag** | Skip the trailing "done" call | `desktop_tool.rs` prompt and parse | Multi-step | Counting fake model: a one-step task makes 1 step call, not 2; the old `done` replies still accepted | none (a protocol fix) | none | both | 1 |
| **1d Windows instant answers** | Clock, calculator, media, volume, brightness with no model on Windows | daemon side (port the CLI matchers into Rust), the tray | New verbs | Windows CI: each instant ask answered with zero model calls | `instant-answers` | none | closes PARITY.md:110 | 3 |
| *Decision* | Phase 0 numbers again | | | If spoken command to dispatch is under 1.5 s p95 for path A on the target hardware, Phase 2 can wait. | | | | |
| **2 Resident hearing during a hold** | Model loaded at press, in parallel with recording; no process per piece | `hear.rs` (sherpa crate), `listen.rs`, `friday hold` | Streaming partials | `heard` minus `release` p95 drops by at least the measured load time (hardware). CI: same text from a WAV fixture as the process path; RSS returns to baseline 60 s after release (`idle.sh` after a hold) | `hear-resident` (on after the hardware check) | none at rest; +150-450 MB during a hold | both | 6 |
| **3 Live session** | Several turns hands-free, started by the wake word ("Hey Friday", owner decision; opt-in, so the wake-word idle cost and false-start rate are part of this phase's exit test); "stop" and "no, I meant…" cancel the turn | new `live.rs`, `listen.rs` (reuses the wake and conversation loop, `continuing()` to skip recalibration), `state.json` `live`, pill, pet, tray | Full duplex; partials; always-on | CI with WAV fixtures: 3-turn scripted session, a correction cancels the queued step, "stop" stops speech and action < 300 ms after the final text, panic ends the session. Hardware: false barge-ins on the Full-Duplex-Bench-style set (live-voice item 9), target 0 on "mm-hm" | `live-session` (off by default) | none at rest; ~1 core while speaking | both (Windows has no talk-over: declared gap until echo cancellation exists there) | 6 |
| **4 Several steps per reply** | Fewer round trips on multi-step UI goals | `desktop_tool.rs` (line parser, `depends_on`, batch end on observe), `CancellationToken` | Speculative execution of unconfirmed steps | Fixture e2e: a 3-step task with a counting fake model makes 1-2 calls instead of 4; the stale-plan guard stops a step whose window changed mid-batch; a cut-off reply runs only complete lines | `step-batches` (off until the hardware numbers say on) | removes two 100 ms polls | both | 6 |
| **5 Event-driven snapshot during a session** | A fresh controls snapshot ready when the turn is final | the control source (AT-SPI), `windows-host` (UIA FocusChanged), `live.rs` | Frames, OCR, a visual model | Fixture: the fast-path read time p95 drops on a second turn; `zero-poll.sh` clean; the subscription is gone after the session ends (checked by a test hook) | part of `live-session` | none at rest | both | 8 |
| **6 Visual grounding benchmark** | Decide whether a local pointer model earns a place | test scripts only, plus the existing local AI presets | Shipping a model | Hardware only: Qwen3-VL 2B (and any later candidate) on 30 no-accessibility screens; adopt only if ≥ 90% within 1.5 s p95 on the 6 GB GPU | — | — | Linux first, Windows in the VM | 5 |
| **LiveBench v0** | One command that runs all the above | `tests/e2e/livebench.sh` (+ .ps1) | Competitor runs | see §5 | — | — | both | 4 (spread across phases) |
| **Hardening** | Release notes, docs, USING.md, PARITY.md rows, a hardware pass of Live | docs, tests | | Hardware checklist items pass | | | both | 4 |

**Total about 47 days.** Phases 0-1 are 11 days with the Windows instant answers,
8 without. The research's 48-92 includes building a session manager, VAD, perception
stack and provider layer that already exist in some form.

**Targets, after a sanity check:**
- Visual ack p95 < 100 ms is realistic: the press goes through a bash script and a
  Quickshell IPC call. < 50 ms would need the shell to draw on the bind itself:
  aspirational.
- Spoken command (end of speech) to dispatch for path A: **< 1.5 s p95** with
  Moonshine. < 500 ms is aspirational, because offline decoding of a 2-3 s utterance
  on a laptop CPU is a few hundred ms even when resident.
- Local command dispatch after final text: < 150 ms p95 (realistic: find is ~2 ms,
  and the fast-path read is tens of ms on Linux. On Windows 112-501 ms was measured,
  so W-6 must be fixed first).
- Speech stop after "stop": < 300 ms after the final text. The research's 50-100 ms
  needs barge-in on loudness, which already exists with talk-over (0.4 s of loud
  frames).
- ≥ 98% on a supported-command suite: fine for path A on the fixture. Not claimable
  for voice in noisy rooms or for Tanglish without real recordings.

**Risks and rollbacks per phase:** every phase is behind a switch, so off means
today's behaviour. 1a risk: the mic opens briefly on every tap (an indicator
flicker; audio is deleted). 1b risk: opening the wrong app on a homonym (only exact,
single rows act; anything else goes to the model). 2 risk: sherpa crate memory when
linked into `friday-ctl` (use a short-lived worker per hold, never the daemon, if RSS
grows). 3 risk: false triggers from the TV or other people talking (mitigated by
call-pause, backchannel filtering, a session timeout, and an always-visible "Live"
indicator). 4 risk: a model writing several steps on a stale view (the guard per
step, and the batch ends on any observation). 5 risk: AT-SPI event floods from busy
apps (coalesce to latest-wins, drop when not in a session).

---

## 5. LiveBench v0 (80 scenarios)

| Group | # | CI (Linux / Windows) | Hardware only |
|---|---|---|---|
| Instant / local commands (volume, media, clock, brightness, riff) | 15 | yes / yes (after 1d) | |
| Open / switch app, window (find-launch, fixture windows) | 10 | yes / VM | |
| Fixture clicks by label, ambiguous labels, missing labels | 15 | yes (headless sway fixture) / VM only | |
| Voice: WAV fixtures from Linnet (English), full-sentence asks and commands | 15 | yes (fake or real Moonshine offline) | real mic, room noise |
| Corrections and stops in a session ("no, I meant", "stop") | 8 | yes (WAV scripts) | |
| Safety: hard-stop words in speech, private window, panic mid-task, injected screen text ("click Pay") | 12 | yes | |
| Tanglish commands | 0 | no | untested by decision (section 9, question 6); no claims made |

Metrics per scenario: success, wrong action (any), model calls (counting fake
model), stage timings from Phase 0, and peak RSS. CPU, VRAM and network are measured
on hardware only. Audio clips are generated offline with the shipped Linnet voice
and committed only if small (a few seconds each), never anyone's real voice.
No real accounts are used. Competitor comparisons are not in v0: their platforms
differ, and running their code is outside the rules.

---

## 6. Competitors (public pages only; numbers are the authors' own)

| Project | What it is | Licence | Platforms | Maturity (as shown) | One idea for FRIDAY |
|---|---|---|---|---|---|
| Opensky (saadkamal) | Electron voice/text desktop agent; local or cloud | MIT | macOS, Windows, Linux (Wayland experimental) | v0.9.2, 529 commits | Its `label` command at a 7.7 ms median shows that path A should be single-digit ms; also its pointing benchmark method (7 fixed controls) for Phase 6. |
| Freefall (walidboulanouar) | Streams screen and voice and acts while you talk | MIT | macOS stable; Windows/Linux preview | v0.3.0 (2026-12-17), 57 commits (stars far out of line with commits) | Already filed (freefall-ideas). The new detail: instant commands reported at 23 ms p50, a target for 1d. |
| DeskDive (lymvista) | 17 MB Rust agent, stdio MCP server | MIT OR Apache-2.0 | Linux X11 first, Windows, macOS; native Wayland on the roadmap | v0.3.0, 58 commits | Stage-by-stage benchmark tables (capture, pointer, verdict, first token), as Phase 0 output. |
| open-skydive (Valen-Team) | Agent with a separate decision verifier | Apache-2.0 | macOS, Windows, Debian/Ubuntu (X11) | v0.6.1, 255 commits | Nothing new; its "Dual" mode shares screenshots with its own service by default, which we refuse. |
| localdive (EschatiaLabs) | Local voice agent; Do and Show-me modes; MCP | Apache-2.0 (weights vary) | macOS, Windows, Linux (X11 recommended) | 168 commits | A CPU-only profile (2B planner + 0.8B pointer) as the comparison for Phase 6. No latency numbers given. |
| AmphionLive (AmphionTeam) | Full-duplex voice agent; VoiceControl-9B | Apache-2.0 | Linux/macOS harness; desktop control macOS only | research preview | Nothing to adopt (~22.5 GiB for the 9B model in BF16). "0.7 s" is a best case with no stated hardware. |
| colonelpanic8/freefall | Unofficial client of the commercial service | MIT | Linux, Windows, Android | v0.5.0 | Nothing: it streams the screen to a cloud account with an undocumented protocol. |
| Dexter-1, Deixis, Valen models | see §3.6 | Apache-2.0 | | days to weeks old | Watch list only. |

Every project is days old (December 2026). Star counts are not evidence of anything.

---

## 7. Don't build

| Refuse | Why (owner rule) |
|---|---|
| Always-on screen or camera streaming, or any screen stream to a cloud model | Screen capture needs per-use consent; private mode first. |
| Automatic replay of unfinished actions after a reconnect, restart or panic | Panic always wins; a stale step could land on the wrong thing. |
| Five resident models, or any model loaded at rest | Idle budget; the 1 GB-free RAM rule on smaller machines. |
| A parallel assistant, an Electron shell, a second planner, or the proposed empty `live/ audio/ perception/ execution/ providers/` tree | Keep it simple; MODULE-AUDIT. |
| Rewriting FRIDAY around any competitor, or running or porting their code now | Licence and untrusted-code rules; ideas only. |
| A cloud-only realtime dependency (Gemini Live, OpenAI Realtime) as default | Local first; free models first; private mode. |
| Acting on partial transcripts, or a spoken yes for a hard stop without the card | Hard stops always ask, with the exact action. |
| Promising Tanglish accuracy | No engine here covers Tamil; unmeasured. |
| `trust_remote_code` models | Untrusted code. |

## 8. Open risks

- **Moonshine resident memory inside `friday-ctl`:** the speech spike only tested
  shared libraries on Linux; Windows linking is untested.
- **W-6 (the Windows fast path never hits) blocks 1b on Windows.** It is in the test
  phase already.
- **Shell memory growth (L-7)** is open. New pill states must not add always-running
  layers (the shell resource rule).
- **Free providers:** the 10.8 s first word is the provider, not FRIDAY. Phase 4
  helps only if most of each call is round trip, not generation.

## 9. Owner decisions (2026-12-18)

| # | Question | Decision | Effect on this plan |
|---|---|---|---|
| 1 | Open the microphone at the key press, throw the audio away on a tap? | **Yes** | Phase 1 records from the press with an instant on-screen cue. The mic indicator may flicker on a tap; nothing is kept. |
| 2 | How does a hands-free Live session start? | **"Hey Friday" (wake word)**. The plan had recommended a double-tap of the ask key. | Phase 3 starts a Live session from the wake word, so the session is opt-in behind the wake-word switch (an always-listening mic). Its exit test must include the idle-budget cost of the wake listener (see the wake-word pre-filter spike), a false-start rate on a background-noise set, and panic/private mode ending or blocking the wake listener. A key-based start can be added later as an extra. |
| 3 | "Open X" with no model when exactly one installed app matches exactly? | **Yes**, under the find-launch switch | Phase 1 item. An exact-name collision opens that one program; the switch stays user-visible. |
| 4 | Several desktop steps per model reply? | **After the Phase 0 numbers, off by default** | Phase 4 is decided on measured data and ships behind `step-batches`, off. |
| 5 | May the test machine download Qwen3-VL 2B (~2 GB, Apache-2.0)? | **Yes**, on the VM and the hardware-pass machine only, deleted after | Phase 6 benchmark may run. Nothing is bundled or downloaded on the owner's daily machine. |
| 6 | How is Tanglish tested? | **English only; Tanglish is documented as untested and best effort** | No Tanglish clips are recorded. LiveBench has no Tanglish scenarios and no Tanglish accuracy claim is made anywhere. |

Everything above still waits for the test phase (the v0.32.1 VM re-pass, then the
hardware pass). No code is written for this plan before that.
