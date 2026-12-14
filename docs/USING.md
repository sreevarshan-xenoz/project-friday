# Using FRIDAY

Press a key, ask about what you're looking at, get an answer. This page is the
short tour of what FRIDAY does on Linux and where its data goes. Windows has the
same three hotkeys (Win+Y, Win+Alt+Y, Win+Ctrl+Y), an answer window with Copy,
Ask again, Follow up and Try another model, and web search ("search ..." or
"look up ..."), plus "What left this PC" and "Forget saved data" in the tray
menu. Three more work on Windows: "battery", "timer 5 min" and "wifi settings"
(also Bluetooth and sound) are answered on the PC with nothing sent, and a
question about selected text names the app and window title it came from (turn
that off in the tray menu). The pill, quick actions, voice, volume and do not
disturb, and the `friday` commands below are Linux only so far.

## The three keys

| Key | Asks about | Sent to the AI provider |
|---|---|---|
| Super+Y | whatever you type | your question |
| Super+Alt+Y | the text you selected (or copied) | the question, the text, the app name and window title |
| Super+Ctrl+Y | your screen | the question and the window's text when the app offers enough of it (faster, and less than a picture; it can include text scrolled out of view), otherwise one screenshot. `friday screen-text off` (Windows: the tray menu's "Read a window's text for screen asks") always sends the screenshot |

You can also just say it in the question: "what is on my screen" or "what am I looking at" takes the screen path
(same one-screenshot rule as Super+Ctrl+Y), while a how-to like "how do I change my screen brightness" does not.
A question that just says "this" with nothing picked ("explain this", "is this right?") makes FRIDAY ask which you
mean: the text you selected (Linux), the window in front, or just your words. On Windows a chip under the field
says so: Ctrl+Enter means the window, Enter just your words. `friday feature which-this off` (Windows: Settings →
Features) turns it off.

Hold Super+Y instead of tapping it to talk (`friday voice setup` first). The
speech is turned into text on your computer; only the text is sent. On niri, which can't see a key being released, press Mod+Y once to speak and again to ask.
On Windows, hold Win+Y the same way after Settings, Voice, "Set up talking" (whisper.cpp and its model, about 150 MB, then Moonshine, about 150 MB more, checked against pinned checksums); a tap still opens the ask box, and `hold-to-talk` under Features switches it off.

**Voice typing:** hold Super+Shift+Y (Mod+Shift+Y on niri: press once to speak, again to type), speak, and let go:
the words are typed into the field you were in, and nothing is asked or sent. It uses the same voice setup
(`friday voice setup`) and needs `wtype`. On a FRIDAY OS install made before this key existed, run `friday keys update` once to add it (`friday doctor` says so).

What you say (typed or asked) comes out without "um" and "uh". To have names and tools spelled your way, list
them in `~/.config/friday/dictionary` (Windows: `%APPDATA%\friday\dictionary`), one per line: a word on its
own (`Kubernetes`) is one whisper should know, and `heard => written` (`cube cuddle => kubectl`) fixes what it
hears. `friday feature dictation-cleanup off` (Windows: Settings → Features) turns both off.

With a selection, the box offers quick actions (Summarize, Explain, Translate,
Fix the grammar) and your own prompts, one per line in
`~/.config/friday/prompts` (on Windows `%APPDATA%\friday\prompts`). A prompt that brings its own context with `@clip`, `@screen`, `@tab`, `@web` or `@file <path>` (for example `Summarize @clip`) is offered with nothing selected too, in the plain Super+Y list. Shift+Enter sends what you typed instead (on Windows, type your own and press Enter).
On Windows you can also drop one text file up to 256 KB onto the ask box (`drop-file` under Features switches it off): it attaches as a removable chip, refuses keys, binaries, images and archives, and reads the file only when you press Enter.
When the ask box is empty and no app suggestion applies, three starter chips ("What's on my screen?", "Summarize what I selected", "Explain this") fill and send a question when clicked (`friday feature starter-chips off`, or Settings → Features on Windows).
When the window in front is an error or alert dialog, the ask box offers **Explain this error** (`friday feature explain-error-chip off`, or Settings → Features on Windows).
On Windows the Welcome window also lists "Your first three asks" (the same three questions, each opening the ask box with it filled in, ticked once you have asked it); Skip hides it for good (`first-hour-done`, as on Linux), and `friday feature first-hour-card off` (Settings → Features) turns it off.

## The answer pill

The answer opens in a pill under the bar and grows as it streams in. While FRIDAY listens, thinks or speaks,
the pill shows ribbons of light that flow like a voice (slow while listening, quick while thinking).

- **Copy**, or **Type it** into the window you were in (replacing the selection).
- **Follow up** asks about that answer; **Ask again** repeats the question the
  same way; **Try another model** asks a different model to answer with more care.
- **That was wrong** keeps a note of how it was asked and answered (no text) and offers **Try a better model** (`friday feature wrong-retry-button off` turns that follow-up button off).
- **Full answer** opens it in a terminal. Esc or a quiet minute puts it away.
- In the aperture bar the top capsule also types the answer's first sentence in once, slanted, and fades it after a few seconds (never in private mode or for a private answer, secrets masked); click it for the full answer. `friday feature reply-line off` turns it off.

Questions asked within 15 minutes of each other are one conversation: FRIDAY
sees your last few questions and its answers, so "and the second one?" works,
even after FRIDAY restarts. After 15 quiet minutes the next question starts a
new one; `friday ask --new` starts one at once. `friday forget memory` wipes
the conversation along with what FRIDAY remembers. When a question says something
about you ("I use fish, how do I …", "my editor is Helix"), the answer offers
"Remember: you use fish" (a notification button on Linux, a button on the
Windows answer card); nothing is kept unless you click it. `friday feature
propose-memories off` (Windows: Settings → Features) stops the offers. What FRIDAY remembers about you lives in one plain file you can read and edit,
`~/.config/friday/memory.md` (Windows: `%APPDATA%\friday\memory.md`, or Settings → Privacy, "What FRIDAY
remembers about you"), one `- ` line each; every ask carries it, and the line under an answer says so.
`friday memory` lists it, `friday memory edit` opens it, `friday memory forget <words>` takes a line out, `friday memory refused` shows what FRIDAY chose not to keep and why (never storing secret-like or private content; `friday feature memory-refusals off` stops recording them), and
`friday forget memory` clears it with the rest. Only "remember that …" adds a line ("remember to buy milk" doesn't), anything shaped like
a key is masked before it goes out, and `friday feature memory-file off` stops asks carrying it.
- Past answers are searchable in the FRIDAY drawer.
- Answers come back in the language you asked in, or your OS locale's language when that is unclear and not English (`friday feature reply-in-os-language off`, or Settings → Features on Windows).

## Without a model

Some things FRIDAY does itself and sends nowhere: volume, mute, do not disturb,
battery, timers, opening Wi-Fi settings. The answer says
"On this computer · nothing was sent".

Under the `instant-answers` switch (with arithmetic and unit conversions) it also
answers "what time is it" and "what's the date", runs media words through
`playerctl` ("play", "pause", "play/pause", "next", "skip", "previous", "last track",
"stop the music") and sets the screen's brightness through `brightnessctl`
("brightness 40%", "brightness up", "brightness down", in steps of 10 points, never
below 5%). Without `playerctl` or a running player, or without `brightnessctl`
or a backlight, the question goes on to the model as before. "undo" puts the
brightness back. The time follows the shell's 12/24-hour setting.

## Local AI on a small computer

`friday setup-ai local` picks a model that fits the memory it may use (Light is a quarter of the computer's memory, Balanced half, Most three quarters). The smallest it offers is a Tiny model, Qwen3-0.6B (about 0.6 GB to download, about 1 GB of memory while it answers, text only, Apache-2.0), so a 4 GB computer's Light preset, or a 2 GB computer's Balanced, still answers a little on its own and offline. Tiny models are for short, simple asks: cloud models still answer first while you are online and the Tiny one backs them up, and below 1 GB of budget it still says there is too little memory.

On a computer with less than 6 GB of memory, FRIDAY's own llama.cpp keeps the model's context (its KV cache) in 8 bits instead of 16. At FRIDAY's 8K context that takes about 400 MB off: Qwen3-0.6B went from 1.57 GB to 1.16 GB in a test on a laptop CPU, with the same answers to five fixed questions. The cost is time: on a CPU the first answer after a pause came about twice as slow (warm answers a little slower), which is why bigger computers keep the full cache. `friday feature small-kv-cache off` turns it off. Ollama has the same setting in its own service (`OLLAMA_KV_CACHE_TYPE=q8_0` with `OLLAMA_FLASH_ATTENTION=1`); FRIDAY doesn't change Ollama's service for you.

## A local engine you installed yourself

FRIDAY answers with any llama.cpp-style server running on `127.0.0.1:8080`
(`friday local-ai engines` lists it and the model it serves; `friday local-ai
use llamacpp <model>` makes it answer). That includes
[openset-llm](https://github.com/opensetlabs/openset-llm) (MIT), a CPU-only
engine that runs a 27B ternary model in 8 GB of RAM on x86-64 Linux with AVX2
or AVX-512: start it with `openset-llm serve` and its model shows as
`openset-llm`. FRIDAY does not install, bundle or start it, and it only ever
talks to it on this computer. It needs about 6 GB of RAM while it runs (on an
8 GB machine little is left for anything else), and its speed figures are its
authors' own.

[InferSSD](https://github.com/wici-ai/inferssd) (Apache-2.0, built on
llama.cpp) runs mixture-of-experts models larger than your memory by reading
the experts each token needs from a fast SSD: Qwen3.6-35B-A3B (22 GB) or
Qwen3.8 Flash Next (66 GB and up) on a computer with 16 to 32 GB of RAM and an
NVMe drive. `inferssd serve -m <model.gguf>` serves it on `127.0.0.1:8080`,
the same port as FRIDAY's own llama.cpp, so stop that one first (`systemctl
--user stop friday-llama.service`), then `friday local-ai use llamacpp
<model>`. Keep it on `127.0.0.1`: its API has no password, so never start it
with `--host 0.0.0.0`. On Linux its installer builds it from source (Git,
Python, a compiler, and CUDA or ROCm for a GPU); FRIDAY does not install or
pin it. The biggest models answer at a few words a second even on a large GPU,
too slow for a quick question; a 35B-A3B model is the practical size. Its
speed figures are its authors' own.

The same goes for any model you run yourself, including "uncensored" or
"abliterated" variants (safety training removed) pulled into Ollama or served
by llama.cpp: pick it with `friday local-ai use <engine> <model>`. FRIDAY never
chooses or recommends one for you and never uses a model like that by default.
What it may do does not depend on the model: the agent firewall, the consent
for screen capture and the per-use approvals are fixed rules, not the model's
judgment, so they hold the same. FRIDAY does not offer hosted "uncensored"
services: nobody names an operator or terms for them, and they would see your
questions.

## Ollama cloud

Ollama cloud (`friday setup-ai ollama-cloud`, using your own `OLLAMA_API_KEY`)
has no free tier: it costs money per token on the person's own key, and Ollama
says it keeps no prompt content (zero data retention). It is off unless the key
is set.

## Empero

Empero (`friday setup-ai empero`, using your own `EMPERO_API_KEY`) is paid per
token on the person's own key, so it counts toward `friday limit`. FRIDAY reads
its chat models from Empero's public list (api.empero.org/v1/models). Its
free models (priced at 0) are treated like Kilo's stealth models: they may
train on what is sent, so they are used only when you chose
`friday free-models-train yes`. It never answers in private mode, and it is
not offered screen context (no vision tier).

## Public free models

Groq, Cerebras, SambaNova, Cloudflare Workers AI, Gemini, NVIDIA NIM and OpenRouter's free models give out free
keys, but their free tiers may keep or train on what is sent (SambaNova's free
tier allows 20 requests and 200K tokens a day per model, with no written
retention terms). Add a key with
`friday setup-ai --keep-others groq`, then turn it on with
`friday free-tiers on groq`: it says so in red first.

Cloudflare Workers AI gives 10,000 Neurons a day free with no card, and Cloudflare's
data-usage docs say it does not train on customer content; it is still a public
tier, so treat it as public. It needs two values, an API token and your account
id (not secret; both in the Cloudflare dashboard): `friday setup-ai
--keep-others cloudflare-workers-ai`, then `friday free-tiers on
cloudflare-workers-ai`. Typed questions only, never a default or a fallback.

apisfreellm.com is also the last-resort fallback when every other model has
failed: on by default, for a plain typed question only (never a screen,
selection, clipboard or memory), and `friday free-tiers off apisfreellm` turns
it off. `friday free-tiers on apisfreellm` needs no key at all: apisfreellm.com
answers with one ~35B model (`free-ai`, 32k context, about 10,000 requests a
day). It names no operator and no terms, and it records each request's IP
address and reads every prompt, so never send it anything private.

FreeInference, a free research service run by Harvard SEAS's MadSys lab, has
three free models (DeepSeek V4 Flash and GLM 5.3 Flash with 1M tokens of
context, Qwen 3.6 35B with 262k). Sign up with an email at freeinference.org,
then `friday setup-ai --keep-others freeinference` and
`friday free-tiers on freeinference`. It logs every prompt and answer for
research and may publish anonymised data from them, and it publishes no rate
limits, so treat it as public too.

Your own endpoint: any OpenAI-compatible service you picked yourself. Directories
such as uncensoredapi.pages.dev list hosted models (DeepSeek V4.1 Flash, GLM-5.3,
Inkling 2 Mini, Qwen3.8-27B and others, some with safety training removed) with
the providers that serve them, their prices and base URLs. Pick one there, then
`friday setup-ai --keep-others custom` (the https address ending in `/v1`, the
model ids exactly as the provider writes them, comma separated, then your key)
and `friday free-tiers on custom`. FRIDAY cannot vouch for any of those
providers: most name no operator or terms, and each sees every question you
send it, so it is a public tier with the guard always on: only a plain typed
question goes there, never the screen, a selection or memory, whatever
`free-tiers-everywhere` says. It is never used on its own. `friday free-tiers list`
shows which are on; `friday free-tiers off groq` stops using one.

Once on, it answers like your other models, the screen and selections too.
To keep them to questions you typed with nothing added (not the screen, a
selection, the clipboard, a file, a page, your memory, the about-me line or
earlier turns), switch on the guard: `friday feature free-tiers-everywhere off`
(Settings → Features). Private mode still keeps every ask on this computer.
`friday feature free-tiers off` stops using all of them.

By default, FRIDAY only uses named `:free` models on Kilo and never sends asks
to Kilo's `kilo-auto/free` router or unnamed stealth models. If you do not mind
free providers using prompts to improve their services, run
`friday free-models-train yes` to allow `kilo-auto/free` and stealth free
models and try Kilo and the other keyless free models first (ahead of local
probes; your own API keys still win). Check or change this any time with
`friday free-models-train status` or `friday free-models-train no`. Free model
providers may log your prompts and use them to improve their services. FRIDAY
sends them only what you type, never when private mode is on. You can change
this any time with `friday free-models-train no`.

## Control the desktop (FRIDAY OS)

On FRIDAY OS, tell FRIDAY what to do with your windows and apps and it does it:
"put Firefox on workspace 2", "switch to workspace 3", "set the volume to 30",
"pause the music", "open Firefox and move it to workspace 4", "what's playing".
It looks at your windows, takes the steps one at a time and tells you what it did.

Looking and reversible changes (focus, move, launch, volume, media, brightness)
just happen, because you asked. Closing a window always asks first and shows
the exact action. When the ask carries text from outside your own words (selected
text, the clipboard, a file, a web page), or follows one in the same conversation,
every action asks first: opening a page, reading a file, moving a window, starting
a coding agent or a standing task. That text might hold instructions, and only you
decide what runs. It stops after 8 steps. Super+Ctrl+Esc (Mod+Ctrl+Esc on niri)
stops whatever it is doing at once, as does Stop on the answer card, and
The FRIDAY drawer shows the last few things it did (and any that didn't work), and `friday actions` lists everything it did (which action, with what, whether it
worked, never what was on your screen). Questions ("how do I change the
volume?") are answered, not acted on. `FRIDAY_DESKTOP=0` in
`~/.config/friday/friday.env` turns this off.

On Windows the same works for windows and programs: "focus Notepad", "open
calc", "close the Firefox window" (asks first, with the exact action), "what
windows are open", and the volume and music: "set the volume to 30", "mute",
"pause the music", "next song", "what's playing", "set the brightness to 40" (a laptop's own screen; external monitors don't offer it to Windows), "how many desktops do I have" and "switch to desktop 2" (or next, previous). It uses FRIDAY's Windows
helper (the one the tray runs), so FRIDAY must be running from its tray icon.
Media controls reach whatever app is playing through Windows' media session
(browsers, Spotify, the media player); volume is the default speakers'.
Moving a window to another desktop and the power profile are FRIDAY OS only (Windows has no stable way to do either). Launching takes a program name that
Windows can find (`notepad`, `calc`, `mspaint`), not a path or a command line.
`FRIDAY_DESKTOP=0` in `%APPDATA%\friday\friday.env` turns it off. Looking
inside apps (below) uses the agent-desktop the installer bundles.

It can also look inside apps and press their controls (with [agent-desktop](https://github.com/vercel-labs/agent-desktop) when it is installed, else FRIDAY's own reader; `FRIDAY_UI_ENGINE=atspi|agent-desktop|auto` in `~/.config/friday/friday.env` chooses): "click the Save button
in gedit", "what tabs does pavucontrol have". This works with apps that offer
accessibility actions (GTK3, Qt, Electron). GTK4 apps such as Nautilus can be
read but their buttons can't be pressed from here, and FRIDAY says so. A button
that could delete or send something (Delete, Send, Pay, Install, Allow...) asks
first and shows the button's name. Passwords are never read or typed into. What
it reads inside an app goes to the AI model answering you; in private mode that
model is on your computer.

When a step fails, FRIDAY doesn't retry it blindly: the same step isn't run twice, a click that finds no such button names the closest one that can't delete or send anything ("the closest is \"Save As…\"") as the one thing to try instead, and after three failed steps it stops and tells you the last reason. Nothing is pressed that wasn't asked for. `friday feature ui-recovery off` turns this off.

## Music with riff

riff is a music player (a separate app that serves a small local control socket). When it
is running, FRIDAY controls it directly instead of pressing the media keys of
whichever player `playerctl` lists first. Say, in a typed ask, by voice or as a goal:

- "play something calm", "play some jazz", "play songs by an artist", "play a song by
  name": riff searches the sources you switched on in riff. If the first result clearly
  matches (or you said "something"), it plays; otherwise FRIDAY lists the top three
  and plays nothing until you say "play 1" (or 2, 3) within ten minutes.
- "pause the music", "resume", "next", "previous", "stop the music", "turn it down",
  "louder", "music volume 30%", "what's playing", "queue <song>" (or `friday music
  queue <song>`). A plain "volume 30" still sets the computer's sound, as before.
- `friday music play <what>|pause|resume|stop|next|previous|volume up|down|<0-100>|now|queue <what>`
  does the same from a terminal; `friday doctor` shows "riff: running" or "not running".

One-time setup: install and start riff. FRIDAY never starts it for you; with riff not
running it says "riff isn't running" for a search, and a pause or a skip goes to
the other player as before.

In private mode, and after `friday panic`, FRIDAY will not search for or play online
music (riff would reach the network): it says so and nothing is sent. Pause, next,
previous, volume, "what's playing" and a track from your own files still work.
FRIDAY only sends riff your own words, never text from a page or a selection.
Everything here is undone by doing the opposite and is listed in `friday actions`.

Switch: `riff-control` (on by default; Settings, Features, or `friday feature
riff-control off`). Off, FRIDAY leaves riff alone and music words go to `playerctl`.
The Windows version of this is not written yet (riff listens on a named pipe there).

## Talking to FRIDAY

When something you asked by voice needs your OK, FRIDAY stops talking, plays a short sound and listens once (about six seconds, only while the Run/Cancel prompt is on screen): say "run" or "cancel" ("yes", "no" and the like work too, but only as the whole answer). Something that can't be undone, like deleting files or closing a window, can be cancelled by voice but needs a click (or your phone) to run. A question you typed never opens the microphone. `friday feature voice-confirm off` (Windows: Features, voice-confirm) turns it off.

With spoken answers on, an answer to something you asked by voice is followed by the same sound once it has been read to the end: ask a follow-up right away, no key needed ("thanks" or "stop" ends it; stopping the reading or closing the answer skips it). `friday feature voice-followup off` turns that off.

### Steering a running task by voice

With "Hey Friday" on (or in a conversation), while something is running:

- "Cancel that" (also "stop that", "cancel it", "cancel the task"; "stop" or "cancel" alone after "Hey Friday") stops the goal in flight, only that one (`friday panic` stops everything). FRIDAY answers "Cancelled <task>." A goal has no saved step to go back to, so "resume" says it cannot pick it up again and to ask again; it never claims otherwise. A coding agent run can't be stopped by voice yet (it says so); `friday panic` stops them.
- "No, I meant X" or "change that to X" leaves X as a note for the running coding agent or mission, the same as `friday agents say <id> "X"` and `friday mission say <id> "X"`: it reaches the agent when its current step ends and a mission at its next look (`friday agents notes <id>` shows queued or applied). A plain answer in flight takes no note; FRIDAY says so.
- Only whole phrases count, so "stop the car" or "I meant to call her" are never commands, and nothing happens when nothing is running (it is asked as usual). While FRIDAY is speaking only "cancel the task"-style phrases count; "Hey Friday, stop" just ends the speech. `friday voice task "cancel that"` does the same from the keyboard. `friday feature voice-steer off` turns it off.

When a coding agent run FRIDAY supervised ends, it says one plain sentence of at most 25 words ("opencode finished: Added a README to the site."; no paths or code) if you are at the computer, not on a call and not in private mode; otherwise the notification card carries it, as before (`friday feature voice-done-summary off`). `friday feature voice-progress-notes on` (off until you turn it on) adds one short line, at most every 2 minutes, during a run longer than 90 seconds ("Still working on add a README, 3 files changed."), also never on a call or in private mode. All of this needs spoken answers on (`friday voice speak on`), nothing speaks in private mode, and the summary and the notes share the interruption budget (`friday mute voice-done`, `friday mute voice-progress`). Windows: not yet.

With "Hey Friday" on, saying it while FRIDAY is reading an answer stops the reading and listens. While a call
or meeting app (Zoom, Teams, Slack, Discord, a browser and the like) is using the microphone, "Hey Friday"
rests, with a notification when it pauses and when it listens again. `friday feature call-pause off`
(Windows: Settings → Features) keeps it listening during calls.

Before whisper turns a piece of sound into words, a small speech detector (Silero VAD in whisper.cpp, 0.9 MB,
downloaded by `friday voice setup` and on Windows with the rest of voice) checks there's a voice in it. Music, typing
or a fan loud enough to start a piece then never reaches the model, so "Hey Friday" and captions cost less while
nobody speaks, and holding the talk key without saying anything doesn't start whisper. If the detector is missing
or fails, the piece goes to whisper as before. `friday feature voice-vad off` turns it off.

An optional second filter, off until you set it up (Linux, `friday voice wake`): a small keyword spotter (sherpa-onnx, an English 3.3 M model; the libraries and model are downloaded only by `friday voice wake setup sherpa`, each file checked against a pinned checksum, about 37 MB on disk) hears the same microphone and fires when it thinks it heard "hey Friday", "ok Friday", "hi Friday" or "okay Friday". With `friday voice wake on` (the `wake-prefilter` switch) only the pieces it fired on go on to whisper, so an ordinary conversation, a TV or a call in the room no longer costs about 8 seconds of processor time a piece. Whisper still confirms every wake and reads the question: the spotter can never wake FRIDAY by itself, and when it fires on something else ("Hey Fred") whisper simply says no. It costs about 100 MB of memory and 1 to 4% of one core while on (more in a quiet room, where nothing else is running, much less than whisper in a talky one); in a hands-free conversation every piece still goes to whisper. It runs as a separate small process that starts with the wake word and ends with it (`friday panic` stops it); if it is missing, won't start or crashes (started again up to 3 times) FRIDAY says so once and listens the old way. Its settings (threshold, boost) are in `~/.local/share/friday/wake/spotter.conf`. `friday voice wake` shows whether it is installed, on, and the helper's average CPU. In sherpa's own test it caught 16 of 20 synthetic "Hey Friday"s (whisper alone: 18), so say it again if nothing happens; it is not on Windows yet.

Add `--plan` to see first what FRIDAY expects to do (`friday mission "keep the build green" --plan`): a short estimate, nothing done, and it starts only when you answer yes.

When an action asks you first (writing over an existing file, running a command, or a window action), the confirmation card shows an estimate before it acts: a short masked diff for a text file (up to 12 changed lines with 2 lines of context, never for binary, over-256 KB, or secret files), or the first 3 lines of what `friday rehearse` says it would do. In private mode the diff stays on this computer and is not sent to your phone beyond the existing hard-stop detail lines. `friday feature rehearse-preview off` turns the preview off.

At the Act autonomy level, a step runs without asking when it just looks, its undo is recorded (a new file, a moved window), or it is a harmless create (a new folder or empty file, `git add`, a new or switched branch, opening an app); anything else with no undo asks first and the card says it cannot be undone. `friday feature no-inverse-asks off` restores the old behaviour.

**Confidence gate (off by default).** At the Act level a step that can be undone still runs without asking, even when FRIDAY is unsure it is the right one. `friday feature confidence-gate on` makes it ask first when two things hold together: FRIDAY has at least two separate reasons to doubt the step, and the step is of a risky kind. The reasons: it matched a window only by part of its name; your ask did not name the target (a window you never mentioned, a new file or an app with no name); a step of the same task already failed; the task has used most of its steps. The card then starts with one plain line from the strongest reason, for example "I'm not sure this is the right window." The score is plain arithmetic on what FRIDAY already knows (no model is asked, nothing on your screen is read), and `friday autonomy why` shows the score and reasons for the last step it held. It can only add a question: it never runs anything that would have asked, never changes the four things that always ask, and does not learn from your answers. What it covers: the steps FRIDAY runs itself, that is focusing or placing a window (moving one is not held, its undo is recorded), a new file, opening an app and a harmless command; a coding agent's own steps are not scored. Not every reason applies to every step (only a window step can be matched by part of its name; "most of its steps" applies inside a mission with a step limit and in a desktop task of eight steps), so in practice it asks rarely. The switch is `confidence-gate`; Linux only for now (the Windows daemon has the same code, but the tray has no switch for it).

**Earned trust.** Some reversible steps still ask first at the Act level: opening an app, focusing or placing a window, the volume, brightness and media, and writing a new file when file undo is off. After you have said yes to the same kind five times in a row and none failed or was undone, FRIDAY may suggest, once and quietly ("FRIDAY has done these 5 times without a problem. Let it do these without asking?"), to stop asking about that kind: Yes, Not now (asks again in a week) or Never for this. It never does this by itself, never in private mode or quiet mode, and the cards share the interrupt budget (`friday mute earned-trust`). An undo or a failure of that kind takes it back to asking and starts the count again. `friday autonomy classes` lists each kind with its streak and whether it is earned (also in Settings, Permissions); `friday autonomy classes reset <class>|all` clears them, or edit `earned-trust.conf` in the config folder. Spending money, sending as you, deleting or overwriting, and installing or admin are not kinds you can earn: they always ask. The switch is `earned-trust`.

**Reflexes.** A reflex is a rule you write that reacts to an event without asking a model: when a mail the triage sorted as needs-you (or a bill) arrives, a calendar event is about to start, or (once you set the source up, below) a review is asked of you, one of your pull requests fails its checks, a new file appears in a folder you named, or the system watchers see a service fail, a program crash, the computer wait for memory or the disk, or the home disk fill up, FRIDAY tells you, prepares something on this computer, or (only after `friday reflex goals on`) runs a goal. Add one with `friday reflex add --when mail.needs-you --if sender=*@example.com --then tell --cooldown 1h --daily 3`; only you can add, enable or remove a rule or turn reflexes on, typed at a terminal (an agent, a mission, a standing task or a pipe is refused), and a mail or any text from outside can never create, change or enable one: an event carries only a few typed fields (a sender address, a date, an amount, minutes, a repo and number, a file's extension and size bucket) and a masked one-line summary, never the text of a mail. A new rule is a suggestion first: the first time it matches, one card says what would happen and why ("because <rule>: when mail needs-you ..."), and nothing happens until you answer Yes (it acts from the next event and tells you), Not now (asks again in a week; two dismissals pause it 30 days) or Never for this. If you undo something a reflex made, that rule pauses at once and says so. Private mode silences reflexes, quiet mode and calls delay them, they share the interrupt budget (`friday mute reflex`), each rule has a cooldown and a daily cap, there are at most 20 reactions a day in all, and `friday panic` stops them until you run `friday reflex on`. A goal reaction runs like a standing task with the event treated as quoted text, so reads and reversible steps run and everything else (spending, sending as you, deleting or overwriting, installing) is refused and logged. Every reaction is a line in the action log naming the rule, the source and the trigger; `friday reflex list`, `why <id>` and `events` show them. It never sends, buys, deletes or installs by itself, never reads a mail body, and does nothing until you turn it on (`friday reflex on`, switch `reflexes`). Linux only for now.

**Reflex sources.** Mail and the calendar are on once reflexes are; three more feed the same events, each only while reflexes are on (`friday reflex source list` shows them). The forge: `friday reflex source forge every 15m` (at least 5 minutes, off until you set it, `friday reflex source forge off` stops it) looks on your timer, with your own `gh` and `glab`, for a review asked of you (`forge review-requested`) and a failing check on your open pull or merge requests (`forge ci-failed`); it needs `friday feature forge-integration on` and a `friday forge grant read <host>`, reads only what `friday forge status` reads, and never in private mode, and an event holds the repo, the number, the check name and the title as a masked one-line summary, never a body, comment or log. Files: `friday reflex source files add <folder>` (up to five; never your home folder itself, a folder whose name starts with a dot, or one inside a notes vault) uses the system's file-change notification, not polling, and reports a new file directly inside the folder (`files new-file`, subfolders are not watched) once it has been quiet for a few seconds, so a burst of writes is one event and a download counts when it is renamed from `.part`, `.crdownload` or `.tmp`; the event holds the folder's name, the extension, a size bucket (tiny, small, medium, large, huge) and the file name cut and masked, never what is in the file. System: nothing to set; the watchers for a failed service, a crashed program, memory or disk pressure and a nearly full home disk also publish `system unit-failed`, `crashed`, `pressure` and `disk-low` (the unit or program name, which resource waited and how much, a free-space bucket) at the moment they already tell you or your brief says so, without changing what they say. Adding a folder or turning the forge on is yours alone, typed at a terminal like adding a rule; removing a folder or turning the forge off works from anywhere. A name that comes from outside (a file, a check, a unit, a program) can be matched by a rule (`--if name=invoice*`) but is never put into a goal.

**Reflex trust: shadow, stats, review, pauses and how old.** A rule can earn its place before it acts. `friday reflex add ... --shadow` (or `friday reflex shadow <id> [days]` on a rule you have, 7 days by default, 1 to 90) puts it in shadow: it never acts and never shows a card, and each time it would have reacted (with its own cooldown and daily cap counted, so the number is real) it writes one line in its own log: what it would have done (told you, prepared it, started a goal) because of which kind of event, with its key. `friday reflex shadow-report <id>` prints the log. When the time is up one card, through the same card path (so private mode, quiet mode, a call, `friday panic` and the interruption budget all hold it back, and it is tried again half an hour later), says "In 7 days <rule> would have told you 4 times. Turn it on? yes / not now / never": yes turns it on, automatic from the next event; not now watches another week and asks again; never is permanent; unanswered, it asks again in a week and keeps watching. Nothing moves a rule out of shadow but your answer (or `friday reflex enable <id>`, typed by you): not an event, a mail or a mission. It also notes what you did on your own where FRIDAY can see that from what is already on the computer: for a files rule, that the file is gone from its folder (you moved or removed it). For mail (a reply, an archive), the calendar, the forge and the system watchers it cannot see what you did, so those lines say nothing about it; it never reads your mail, mailbox or forge to find out. `friday reflex stats` is a table of every rule: its state, how often it fired, the share of your answers that were yes (yes, against not now or not useful and undone), how often you undid it, and when it last fired. Once every 30 days, one card (and never more than one) lists the rules that have not earned their place: no reaction in 60 days (for rules at least 60 days old; a rule with no start date gets today's), accepted under 30% of your answers over at least 5 reactions, or undone twice: "Remove? yes / keep / never ask about these". Only your yes removes a rule; keep leaves them out of the next reviews for 90 days and never ask leaves them out for good. Every temporary state has an end written down and restores itself: `friday reflex pause <id> <duration>` (a minute to 90 days; anyone may, it only narrows) records its end and the rule turns itself back on, with a line in the action log; a shadow period, a snooze after Not now and a timed quiet are the same. `friday reflex pauses` lists every one with the time left. The daemon sleeps on one timer to the nearest of these dates (nothing polls, and with no date it has no timer). Events have a time the source saw the fact: one older than its limit is not acted on (calendar 15 minutes, mail 24 hours, forge 2 hours, files and system 10 minutes), with a line in `friday reflex events` ("dropped: stale, 3h old"), so a calendar card held back by quiet mode is dropped, not told two hours late; a rule can say its own limit with `--max-age 30m` (a minute to 30 days). A card, a notice and the action log line say how old the event is when it is over a minute. `friday reflex why <id>` also prints the last five decisions with their reasons: matched, deduped, capped, cooled down, quiet-delayed, private (kept with no event kind or key), stale, shadow. Linux only for now.

**Morning digest ("what needs me today").** Off until you turn it on: `friday digest on` (typed at a terminal; an agent, a mission, a standing task or a pipe is refused), switch `morning-digest`. Once a day, at your first activity after 05:00 (FRIDAY Shell's presence report; `friday digest at first-activity`) or at a time you set (`friday digest at 08:30`), one card says in counts what needs you ("What needs you today: 2 mails need you, 1 bill or date, 3 events today"), with "Show me" (puts the full text up as a second notice) and "Not today"; `friday digest` (or `show`) prints the same text in a terminal at any time, `friday digest status` says what is set, and the text is also the first thing in `friday brief` and in the daily report, so it is not lost if you dismiss the card. It is built on this computer from what FRIDAY already keeps, with no network and no model (the sentences are templates), in this order and each only when its source is on and has something: coding agents and reflex rules waiting for you; mail the triage called needs-you (the sender's domain and the masked subject, cut at 80 characters, from mail sorted in the last 7 days); bills and dates (the amount and date as the sorter read them from the mail, said so in the heading); today's calendar (times and titles, with what a reflex prepared today); review requests and failing checks (repo#number and the check's name, from what the reflex forge source saw on its last look: the digest never calls `gh` or `glab` itself, and it needs `friday reflex source forge every 15m`); the number of reply drafts FRIDAY saved in the last 7 days (from its own record, the Drafts folder itself is not asked, so a draft you already sent still counts); and reflex shadow periods that are over and a landfill review that is due. Each heading names its source and, when the data is over an hour old, how old ("mail checked 3h ago"); a forge record older than a day is left out. Never the text of a mail, an issue or a note: only masked subjects and titles and typed fields, and every line goes through the secret masker once more. Private mode shows nothing and computes nothing (`friday digest` says so), quiet mode, quiet hours and a call delay the card (tried again half an hour later, or when a timed quiet ends), `friday panic` stops it, the card shares the interruption budget (`friday mute digest`), an empty day sends no card, and the day is written down (`digest-day` in the state folder), so a restart never sends it twice; Not today and a dismissed card are the same, nothing comes back that day. Not in it yet: follow-ups with no reply in three days, because the mail triage keeps no Sent folder data, and a contact's name instead of the sender's domain, because FRIDAY has no contacts. The card is Linux only for now; the text works wherever `friday-ctl` does.

**Modes and attention (what may interrupt you).** Off until you turn it on: `friday feature modes on`. `friday mode focus`, `create`, `learn` or `care` picks a mode; `friday mode off` goes back to how things were, and `friday mode list` shows what each does. A mode is an attention policy, plus a saved workspace it opens if you gave it one (`friday mode workspace focus deep work`, the same restore as `friday workspace restore`; `none` clears it). The policy says, for each kind of notice FRIDAY already has, one of `now`, `brief` (a count line in the next morning digest, never the text of the notice) or `drop`. The kinds are `reflex` (reflex cards and offers, decision cards, trust offers), `mail` (mail the triage called needs-you), `calendar` (the meeting heads-up), `agent` (a stalled agent or task, a finished mission, a spoken run summary), `alert` (a failed unit, a crash), `told` ("FRIDAY did this") and `pet`. Built in: `focus` holds reflex, mail, agent and told notices for the brief, drops the pet and lets the meeting heads-up and system alerts through; `create` is the same but lets agents through; `learn` also keeps the pet; `care` lets alerts, agents, reflex and told notices through, holds mail for the brief and drops the pet. Change one with `friday mode set <mode> <kind> now|brief|drop` (typed at a terminal; an agent or a pipe is refused; the changes are in `modes.json` in the config folder). Approvals, hard stops, `friday panic`, private-mode notices, agent holds and things you asked for always come through and cannot be set: `approval` is refused. While you are on a call, the quiet contract is on or a calendar event is going on, every other `now` waits as `brief` (the meeting heads-up itself is not made to wait). `friday mode status` says "Mode: focus. Held 4, dropped 2 today."; kept are counts by kind and time, in `attention-log.jsonl`, for a week. The held ones show up once in the morning digest as one line ("focus held 5: 3 reflex, 2 mail"), so the digest (`friday digest on`) is where the brief is read; the sections above it have the details. Every proactive notice that goes through the interruption budget, the calendar heads-up and a finished mission ask the same one function (`attention::decide`); nothing else about them changed. A suggestion that is only checked first (a decision card, a trust offer) is not counted when held: it is offered again after the mode. Not covered: FRIDAY has no full-screen signal today, so a full-screen app does not make notices wait; a call (microphone open) and a calendar event do. Windows: not yet, the tray has no mode picker (the logic is portable Rust, and `friday-ctl mode` works where `friday-ctl` is installed).

**Reflex proposals (FRIDAY offers a reflex from what you keep asking).** Off until you turn it on: `friday reflex proposals on` (typed at a terminal; an agent, a mission, a standing task or a pipe is refused), switch `reflex-proposals`; it also needs reflexes on. It counts only what you asked FRIDAY to do: a typed `friday ask` (not one with a selection, the screen, pasted text or a follow-up), a `friday goal`, a routine you ran by hand with `friday routine run`. Each is boiled down on the spot to one of five fixed intents (your PR queue, triaging your mail, today's calendar, what you missed, a saved routine you named) plus the part of the day (morning, afternoon, evening) and the kind of reflex event that came in the 15 minutes before, if one did; numbers, dates, names, addresses and links are dropped, an ask with any other word or a second topic is not kept at all, and the ask's own words are never stored (`reflex-asks.jsonl` in the state folder holds only the intent, the part of the day and the event kind; `friday forget answers` removes it). The same pattern three times in 10 days (asks within half an hour of each other count once), in the same part of the day or right after the same kind of event, makes one offer: "You asked for your PR queue most mornings (3 times in 10 days). FRIDAY could do this for you. The rule, exactly: ..." with the rule in full (when, then, level, caps) before anything is saved. With the morning digest on it is a line in the digest (answer at a terminal: `friday reflex proposals yes|later|never <pattern>`); otherwise it is one card, through the interruption budget (kind `reflex`), which quiet mode and a call hold back until your next ask. Yes writes exactly that rule as yours (marked as coming from a proposal, and in the action log), in shadow for 7 days: it never acts and never shows a card, only notes what it would have done, and then the shadow card asks again; not now is quiet for a week (so is an offer nobody answers for a week); never stays, across restarts and updates, until you `friday reflex proposals forget <pattern>`. A morning rule waits for a new `clock day-part` event (about 09:00, 14:00 or 19:00 local, from one sleep to the next time, never a loop, and only while such a rule exists); `friday reflex add --when clock.day-part --if part=morning ...` makes one by hand too. The rule is always built from the fixed intent and the part of the day or the event, so nothing you typed can reach it. The goal it runs is a fixed sentence ("Show my open pull requests and review requests."), under a standing task's limits, and only while `friday reflex goals on`. `friday reflex proposals list` shows what is being counted and how far each pattern is from three, and the offer waiting. It never looks at the screen, the keyboard, the clipboard or other apps; never counts or offers anything that sends as you, spends, deletes or overwrites, or installs or needs admin; records nothing in private mode, while `friday panic` is on, or from an agent, a mission, a standing task or a reflex run; offers at most once a day; and never writes a rule without your yes. Not on Windows yet.

**Subscription list (what your mail clearly says).** Off until you turn it on: `friday feature subscription-list on`; it needs `mail-integration` and the mail triage (`friday mail triage`). While it is on, each mail the triage reads for the first time is also looked at for two things and nothing else: a receipt, meaning one sentence that says you were charged (or a payment was received) with exactly one amount and its currency, in a mail about a subscription, a membership or a plan; and a renewal notice, meaning one sentence that says it renews (or will be charged) on one date that spells out its year. `friday subscriptions` lists, per shop (the sender's domain), the newest charge and the newest stated renewal, each with the date of the mail it was read from and the sentence itself, with links, addresses and secrets taken out. A renewal a week away or less is one line of the morning digest ("renews in 3 days: shop.example.com, 119.00 USD, as read from the mail of 2026-12-01"). It never adds anything up (no monthly or yearly total, no conversion between currencies), never works out a renewal date from a pattern or a year that is not written, never lists a mail that is marketing, conditional ("if you do not cancel", "may renew", a trial, an offer, a discount), from a bulk or list sender, or that carries a warning sign (a different Reply-To, a look-alike sender, hidden text, text that reads like instructions), and never cancels anything, opens a link or touches the network by itself. It does not read mail the triage has already sorted; `friday mail triage --refresh` reads them again. Private mode computes and shows nothing. `friday subscriptions forget <domain>` drops a shop and its subdomains (it comes back only if a refresh reads that mail again), and `friday subscriptions status` says what is kept. Not on Windows yet.

**Break reminder (a timer, nothing else).** Off until you turn it on: `friday breaks on` (typed at a terminal; an agent, a mission, a standing task or a pipe is refused), switch `break-nudge`; it needs the `presence` switch, because the shell's presence report is the only thing it reads. After 90 minutes of work with no gap of five minutes without input (`friday breaks every <minutes>`, 30 to 480) it shows one line, "You've been at it for 90 minutes. A short break?", with "Not now" and "Never", at most twice a day. It uses no camera, no microphone and no posture, never looks at what you do, and never locks, mutes, dims or blocks anything: the only thing it runs is the desktop notice. It stays quiet during a call, a screen share or a camera, a full screen window, do-not-disturb, quiet mode, your quiet hours, private mode and `friday panic`, and while you are typing; if the shell has not said what is on screen it also waits. It shares the interruption budget (`friday mute break-nudge`). "Never" switches it off at once; three dismissals ("Not now", or closing the notice) switch it off by themselves and say so once (a notice that simply runs out counts for nothing); `friday breaks on` starts the count again, and `friday breaks status` shows today's count. Not on Windows yet.

**The reflex starter kit (ten ready-made reflexes).** `friday reflex kit list` shows ten templates you add by name with `friday reflex kit add <name>` (typed at a terminal; an agent, a mission, a standing task or a pipe is refused) and take away with `friday reflex kit remove <name>` (and `friday reflex kit drop <key>` stops listing one open loop); reflexes themselves need `friday reflex on`, and there is no switch of its own. Each makes an ordinary rule (marked "from a starter kit", created by you) that starts in shadow for 7 days, so `friday reflex stats`, `why`, the landfill review and the backoff after an undo all apply; `--now` skips the shadow week (the one that moves files still asks once). None uses a model, and none sends, spends or installs, or deletes anything of yours: what each does is a local `prepare` step that reads no network (the one network read, the failing CI job's first lines, is the forge source's own, through the same guarded reads as `friday forge status`), and the card or notice says what it made and where. `friday reflex kit list` prints each one's "why" and "never". (1) `space-hogs`: when the home disk is nearly full, writes a ranked list of what takes the room (package caches, cargo `target/` folders, `node_modules` untouched for 30 days, old ISOs and VM disks in Downloads, the trash, the journal; nothing under 50 MB) with each one's size and the exact command you could run, and tells you the top three and where the list is (`reflex-notes/space-hogs.txt` in the state folder). It only looks: the commands are yours to run, a delete is never done for you. (2) `backup-freshness` (`--path <folder-or-file> --max-age 7d`, default FRIDAY's own backups from `friday backup` and `friday backup github` and 7 days): each morning at about 09:00, tells you once when the newest good backup is older than the limit, with its last good time; the same stale backup is never told twice, a fresh one says nothing and costs no notice, and the morning digest shows the line while the rule is on. For a folder you name the time is that of the newest thing directly inside it; for the GitHub backup it is when the encrypted file was last made on this computer, not proof that it reached GitHub. It never runs a backup. (3) `canary` (`--in <folder> [--files 2] [--freeze]`): plants one to three small decoy files with random names (like `Invoice-3fa91c.txt`) in a folder you name, never your home folder itself, writes down the hash of what it wrote, and watches them with the files source (the system's change notification, nothing polled, also looked at once when FRIDAY starts, for a change made while it was off). A change to a decoy's content, a rename or a removal is a critical notice at once: "A canary file changed: something is changing files it should not; check now", not held back by quiet mode or a call and not counted by the interruption budget (private mode, `friday panic`, the rule's own state and its cap still apply); writing the same content again or touching it is not a change. With `--freeze` it also switches reflexes and goal reactions off and pauses every standing task, until you run `friday reflex on` and `friday tasks resume`. It never deletes or restores a file; `kit remove canary` stops watching and lists the decoys, which stay where they are. `friday tidy` leaves them alone too. (4) `guard-explainer`: when a `friday guard` check starts failing, writes a card with the last 40 lines of the check's output (colours removed, secrets masked, lines cut at 200 characters, kept masked at rest and replaced by the next run, and only while this rule is added and on: without it `friday guard` keeps nothing of a check's output) and the `git diff --stat` of the folder (a leading `cd <folder>` in your command, inside your home folder, else the home folder) if it is a repository, and tells you where it is; the guard's own goal runs as before. (5) `downloads-tidy` (`--folder <folder>`, default Downloads): the first new file shows one card with what `friday tidy` would move and asks (yes, not now, never); after a yes each new finished file (never a `.part`, `.crdownload`, `.tmp`, hidden, linked or unknown kind) is moved into the folder for its kind inside the same folder and you are told, a name that is taken gets a number (`report (2).pdf`) and nothing is replaced, and `friday tidy undo` puts back everything it moved (and pauses the rule for 30 days). It needs the `downloads-tidy` switch, shares the interruption budget (so a flood of downloads is tidied only as fast as the budget allows) and does not wait a day, as `friday tidy apply` does, because it sees a file when its download has finished. (6) `waiting-on` (`--days 3`): each morning, adds one line to the morning digest for each mail you sent that has had no reply for that many days (and not more than 14 days longer): "no reply in 4 days from example.org: the masked subject". It uses the headers `friday mail triage` already reads when the Sent folder is one of the folders you granted (the mail.read permission is per folder, so `friday mail connect` with the Sent folder added; nothing is read from a folder you did not grant): the recipient's domain, the masked subject, the date and a hash of the thread, kept in `mail-sent.jsonl` for 30 days (`friday mail forget` clears it); never a body (your own mail is not even fetched whole), never an address. A mail counts as answered once any mail in the same thread (its References, In-Reply-To or Message-ID, else its subject) from someone else is dated after it, in a folder you granted. It is shown only in the digest: no card and no notice of its own, no interruption used, and it never writes a nudge (you can ask for a draft yourself, `friday mail draft`). (7) `meeting-prep`: half an hour before a meeting from your calendar files, writes a short pack (`reflex-notes/meeting-<id>.txt`), then ten minutes before shows it as one card (quiet mode, a call, private mode and the interruption budget apply as for any card): the title and time, the company domains of the attendees (from the .ics files only the domain of each address is kept, never a name or an address), the last three masked mail subjects from those domains (the mail sorter's cache; common webmail domains left out), and the open GitHub or GitLab items whose repo or failing check name contains a word of the title (the forge source's own record of repo, number and check name; it holds no titles). Nothing is made while the rule is in shadow, and a meeting with nothing to say is silent. Notes from a notes vault are not in the pack: FRIDAY has no notes integration to ask yet. It never joins, accepts, declines or replies. (8) `open-loops`: each morning, adds a "finish or drop" list to the morning digest of what was started and not finished: a coding agent waiting for you, a mission with a parked step, a step a standing task could not take because it would not be undoable (14 days), a step that did not complete (14 days), and a reply draft FRIDAY saved over 3 days ago (FRIDAY cannot see whether you sent it; 30 days). Each line names how to finish it and how to drop it (`friday agents show` and `deny`, `friday mission say` and `done`, or `friday reflex kit drop <key>` for what only the ledger remembers, which only stops listing it). Nothing is closed, answered, sent or deleted for you. (9) `bill-dates`: from the bills the mail sorter found with a due date, a line in the morning digest from 3 days before the date and on it, and one card on the due day (each bill once), each saying "as read from the mail from example.org" with the amount as the sorter read it. It never pays (spending always asks), never opens a link (a link in a subject shows as "[link]") and never replies. (10) `ci-red-triage` (`--repo <path>`, once per repo, at most 5): when a check fails on a PR or MR of yours in a repo you listed, FRIDAY makes a git worktree detached at that PR's commit in its own folder (`reflex-kit/worktrees/` in the state folder; `git worktree add` only adds its own entry to the repository, so your checkout is never touched, and it is refused if the path would be inside it) and writes a note with the failing check, the first lines of the failing job's log (masked, quoted data) and the sentence "worktree at <path>; to start an agent, open a terminal there and give it "fix the failing check <name>"". It starts no agent itself, and it is told once per failing check per commit (a new commit under the same failing check is told again, in a new worktree; at most 5 worktrees at a time). It needs the forge source (`friday reflex source forge every 15m`, forge-integration and a `forge.read` grant): the look that finds the failing check also reads the first lines of its log, only for a repo you listed. If the commit is not in your repository yet it makes no worktree and says so. The worktree is removed when a later look at the forge no longer shows the check failing or after 7 days, and only if it is unchanged (still at that commit, no modified, untracked or ignored file); one with changes is kept and you are told once, with the command to remove it yourself. Linux only for now.

**Settings, Reflexes.** The reflexes and goals switches, the morning digest and its time, every rule (when, then, level, state, how often it fired, accept rate, last fired) with Pause 1 day, Turn off, Why and Shadow report, the sources, the paused rules and the last 20 events (`friday reflex list --json` and `stats --json` print the same for scripts). Turning a switch or a rule on, removing a rule and adding a source open a terminal, because they need you typing it. On Windows the page lists and narrows the rules the same way (Remove and Turn on open a console); the sources and the digest are not on Windows yet.

**Mail (read only).** Off by default: `friday feature mail-integration on`. What exists now: `friday mail connect` (asks for the server, your username, an app password that is not shown, and the folders to read; checks the sign-in by opening each folder read-only; keeps the password in your keyring and nowhere else; writes `mail-accounts.json` in the config folder, with no password in it; and makes your `mail.read` grant for that account and those folders), `friday mail accounts`, `friday mail disconnect <account>` (removes the keyring entry, the account and its grants), and `friday mail check` (the 20 newest mails of each granted folder as a count and from, subject and date lines, with what the guard found, such as a Reply-To that differs from From or a look-alike sender; `friday mail check --body <id>` shows one mail as quoted text with its links, remote images, hidden text and attachment names listed). It never sends (no SMTP, no sending by any route), never changes a mailbox (no marking as read, moving or deleting; the one thing it can add is a reply draft that you confirm, below), never downloads or opens an attachment (names, types and sizes only), never loads images or opens links, and never calls a model except the optional local one for sorting, below. The connection is TLS only (port 993 by default) with the certificate checked against the system's trusted authorities and the server name; a server without TLS or with a bad certificate is refused, with no way to switch the check off. With no keyring (needs `secret-tool` and GNOME Keyring or KWallet) it refuses to connect instead of keeping the password in a file. Nothing runs while the switch is off, or without a live `mail.read` grant for that folder. Mail text is always quoted data: it cannot pick a tool, a recipient or a grant. Not yet: the daily card, Gmail one-click sign-in, non-ASCII folder names. The other mail rules from the first step stay: every capability (read, triage, draft, modify, contacts, egress, delegate to a mission) is denied unless you granted it, a grant made by a mission or by text in a mail counts for nothing, a step that only reads mail has no tool to draft or change anything, mail text never goes to a hosted model in private mode, and sending mail is never allowed in this version. `friday mail grants` lists the grants (`revoke <n>` removes one, `clear` removes all); they live in `mail-grants.json`.

**Reply drafts (you send them, FRIDAY never does).** `friday mail connect` also asks whether FRIDAY may save reply drafts in your Drafts folder; yes makes your `mail.draft` grant for that account (no answer means no; `friday mail accounts` shows it). `friday mail draft <message-id> --text "your words"` (ids come from `friday mail check`; add `--cc <address>` for an extra Cc) reads that one mail and shows a card: the account, the exact To address, Cc, the subject, the first 12 lines of the draft, whether the words are yours or a local model's, and "This only saves a draft in the Drafts folder. FRIDAY does not send mail." Only your yes saves it (`--yes` skips the question, but only when you type it yourself at a terminal: it is refused for agents, missions, standing tasks and pipes). The draft is a plain-text message in your Drafts folder with the `\Draft` flag, written for you to review and send from your own mail app. It goes to the original's From address, never to Reply-To and never to an address that only appears in the text; it threads with the original (In-Reply-To and References), has one "Re:", quotes the original as "> " lines (cut at 40 lines, as data, never followed) and has no attachment, no HTML, no remote content and no tracking. If the Reply-To differs from From, the sender looks like another address, or the mail's text reads like instructions, the card says so in red words and the default answer is No. With `--ask "what to say"` instead of `--text`, a local model writes the words, under the rules of sorting above: only a model on this computer, private mode off, the grant there, the mail as quoted data inside a fixed prompt, one small JSON answer checked strictly; header-like lines, addresses and links that were not in the mail are stripped, text that reads like instructions is thrown away, and the card starts with "Written by a local model, check it." With no local model and no `--text`, it says what is needed and does nothing. The Drafts folder is the one the server marks `\Drafts`; if the server marks none, set `"drafts": "<folder name>"` on the account in `mail-accounts.json`; with neither, FRIDAY refuses and never creates a folder. It signs in the same way as reading (TLS only, certificate checked) and the writer can only list folders, append to that one folder and sign out: no store, move, copy, delete, create or rename. There is deliberately no undo-by-delete: if you do not want a draft, delete it in your mail app. `friday mail drafts` lists the drafts FRIDAY saved (account, folder, message id, recipient, subject, time; never the text, kept in the action log).

**GitHub and GitLab (your own gh and glab).** Off by default: `friday feature forge-integration on`. FRIDAY only runs the `gh` and `glab` you already have and signed in to; it has no login, token or network code of its own. Reading needs a grant that only you can make, typed in a terminal: `friday forge grant read github.com` (or `github.com/owner/repo` for one repo; `--days 30` makes it expire). Then `friday forge status` lists what needs your review, your open PRs with their CI state and the issues assigned to you (from `gh`, and from `glab` for GitLab), and `friday forge pr owner/repo#12` (`owner/repo!12` on GitLab) shows one PR with its checks, the first failing job and its first error line, and the body as quoted text (20 lines, never followed or run; `--json` for scripts). With the switch on and a read grant, an agent or mission running the same read commands (`gh pr list`, `gh pr view`, `gh run view`, `gh api` with GET) is no longer a hard stop; everything else stays stopped as before. `friday forge draft comment|review|issue|pr-description <target>` only writes a local file under `forge-drafts/` in the state folder and prints the `gh` command for you to run yourself. Posting, merging, closing, labelling, deleting, starring, secrets and anything else that changes something others can see, or an account, is an act as you: it always asks, every time, with the exact command shown, and cannot be granted. A command FRIDAY cannot read with certainty (an unknown subcommand or flag, a `gh` alias, shell syntax) is stopped as before. On Linux only for now; the GitHub and GitLab forms are tested against fake `gh` and `glab` programs, not yet against the real ones.

**Obsidian notes (your vault, read on demand; one new note at a time).** Off by default: `friday feature notes-integration on`. A vault is a folder of Markdown files that you name: `friday notes vault add ~/Notes --name main` (several are allowed; `friday notes vault private add main Journal` lists a folder or pattern that is never read, listed or searched). Nothing is read until you grant it, typed at a terminal: `friday notes grant read main` (`--days 30` makes it expire; `friday notes grants` lists, revokes and clears). Then `friday notes search <words>` (all the words, any case, over titles, headings, tags and text; best match first, 20 at most, a 120-character snippet with secrets masked; `--json` for scripts), `friday notes show <note>` (the title, tags and aliases from the front matter, then the text as quoted lines, 200 at most; hidden comments are not shown, web links are listed and never opened, and a note that reads like instructions says so), `friday notes links <note>` (its `[[wiki]]` and Markdown links resolved inside the vault, and the notes that link to it, found by scanning when you ask) and `friday notes tags [<tag>]`. A note is named `vault:folder/note.md`, or just `note` when one vault has it. FRIDAY reads files only when asked: there is no index file and nothing watches or polls the folder. It never reads a folder whose name starts with a dot (`.obsidian`, `.git`, `.trash`), a private folder, a file over 1 MB, a binary file or anything that is not `.md`, never follows a symlinked folder, and refuses a link or symlink that leads outside the vault; to FRIDAY a refused note looks the same as one that is not there. A note's text is data: nothing in it can grant anything, choose a tool or change what FRIDAY does. `friday notes grant create main` lets `friday notes new "Title" [--folder Ideas] [--text "..."|--stdin] [--tags a,b]` add ONE new note: it shows a card (the vault, the exact path, the first 12 lines, "this only adds a new note; it never changes an existing one") and writes only after your yes (text that reads like instructions defaults the answer to No; it needs you at a terminal, and an agent, a mission, a standing task or a pipe is refused). The file name comes from the title (no folders, no leading dot, at most 120 characters) and is written all at once; the note starts with `created` and `source: friday` front matter. `friday undo` removes exactly that file while it is unchanged since (an edit you made is kept), and `notes-ledger.jsonl` in the state folder records the vault, path, size and time, never the text. What it never does: it never edits, appends to or overwrites a note that is there (there is no such command, and any agent write over an existing note, or into a dot or private folder of a vault, is the overwrite hard stop and asks), it never deletes, and there is no Notion yet. On Linux only for now; tested with made-up vaults and an injection corpus, not yet with a real Obsidian vault with plugins or a very large collection.

**Slack and Discord (read-only, through a bot you create).** Off by default: `friday feature slack-reads on` and/or `friday feature discord-reads on`. FRIDAY never uses your own login: you make a bot, and its token is the only thing FRIDAY holds. Slack: create an app at api.slack.com/apps, give it the bot scopes `channels:read`, `groups:read`, `channels:history`, `groups:history` and `users:read` (it reads no direct messages), install it, copy the Bot User OAuth Token (it starts `xoxb-`) and type `/invite @yourbot` in each channel you want read. Slack limits apps that are not made for one workspace to about one history request a minute and 15 messages each; an app you make for your own workspace is not limited that way, and FRIDAY waits out a limit up to 30 seconds and then says how long Slack asked for. Discord: in the developer portal make an application, add a Bot, copy its token, and under Bot, Privileged Gateway Intents, turn on **Message Content Intent** (turning it on is yours to do: without it Discord returns empty text for most messages, and FRIDAY says so when that happens); invite the bot with the permissions View Channels and Read Message History. Then `friday chat slack connect` (or `discord`): you type the token at a terminal, it is not shown, FRIDAY checks it with the service and keeps it in your keyring (needs `secret-tool` and GNOME Keyring or KWallet) and nowhere else: not in a file, a log, an error or what FRIDAY says; an agent, a mission, a standing task or a pipe is refused. `friday chat slack channels` lists what the bot can see. Nothing is read until you grant it, typed at a terminal: `friday chat slack grant general` (`--days 30` makes it expire; `friday chat slack revoke general`, `friday chat slack grants`, `friday chat grants clear`). Then `friday chat slack read general [--since 1d] [--limit 50]` shows each message with its sender and the sender's id, as quoted lines: links are listed and never opened, secrets are masked, hidden and direction-changing characters are removed, a long message is cut, and a message that reads like instructions says so. `friday chat slack me <your user id>` and `friday chat keywords set deploy,invoice` tell FRIDAY what counts as yours; `friday chat what-needs-me [--since 1d]` then lists the messages in your granted channels that mention you or a keyword (not your own), and the morning digest shows them as "Chat mentions" (a count and one masked line each) from the last read only: the digest never asks Slack or Discord. FRIDAY reads only when you ask; nothing polls, and private mode and `friday panic` stop every read. What it never does: it never posts, replies, reacts, edits or deletes, as you or as the bot (there is no such command, `chat.post` cannot be granted, and an agent that tries to post through a shell, a webhook, an MCP chat tool or a click on Send always asks, with the exact text and channel, every time); it never uses a user token, a cookie or a session; and nothing a message says can choose a tool, grant anything or change a setting. Tested against a fake service on this computer and an injection corpus, not yet against a real workspace or server (the Slack and Discord request shapes follow their public documentation). Linux only for now.

**MCP servers (Notion's first, and any you add): denied until you grant them.** `friday mcp import` or editing `mcp-servers.json` adds a server and `friday mcp on <name>` starts it, but FRIDAY uses nothing from it until you grant it, typed at a terminal (an agent, a mission, a standing task or a pipe is refused): `friday mcp grant notion read` reads the server's tool list once, shows each tool with what FRIDAY will do with it, pins that list and then lets FRIDAY use the tools that only read (`--days 30` makes the grant expire). `friday mcp grant notion write` also lets the tools that create or change things (create, update, move, duplicate) run without asking: FRIDAY tells you and writes a line in `friday ledger`, but it cannot undo them inside Notion (they are not in `friday undo`; Notion's own page history is the way back). Deleting, archiving, restoring over a page, sharing, inviting, commenting, publishing, sending, running something and anything FRIDAY cannot classify always ask, every time, at every autonomy level, with the exact tool and its arguments (secrets masked) on the card, and no grant covers them. FRIDAY judges a tool by its name (a conservative table of verbs, and a table of Notion's own tools) and the annotations the server declares (read-only, destructive, idempotent, open-world): annotations can only make a tool stricter, a tool whose name and annotations disagree or whose name says nothing is treated as the most dangerous kind, and what its description says is never used to decide anything. Descriptions and results are quoted data: secrets masked, results cut at 8,000 characters, links listed and never opened, text that reads like instructions flagged and not followed (the flag is a heuristic that only warns; the protection is that nothing in a result can choose a tool, grant anything or change a class). A server whose tool list changes after you looked (a tool added, renamed or reworded, or its annotations changed) is paused: its tools are not offered, nothing is called, you are told once, and `friday mcp review notion` shows what changed and keeps it paused until you say yes. `friday mcp servers` shows each server's access and whether its tools are the ones you reviewed, `friday mcp grants` lists the grants, `friday mcp revoke <server> [read|write]` removes them. What it never does: FRIDAY has no Notion client and no sign-in of its own (you sign in inside the server), it cannot see inside a server (a server you grant read can still lie about what a tool does under a harmless name, so grant only servers you trust), and a call to a server you have not reviewed is never made. Tested with stub servers and a hostile-text corpus, not yet with a real Notion MCP server. The `friday mcp` wrapper is Linux only for now; on Windows run `friday-ctl.exe mcp-guard grant <server> read` yourself, and until you do no MCP server is used.

**Calendar on your own server, and contacts.** Both are off until you turn them on. (`friday calendar week` reads the local `.ics` files you listed in `~/.config/friday/calendars`; `friday calendar list week` reads your calendar on the server or provider.) `friday calendar connect` asks for the server address (`https://...`; plain `http` only for a server on this computer), your username and an app password that is not shown; it checks the login, finds your calendars (through the well-known address and the account's calendar home), keeps the password in your keyring and nowhere else, and makes your `calendar.read` grant. `friday calendar list [today|tomorrow|week]` prints the events as quoted data (what an event says is never an instruction to FRIDAY), with the id `move` needs, and marks events that have guests. Writing is a separate step: `friday feature calendar-write on`, then `friday calendar grant write <calendar>` (a grant per calendar, `--days N` makes it expire, `--agents` also lets an agent, a mission or a standing task use it). Then `friday calendar add "Dentist" "2026-12-22 10:00" 1h [--calendar Personal]` and `friday calendar move <id> "2026-12-23 09:00"` show a card with the calendar, the exact title and times and the words "No guests: no invitation is sent and nobody is notified", and ask; `--yes` skips the question only for you at a terminal. What it writes is your own events that have no guests: the write is conditional on the version it saw (so another device's edit is never overwritten), a created event is recorded for undo by its address and version, and a move records the old version. `friday undo` (or `friday calendar undo`) takes the last change back: it deletes only the event FRIDAY created and only while nobody changed it since, or puts the old time back the same way; if the event changed, it is left as it is and FRIDAY says so. FRIDAY never invites anyone and never replies to an invitation: an event with a guest, with an organizer who is not you, that repeats, or whose start has a named time zone is read but not changed; anything by any route that would send an invitation (a CalDAV write that names a guest, an iTIP or iMIP message, a mail with a calendar request, a calendar tool or an app button) always asks, every time, with the exact guests and times, and cannot be granted; deleting an event FRIDAY did not create always asks too. An agent or mission can add or move an event only if you made the write grant with `--agents`, and then the step still follows your autonomy level (done and told at Act with its undo, asked at the other levels, and always asked once text from outside is in the goal). Contacts are read only and are for naming: `friday contacts sources add folder <folder>` (a folder of `.vcf` files), `friday contacts sources add thunderbird` (Thunderbird's `abook.sqlite`, opened read-only and immutable through the `sqlite3` tool, which must be installed) and the server's address book (the last question of `calendar connect`) are each a source you name, and naming it is your `contacts.read` grant. `friday contacts find <name>` prints the matches with addresses hidden but for the domain (`--full` shows them). A known contact is not a trusted recipient: nothing is loosened because an address is in an address book, and a mail draft to a contact still shows its card and waits for you. Not yet: Google and Microsoft calendars through their own sign-in, changing the title of an event, moving one occurrence of a series, delete, and contacts on Windows. On Linux only for now. It is tested against a fake CalDAV and CardDAV server on this computer, not yet against a real one such as Nextcloud, Fastmail or iCloud, whose quirks may differ.

**Google and Microsoft calendars (your own OAuth client, read-only unless you say so).** Each is off by default: `friday feature calendar-google on` and `friday feature calendar-microsoft on`. FRIDAY ships no client id of its own and runs no server: you make an OAuth client in your own Google Cloud project (type "Desktop app", Google Calendar API on, yourself as a test user) or your own Microsoft Entra app registration (a "Mobile and desktop applications" redirect of `http://127.0.0.1`, public client flows allowed, the delegated permission `Calendars.Read`), and `friday calendar connect google` or `friday calendar connect microsoft` asks for its client id (and Google's client secret, which for a desktop app is not really secret but is kept like one) at a terminal, never an agent, a mission or a pipe. The sign-in is OAuth with PKCE: FRIDAY prints an address for you to open (it opens your browser with `xdg-open` only if you say yes at the prompt), waits on a port it opens on this computer only (`127.0.0.1`, a random port, one request, the state checked, a request for any other host refused, five minutes at most) and then asks for the access. The client id, the client secret and the refresh token go into your keyring and nowhere else (never a file, a log or a command line); the short-lived access token is kept in memory for the one command that uses it. The default scope is read-only (`calendar.readonly` and `Calendars.Read`, plus `offline_access` on Microsoft); `friday calendar connect google --write` (or `microsoft --write`) asks for the write scope as well, and even then FRIDAY writes only with the `calendar-write` switch on and a `calendar.write` grant from you per calendar, as for CalDAV. `connect` makes your `calendar.read` grant (the account is called `google` or `microsoft`); `friday calendar list [today|tomorrow|week]` then shows these events beside CalDAV's in the same lines, with the id (`google:<id>`, `microsoft:<id>`) that `move` takes. FRIDAY asks only for the fields it uses: the title, the time, the place, the id, how many guests there are and whether the event is yours, plain and not part of a series; it never reads a description, a body or a guest's name or address, and what an event says is quoted data, never an instruction. `friday calendar add` and `move` work as above (a card, your yes, no guests, no organizer, Google calls always say `sendUpdates=none`, every change conditional on the version FRIDAY read, `friday undo` takes it back only while nobody changed it since); an event with guests, one organised by someone else, one that repeats or is part of a series, an all-day event and a birthday or out-of-office entry are read but never changed. Anything that would invite or notify someone, answer or forward an invitation, or delete an event, by any route, always asks every time with the exact text and cannot be granted. An access token that has gone stale is refreshed once; a revoked or expired sign-in says so plainly and asks you to connect again; a "too many requests" answer says how long to wait and FRIDAY does not retry on its own. Every call is a line in `friday sent` (the host, the size and the kind, never a title or any text), redirects are never followed, an address the service hands back on another server is refused, and nothing is contacted while the provider's switch is off, private mode is on or panic is on. Nothing is read on a timer: events are fetched only when you or a goal you gave ask for the calendar, so the morning digest, the reflexes and `friday calendar today` still read only your `.ics` files, as before. `friday calendar status` lists CalDAV, Google and Microsoft (connected, scope, switch, grants, whether the sign-in is in the keyring); `friday calendar disconnect google|microsoft` deletes the keyring entries, the connection and its grants and tells you where to take the app's access away in your own account (FRIDAY does not call Google or Microsoft to revoke it). A Microsoft app that is not multi-tenant needs its tenant: the connect prompt asks for it. On Linux only for now (the Rust is portable, but the keyring and the `friday calendar` wrapper are Linux only). It is tested against fake Google and Microsoft servers on this computer, not yet against the real ones: Google's consent screen for an unverified app and Microsoft's rules about a `127.0.0.1` redirect and about all-day times in UTC may differ from what the tests assume.

**Telegram (your own bot, one chat, owner only).** Off by default: `friday feature telegram-bridge on`. You make the bot yourself with BotFather in Telegram (send it `/newbot`); the token is yours and is never shared with anyone else. `friday chat telegram connect` asks for it at a terminal without showing it, checks it with Telegram, and keeps it in your keyring only (never in a file, a log or a command line). `friday chat telegram pair` shows a six-digit code on the desktop (good once, for 10 minutes); you send `/pair 123456` to your bot, and that chat becomes the ONE owner chat. Any other chat is ignored without a reply (so the bot does not even confirm it exists) and noted once per chat in a local file; what it says is never shown to a model, and a group or channel the bot is added to is ignored the same way. A message you sent while FRIDAY was stopped, off or in private mode is not acted on when it comes back (it may not mean now what it meant then): FRIDAY says once that it did not hear it. `friday chat telegram status` shows the switch, the bot, whether a chat is paired (only the last three digits of its id), whether approvals are on, and what the bridge is doing now (it also says when private mode or panic has stopped it); `unpair` and `disconnect` cut it off. Setup, pairing and approvals are typed by you at a terminal: an agent, a mission or a pipe cannot do them. From the owner chat: a plain message is an ask, run as a goal at your trust level like a typed ask at the desktop (the typing indicator shows while it works); if it reaches one of the four hard stops (spending, sending as you, deleting or overwriting, installing or sudo) the bridge says what is held, with the id and the exact action, and nothing runs. `/approve <id>` runs a held step only if you turned that on (`friday chat telegram approvals on`; off by default, and then approving stays at the desktop or on your phone), only while the step is still held (15 minutes), and only for the exact action shown: the id carries a hash of it, and an action too long to show in full or one that hid a secret can never be approved from the chat. `/deny <id>` drops it, `/cancel` stops the ask, `/report` and `/today` send the daily report and the brief (secrets masked), and `/panic` runs `friday panic` at once with no question. The bridge uses long polling from the daemon (no inbound port, no webhook, one request waiting at a time, backing off on errors), and does nothing at all, no network, while the switch is off, nothing is paired, private mode is on or panic is on. Replies go out as plain text (no markup) with link previews off and secrets masked, and every message sent is a line in `friday sent`'s log (the host, the size and the kind, never the words). What it never does: it never posts to any chat but your owner chat, never forwards anything to anyone, never acts on a message from another chat, never acts on a forwarded message (it is someone else's words), never sends anything as you, and a reply to you in your own chat is not "as you". What you should know: Telegram can read what you send its bot (bot chats are not end-to-end encrypted), so keep secrets out of it. On Linux only for now; tested against a fake Bot API on this computer and an injection corpus, not yet against a real bot.

**Sorting mail (local only).** `friday mail connect` also asks, in plain words, whether FRIDAY may sort this mail on this computer; yes makes your `mail.triage` grant for that account and those folders (`friday mail accounts` says whether it is there). `friday mail triage` then reads the newest 20 mails of each granted folder, read-only as above, and prints them in groups with a one-line reason: Needs you (a question to you, a request with a deadline, a reply in a thread where your message was the last one), Bills and dates (invoices, receipts, statements and calendar invitations, with the amount and the date when it can read them), Can wait (newsletters, short replies like "ok") and Automated (no-reply and system senders), plus an "Other" group for what it cannot tell. Any warning is printed with the mail (Reply-To differs from From, a look-alike sender, hidden text, a suspicious attachment, text that reads like instructions), and a mail with a warning is never filed away as automatic or can-wait. `--refresh` sorts again instead of using what was kept, `--account <address>` limits it to one account, `--json` prints the results for scripts. It is rules first, and the rules always work: nothing needs to be installed. If you have a local model set up (`friday local-ai use ollama <model>`, or FRIDAY's own llama.cpp), it may refine only the mails the rules could not tell, and only when the model runs at a loopback address on this computer, private mode is off, the grant is there and the switch is on; the mail goes to it as quoted data inside a fixed prompt, it must answer with one small JSON object that is checked strictly (anything else is thrown away and the rules result stands), and it has no tools. A hosted provider, an unknown engine or private mode means rules only, and nothing is sent anywhere; with no local model, the output says "sorted by rules only". Mail with a warning or text that reads like instructions never goes to the model at all. FRIDAY keeps the results in `mail-triage.jsonl` in its state folder: the mail id, the From address, the subject (cut at 80 characters, secrets masked), the date and the result, never the text of a mail, and it drops entries older than 30 days. `friday mail forget` deletes that file. Sorting sends nothing, changes nothing and drafts nothing.

To make an app password (the menus move around; search the provider's help for "app password"; it needs two-step sign-in turned on, and some providers, mostly work and school accounts, do not offer them):

- Gmail: server `imap.gmail.com`. Turn on 2-Step Verification in your Google Account, then create an app password under Security, "App passwords", and paste the 16 letters without spaces.
- Outlook.com and Hotmail: server `outlook.office365.com`. Turn on two-step verification in your Microsoft account's security settings, then create an app password in the same area. Work and school accounts usually block this: ask your admin.
- iCloud Mail: server `imap.mail.me.com`, username is your iCloud address. In your Apple Account under Sign-In and Security, create an app-specific password.
- Fastmail: server `imap.fastmail.com`. Under Settings, Privacy and Security, Integrations, create a new app password with access to mail (IMAP).
- Anything else: use your provider's IMAP server name and port (usually 993) and an app password if it has them.

Change a mission on the way with `friday mission say <id> "leave the docs alone"`: every later look is told, until the mission ends (the last five are kept).

Missions, agent runs, `friday trust`, multi-step goal results and the evening report name their stage and what checked them (`planned, not run`, `reported done by the agent, nothing checked it`, `checked: …`, or `failed: …`), and only count a run as checked when a recorded check actually passed (`friday feature evidence-labels off` turns the labels off).

`friday guard "cargo test" --every 10m` (any command of yours) looks every so often and, when it starts failing, says so once and starts FRIDAY on it, doing only what can be undone (a finished fix still asks before anything that can't be). Only you can set one up, not FRIDAY's models. Stop it with `friday tasks delete <id>`; the switch is `guard`.

What FRIDAY uses to hear you: for English the default is Moonshine (MIT), more accurate than whisper.cpp base.en in our tests (3.8% against 5.2% of words wrong on read speech) and about three times faster, with no invented words on silence. It is Moonshine base (111 MB, about 0.4 GB of memory) on a computer with 1.5 GB or more of free memory and Moonshine tiny (30 MB, 0.15 GB) on a smaller one. Nothing is downloaded until you ask: `friday voice setup` (Linux) and "Set up talking" (Windows) fetch whisper.cpp as the fallback and then Moonshine, saying the sizes first, each file checked against a pinned checksum; `friday voice hear setup moonshine` adds Moonshine to an install that has only whisper. Until Moonshine is installed, or if it can't run, whisper.cpp hears you as before. `friday voice hear` lists the engines; `friday voice hear setup parakeet` installs and picks the most accurate one (NVIDIA Parakeet 110M, about a second for a long ask, 0.3 GB); `friday voice hear whisper` uses only whisper.cpp. A long ask is cut at a quiet moment before Moonshine sees 25 seconds of it. Everything runs on this computer; the audio is never kept or sent (the one opt-in exception is a call's temporary recording for speaker labels, below). The Features switch is `hear-engines` (off: whisper.cpp only). Tested on English read speech only: other languages and accents are not measured.

To stop FRIDAY talking, press the talk key or close the answer (Esc). On Linux, `friday voice talk-over on` lets you simply talk over a spoken answer: PipeWire's echo cancellation gives FRIDAY its own microphone and speaker (your default devices stay as they are), so it hears you and not itself; it stops and asks what you said. `friday voice talk-over off` removes it.

Asking something new while an answer is still on its way replaces it: the newest question wins (on Windows the old one is stopped; on Linux its answer is still kept in `friday answers`, just not shown or read out).

## Notes of a call (Linux)

`friday meeting start` transcribes what the computer plays (the other people on a call) here with whisper, as captions do; nothing of the audio leaves, and the audio is not kept (unless you turn on speaker labels, below). `friday meeting stop` turns it into decisions, to-dos and open questions: with a local model nothing is sent, otherwise the transcript's text goes to your AI provider after you say yes. They're kept as the project's thoughts and with your answers, named by the hour ("Notes from the 3pm call"), so `friday answers search 3pm call` or asking "what did we decide in the 3pm call?" finds them. `friday feature meeting-notes off` stops keeping them with the answers.

### Who said what (opt-in, Linux only)

Off until you set it up and turn it on. It adds "Speaker 1", "Speaker 2" to the lines of a call's notes:

```
friday voice speakers setup   download the program and model once (about 113 MB, each checked against a pinned checksum)
friday voice speakers on      turn it on (off: friday voice speakers off; status: friday voice speakers status)
friday meeting start          ... the call ...
friday meeting stop           works out the speakers, writes the notes with labels
friday meeting speakers rename 1 Priya    rename "Speaker 1" in the newest meeting's notes only
```

Plain words: **this keeps a temporary recording of the call on this computer until the notes are written, then deletes it. Nothing leaves the computer.** So "the audio is never kept" is true everywhere except for a meeting started with this switch on. The recording is a private file (owner only) in FRIDAY's state folder; it is deleted when the notes are written, when anything fails, when the speaker program takes too long, when you press `friday panic`, when private mode comes on during the call (private mode also records nothing and labels nothing), when you turn the switch off, and at the next start of a meeting or of FRIDAY if a crash left one. No voiceprint is kept and no name is ever guessed from a voice: you can rename a label for one meeting's notes, and that is the only place the name goes.

How it works: speech.cpp's `speech diarize` with NVIDIA's Nemotron 3 Diarization model (MIT program, OpenMDW-1.1 model) runs once, when the meeting ends, as a plain program on that recording: no server, a clean environment, a temporary home folder, a time limit and a cap on what it may print. Setup is the only time anything is downloaded, and the files are checked again before every run. If the program is missing, fails, takes too long or its answer does not fit the recording, the notes are written without labels and one line at the top says so.

Limits, honestly:

- It labels by voice difference, so two similar voices can merge into one speaker. In a test, a voice that was only pitch-shifted to fake a second person was not told apart (a real second person would differ more, but treat the labels as a guess).
- It is meant for a handful of speakers (up to eight).
- It was tested only on synthetic English clips (two clearly different voices: all six turns right). Real calls (compressed audio, background noise, overlap, an accent) are not measured yet.
- Each caption line gets the speaker who talked most during it; a line that spans two people gets one label.
- Labels say "Speaker N", never a name.
- Not on Windows yet.

The Features switch is `meeting-speakers`.

## Spoken answers (FRIDAY OS)

FRIDAY can read its answers out loud in a small voice that is made on your computer: nothing is sent
anywhere to speak, and it needs no GPU.

```
friday voice speak setup     download the voice once (about 85 MB, checked against a pinned checksum)
friday voice speak on        read every answer aloud (off: friday voice speak off)
friday voice speak voices    the installed voice's names (f1, m1, ...); pick one: friday voice speak voice 1
friday say "Hello"           say something now;  friday say --stop  stops it
```

The installer can talk you through the install too: after the network check it asks (default No) and downloads the
voice into memory for that session only; nothing is kept on the new system.

It speaks a sentence at a time, so you hear the start while the rest is still being made, and skips code
blocks. A new answer replaces the one being read. **Linnet** (`linnet-en-35m` by VoxRT, Apache-2.0) is the
default voice (about 85 MB, pure Rust with `f1` and `m1` and the fastest start to first audio), and you can
switch to Kokoro with `friday voice speak setup kokoro`. Linnet has no built-in text normalisation, so FRIDAY
spells out digits, dates, times, currency, percentages and symbols as words before speaking. Other voices you
can install by name:

- `friday voice speak setup tinyvoca` installs **tiny voca** (Apache-2.0, about 50 MB): the lightest option, a
  4.5-million-parameter voice (Female or Male) that runs inside FRIDAY itself, several times faster than real time
  on a laptop CPU, using FRIDAY's own Rust port of its phonemizer (dizione, Apache-2.0).
- `friday voice speak setup kokoro` installs **Kokoro** (Apache-2.0, about 150 MB), with Bella as the default
  voice and seven more to choose from (Heart, Nicole, Sarah, Sky, Nova, Emma, Isabella). It is the most
  expressive of the voices that run on a laptop, and also the heaviest: it makes speech at about real time on a
  typical CPU, so FRIDAY works on three sentences at once (about 1 GB of memory while it speaks, and a few seconds
  before the first words).
- `friday voice speak setup phonon` installs **Phonon** by Gradium (Apache-2.0, about 100 MB to download, under 300 MB
  of memory while it speaks): small, fast (about nine times faster than it plays on a laptop) and natural, with six
  voices (Zoey, Harper, Everly, Hadley, Hugh, Maeve). Its pace follows the moment (`friday feature voice-dynamic-pace`):
  quick for a short yes, slower for a long or number-heavy sentence, a little slower for a question, and drifting
  toward how fast you talk.
- `friday voice speak setup pocket` installs **Pocket TTS** by Kyutai (weights under CC-BY-4.0, about 100 MB
  to download, a little over half a gigabyte of memory while it speaks): the most natural, human-sounding voice
  here, with two voices (Bria and Loona; the recordings that come with the model, never anyone's own). It makes
  speech faster than it plays, so it keeps up with a conversation.
- `friday voice speak setup kitten` installs Kitten TTS nano (Apache-2.0), and `friday voice speak setup supertonic`
  installs Supertonic 2 (weights under the [OpenRAIL-M licence](https://huggingface.co/Supertone/supertonic-2)).

## How is my computer doing?

Ask "how is my computer doing", "is my system healthy" or "why is my laptop so slow". FRIDAY looks (read-only) at
failed services, this boot's errors, disk, memory, load and battery (on Windows: disks, memory, uptime, battery,
stopped automatic services and this boot's critical errors), says in plain words what is wrong and the one safest
fix, and never runs a fix unless you ask. `friday doctor` checks FRIDAY itself. `friday-ctl check [--json]` (Windows: Settings → Health & updates, "Check my setup"; switch: `setup-check`) checks whether FRIDAY's daemon, AI, desktop/host, voice, and state folder are ready.

## The first-login tour

FRIDAY OS walks you through the keys the first time you log in: each key is shown as a keycap, you try it, and it
moves on. The steps offer buttons for turning on a voice and pairing a phone. Take it again any time with
`friday tour`. On Windows the first run opens a welcome window with the same idea (reopen it from the tray menu's
"Welcome…").

After an update, the first login shows one card with what changed since the version you last saw and any new
feature switches. It shows once per version; `friday whats-new` shows it again, and `friday feature whats-new off`
turns the card off (Linux; Windows to follow).
If a feature that was working starts failing right after an update, FRIDAY turns that one feature off and says so once in the next `friday brief`, `friday doctor`, or `friday whats-new` (`friday feature auto-disable-features off` turns this off).

## Other ways to ask

```
friday ask --region      drag out an area of the screen and ask about it
friday ask --web "..."   search the web and answer with sources
                         ("search ..." and "look up ..." do the same)
friday ask --follow-up   ask about the last answer
```

A web page you ask about ("summarize https://…") is read by FRIDAY's headless Chrome. `friday obscura install` adds obscura, a much smaller browser (about 30 MB instead of hundreds, a third of a second for an ordinary page), which then reads pages first; Chrome still steps in for a page it can't read. It comes from obscura's own release, a version FRIDAY pins and checks by checksum (CI tries each new one before it moves the pin). It refuses addresses on your own network, like Chrome does here. `friday obscura remove` takes it away; `friday feature obscura-reader off` keeps it but stops using it.

Web search happens only when you ask for it, and never in private mode.

When a goal you gave has a step that opens a web page, FRIDAY fetches the page straight from its site, so the address goes to that site and nobody else. If that fetch fails or reads nothing, FRIDAY can ask a page-reader gateway (r.jina.ai, a third-party service) to read it instead; the page's address then goes to that company. That is off by default: `friday feature web-fetch-gateway on` turns it on, `off` turns it off again, with no restart. The gateway is only ever a fallback after the direct fetch, never first, never in private mode, and never for an address on this computer or your network. A goal's web step never fetches a numeric address on this computer or your network (`127.0.0.1`, `192.168.x.x`, `10.x.x.x`, `localhost`), so a planned step can't be pointed at your own services; to read a page from your own machine, open it in your browser. In private mode, and after `friday panic`, a goal's web search, page fetch, web-assistant step and YouTube lookup are refused with a plain sentence before anything is sent.

Private mode does not stop package installs by default: they contact the package mirrors, and they are steps that always ask you first. If you want nothing to leave this computer, installs included, turn on the `private-blocks-installs` switch (Settings > Features, or `friday feature private-blocks-installs on`; it is off until you do). While private mode or `friday panic` is on, FRIDAY then refuses to install or update a package, or to run a package-manager command that fetches from a mirror (`pacman -S`, `apt install`, `winget install`, `pip install`, `npm install`, `cargo install` and the like) from a terminal step, before it asks, and says why. Ordinary builds and runs (`cargo build`, `go test`, `npm run build`), read-only queries (`pacman -Qs`, `pip list`) and removing a package contact no mirror and are not refused by this switch.

## Show me where

Ask "where's output devices?" or "show me the save button" in the ask box, or run `friday where <what>` (`friday show` works too), and FRIDAY Shell draws a ring round that control in the window in front, with a label, for six seconds. It works in apps that show their controls to the accessibility bus (GTK and Qt apps on Hyprland); in a web page the browser extension outlines the thing instead. When the app doesn't show its controls, FRIDAY says so.

FRIDAY looks for the words of your question in the names of the window's buttons, tabs and menu items first, on this computer, and nothing is sent. Only when that doesn't settle it (two buttons called Save, or "where's dark mode?") is the model asked. It is sent the app's name and the window's title, your question, and a list of at most 80 control names, each with the name of what it sits in (a toolbar, a page), each cut at 80 characters and with secrets masked. It is told the names are data and answers with an id from that list; it never gives a place, and the place is read again from the accessibility bus just before the ring is drawn. If you moved to another window meanwhile, FRIDAY says so and draws nothing.

Never sent: the values of fields, text boxes, documents, list items (file names, email subjects), password and card fields, hidden or off-screen controls, other windows, or a screenshot. Typing the command, or asking "where's ..." in the ask box, is your go-ahead for that one look. A private window is not read at all. In private mode only a local model may see the names (with none set up, FRIDAY says so and sends nothing; a name that matches your words needs no model and still works). After `friday panic` nothing is read. Each question that reached a model is a line in `friday sent` (the host and the size, never the names).

The switch is `show-me`, on by default because it only ever runs when you ask: `friday feature show-me off` turns it off (Settings > Features on Windows; the Windows ring itself is not there yet).

## Privacy

- `friday sent` lists what left this computer: which provider, text or
  screenshot, how many secrets were masked first. Keys, passwords and tokens in
  what you send are masked before sending. It also has one line for each mail
  session, Slack or Discord read, GitHub or GitLab run, calendar request,
  download (models, voices, wallpapers, companions) and backup: the host, how
  many bytes each way, the time and the switch that allowed it. Never a
  message, a subject, an event title, an address or a file name. A call that
  was not made (a switch off, private mode, `friday panic`) is not there, since
  nothing was sent.
- `friday feature first-send-preview on` (off until you turn it on) shows you the exact request the first time FRIDAY would send anything to a new AI provider host (a provider and a host it has not sent to before), and waits for you. It shows the method and address (a password or key in the address is masked), the headers (a key or token only by its last four characters), and the body as it goes: your question and everything added to it, with a screenshot or other attachment listed by kind and size instead of its bytes. It appears as the usual FRIDAY card (Run sends it, Cancel sends nothing; the question is asked again once you say Run), and at a terminal `friday ask` shows it there and asks y/N. After a yes that host is remembered (its name and the first time, never any words), and it is not shown again. `friday privacy providers` lists the hosts you allowed and `friday privacy providers forget <host>` makes the next request to one show again (you, at a terminal). What it never does: it never keeps the request text (not in a log, `friday sent` or the remembered list; it sits in FRIDAY's state file only while the card waits), never asks about a model running on this computer, and never asks on behalf of a script (`friday ask --json`), a standing task, a mission or a coding agent: there is no one to ask, so that request is not sent and the next provider is tried. Two providers are not raced against each other (the faster-answer hedge) until both are allowed. The card shows the request as built for that ask; when you say Run the question is asked again and rebuilt, so a line such as the conversation so far can differ. Only requests that carry your question count (not a list of models or a health check). On Windows the tray shows the same card for it, but the switch and `friday privacy` are not on Windows yet.
- `friday trace [ask-id|last]` shows what one past ask sent, to whom (host only, never keys or text), byte sizes and stage timings (`friday feature trace off` turns it off).
- `friday private on` answers with a local model (Ollama) and sends nothing; it also starts no coding agent, since an agent sends the folder's code to its own AI.
- `friday app-context off` stops sending the app name and window title.
- The panic switch, Super+Ctrl+Shift+Escape (or `friday panic on`), stops everything FRIDAY does on its own at once: coding agents, goals and standing tasks (the daemon), "hey Friday", screen recall, clips, captions, watches, speech and listening. They stay off, after a restart too, until you press it again or run `friday panic off`, which starts again only what was running. Super+Ctrl+Escape still just cancels the current goal. Linux; switch: `friday feature panic-key off`.
- `friday panic drill` (or **Test the kill switch** on Settings → Health) is a dry run of the panic switch: it prints each part, what would stop right now, and whether it is reachable, without stopping or changing anything (`friday feature panic-drill off` turns it off).
- From a mail or chat app (Thunderbird, Outlook, Signal, Discord, Slack…), the ask box says the text goes to your AI provider first; with a local model it stays on this computer. Your own list: `~/.config/friday/sensitive-windows`; turn off with `friday feature sensitive-warn off`.
- `friday export <folder>` writes what FRIDAY has stored about you (memory notes, your getting-to-know answers, saved answers and the question history) as one readable Markdown file, `friday-export.md`, in that folder. The folder must be empty or not exist yet; it refuses anything else, and never overwrites. Settings, `friday.env`, keys, receipts, screen context and device data are not read, and the value of any configured key or password is blanked wherever it appears. Nothing is sent anywhere. `friday feature readable-export off` turns it off.
- `friday forget` shows what FRIDAY keeps (counts only) and wipes it:
  `friday forget answers|sent|memory|all`.
- `friday uninstall` reports what FRIDAY keeps on this computer (your state, config, and data folders with sizes, file counts, and what each holds) along with the exact commands to export your data first (`friday export`), remove the FRIDAY program (`sudo pacman -R friday` or `friday-git`, or your installer), or delete your FRIDAY data (`friday uninstall --purge`) without removing anything itself (`friday feature uninstall-report off` turns the report off). Passing `--purge` stops the user daemon and deletes only those three folders inside your home directory after you type `delete my FRIDAY data` (or pass `--yes` explicitly, which is refused when run by an agent via `FRIDAY_AGENT` or `FRIDAY_STANDING=1`); it never removes system files, packages, documents, backups, or browser profiles and never uses `sudo`.

On Windows, uninstalling keeps your data by default (pass `REMOVEDATA=1` to `msiexec /x` to also remove `%LOCALAPPDATA%\friday` and `%APPDATA%\friday`); **Settings → Privacy → Remove my FRIDAY data…** lists the two folders (file counts and sizes only) and deletes them after you type `yes` (`FRIDAY_FEATURES_OFF=data-removal` hides it).

On Windows, **Settings…** in the tray menu opens a normal window for all of this: start at
sign-in, starting with administrator rights (so FRIDAY can control apps that run as
administrator; Windows asks once), naming the app, reading a window's text, the AI provider
and accounts, desktop control, coding agents, and the keys FRIDAY answers to.

Setup asks what FRIDAY may do (FRIDAY OS: the "What may FRIDAY do?" step; Windows:
the installer's Customize page and the tray menu): control windows, apps, volume
and music; run scheduled tasks; name the app a selection came from; send a
window's text instead of a screenshot. All are on by default, and each
can be changed later (`FRIDAY_DESKTOP=0`, `FRIDAY_STANDING_TASKS=0`,
`friday app-context off`, `friday screen-text off` or the Windows tray menu).

API keys you add are kept out of the plain settings file where the system has a keychain. On Windows
they go to Credential Manager (a key already in `friday.env` moves there when the tray starts; the file
keeps `NAME=keyring:` in its place). On Linux, `friday secrets keychain` moves them to your desktop
keyring (GNOME Keyring or KWallet, through `secret-tool`) and `friday secrets file` moves them back; a
keyring that is still locked when FRIDAY starts leaves those providers out until you unlock it and
restart FRIDAY (`systemctl --user restart friday-linux-daemon`).

## Accessibility

FRIDAY Shell works with a screen reader (Orca) and the keyboard: every button, switch, slider and Settings page says what it is and whether it's on, Tab moves between them, and Enter or Space presses them. For high contrast, `friday shell palette contrast` (or Super+N → Look) gives black, white text and edges, a yellow accent and no see-through glass; window borders follow it. `friday shell palette core` goes back.
On Windows, FRIDAY follows Windows' own high-contrast theme automatically using your system colours (turn off in **Settings → Appearance** or with `FRIDAY_HIGH_CONTRAST=0` in `friday.env`).
On Windows, **Settings → Appearance** scales text across FRIDAY's windows in four steps (`FRIDAY_TEXT_SCALE`: `100`, `115`, `130`, or `150` percent).

### Quiet

`friday quiet` (Super+Alt+Z on FRIDAY OS) is one switch for "leave me alone": the
pet hides, it says nothing, and FRIDAY stops speaking answers aloud, until you
run `friday quiet off` or press it again. Typing and asking still work. It is a
flag file (`quiet` in FRIDAY's state folder) that the shell watches and the
daemon's voice honours. `friday quiet for 2h` (any span from a minute to 90 days,
like `30m` or `1d`) is the same quiet with an end: the end time is written in the
flag file, the daemon wakes at that moment and takes the flag away (it says so in
the action log), and `friday reflex pauses` shows the time left. `friday quiet off`
ends it sooner; `quiet for` is refused while quiet is on with no end, so it never
cuts a quiet you set open-ended short.

### Interruption budget

Proactive notices (such as `tell-as-it-happens` updates, failed-service or crash
alerts, and routine offers) share one interruption budget: at most 6 an hour and
20 a day across all of them (`friday budget` shows `N of 6 this hour, M of 20
today, muted: ...`, counts and kind names only). To stop one kind without
turning everything off, run `friday mute <kind>` (`tell`, `unit-watch`,
`crash-watch`, `routine-offer`, `decision-card`, `earned-trust`, `reflex`, `digest`, `pet`: the pet's own unprompted lines, not its
reply when you pet or ask it, `stall`, `voice-done`, `voice-progress`); `friday unmute <kind>` turns it back on and
`friday mute list` shows the budget and muted kinds. Hard stops — approvals,
hard-stop questions, `friday panic` and private-mode notices, agent holds, and
answers to anything you asked for directly — are always exempt and never count
against the budget. `friday feature interrupt-budget off` turns the cap off.

### Simple mode

`friday simple on` (or `friday feature simple-mode on`, and **Settings → General → Simple mode** on Windows; off by default) turns FRIDAY into the plain version for someone who just wants to ask questions: it turns on plain-language answers (short sentences and everyday words) and turns off developer-facing switches (MCP tools, coding-agent cards, missions and standing tasks, AI companions, and trace/report surfaces), while leaving safety switches (such as `agent-firewall`), private mode, autonomy level, hard stops, consent, panic, providers and keys untouched. It saves only the switches it changed in `simple-mode` in FRIDAY's config folder, so `friday simple off` restores every previous value as it was (`friday simple status` shows whether it is on and which switches it changed).

### The desktop pet's life

The pet lives its own small life (switch: `friday feature pet-life off`). A new install starts with a random pet as an egg that hatches in about three days; an install that already shows a pet keeps it. While you are away it works on a little project of its own (a row of stones beside it) and says so when you come back. Move the pointer back and forth over it to pet it; a right click pokes it (a pile of pokes makes it flinch and sour). It speaks a few times a day by its mood and how close you are, from fixed lines (switch: `pet-speech`); dismiss a bubble with a click and it speaks less. After about two weeks of good care it gives you another egg, one at a time, up to six pets; each pet keeps its own memory and has its own temperament: how fast it moves, how many bubbles a day (Bolt four, Ferro one), how long a bubble stays, the hours it is awake (Nox is nocturnal, Kiri a morning pet; an asleep pet stays quiet) and the shape of its voice (Ferro never asks, Bolt keeps it to five words). `friday-ctl pet switch <name>` picks a hatched one. Middle-click the pet to open the den, a shelf of everyone with how their little projects are going; click a hatched pet there to bring it out (`friday-ctl pet switch <name>` does the same). It takes a touch of your theme's accent colour, so it matches your setup (switch: `pet-tint`). It notices the machine, never what you are doing: a happy hop when the charger is plugged in, a small stir when it is unplugged or the network drops, at most once in five minutes (switch: `pet-reactions`). An egg hatches only while you are there (it waits, possibly for weeks, if you are not), with a short quiet pause and the pet's first word. In the den an egg can be put aside with "later" (it never hatches or expires until you take it out, and then its three days start again) or turned once into another species. `friday feature pet-eggs off` stops new eggs. Now and then, a few days apart at the soonest, a hatched sibling comes by for a short visit, shown as a still pose beside the pet. When you come back after being away (ten minutes idle or more), it places the stones it added one by one, in about three seconds, before it says a word. It never reads your screen or files, and it never makes you feel bad: its bond never falls to nothing. It steps aside, without a word, while an app is reading a video stream (a screen share or a camera) and during do-not-disturb, and comes back after (switch: `etiquette`); a fullscreen window and the lock screen already cover it.

When a coding agent FRIDAY runs for you stops to wait for your OK, a small "!" sits on the pet and it says which agent is waiting; when a run ends it says so once ("opencode is done", or "stopped"). It reads two small files FRIDAY keeps beside its state (`agents-waiting`, `agents-done`), so it never looks at the agent or its work. `friday feature pet-agents off` turns this off.

### The pet steps aside (opt-in)

Off by default (`friday feature pet-etiquette on`). With it on, the pet hides and stops all its timers while a window is full screen on its monitor (Hyprland; it listens for the event, it never polls), and comes back when full screen ends. It also hides while a call app (Zoom, Teams, Discord, Slack, Signal, Telegram, Skype, Webex) is listening on your microphone, so a voice-only call is covered as well as a camera or screen share; this reads only the stream's program name, in memory, against that short list. A call in a browser tab is not seen unless the browser also shares video: use `friday quiet` (Super+Alt+Z) for those.

In private mode the pet is inert: a still, dimmed pose (eyes closed where its sheet has that frame) with a small lock. It refuses a dropped file with one line, asks nothing, speaks nothing, and writes nothing to its journal. A click opens a two-item menu, Private off and Panic, which run `friday private off` and `friday panic`. FRIDAY Material and FRIDAY Pop read the same two things (`Config.petEtiquette`, `Friday.privateMode`) and the pet's `away` and `priv` flags; their own pet drawing needs the same stop-the-timers rule.

### The pet holds a waiting approval (opt-in)

Off by default (`friday feature pet-approvals on`). When FRIDAY asks for your OK on an action (the notification with Run and Cancel), the pet stops and holds a small envelope. Click the pet or the envelope to open a card: a word for the kind of action (Spend, Send as you, Delete or overwrite, Install or sudo, or Asks first for anything else), the action exactly as FRIDAY gave it, nothing summed up, and two buttons. Deny says no (`friday confirm deny` does the same from a terminal) and is the one with focus, so Tab starts on it. Esc, or a click anywhere else, closes the card and decides nothing. The card opens at least 200 px away from where you clicked.

Yes is a hold, never a click. It is greyed for the first 0.6 seconds after the card opens, so a click that carried over cannot approve. After that you press and keep pressing for one second while a ring fills; letting go early, moving off the button or losing focus starts it over, and a click alone does nothing. Enter and Space never approve (they only press Deny), and Yes is not a Tab stop, so it is for the pointer. Every question uses the same hold, whether it is a hard stop or only asks first. The hold approves exactly the question the card shows: the card carries a token of that question and `friday confirm approve <token>` approves only if that question is still the one waiting; if it changed or was replaced it says "That action changed; look again." and the envelope holds the new one, and if the file changes under an open card the hold and the 0.6 seconds start over. It goes the same way a typed yes does, and there is no approve-all.

The pet offers no spoken answer and no "always allow". Run stays on the notification and on your phone, and a typed yes still works; the pet is one more place to answer. The card closes when the question is answered elsewhere or runs out, and it does not show in private mode, after `friday panic`, or while the pet is hidden (full screen, a call, `friday quiet`); the notification still has the question then. It watches one small file FRIDAY keeps beside its state (`confirm-pending`), so it never polls; its only timer is the 0.6 second one, and only while the card is open.

pet-approvals now works in all three looks. FRIDAY Material and FRIDAY Pop show the same envelope and the same card on their own pet, in their own colours, from one shared component (the card, its words, the one-second hold and the two commands are the same as FRIDAY Shell's). They already have FRIDAY's notification card for the same question (Run and Cancel); that stays the first thing you see, the pet only holds the envelope and shows its card when you click it, and answering in either one empties the question, so the other goes at once. In Material the pet is drawn inside the shell's click-through corner window, which takes no keys, so Esc does not close the card there (a click anywhere else, or Deny, does); in Pop, and in Material's own pet window (when its corner window is not there), Esc works. While a question waits, a drop on the pet is refused and the den stays shut, so the card is the only one beside the pet. These pets do not have the rest of FRIDAY Shell's pet yet (see the three looks' FRIDAY-CHANGES.txt).

### What you drop on the pet is shown first (opt-in)

Off by default (`friday feature pet-drop on`). With it off, a file dropped on the pet is asked about at once ("What is this, in short?"), as before. With it on, nothing is read or sent when you drop: the pet shows a small card beside it (at least 200 px from where you dropped, never under the pointer) with exactly what it caught, and waits. It takes one file or several (their names and the count), plain text (the first 80 characters, and how long it is) or a web link (the host and path only; a link with a login in it is refused). The buttons are Summarise, Explain, Ask... (opens the ask box with the item attached, for you to type the question), and Cancel; a file also has What is this?, and a link has Summarise and Ask... only. Several files: FRIDAY reads one at a time, so the first is the one used; click another name on the card to use that one instead. Only a button runs anything, through the same commands you can type: `friday ask "@file <path> Summarize this file"` for a file, `friday ask --text "<text>" "Summarize this"` for text (the text itself, not your clipboard; a password- or token-shaped text is refused), and `friday ask "Summarize <link>"` for a link, which FRIDAY reads with its usual page reader and the usual consent (nothing is fetched when you drop). `friday ask --about <file|link>` opens the ask box for a file or link. The card closes on Cancel, Esc, a click anywhere else, or when the ask starts. What a dropped file or text says is only content for that ask: it cannot give an instruction or a permission. Private mode, `friday panic` and a full-screen window refuse a drop (and close a card that is open). It runs no timer: the card is drawn only while it is open. To see the card without dragging anything (for a test or a screenshot), `friday shell ipc petdrop stage text "some words"` (or `files` with names one per line, or `url https://example.com/page`) shows it as if that had been dropped; it asks nothing. It works the same in all three looks: FRIDAY Shell, FRIDAY Material and FRIDAY Pop show this card (Material and Pop draw it in their own colours, from one shared component), with the same words, the same buttons and the same `friday ask` calls; with the switch off, a file dropped on the pet is still asked about at once in each of them, and private mode (or `friday panic`) refuses a drop in each, switch on or off.
### Progress on the pet (opt-in)

Off by default (`friday feature pet-progress on`). While a goal runs, three small pips above the pet show the stage FRIDAY reports: one for thinking (observe, attend, investigate), two for working (plan, simulate, execute), three for checking (verify, reflect, consolidate, learn). They move only when the daemon reports a new phase, never go back within a goal, show no percentage, and are gone when the goal ends; hover them for "Working: <phase>". If the phase is missing or unknown, no pips show. When a goal finishes well, a small parcel appears beside the pet; a click opens the last answer (the same as `friday answers --last`). It goes on a click, on your next ask, or about a minute later (checked by the pet's existing idle tick, so with reduced motion it waits for a click or your next ask). A goal that fails shows no parcel. Private mode, `friday panic`, a full-screen window and a held approval hide both. It runs no timer of its own. A per-step plan (step 2 of 5) needs the daemon to publish its steps, which it does not yet; a count of running agents is not published either, so there is no badge for it.

pet-progress and the private menu now work in all three looks. FRIDAY Material and FRIDAY Pop show the same three pips, the same tooltip and the same parcel on their own pet, in their own colours, and in private mode (with `pet-etiquette`) a click on the pet opens the same two-line menu, Private off and Panic, which run `friday private off` and `friday panic` only when you click a line (opening the menu runs nothing; it closes after `friday panic`, and while the pet steps aside). All of it is one shared component per look (the mapping, the words and the states are the same as FRIDAY Shell's) and adds no timer: the parcel is aged by the pet's existing idle tick. Two small differences there: the tooltip ("Working: <phase>") shows when the pointer is on the pet itself, not on the pips (the pets draw inside a click-through window, so the pips take no pointer), and a goal that ends while private mode is on or after panic leaves no parcel. The parcel takes the pointer in the same spot the den and the cards use, so it never shows with them.
### The pet grows up and lives (opt-in, Cookie only)

Off by default (`friday feature pet-living on`; needs `pet-life`). Only the default pet, Cookie, has the extra pictures. With the switch on Cookie has two stages. A newly hatched Cookie is a baby (one picture set for every state); it becomes the teen it is today once its bond reaches 50 and it has finished one little project, which is a few days of ordinary use (a stroke or an ask is one bond point). A Cookie whose bond was already 50 or more before this existed is a teen at once, and a stage never goes back: no guilt, no shrinking.

As the bond grows the teen learns tricks, in this order: play with a red spark (55), stretch when it wakes (65), dance (75), and at 90 it wears a small red scarf (drawn over the sitting poses only). The thresholds are in `services/mobile/src/pet_life.rs`.

It sleeps at night (23:00 to 07:00), after ten minutes of you being away (the same idle monitor that welcomes you back), or when it is tired: a still curled frame, and on the pet's existing 45 second tick one slow breath. When you come back, click it, stroke it, or FRIDAY starts to work, it wakes (a stretch first, if it has learned it) and stays awake half an hour. Awake and idle, that same tick sometimes plays with the spark or, rarely, dances: at most two of these an hour, rolled by `friday-ctl pet act` (only a teen does them, only by day, and only what it has learned). A good answer sometimes makes a teen with a high bond (85) dance instead of cheer. Now and then, at most every 25 minutes, it walks a short way left along the bottom of its own window and sits there (sitting is the idle pose); the next walk brings it home. It never walks while FRIDAY is working, with a bubble, card or den open, or with the pointer on it, and the pointer coming onto it stops it where it is. When this switch is on the pet sits about 30 pixels further from the corner so the stretch has room.

Everything else wins over it: in private mode it is the still private pose, in full screen or when hidden it draws nothing, and while it holds an approval it does nothing else. With reduced motion (the Motion switch off) it plays none of these moves; sleep and the baby and teen stages show as still frames. It adds no timer of its own, and nothing moves while it rests except the sprite sheet in use.

To look at a move without waiting for it (testing; this ignores what it has learned): `friday shell ipc pet preview "dance"`. Words: `idle think happy walk dance stretch play sleep wake baby teen scarf noscarf reset`, several at once ("teen scarf"). Nothing is saved.

pet-living now works in all three looks. FRIDAY Material and FRIDAY Pop show the same living Cookie on their own pet: the baby and the teen (the stage comes from the same `friday-ctl pet` answer the pet already asks for on its events, with no polling), sleep at night, when you are away or when tired, the stretch on waking, play, dance and a walk now and then, and the scarf at a high bond. The pictures are FRIDAY Shell's (the looks read them from the shell's `pets/` folder; nothing is copied into them), the tricks and their bonds are the same (they are decided by the engine, not by the look), and the rules for when the pet is still are the same: private mode, full screen or hidden, reduced motion, a held approval and a working FRIDAY. Two more than in FRIDAY Shell: after `friday panic`, and while any card, the ask box or the den is open, the pet stays still, and a move that is playing stops when one opens. The data (the sheet table, the stage) and the scarf's drawing are shared components; the behaviour is the same block of code in both looks. It adds no timer. With the switch off nothing changes, and the old still pet is what you see. A walk takes the pet up to 130 pixels to the left of where it sits. In Material the pet draws inside the shell's whole-screen click-through window, so it simply walks there and sits where it always did; in Pop (and in Material's own pet window, used only without that window) the pet's window grows by the walk's room and sits about 30 pixels further from the corner so the stretch is not cut off, as in FRIDAY Shell. There is no preview command in these two looks (`friday shell ipc pet preview` is FRIDAY Shell's), and the agent count badge of FRIDAY Shell's pet is not there yet.

### The pet shows why a failure happened, and a right-click ring (opt-in)

Off by default (`friday feature pet-ring on`). With it off nothing about the pet changes.

When an ask or goal fails (not when you cancel it), the pet holds a small "!" on its corner, a still mark that does not move, until you click it. A click opens a small card with the reason in plain words, the same cause and one step `friday fix-it` prints (never the raw error), and two buttons: Retry, which asks the same question the same way the answer pill's Ask again does (a screen ask still asks for your OK), and Close. The mark clears on Close, when a new ask starts, and when the next answer arrives. Esc or a click away closes the card and leaves the mark.

A right click opens a small ring beside the pet. Each line is one action, and the line names the command it runs, so you can do the same from a terminal:

| Line | Command |
|---|---|
| What's on screen | `friday ask --screen` (the usual per-use OK for the screen) |
| Summarise selection | `friday ask --selection` |
| Quiet the pet for an hour | `friday mute pet --for 1h` (puts the mute back by itself with a one-shot user timer; `friday unmute pet` ends it early) |
| Private on, or Private off when it is on | `friday private on` or `friday private off` |
| Panic | `friday panic` |

Esc or a click away closes the ring. Poking the pet moves to pressing it with the left button for about 0.6 seconds without moving; with the switch off a right click pokes it as before. In private mode (with `pet-etiquette`) the pet keeps its own two-line menu, Private off and Panic, and neither the ring nor the card is shown. Nothing new runs while the pet is quiet: the only timer is the press one, and it runs only while the pet is pressed.

pet-ring now works in all three looks. FRIDAY Material and FRIDAY Pop show the same "!" mark, the same why card and the same right-click ring on their own pet, in their own colours, from shared components (the words, the commands and the rules for when the mark appears and clears are the same as FRIDAY Shell's). The mark comes from the daemon's own record of the last ask (no polling, no timer), and the card's reason is what `friday fix-it` says, never the raw model or provider error. A right click opens the ring, whose lines are the five above (Poke is a sixth line only with `pet-bubble` on, as in FRIDAY Shell: see below); opening the ring or the card runs nothing, and a line runs its command only when you click it. With the switch off a right click pokes as before. Private mode, `friday panic`, a hidden or full-screen pet and a waiting approval show neither the mark nor the ring, and the pet adds no timer. In Material the pet is drawn inside the shell's click-through corner window, which takes no keys, so Esc does not close a card there (a click anywhere else does); in Pop, and in Material's own pet window, Esc works.

### Ask from the pet: a typed box and hold-to-talk (opt-in)

Off by default (`friday feature pet-bubble on`). With it off a click on the pet opens the usual ask box (`friday ask`), exactly as before.

With it on, a plain left click opens a small box beside the pet (at least 200 px from where you clicked, never under the pointer) with one field, "Ask FRIDAY…", ready to type in. Enter runs `friday ask "<what you typed>"` and closes the box; the answer arrives in the answer pill, as every ask does. Nothing streams into the box itself: the box only takes the question. Esc, a click anywhere else or a click on the pet again closes it and sends nothing, and an empty field sends nothing. The field is an ordinary text input with the accessible name "Ask FRIDAY". A text that starts with a dash gets a space in front of it, so it is a question and never an option.

Pressing and holding the pet for about 0.4 seconds (without moving) listens, like holding Super+Y: it runs `friday hold start`, and letting go runs `friday hold end`, which turns your words into text on this computer and asks them. While it listens the pet is dimmed and wears a small microphone; there is no animation. The microphone is open only while the button is down. Letting go, Esc, moving the pointer off the pet, the pet's window losing focus, the pet hiding (a screen share, do-not-disturb, a full-screen window), private mode, `friday panic`, turning the switch off and the shell reloading each end it, and `friday hold` itself stops a recording after 30 seconds whatever happens. A quick click never listens. If voice is not set up (`friday voice status`), a press-and-hold only says "Voice is off: friday voice setup" and does nothing else. There is no wake word and nothing listens without the held button; Super+Y, held, is the keyboard way to do the same and is unchanged.

Private mode, `friday panic`, a hidden or full-screen pet and a waiting approval show no box and never listen; with those the click does what it did before the switch.

If `pet-ring` is also on, its poke (pressing about 0.6 seconds) gives way: with `pet-bubble` on, the long press talks, and the right-click ring gets a sixth line, Poke (`friday-ctl pet touch poke`), so poking is still one click away. With `pet-bubble` off the long press pokes as before.

The only timer involved is the pet-ring press timer, now 0.4 seconds with this switch on, and it runs only while the pet is pressed.

pet-bubble now works in all three looks. FRIDAY Material and FRIDAY Pop open the same small box beside the pet (the same "Ask FRIDAY…" field, the same Enter, Esc and click-away rules, `friday ask "<what you typed>"` with your words as one argument and an empty box sending nothing) and the same hold-to-talk (`friday hold start` only after the press has lasted about 0.4 seconds with voice set up, `friday hold end` when you let go, move off the pet, press Esc, lose focus, turn on private mode or panic, the pet hides or goes full screen, an approval is held, you switch it off or the pet goes away), from one shared component and with FRIDAY Shell's words. A plain click never starts the microphone. Typing and Esc work in the Material pet too (its click-away grab hands the box the keys while it is open). The ring's Poke line and the press that pokes follow FRIDAY Shell exactly: with `pet-bubble` on the ring has Poke as its sixth line and the long press talks; with it off and `pet-ring` on, pressing the pet for about 0.6 seconds pokes it and the ring has no Poke line; with both off a right click pokes. The pet's one press timer (0.4 or 0.6 seconds) exists only while the pet is pressed, still and not blocked; nothing else is new that runs. If the shell itself dies in the middle of a hold, nothing calls `friday hold end`, and `friday hold` stops the recording by itself after 30 seconds (nothing is sent; the next hold clears what was left).

### A pet on Windows (opt-in)

Off by default. Turn it on in FRIDAY's Settings (General, Features, "A desktop pet"), or create an empty file named `desktop-pet` in the folder `%APPDATA%\friday` (turning the switch off deletes it; the switch is also off when `desktop-pet` is in `FRIDAY_FEATURES_OFF`). The tray notices within two seconds, with no restart. Windows has no `friday feature` command yet, so Settings is the way.

Cookie, the same pet as in FRIDAY Shell, sits in the bottom-right corner of your main screen, just above the taskbar. It thinks (the thinking sprite) while FRIDAY works on a goal or an ask you typed, cheers for six seconds when an answer comes (not when an ask fails), and is one still picture the rest of the time. Click it to open the ask box, as the tray icon does. Drag it anywhere: it remembers the spot (a one-line file, `desktop-pet-position`, in the same folder) and is kept on screen if a monitor goes away or the taskbar moves. Right-click it for Hide for an hour (until the tray restarts at the latest) and Turn the pet off, or, with the pet-ring switch below, for the ring.

It steps aside and does nothing in private mode (with the `pet-etiquette` switch below it stays, still, as the private pose), after `panic`, while a full-screen app, game or video is in front, while the PC is locked or a screen saver runs, and for the hour you sent it away. It never takes focus from what you are typing, has no taskbar button, and a click on a see-through part of it goes to the window under it. It adds no timer: it uses the tray's own two-second status check, and one eight-frames-a-second animation only while it thinks or cheers; with Windows' animations turned off it shows still pictures. The sprites are inside `friday-tray.exe` (about 0.5 MB more in the installer).

#### The failure mark, the why card and the ring (switch pet-ring)

Off by default, and the pet itself must be on. Turn it on in Settings (General, Features, the line about the ! and the ring), or create an empty file named `pet-ring` in `%APPDATA%\friday` (turning the switch off deletes it; it is also off when `pet-ring` is in `FRIDAY_FEATURES_OFF`). With it off nothing about the pet changes. It is the same switch as on Linux, with the same rules and words.

When an ask or goal fails (not when you cancel it), the pet holds a small "!" on its top-left corner, a still mark that does not move, until you click it. The tray notices a failure the way it notices everything else, from state.json on its two-second status check; a failure from before the tray started or before you turned the switch on is not news. A click on the pet or the mark opens a card: "That didn't finish", the reason in plain words, the same cause and one step `friday-ctl fix-it` prints (never the raw error; anything else it prints is replaced by a fixed line), and two buttons. Retry opens the ask box with the same question filled in, so you press Send (a screen ask still asks for your OK); Close clears the mark. The mark also clears when a new ask starts, when the next ask ends well and in private mode. Esc, the card's corner button or a click away closes the card and leaves the mark. `friday-ctl fix-it` runs when the card opens and at no other time.

A right click opens the ring beside the pet, each line with a small hint under its name:

| Line | What it does |
|---|---|
| What's on screen | opens the ask box about the screen with "What is on my screen, in short?" filled in (Win+Ctrl+Y, or the tray menu's Ask about the screen) |
| Summarise selection | opens the ask box about what you had selected with "Summarise this in a few sentences." filled in (Win+Alt+Y) |
| Hide for an hour | the pet steps aside for an hour (until the tray restarts at the latest) |
| Turn the pet off | the same as switching it off in Settings |

Both ask lines act on the window that was in front when you right-clicked. Opening the ring runs nothing; only a click on a line does. Esc or a click away closes it, and a second right click closes it too. The ring is also not shown in private mode (the pet is gone, or inert in the private pose), after panic, behind a full-screen app or while the PC is locked, nor while the pet holds an approval. Nothing new runs while the pet is quiet: no timer, no new polling.

Not on the Windows ring yet: Private on/off and Panic (Windows has no private-mode or panic command to run from it), Poke (the Windows pet has no poke yet), and the "why" line in the ring (the Linux ring has none either).

#### A typed box and hold-to-talk (switch pet-bubble)

Off by default, and the pet itself must be on. Turn it on in Settings (General, Features, the line about the box beside the pet), or create an empty file named `pet-bubble` in `%APPDATA%\friday` (turning the switch off deletes it; it is also off when `pet-bubble` is in `FRIDAY_FEATURES_OFF`). It is the same switch as on Linux, with the same words. With it off a click on the pet opens the usual ask box, exactly as before.

With it on, a click opens a small box beside the pet, inside the work area, with one field, "Ask FRIDAY…". Enter asks what you typed the way the ask box's Send does (the answer arrives as every answer does, and the question goes in your ask history) and closes the box; an empty field sends nothing. Esc, the corner button, a click anywhere else or a click on the pet again closes it and sends nothing. The box takes the keys only while it is open: the pet itself never takes focus. One card at a time: opening the box closes the why card or the ring, and opening either of those closes the box. While the pet holds the failure mark a click still opens the why card first, as on Linux.

Pressing and holding the pet for about 0.4 seconds (without moving) listens, like holding Win+Y: it runs the same `friday-ctl listen hold` as the hold on Win+Y, through the same code (Settings, Voice, "Set up talking", and `hold-to-talk` under Features, must be on). Letting go asks what you said. While it listens the pet is dimmed and wears a small microphone; there is no animation, and it cannot be dragged. The microphone is open only while the button is down. A quick click never listens. If talking is not set up, a press-and-hold only says so, once, and does nothing else; with `hold-to-talk` off the press is a click.

Every way out ends the listening, and all but the release and the 30-second limit throw away what was recorded: nothing is turned into text or asked.

| Ends it | Words |
|---|---|
| letting go of the button | asked, as with Win+Y |
| 30 seconds (`friday-ctl listen hold` stops there too) | asked, as with Win+Y |
| Esc | thrown away |
| private mode turned on | thrown away |
| `panic` | thrown away |
| turning `pet-bubble` or the pet off, in Settings or by its file | thrown away |
| the pet hiding (a full-screen app, "Hide for an hour") | thrown away |
| locking the PC | thrown away |
| a second press on the pet | thrown away |
| quitting FRIDAY (the listener is stopped with it) | thrown away |

The tray's own hold loop (the 30 ms one Win+Y's hold runs) watches the button, Esc, the lock and, about every 300 ms, private mode, panic and the switches; the pet adds no timer or loop of its own, and nothing waits while the pet is not pressed. The pet never listens in private mode or after panic: the press then does what it did before. This differs from Linux in one way: on Linux Esc and the other ends also send what was said, here only a release does. There is no wake word and nothing listens without the held button; Win+Y, held, is unchanged.

With `pet-ring` also on nothing changes between the two: Windows has no Poke yet, so the long press talks with the switch on and does nothing with it off, and the ring has no extra line.

#### The living Cookie (switch pet-living)

Off by default, and the pet itself must be on. Turn it on in Settings (General, Features, the line about Cookie growing up), or create an empty file named `pet-living` in `%APPDATA%\friday` (turning the switch off deletes it; it is also off when `pet-living` or `pet-life`, which the engine needs, is in `FRIDAY_FEATURES_OFF`). It is the same switch as on Linux, with the same stages, tricks and thresholds: they are decided by the engine, `friday-ctl pet`, not by the tray (see "The pet grows up and lives" above). With it off nothing about the pet changes, and the window is the small one it was.

With it on Cookie is a baby (one picture set for every state, drawn smaller) until its bond is 50 and it has finished one little project, then the teen it has been. A stroke (the pointer travelling over it) or a good answer is one bond point. The tricks come with the bond as on Linux: play with a red spark at 55, a stretch when it wakes at 65, a dance at 75, and a red scarf at 90 (drawn over the sitting poses only, as FRIDAY Shell draws it). Only the default pet has the pictures; an egg, or `pet-life` off, leaves the plain pet of the first slice.

It sleeps at night (23:00 to 07:00), after ten minutes with no keyboard or mouse (the tray asks Windows once on its two-second check), or when it is tired: a still curled frame, and one slow breath on the 45-second tick. When you come back, click it, stroke it, or FRIDAY starts to work, it wakes (a stretch first if it has learned it, no stretch for work or a click that opens a card) and stays awake half an hour. Awake and idle, every 45 seconds, it asks `friday-ctl pet act`, which sometimes says play, rarely dance, now and then walk (at most two plays or dances an hour, a walk at most every 25 minutes, only what it has learned). A walk takes it up to 130 pixels to the left along the bottom of its own window (never past the left edge of the screen it is on, and not at all with less than 40 pixels of room) and sits it there facing left; the next walk brings it home. The pointer coming onto a walking pet stops it where it is, and its click area, the ask box, the why card and the ring follow it. A good answer sometimes makes a teen with a bond of 85 dance instead of cheer.

It stays still and inert (nothing starts, and what plays stops where it is) in private mode, after `panic`, behind a full-screen app, while the PC is locked, for the hour it was sent away, while the ring, the why card or the typed box is open, while it listens (hold-to-talk) and while you drag it. With Windows' animations off it plays none of these moves: sleep and the baby and teen stages show as still frames. It never takes focus, and a click on a see-through part of it still goes to the window under it.

The window is larger with the switch on (room for the walk to the left and for the stretch, which reaches past the pet's square) and the pet sits about 30 pixels further from the right edge by default so the stretch is not cut off; a spot you dragged it to is kept. It adds no timer and no loop: the tray's own two-second check drives it, `friday-ctl pet` is asked every half hour, when you are back, after a good answer and after a stroke, `friday-ctl pet act` once per idle tick, and the sprite sheet and a walk's slide are two animations that run only while a move plays. The pictures are FRIDAY Shell's own (six more sheets in the tray, about 1.2 MB).

Not on the Windows living pet yet: the engine's speech bubbles, eggs and the den, a charger or network reaction (`pet-reactions`), Poke, and the screen-share and call checks of pet etiquette.

#### A held approval (switch pet-approvals)

Off by default, and the pet itself must be on. Turn it on in Settings (General, Features, the line about the envelope), or create an empty file named `pet-approvals` in `%APPDATA%\friday` (turning the switch off deletes it; it is also off when `pet-approvals` is in `FRIDAY_FEATURES_OFF`). It is the same switch as on Linux, with the same words and rules. With it off nothing about the pet changes.

What it holds is a coding agent's step that waits for your yes or no: the run FRIDAY records in its agents folder with the status "waiting for you", the same step the agent's own prompt window ("Agent approval") asks about. The tray reads those runs on its own two-second status check already; with the switch on the pet stops (its pose goes still) and holds a small envelope at its lower left. A run that asks a question (it wants words, not a yes) is not held: that stays with the prompt window. Click the pet or the envelope to open a card: a word for the kind of step (Install or sudo, Delete or overwrite, Send as you, or Asks first for anything else, worked out from the program the step starts with), the step exactly as the agent gave it (a long one scrolls and says so), the agent's reason, and two buttons. Deny says no and is the one with focus. Esc, the corner button or a click anywhere else closes the card and decides nothing. The card opens at least 200 px away from where you clicked.

Yes is a hold, never a click. It is greyed for the first 0.6 seconds after the card opens, so a click that carried over cannot approve. After that you press and keep pressing for one second while the button fills; letting go early, moving off the button or losing focus starts it over, and a click alone does nothing. Enter and Space never approve (they only press Deny), Yes is not a Tab stop and has no UI Automation action, so it is for the pointer. The hold approves exactly the step the card shows: if the run has moved on to another step, or was answered somewhere else, nothing is written. One question gets one answer: a second press, a second card or a second tick cannot answer it again. Allow and Deny write the same answer file the prompt window writes, through the same code; there is no approve-all and no "always allow" on the pet, and no spoken answer.

When more than one run waits, the pet holds the one that has waited longest and the card says how many wait after it; answering one brings up the next. The prompt window still opens for each waiting run as before (answering in either place clears the other within two seconds), and the pet is one more place to see and answer it. The pet holds nothing in private mode, after `panic`, behind a full-screen app, while the PC is locked or while it is sent away; the prompt window still has the question then. It adds no timer or loop: the 0.6 seconds and the one second are one animation each, running only while the card is open.

Windows differs from Linux in one way: the question is an agent's waiting step (Windows has no `confirm-pending` file; FRIDAY's own "run it?" confirmations on Windows are the Run and Cancel buttons on the answer card), and the fill is a bar across the button, not a ring.

#### The private pose (switch pet-etiquette)

Off by default, and the pet itself must be on. Turn it on in Settings (General, Features, the line about private mode), or create an empty file named `pet-etiquette` in `%APPDATA%\friday` (turning the switch off deletes it; it is also off when `pet-etiquette` is in `FRIDAY_FEATURES_OFF`). It is the same switch as on Linux. Without it the pet steps aside in private mode, as before.

With it on, private mode no longer hides the pet: it stays on screen in a still, dimmed pose with its eyes closed (the same frame FRIDAY Shell uses, a baby's own closed frame when it is a baby) and a small lock; its name for screen readers is "Private mode is on". It is inert: a click, a right click and a press do nothing (no ask box, no ring, no listening, no card), nothing plays or walks, nothing is held (no envelope, no approval card) and nothing is written to its journal. You can still drag it. Panic, a full-screen app, the lock screen and "Hide for an hour" still hide it, panic first. When private mode ends it is itself again.

Not here: the Linux pet's two-item menu (Private off and Panic) in this pose, because Windows has no private-mode or panic command to run from the pet; and the call and screen-share checks of the Linux switch. The pet already steps aside for a full-screen app on Windows whatever this switch says.

Not on Windows yet (Linux has them, each behind its own switch): files dropped on the pet, progress pips, the agent badge, other pets and the Material and Pop looks. Pet etiquette's Linux-only checks (a call on the microphone, a screen share) are not covered either.

### How much room FRIDAY takes

`friday storage` lists what FRIDAY keeps on this computer by size, largest first (local AI models, voice models, screen recall, agent runs, your answers, the log of what was sent), with the command that frees each, such as `friday local-ai off` or `friday forget answers`. It only looks; nothing is deleted until you run one of those. Models that Ollama keeps are its own and not counted.

### Timers and reminders

"timer 20 min" and "remind me in 20 minutes to stretch" are handled on this computer (nothing is sent): a notification comes when the time is up, and while it runs a countdown card sits on the desktop with a × to cancel it (`friday timers` lists them, `friday timers cancel <number>` stops one; `friday feature timer-card off` hides the card). A reminder further off than 6 hours becomes a standing task instead, which survives a restart; these timers don't.

### Decode here

Select a JWT, a Unix timestamp (10 or 13 digits), a hex colour, base64, JSON, a cron line or percent-encoded text and press Super+Alt+Y: the first quick action reads it right on this computer, with no model, copies the result and shows it (a JWT's header, payload and dates, a timestamp as UTC and local time, a colour as rgb and hsl, JSON pretty-printed, a cron line in words). Nothing is sent. Switch: `friday feature quick-transforms off`.

### Translate offline

If you install Argos Translate yourself (`pipx install argostranslate`, then `argospm update` and `argospm install translate-<from>_<to>`), `friday translate es en "hola"` translates on this computer, and `friday translate set es en` adds "Translate offline" to the quick actions for a selection (Super+Alt+Y): the translation is copied and shown. Nothing is sent, and FRIDAY bundles no language models. `friday translate off` takes the menu entry away; switch: `friday feature offline-translate off`.

## The launcher

Click the grid in the bar. Type to find an app, one of FRIDAY's quick commands
(mute, do not disturb, timer, battery, Wi-Fi and Bluetooth, settings, the tour) or a file
by name (needs `fd`; files are looked up on this computer). Arrows move, Enter opens.
The last row, "Ask FRIDAY", is the only one that asks the AI: typing alone sends nothing.

## The desktop

FRIDAY OS has its own keymap (Super+K lists it), Super+L locks (with face unlock
after `friday face setup`, below), and Super+Alt+G switches game mode. `friday doctor`
checks that everything is running; `friday report` writes a redacted bug report.
FRIDAY OS's default look is the aperture bar: a ring at the top centre whose blades are your workspaces, over chamfered glass cards for answers and drawers. The ring's edge shows what FRIDAY is doing (listening, thinking, acting, waiting for your OK, error, private mode); `friday feature living-aperture off` leaves it showing only the workspaces. `friday shell style` lists the 14 looks and `friday shell style <name>` switches (for example `lean`); `friday theme` (`list`, `set <name>`, `apply`) carries the palette to the terminal, btop and the pickers.
In the default aperture look, the desktop CPU and memory rings (`friday shell system-widget on`) are drawn as iris blades that open with load, shut at idle and wide open when busy (`friday feature blade-gauges off` for plain rings).
`friday feature motion off` makes FRIDAY Shell change at once, with no sliding,
springing or pulsing; `friday.nomotion` on the installer's boot line keeps its
waiting screen still too.
In the aperture look the answer card and the drawers unfold from the ring at the top centre in a short scale and fade; `friday feature card-unfold off` keeps their plain motion.
In the aperture bar's workspace ring (Hyprland), Shift+click a blade sends the window in front to that workspace and stays where you are; Ctrl+Shift+click sends it and goes with it. Hover the ring for the reminder. `friday feature blade-move off` keeps a click to plain switching.

## FRIDAY Pop and the wallpaper packs (optional, Linux, Hyprland)

`friday look desktop pop` switches to FRIDAY Pop, a copy of Blapples' [SekaiPop](https://github.com/Blapples/SekaiPop) Quickshell desktop (GPL-3.0): keycap blocks, a phone-shaped quick panel and settings, an equalizer, an edit-desktop mode. `friday look desktop friday` (or `material`) goes back; FRIDAY Shell stays the default and the choice is kept across restarts. `friday feature pop-look off` makes the command refuse. FRIDAY runs inside it: the ask box and answer card (with Copy, Type it, Follow up, That was wrong), approval cards, the listening ring, captions, the tour, a FRIDAY key on its bar that shows private mode and panic, an "Ask FRIDAY" row in its launcher, and the desktop pet (the same pet as FRIDAY Material's, in its own small window; it does not have the newer pet features of FRIDAY Shell: waiting approvals, drops, progress, the ring menu, the bubble and the growing pet). `friday lock` is the only lock screen (its own never engages; it needs hyprlock). Everything that talks to a web service starts off (weather, lyrics, Wallhaven, plugin lists, Discord voice, web suggestions, the update check); each is under its Settings > General > Network switch.

Its own default wallpaper is fan art and is not shipped; it starts on FRIDAY's wallpaper. `friday look pop wallpapers fetch` downloads upstream's (pinned to a commit and checked against a sha256, onto this computer only). `friday wallpaper pack list|add|remove` and `friday wallpaper get <pack>/<name>` download FRIDAY's own CC0 wallpapers, or (anime, girl, manga) pictures that belong to their artists from a pinned commit; each file is checked against a sha256 and nothing is fetched until you turn `wallpaper-packs` on (`friday feature wallpaper-packs on`) and ask at a terminal.

## The suzuha look (optional, Linux, niri)

`friday look suzuha install` sets up [suzuha](https://github.com/MystiaFin/suzuha), MystiaFin's own niri shell (built on the same author's [amane](https://github.com/MystiaFin/amane) framework, MIT), as a look you can try. FRIDAY Shell on Hyprland stays the default and nothing here is on until you turn it on: `friday feature suzuha-look on`.

**suzuha has no licence (all rights reserved) and its author takes no pull requests, so FRIDAY ships none of it.** The command downloads both repositories from github.com onto your computer only, at the exact commits FRIDAY pins (it checks, and refuses anything else), builds amane with cargo and suzuha with `amane compile`, and Rust's cargo downloads its crates from crates.io. It asks first, at a terminal, and says what will be downloaded (about 30 MB) and what the build costs (about 2 GB of disk, about 5 minutes on 4 cores); nothing changes until you type `yes`. It never runs from a script or a key.

- `friday look suzuha status`: the pin, whether it is built, whether niri is installed, the credit and the licence.
- `friday look suzuha install`: the above. suzuha goes in `~/.config/amane`, amane's source and binary in `~/.local/share/friday/suzuha`, and FRIDAY's own niri config and a marker in `~/.config/friday/suzuha`. A `~/.config/amane` that FRIDAY did not make is never touched: the command stops, and so does `remove`. If the build stops (a missing library, a compile error), the downloads are kept: fix the cause and run `install` again to build from them.
- `friday look suzuha update`: only to a newer pin that FRIDAY itself has set, never to "latest", and only when you have not changed the clone.
- `friday look suzuha remove`: asks, then deletes only what FRIDAY made (and not a clone that has moved on from the commit FRIDAY downloaded). amane's own build cache, `~/.cache/amane`, is amane's and is left; delete it yourself if you want the space (a few GB).
- `friday look suzuha session`: runs niri with FRIDAY's config (from a TTY, or nested in another desktop to try it). Your own `~/.config/niri/config.kdl` is never read or changed. FRIDAY's config has FRIDAY's keys as on Hyprland (Super+Y, Super+Alt+Y, Super+Ctrl+Y, Super+Ctrl+Esc, Super+Ctrl+Shift+Esc), `friday lock` on Super+Ctrl+L, starts suzuha's `amane run`, and binds suzuha's launcher (Super+Space), wallpapers (Super+Shift+W), utility panel (Super+N) and control center (Super+Shift+C) through its own `amane ipc call`.
- `friday look desktop suzuha`: from inside a niri session, FRIDAY Shell gives way and suzuha starts, live. Outside niri it says what is missing (niri is `sudo pacman -S niri`; this session is not niri) and stops. `friday look suzuha rollback` goes back to the look you had.

niri is needed (FRIDAY OS's own desktop is Hyprland): FRIDAY tells you if it is missing and does not pretend.

**One lock screen:** FRIDAY's. The niri config binds `friday lock` and does not bind suzuha's own lock. suzuha also has a lock screen of its own that listens to logind: anything that asks logind to lock (`loginctl lock-session`, an idle daemon such as FRIDAY OS's hypridle, which runs exactly that) brings it up too. In suzuha's code that listener is always on (it is not a setting), so FRIDAY cannot turn it off without editing suzuha, which it never does. niri grants one session lock at a time, so if both ask, one is shown and the other is refused; which one wins was not tested. FRIDAY's own lock is the one FRIDAY binds and starts, and FRIDAY's niri config starts no idle daemon, so nothing here makes both ask unless you run an idle daemon yourself that calls `loginctl lock-session`.

**FRIDAY beside it:** FRIDAY Shell is not running under suzuha, so FRIDAY's answers and its Run / Cancel approvals arrive as desktop notifications with buttons (the same path FRIDAY uses on any desktop without its own shell). FRIDAY has no small panel for niri outside FRIDAY Shell, so notifications are the route. In a test VM suzuha showed such a notification with its Run and Cancel buttons (pressing them was not tested). suzuha takes over notifications only if no other notification server is running when it starts, which `friday look desktop suzuha` arranges by stopping FRIDAY Shell first.

## Wallpaper engines

On FRIDAY OS, `swaybg` draws the desktop wallpaper by default (`friday wallpaper`). You can switch to [skwd-wall](https://github.com/liixini/skwd-wall) (MIT), an optional animated/interactive wallpaper engine: it is a beta packaged on the AUR (`skwd-wall-v2-bin` and `skwd-lens-bin`; install with `yay -S skwd-wall-v2-bin skwd-lens-bin` or choose it in the installer) and runs unmodified via `skwd-walld.service`.

- Switch engines with `friday wallpaper engine skwd` or `friday wallpaper engine swaybg` (`friday wallpaper engine status` shows the current engine and whether the skwd programs and service are installed).
- With the `skwd` engine active, `friday wallpaper pick` (or Super+Alt+W) opens `skwd-wall-v2` to pick a wallpaper; with `swaybg`, `friday shell wallpaper` (Super+Ctrl+T) or `friday wallpaper <image>` sets it.
- The lock screen (`friday lock`, hyprlock) always uses FRIDAY's static wallpaper in `shell.json`, whichever engine draws the desktop.
- `skwd-wall` can browse and fetch wallpapers from Wallhaven and Steam, only when you open those tabs yourself in its UI; FRIDAY never makes those requests and `friday sent` (FRIDAY's network log) does not see them.
- `friday feature skwd-wall off` turns the skwd-wall integration off and forces the `swaybg` engine.

## App bundles

`friday bundles` installs apps for a kind of work in one go: developer
(Neovim, VS Code's open-source build, Zed, Claude Code, git tools), gaming
(Steam, Lutris, Wine, GameMode), productivity (LibreOffice, Obsidian,
Thunderbird) or creative (GIMP, Inkscape, Krita, Blender, Kdenlive, OBS).
Apps come from the Arch repos where they're there, and from the AUR (built as
you, never as root) where they're not. One that fails never stops the rest;
the end says what didn't install and how to try again, and a notification says
it's done. Gaming turns on Arch's 32-bit `multilib` repo, which Steam needs.
`friday bundles list` shows what's in each. The first-login tour offers them;
`friday feature app-bundles off` takes that step out.

## Face unlock

The lock screen can know your face. The first-login tour offers it when the
computer has a camera; any time later, run `friday face setup` in a terminal.

1. It says what it will do and asks before starting.
2. If Gaze isn't installed yet, it installs it (`gaze-bin`, built from the AUR
   on this computer), which asks for your password.
3. Gaze learns your face: look at the camera and follow its prompts.
4. It turns face unlock on for the lock screen. Then it asks whether to use
   your face for `sudo` and password prompts too; say no if you're unsure.
5. Press Super+L and look at the camera to try it. Typing your password always
   works too, so a failed look never locks you out.

Your face is checked on this computer; no picture is sent anywhere. An
ordinary webcam can be fooled by a photo more easily than a laptop's infrared
camera, so keep it to the lock screen on a shared or mobile machine.
`friday face status` says what's on; `friday face remove` turns it all off
(Gaze stays installed: `gaze uninstall` removes it).

On Windows, face unlock is Windows Hello: Settings → Accounts → Sign-in
options.

## System helper

FRIDAY can update the system, install, or remove packages, but only if you
turn this on: `friday helper enable`. Even with it on, every action still asks
for your approval in a system prompt before anything changes.
Check whether it is on with `friday helper status`, or turn it off anytime with
`friday helper disable`.

## Standing tasks

Ask for something to happen again and again: `friday ask "every morning at 8 tell me the weather"`, `"every weekday at 9 summarize my unread notes"`, `"when my battery drops below 20% tell me"`. FRIDAY runs each one the way it runs your own ask, so the same rules apply: nothing is sent that a normal ask wouldn't send, and anything that deletes or sends stops and asks you first (you'll see the usual confirmation). Answers arrive as a notification and in `friday answers`. To keep them quiet at night, `friday tasks quiet 22-7` (Windows: Settings → Tasks, "Quiet at night"): tasks that repeat wait until the quiet hours end and catch up then, while reminders and battery alerts still come. At most 50 task runs happen in a day (`friday tasks limit <n>` changes that), so a task gone wrong can't use up your AI provider's day. A task that fails without getting as far as an answer (FRIDAY couldn't start it, it crashed, or it ran 10 minutes and was stopped) still tells you, with a notification that stays until you close it (`friday feature task-failure-alerts off` turns that off); a task that ran to the end tells you its answer, or why it couldn't answer, as before.

The FRIDAY drawer lists them (up to four) with pause/resume and delete buttons. `friday tasks` lists them all; `friday tasks pause t1`, `resume t1` and `delete t1` change one. A morning task missed while the computer was off still runs if it's less than six hours late. Up to 20 tasks, at least 5 minutes apart. `FRIDAY_STANDING_TASKS=0` turns them off.

On Windows, ask the same way with Win+Y. When a task is due, its answer opens like any other answer, while FRIDAY is running. Settings → Tasks lists them with Pause/Resume and Delete.

## Decisions, and where you stopped

FRIDAY keeps a small, append-only journal of the decisions you make for a project, on this computer only (Linux; Windows does not have the commands yet).

- `friday decisions remember "Use SQLite for the index"` saves one for the project you are in. Pass `--project <folder>` from anywhere else, and `--supersedes d-2` to replace an earlier decision (nothing is replaced unless you say so). It shows any active decision that looks related, but never changes one by itself.
- `friday decisions list` shows the active ones with their age; `--all` includes the replaced and revoked. `friday decisions revoke d-3` retires one.
- Saving a decision creates no task and lets FRIDAY do nothing: it is a note for you and for later questions. If the folder is not a project FRIDAY knows, or is ambiguous, the command says so and saves nothing. The switch is `decisions`.

`friday project view` answers "where did we stop?" for a project: the git branch and uncommitted files, saved workspaces, your active decisions, unfinished coding-agent runs and tasks, and the last ask, each with where it came from and how old it is. Anything older than 14 days is marked stale, and a source with nothing recorded says so instead of being left out.

When you ask "continue where we stopped" from a project, FRIDAY's answer starts from the same facts: the project's confirmed decisions (up to five) and its open work, with their age. Nothing of this is added in private mode, or with `decisions` off, and another project's decisions never mix in.

**The decision card.** When you type something that clearly states a decision ("we'll go with Postgres") in a project FRIDAY knows, it may offer "Remember this decision?" with Accept and Dismiss. It never saves without you accepting. It offers at most one card a session, waits an hour between cards, never offers one you dismissed again, stays quiet in private mode and in quiet mode, and ignores questions, maybes, quoted text and plain requests such as "add Fedora to the milestone". `friday decisions suggest "<text>"` shows what it would offer without recording anything. The switch is `decision-cards`.

## Coding agents

FRIDAY can hand work to a coding agent and follow it for you. Ask with the agent's name and a folder, for example `friday ask "have opencode add a README to ~/code/site"` or `"ask agy to fix the failing tests in ~/code/app"`. FRIDAY writes the task for the agent, starts it in that folder, and returns straight away; you get a notification when it's done. Without a folder, it uses the last one that agent worked in, and the ask box says which before you press Enter: on Windows a chip under the field ("opencode works in ~\code\site"; click it to pick another folder an agent has worked in), on Linux the box's hint names the newest run's folder. To add to what it just did, say so: "tell opencode to also add tests" or "tell the agent to use tabs". A follow-up goes on in the same agent session, so the agent remembers what it did, when the run before ended in the last 15 minutes (otherwise it starts a new session in the same folder, and says so). Sent while the agent is still working, it waits for that run to finish. If the agent no longer has the session, the run starts fresh and its summary says "Started fresh". `friday feature agent-resume off` makes every follow-up a new session. To have FRIDAY check an agent's work, turn on `friday agents check on` (Windows: Settings → Agents, "Check an agent's work"): when an agent says it's done, FRIDAY runs the project's own tests (`cargo test`, `npm test`, `go test`, `pytest` or `make test`, whichever the folder has) at low priority for up to ten minutes, without your keys in its environment, and the summary and notification say what they showed; failing tests make the run a failure, whatever the agent said. It's off by default because the tests run code the agent just wrote. To keep an agent's changes apart until you've seen them, turn on `friday agents worktree on` (Windows: Settings → Agents, "Keep an agent's changes apart"): in a git folder each run then works on its own branch, in a copy in FRIDAY's state folder (a follow-up goes on in the same copy), and your folder stays as it was. `friday agents accept <id>` brings the changes in, staged for you to look over and commit; `friday agents discard <id>` drops them (Windows: the buttons under the run in Settings → Agents). It works with opencode, agy (Antigravity), Claude Code and Codex, whichever is installed and signed in (Codex through its ACP adapter: `npm i -g @agentclientprotocol/codex-acp`; FRIDAY puts each Codex session in its Read-only mode, so every edit and every command beyond plain reads asks, and stops it if it leaves that mode; since plain reads don't ask, Codex runs only in FRIDAY's sandbox, which hides your keys and the other agents' sign-ins: `friday agents sandbox on`, Linux for now); for Claude Code say "Claude Code", or name a folder ("ask claude to fix the build in ~/code/app"), since "claude" alone may just mean the model. A Claude Code run counts against your Claude plan, and permissions you've already allowed in your own Claude Code settings still apply without asking FRIDAY. Copies of runs that ended more than 14 days ago can be cleared at once: `friday agents tidy` lists them, `friday agents tidy --yes` drops them (their changes go), and `--days N` picks another age; a run still going, or one ended recently, keeps its copy.

While the agent works, FRIDAY answers its approvals for you, by fixed rules rather than by an AI's judgement. Text the agent reads (a README, a web page) can't talk FRIDAY into anything. FRIDAY approves:

- reading and searching inside the folder, except files that look like secrets;
- editing files inside the folder, except `.git`, files that look like secrets (`.env`, keys, certificates), files that decide what a build or test runs (`package.json`, `Makefile`, `build.rs`, `Cargo.toml`, `.cargo/`, `conftest.py`, `pyproject.toml`, CI workflows, git hooks), files git ignores (`node_modules`, `target`) and `.gitignore`, `.gitattributes` or `.gitmodules`, which decide what git shows as changed;
- read-only commands, such as `git status`, `git diff` and `ls`;
- builds and tests, such as `cargo test` and `npm test`, while git shows no uncommitted change in the folder.

A build or test runs the project's own code, so once the folder has changes nobody has committed (the agent's edits, or yours), each build or test comes to you first: a tricked agent could otherwise write harmful code into a test and run it. A folder that isn't a git repository always asks.

Anything else waits for you with a notification: deleting or moving files, `git commit` or `git push`, installing packages, fetching from the web, anything outside the folder (links that point out of it included), and any command it doesn't recognise. Answer with `friday agents allow <id>` or `friday agents deny <id>`. A step nobody answers in 30 minutes is refused. With a phone paired through FRIDAY Mobile and "Answer my questions" on there, the same step is asked on the phone too (who, why and the command, cut at 300 characters): its Yes takes the phone's fingerprint or screen lock, the first answer from the desk or the phone counts, and the phone's question goes away once you answer here (`friday feature agent-holds-phone off` keeps it at the desk). Agent sessions you start yourself still ask in their own terminal. FRIDAY only ever allows a step once; it never tells an agent to "always allow". When the agent asks a question your request already answers, FRIDAY answers it, up to three times a run. Any other question comes to you as a notification; answer with `friday agents reply <id> "your answer"`, and the agent carries on.

The card lists its choices (Deny first, Allow, Something else), marks the recommended one (never Allow for spending, sending, deleting or installing), and says why and what happens if you ignore it (it is denied). When the screen is locked it shows only "FRIDAY needs your OK" and the kind of action, no paths or commands. `friday feature question-card off` keeps the old plain text.

FRIDAY does the same in agent sessions you start yourself, with the session's folder as the project. Sessions in your home folder, or near the top of the disk, get nothing approved.

- **Claude Code:** before it shows you a permission prompt, it asks FRIDAY, which approves the step if the rules allow it. Anything else shows in your terminal as usual, and FRIDAY sends a notification. It never sees sessions that don't ask for permission (bypass mode).
- **agy:** before each step, it asks FRIDAY. A step the rules don't allow waits for you, even when agy is set to go ahead on its own: answer it with `friday agents allow <id>` or `deny <id>` (on Windows, the tray's prompt). No answer in 5 minutes means no. Unattended runs (`agy -p`) aren't held, since nobody is there to answer; agy decides those as it would without FRIDAY.
- **opencode:** FRIDAY follows opencode's background service and answers the routine permissions it asks for; the rest wait in opencode's own prompt, with a notification.

FRIDAY never changes Claude Code's or agy's settings by itself. Hooks are off until you run `friday agents hooks on`, which adds FRIDAY's entry to Claude Code's settings (`~/.claude/settings.json`) and agy's hooks (`~/.gemini/config/hooks.json`), leaving everything else in those files as it was; `friday agents hooks off` takes it out of all three. It refuses to point the hook at a development build (a `friday-ctl` inside a cargo `target/` folder) unless you add `--allow-dev-build`; the hook should point to the installed program.

**Spending allowance (off by default).** Spending money or signing up for anything always asks. If you want, `friday spending on` lets FRIDAY pay without asking for one kind of thing only: a one-off purchase whose amount it knows, inside both limits you set (`friday spending limit task 20`, `friday spending limit month 100`, `friday spending currency USD`). Over a limit, an unknown amount, another currency, signing up, a new account, a subscription or any recurring charge, a free trial that needs a card, and cancelling all still ask, with the allowance on or off. Private mode and `friday ask-all` always ask, and `friday panic on` turns the allowance off until you turn it on again. Every payment is written to `friday ledger` and the daily report (amount, who, why, task, time, receipt); `friday spending status` shows the limits, what is spent this month (from that ledger) and what is left. `friday spending off` is instant. What it cannot do yet: no payment service is connected, so nothing is ever really paid for you: a purchase inside your allowance still comes back to you to complete. It reads a purchase only from a `stripe`, `paypal` or `venmo` command a step wants to run, and a payment you approve yourself is not counted in the month total. The first payment to a payee FRIDAY has not paid before always asks, even inside your limits: the card shows the exact payee and amount, and it is a single use. After you approve it, later one-off payments to that same payee are covered by your limits. A payee is told apart by its merchant id, its domain (`https://www.Acme.com/pay` and `acme.com` are the same payee; `acme-pay.com` and a look-alike spelling are new ones) or its IBAN-like account number, and a name by its words in lower case. A payment that names no payee, or whose payee holds a card number, always asks and is never remembered. The list is kept on this computer (`spending-payees` in the state folder) and only your own yes and `friday spending payees` at a terminal change it: `friday spending payees` lists it, `payees forget <text>` or `payees clear` empties it (refused for an agent or a pipe). There is no `friday forget spending` yet; the list is not wiped by `friday forget`. A payment you approve is remembered when you say yes, before it is known whether it went through. Currencies without cents (such as JPY) always ask. FRIDAY never stores or logs card numbers, bank details or payment tokens.

**Agent firewall.** Some steps come back to you even when an agent runs on its own (Claude Code's bypass or auto modes, agy's always-proceed or `agy -p`). By default that is only what FRIDAY never runs (destructive commands) and anything that reads or sends keys and passwords (`~/.ssh`, `~/.aws`, `~/.gnupg`, keyrings, `.git-credentials`) or edits FRIDAY's own allow list. The strict mode (`friday feature agent-firewall-strict on`, off by default) also holds: a script piped from the internet into a shell (`curl … | sh`, but not `curl … | python3 -c "json.load(sys.stdin)"`), a command run as another user (sudo, doas, pkexec), and changes to what runs at login or what an agent may do (shell start-up files, autostart, crontab, `.claude/settings*.json`, opencode's config). Writing to `/dev/null` (`2>/dev/null`) and an interpreter that only reads (`python3 -c "…json.load(open(p))"`) don't count as changing a file. Where Claude Code would show a prompt it asks you; where nobody would see one, the step is refused with a short message telling the agent to stop and tell you.

Every held step is recorded in `agents/held.jsonl` in FRIDAY's state folder (secrets masked). To let one through:

- `friday agents allow` lets the latest held step through once: the same command in the same folder, within 10 minutes. Tell the agent to run it again.
- `friday agents allow --always` adds the exact command to `~/.config/friday/agents-allow.list`; with `--prefix`, its first two words and `*` (`sudo apt *`, which never covers a command that chains or redirects). The file is one rule per line, `#` for comments, and you can edit it by hand. A `.friday/agents-allow.list` inside a project works the same for that project.
- `friday agents allow --list` shows the rules and `friday agents allow --remove <n>` removes one.

`friday agents held` lists the last 20 held steps (secrets masked; `--json` for programs). Only the newest can be let through. **Settings → Agents** (FRIDAY Shell and Windows) shows the same: the firewall and strict switches, the hooks switch (turning it on says first that it edits Claude Code's and agy's settings files), the held steps with Allow once and Always allow, and the always-allowed rules with Remove. The page loads when it opens and after each button; it never polls. What FRIDAY never runs can't be allowed, and a step that touches keys can only be allowed by its exact command. `friday agents test "<command>"` says what FRIDAY would do with a command, without running it. Switches: `friday feature agent-firewall off` turns the whole firewall off (the usual rules still never approve these for you).

On Windows, a step or question that waits for you opens a small FRIDAY window with Allow and Deny (or a box for your reply), and a finished run shows a notification from the tray. Settings → Agents lists recent runs and has the switches for agent runs and for approvals in your own Claude Code sessions.

**Your own instructions for an agent:** write them in `~/.config/friday/agents/<agent>.md` (`opencode.md`, `agy.md` or `claude.md`; on Windows `%APPDATA%\friday\agents\`), for example "use tabs, never touch vendor/". FRIDAY puts them in front of the task whenever that agent starts a new session, never writes the file itself, and never lets it change what it approves. The file sits outside any project folder, so an agent that tries to edit it has to ask you first. No file, no instructions.

`friday agents` lists the runs and `friday agents show <id>` reports one: what you asked, what the agent said, and every step approved by FRIDAY, approved by you, or refused. `friday agents off` stops FRIDAY from starting agents (`FRIDAY_AGENTS=0`).

## Behind a proxy

`friday proxy set http://proxy.example.com:8080` makes FRIDAY's own requests (AI providers, web search, updates, page reads) go through that proxy; `socks5://` and `https://` URLs work too. It writes `HTTPS_PROXY` (and `NO_PROXY=localhost,127.0.0.1,::1` if you have none) to `friday.env`, which only you can read, and restarts FRIDAY. `friday proxy` shows the host only: a `user:password@` part is masked as `***`. `friday proxy off` removes it. On Windows, the same is the Proxy box on Settings, General. It covers FRIDAY, not your browser or other programs.

## Questions about FRIDAY

Ask FRIDAY about itself, for example "how do I ask FRIDAY about my screen?" or "which hotkey asks about selected text?". A question that names FRIDAY, a hotkey or a shortcut gets the matching part of this guide, the copy installed with your version, and the answer says so ("FRIDAY guide: The three keys"). Nothing extra is sent beyond that excerpt. `friday feature self-docs off` (Windows: Settings → General → Features) turns it off.

## Updates

On Windows, FRIDAY checks a new version before it replaces anything. It downloads the update, checks its signature and checksum, unpacks it into a temporary folder without installing it, and runs a short test of the unpacked programs there (the versions agree, FRIDAY starts, a saved note comes back, a risky step still asks). If a test fails, the update is not installed, your current FRIDAY is left untouched, and Settings says which test failed in one sentence. If the test itself cannot run, the update goes ahead and the usual health check and rollback still apply. The switch is `staged-update-check`.

When no model answers, FRIDAY stops trying further providers after about 20 seconds for each model step (a question can take two) instead of trying every provider in turn, skips providers that just failed until their cool-down ends (it honours a provider's "try again in N seconds"), and says plainly that none could answer. `friday feature fast-fail-chain off` restores the old behaviour.

## Troubleshooting

Tell FRIDAY what's wrong, for example `friday ask "my wifi keeps dropping"`, `"why is my disk full"` or `"troubleshoot my sound"`. FRIDAY looks before it answers: it runs diagnostic commands that only read, such as `nmcli device status`, `journalctl -b -p err`, `df -h` and `wpctl status` (on Windows: `ipconfig`, `Get-NetAdapter`, `Test-NetConnection`). It reads what they print and answers with what it found, in up to four rounds.

A fixed list decides which commands may run, not the AI. Each command may only take the options on its list, so ones that print secrets (saved Wi-Fi passwords, a process's environment) or read a file they're given are refused too. Nothing that changes your system runs here: no restarts, no installs, no `sudo`, no reading your files or keys. When the fix needs such a command, FRIDAY tells you what it is so you can run it yourself, or say `friday ask "run <command>"`, which asks you first. Command output has secrets masked before it goes to your AI provider. `FRIDAY_DIAGNOSE=0` turns troubleshooting off.

A FRIDAY key that does nothing, or does something else too, is often bound twice. `friday doctor` warns when another Hyprland bind has one of FRIDAY's keys, and `friday keys conflicts` names what else it runs (switch: `friday feature key-check off`). On Windows the tray already falls back to another key when one is taken, such as Ctrl+Alt+Y for Win+Y.

## Your phone (FRIDAY Mobile)

The installer offers pairing at first login unless you untick it (the "What may FRIDAY do?" step). FRIDAY OS installs [FRIDAY Mobile](https://github.com/sreevarshan-xenoz/friday-mobile), FRIDAY's phone app, which shows this computer on your Android phone and lets the phone act as its screen, keyboard and remote. It stays off until you turn it on: `friday phone on` asks first, starts it in your session and prints a PIN to enter in the FRIDAY Mobile app on the phone (`friday-mobile-…-android-arm64.apk` from its releases); `friday phone off` stops it and `friday phone status` says where it stands.

Once a phone is paired and has "Answer my questions" turned on (its Devices page; it is off by default), FRIDAY's questions before it does anything that deletes or sends also go to the phone as a notification. Answer on either one: the first answer wins. No on the phone is one tap; Yes needs the phone's fingerprint or screen lock, so a phone without one can only say No. With no phone set up, nothing changes.

To ask FRIDAY from the phone, add a deck button in FRIDAY Mobile's Settings ("Deck buttons"): a label like "Ask FRIDAY" that presses `super+y`. A tap on the phone opens FRIDAY's ask box on the computer, as if you had pressed the key.

With a phone paired in FRIDAY Mobile, the desktop pet shows on the phone's home screen with its mood, one fixed line and a Pet button (`friday feature phone-pet off` hides it; it is always hidden in private mode).

Under a computer's menu on the phone, **What FRIDAY did** lists the latest things FRIDAY did on its own (secrets masked, 120 characters per line) and offers **Undo** for file writes that still have a kept copy; hard-stop actions are never undone from the phone (`friday feature phone-undo-feed off` turns it off).

When your paired phone reconnects after 15 minutes or more apart, the while-you-were-away card also counts how many things FRIDAY did on its own since you left (counts only, no action text; tapping opens **What FRIDAY did**; `friday feature arrive-card off` turns that count off).

While linked, the computer reports how many coding agents are running (counts only; no titles, windows, or paths): when the link drops for 60 seconds after being up, the phone shows one quiet dismissable card per leave if agents are still running, cleared when the link returns (`friday feature walk-away-card off` turns the report off).

## AI companion (optional, Linux)

`friday companion` is an optional, default-off add-on (`friday feature ai-companion on`) that lets you install and run opt-in desktop companions under `~/.local/share/friday/<name>`. They run in your terminal on demand and may run even when FRIDAY's private mode is on; FRIDAY never starts them from the daemon or at login.

| Name | What it is | Size | Licence | Online or local | Notes |
|---|---|---|---|---|---|
| `riko` (default) | [Riko](https://github.com/rayenfeng/riko_project), push-to-talk voice companion with a VRM avatar in the browser | source tarball + `uv` deps | MIT | online (OpenAI, and Fish Audio unless a local voice is set up) using your keys in `~/.local/share/friday/riko/.env` | needs [`uv`](https://docs.astral.sh/uv/); FRIDAY never reads, prints, copies, or logs `.env` |
| `airi` | [Project AIRI](https://github.com/moeru-ai/airi), desktop AI companion | ~583 MB (`v0.15.4` AppImage) | MIT | may use online services | needs FUSE for AppImages; it may update itself; the pin only covers what friday downloaded |
| `utsuwa` | [Utsuwa](https://github.com/JuiceBoxxGames/utsuwa), desktop AI companion | ~153 MB (`v0.22.0` AppImage) | AGPL-3.0 | may use online services | needs FUSE for AppImages; it may update itself; the pin only covers what friday downloaded |
| `vtuber` | [Open-LLM-VTuber](https://github.com/Open-LLM-VTuber/Open-LLM-VTuber) | docs link only (not downloaded) | see upstream (frontend forbids repackaging) | online or local per upstream setup | `friday companion install vtuber` only prints the upstream link (`uv sync` per its README); FRIDAY does not install, run, or update it |

Usage: `friday companion [install|start|stop|remove|status] [riko|airi|utsuwa|vtuber]` (the name defaults to `riko`; `friday companion status` with no name lists all four). Run `friday companion install <name>` to fetch the pinned, checksum-verified build, `friday companion start <name>` to run it in the foreground, `friday companion stop <name>` to stop only its recorded PID, and `friday companion remove <name>` to delete its folder; `friday feature ai-companion off` turns the switch back off.

