# Security

FRIDAY runs on a real desktop with real consequences. Safety is a first-class
design constraint, not an afterthought.

## Permission layer

Every action that touches the outside world flows through a permission gate
before execution. **Implementation:** `PermissionEngine` inside the AgentKernel
(`services/action-runtime`, `friday-actions`) is the sole authority —
adapters never decide their own permissions. Decisions include `AllowOnce` /
`AllowAlways` / `Deny` / `Sandbox`, plus a static always-deny list aligned with
the forbidden actions below. Every dispatch also records an `AuditEntry`
(who / what / when / trace / latency / result).

The gate consults:

1. A static policy of **forbidden** actions (never allowed).
2. A per-session **allow-list** the user has approved.
3. An **explicit approval** prompt for anything not already allowed.

Dangerous operations **never** execute silently.

## Forbidden by default

FRIDAY must NEVER do any of the following without explicit, per-action approval:

- Delete user files or directories. A "delete ..." ask names one full path as the object of the sentence, refuses dot components, wildcards, system folders, the home folder and its parents (also through links) and is stopped for your yes like any `rm`; a link is removed alone.
- Format drives or partitions.
- Send emails or messages on the user's behalf.
- Transfer money or make purchases.
- Install or uninstall software.
- Modify system/security settings.
- Exfiltrate data outside the local machine.

## Secrets

- No secrets are ever committed to the repository.
- Credentials live in OS-backed secure storage or a local `.env` (git-ignored).
- API keys are passed to plugins via `PluginContext.config`, never logged.
- The logger redacts known secret fields.

## Sandboxing

- Plugins run with least privilege.
- Native integrations (C#, terminal) execute in constrained contexts where
  possible.
- Every privileged action writes an immutable audit entry (who, what, when,
  trace id).

## Auditability

The "log everything" rule (`telemetry.rs`) captures voice, planning, errors,
actions, memory, latency, models, and performance. Combined with `trace_id`,
any autonomous decision can be replayed and explained after the fact.

## What leaves this machine

Every data flow FRIDAY has that reaches another computer, from a search of this
repository for network calls (`reqwest`, `curl`, `git clone`, `HttpClient` and
the web requests of the QML shells). `friday sent` is the egress log; it holds
counts and hosts, never the words (`services/intelligence/src/egress.rs`). Every
call or batch of calls that leaves this computer for mail, chat, a forge, a
calendar or a download is one line in it, next to the questions asked of an AI
provider (what a line holds is under the table). "Not in `friday sent`" means
no code that writes to that log was found for the flow, and the reason is in
the row. A row that says "not verified" is a flow found in the code whose
detail was not read to the end. A switch is `friday feature <name> on|off`; "off by
default" rows need their own flag file too. The ISO installer (pacstrap, the
AUR) and the vendored end-4 dots are not covered.

| Destination | What is sent | When | Switch | How to see it |
|---|---|---|---|---|
| Your AI provider: OpenCode Zen's free models by default, or your own keys (Kilo, OVH, Groq, ...) | Your question with secrets masked, plus what that ask added: selected text, `[memory]` lines (the facts in `memory.md`, project notes, thoughts, lessons), earlier turns of this conversation, tool output, a page, a few facts about this computer, the app and window title when you say "this window", and a screenshot only for an ask about the screen | Each ask that no local rule answered; a second provider is also asked when the first is slow | `friday private on` (a local model only), `hedged-first-answer`, `first-send-preview` (off by default: shows the exact request the first time a host is used), `friday app-context off`, `memory-file` | `friday sent`, `friday sent --last`, `friday trace` |
| Your AI provider (`friday where`, the `ui.where` command) | Only when the question's own words don't settle which control it names: the app and window title, your question, and a list of at most 80 control names, each with the name of what it sits in (cut at 80 characters, secrets masked), as data. Never values, text fields, list items, documents, password or card fields, hidden controls, other windows or a screenshot; the model answers with an id, never a place | When you type `friday where ...` or ask "where's ..." in the ask box (that is the go-ahead for that one look); never in a private window; in private mode only a local model; nothing after `friday panic` | `show-me` (on by default: it only runs when you ask) | `friday sent` (host and size, never a name) |
| A coding-agent CLI used as an answer provider (Claude Code, Codex, Antigravity, Cline) | The question as text, run with no tools in an empty folder; never a screenshot | Only for the CLIs you connected (`friday connect`) | `FRIDAY_AGENT_CLIS` | `friday sent` |
| apisfreellm.com (no key, no named operator; it records the request's IP and reads the prompt) | A plain typed question only, never a screen, selection, clipboard or memory | On by default, as the last resort when every other model failed | `friday free-tiers off apisfreellm`, private mode | `friday sent` |
| FreeAI (freeai.com, an ad-supported free gateway; it routes each question to whichever free provider answers, some of which may train on it, and keeps your chats until you delete them) | A plain typed question only (secrets masked), never a screen, selection, clipboard, memory, page, file or spoken text; your own FreeAI token as the login. FRIDAY calls only `https://www.freeai.com/api/v1`, never its website or ad tags | Only after you paste your own token (`friday setup-ai --keep-others freeai`, which warns in red first) and run `friday free-tiers on freeai`; a limit (429, 402) moves on to the next model; never in private mode | `free-tiers`, `friday free-tiers off freeai`, private mode | `friday sent`, `friday free-tiers list` |
| Public free tiers you turn on (OpenRouter free, Groq, Cerebras, SambaNova, Cloudflare Workers AI, Gemini, NVIDIA NIM, FreeInference, your own endpoint) | Asks like any provider, including the screen and selections; with `free-tiers-everywhere` off, typed questions with nothing added | Only after `friday free-tiers on <id>` (it warns in red first) | `free-tiers`, `free-tiers-everywhere`, private mode | `friday sent`, `friday free-tiers list` |
| Free keyless models that may log and train (Kilo router, stealth models, Empero free models) | Asks like any provider | Only after `friday free-models-train yes` | `free-training-ok` | `friday sent` |
| Web search: Brave (with your key), your own SearXNG, DuckDuckGo's HTML page, Wikipedia | The typed question only, secrets masked; never selected text, the screen or memory | `friday ask --web`, "search ..." or "look up ...", or a weather, news, score or price question | `live-web` (the automatic ones), never in private mode | `friday sent` (kind `search`) |
| A web page you name in a question ("summarize https://...") | A fetch of that address by obscura, a fresh headless Chrome profile (no logins) or a plain download; the page text then goes to your AI provider as the source | When the question contains an address; nothing is read in private mode | No switch of its own found (`obscura-reader` only picks the reader) | `friday sent` |
| Pages you watch (`friday watch <url>`) | A GET of each page, with the ETag and Last-Modified of the last look; up to 20 pages, never your own network | Every interval you set (`--every 6h`) | `page-watch`, private mode | `friday sent` |
| hn.algolia.com and api.github.com (`friday research`, `friday look-into`) | Your topic, secrets masked; no model for the search itself | When you type the command; not in private mode | `research`, `research-inbox` | `friday sent` |
| The page a goal's web fetch step opens (the site itself, fetched directly first) | A plain GET of the page's address. A numeric address on this computer or your network (`127.0.0.1`, `[::1]`, `10.x.x.x`, `192.168.x.x`, `169.254.x.x`) and `localhost` are refused before any request, a name that resolves inside is refused the same way, and every redirect is checked against the same rule first; the page text is quoted to the model as data | When a goal you gave includes a web fetch step. The planner's own web step is a search, so a fetch step appears only when a plan names a page; how often that happens is not measured | Never in private mode and never after `friday panic`: the step is refused with a plain sentence before anything is sent (checked on every call, by test). No switch of its own | Not in `friday sent` |
| `r.jina.ai` (a third-party page-reader gateway) | The address of the page, in the gateway's URL (the gateway then fetches the page itself) | Only with `web-fetch-gateway` on, only after the direct fetch of that page failed or read nothing, never first, never in private mode, never for an address on this computer or your network | `web-fetch-gateway` (off by default; `friday feature web-fetch-gateway on`) | Not in `friday sent`; `friday feature web-fetch-gateway status` shows the switch |
| DuckDuckGo's HTML page (the search step of a goal's plan) | The search words, straight to DuckDuckGo (no gateway) | When a goal you gave includes a web search step; the planner adds one when the goal's words call for the web (how often in ordinary asks is not measured) | Never in private mode and never after `friday panic`: refused with a plain sentence before anything is sent (by test). No other switch of its own | Not in `friday sent` |
| A website's chat assistant (a goal step that asks ChatGPT, Gemini, Grok, Claude or Perplexity through FRIDAY's own browser profile) | The goal's words, typed into that site | Only when the goal names a web assistant (the planner's external channel) | Never in private mode and never after `friday panic`: refused with a plain sentence before the browser opens (by test). No other switch of its own | Not in `friday sent` |
| YouTube (`play <x> on youtube`: FRIDAY looks up the first video itself) | The search words, to youtube.com | When you ask to play something on YouTube and no quoted text is in the ask | Private mode: no lookup is made and the YouTube search page opens in your own browser instead, and the answer says so | `friday sent` (provider `youtube`, kind `search`) |
| riff, your music player (`friday music ...`, "play something calm", "pause the music") | Nothing leaves this computer through FRIDAY: it talks only to riff's own local socket, or on Windows its named pipe (same user only), with your own words as the search or the command. riff itself then contacts the music sources you enabled in riff | When you ask for music and riff is running; FRIDAY never starts riff (only the desktop session's login entry does, when you left `riff-autostart` on) | `riff-control`. Private mode and `friday panic` keep riff on your own files: they refuse searching or playing online music, stop riff's stream when it comes from the network (when private mode or panic turns on, best effort and only with riff running, and again at your next music command), and refuse a `next`, `skip to` or `resume` that would start an online song (`previous` can't be checked in advance: an online song it lands on plays for a moment before FRIDAY stops it; anything riff doesn't say is local counts as online); pause, stop, volume, what's playing and your own files still work. A plain music command ("play something calm", "pause", "next", "what's playing") is done by riff alone: no model is asked, so neither your words nor the song's title reach one | `friday actions` (what FRIDAY asked riff to do); riff's own settings (what riff contacted) |
| Your mail server (IMAP over TLS) | Your sign-in and read-only commands; mail text stays on this computer unless you granted `mail.egress` for a hosted model (a local model on this computer is the only other reader) | When you run `friday mail ...` or a granted step reads | `mail-integration` (off by default), `mail.read` and `mail.egress` grants | `friday sent` (kind `mail`: one line a session, the server's host and the bytes each way), `friday mail accounts` |
| Your CalDAV and CardDAV server | Your sign-in and calendar or contact requests; a write only with the grant | When you run `friday calendar ...` or `friday contacts ...` with an account connected | `calendar-write` for writes, `contacts` (off by default), grants | `friday sent` (kind `calendar`: one line a request, host and size) |
| Google Calendar and Microsoft Graph, with your own OAuth client | Read-only requests for title, time, place, id and guest count; writes only with `--write`, `calendar-write` and a grant | When you or a goal you gave ask for the calendar | `calendar-google`, `calendar-microsoft` (off by default), private mode, `friday panic` | `friday sent` (host, size, kind) |
| GitHub and GitLab, through your own `gh` and `glab` | Whatever those tools send for a read-only query; FRIDAY has no token or network code of its own here | When you run `friday forge ...` and have a grant | `forge-integration` (off by default), grants | `friday sent` (kind `forge`: one line a `gh` or `glab` run, the forge's host and the bytes that came back) |
| Slack and Discord, with a bot token you made | Read-only requests (GET) for channels you granted | Only when you run a `friday chat ... read` or `what-needs-me` | `slack-reads`, `discord-reads` (off by default), grants, private mode, `friday panic` | `friday sent` (kind `chat`: one line a request, host and size) |
| Telegram (`api.telegram.org`), your own bot, one owner chat | Long polling for your messages and plain-text replies, secrets masked | While paired and on; nothing at all when off, unpaired, in private mode or with `friday panic` on | `telegram-bridge` (off by default) | `friday sent` (host, size, kind) for each reply and typing sign; the long polls that wait for your messages carry nothing of yours and are not listed one by one |
| Hugging Face and GitHub releases: AI models, speech models, voices | Download requests for pinned files, each checked against a pinned sha256 (llama.cpp and its GGUF models, the whisper model and speech detector, sherpa-onnx engines and voices, the Moonshine and Parakeet hearing models and the sherpa-onnx recognizer program that runs them, wake-word files, speaker-label files) | Only when you run the setup command for it (`friday setup-ai local`, `friday voice setup` (the Windows "Set up talking" button runs the same), `friday voice hear setup`, `friday voice speak setup`, `friday voice wake setup sherpa`, `friday voice speakers setup`) | `wake-prefilter`, `meeting-speakers` and the others are off until set up | `friday sent` (kind `download`: the host and the size of each file) |
| Ollama's registry | `ollama pull <model>` run for you | When you pick a local model in `friday setup-ai local` or `friday private on` | Your choice of local model | `friday sent` (kind `download`, host `registry.ollama.ai`; the size when Ollama says it) |
| github.com release downloads and the Arch and AUR servers: obscura, riff (the music player), desktop companions, apps from `friday bundles`, system packages | A download request; obscura, riff and companions are checked against pinned checksums (riff then updates itself with its own signed updater, which is riff's, not FRIDAY's) | Only when you run `friday obscura install`, `friday riff install`, `friday companion install` or `friday bundles install`, and once during FRIDAY OS setup for riff unless you unticked it | `obscura-reader`, `ai-companion` (off by default) | `friday sent` (kind `download`) for obscura, riff, `llmfit`, companions and the AUR clones of `friday bundles` and `friday face setup`; not for pacman's own requests (its mirrors are pacman's, not FRIDAY's: see the package mirrors row) |
| github.com (wallpaper packs, the suzuha look) | Download requests for the files a manifest lists (read from the wallpapers repository's main branch, each file checked against the manifest's sha256; the anime, girl and manga packs come from a pinned commit of a third-party repository), or a clone of the suzuha upstream repositories | Only when you run `friday wallpaper pack add` or `friday look suzuha install` (you type yes) | `wallpaper-packs`, `suzuha-look` (off by default) | `friday sent` (kind `download`) |
| GitHub, for the encrypted backup (`friday backup github`) | An age-encrypted backup pushed to your own `friday-backup` repository; the key stays here | After you set it up, once a day | `friday backup github` (setup, status) | `friday sent` (kind `backup`, host `github.com`, the size of the encrypted file); the repository is your own |
| The package mirrors (`friday upgrade`) | pacman's usual requests | Only when you run `friday upgrade now`, or daily for FRIDAY's own packages only, from FRIDAY's repository (on by default for a new FRIDAY OS install; `friday upgrade auto off` stops it) | `friday upgrade auto on|off` | `friday upgrade status` |
| The package mirrors and registries, through a goal (the system helper's install or update, or a package manager in a terminal step you confirm: pacman, yay, paru, apt, dnf, zypper, winget, choco, scoop, pip, npm, cargo, flatpak, snap, brew) | The package manager's usual requests; a removal contacts nothing | Only after you confirm the exact step: installs, updates and these commands are hard stops that always ask. Not blocked by default in private mode or after `friday panic`; blocked when `private-blocks-installs` is on, for the commands that fetch from a mirror only | `private-blocks-installs` (off by default: with it on, private mode and panic refuse the installs and updates before they ask; builds, runs and read-only queries are not refused) | The helper's steps are in `friday actions`; not in `friday sent` (the mirrors are the package manager's, not FRIDAY's) |
| `api.github.com` (Windows tray update check) | One request for the latest release a minute after sign-in; the MSI is downloaded only if you say yes, and checked against `SHA256SUMS` | On by default on Windows. On Linux FRIDAY checks nothing: updates come from your package manager | `update-check` (Windows) | Not in `friday sent`: the tray is C# and has no writer for that log |
| Your AI provider's address (`friday doctor`, `friday check`) | An empty request to the host to see that it answers; no question | When you run the command | None | Not in `friday sent`: an empty request, nothing of yours in it |
| example.com, 1.1.1.1 and your router (`friday net`) | Two pings, one name lookup and one request, no data of yours | When you run `friday net` | `net-ladder` | Not in `friday sent`: two pings, a lookup and one request with no data of yours |
| Your paired phone (FRIDAY Mobile, over your network or tailnet) | What each phone's permissions allow: answers you send to it, approvals, the pet's mood, undo cards | Only phones you paired with a PIN, while `friday phone on` is on | `phone-send`, `phone-pet`, `phone-undo-feed`, `friday phone off`, `friday phone unpair` | `friday phone devices`. The phone app is a separate package and repository: not verified here |
| A coding agent FRIDAY starts or supervises (opencode, Claude Code, Codex, ...) | The agent sends what it reads in the folder to its own AI; FRIDAY holds no credential for it | When you start or approve an agent run; `friday private on` starts none | `friday agents hooks off` for your own sessions | Not in `friday sent`: the agent's own traffic, not FRIDAY's (FRIDAY starts it and holds no credential) |
| MCP servers you switch on | Whatever you grant a server; a remote one is reached over HTTP with server-sent events | Only for servers you added and granted | `mcp-tools`, grants | Not in `friday sent`: the MCP client crate has no writer for that log (a remote server's address and size are not recorded) |
| FRIDAY Shell | Nothing found: no web request in `packaging/linux/shell` | Never | None | Not applicable |
| FRIDAY Pop and FRIDAY Material (vendored shells; look switchable) | Weather and location, lyrics, sports, wallpaper sources, plugin lists, mail and similar widgets of the upstream shell | Pop starts with every one of them off (its `FRIDAY-CHANGES.txt`); Material has 13 defaults flipped to off and marked "FRIDAY: off by default (network)" in its `Config.qml`, and weather off in `Weather.qml`; panels you open yourself (booru, GIFs, dictionary, speed test): not verified | Each widget's own setting under Settings | Not in `friday sent`: the vendored shell makes these requests in its own process |
| skwd-wall (optional wallpaper engine) | Requests to Wallhaven and Steam | Only when you open those tabs in its own interface | `skwd-wall` | Not in `friday sent`: its own program makes them (`docs/USING.md`) |
| An HTTPS proxy, if you set one | The daemon's own requests, through it | Always, once set (`HTTPS_PROXY` in `friday.env`) | `friday proxy` | Not applicable |

### What a line in `friday sent` holds

One line per call, or per batch of calls (a mail session, a forge run, a
download), written by the same code and into the same file as the lines for AI
providers (`egress.jsonl` in the state folder, mode 0600, the newest half kept
when it passes about 1 MB). A line has:

- the **time** and **whether it worked** (`ok` or `error`, with one word for
  why: `timeout`, `free_limit` or `other`);
- the **kind**: `mail`, `chat`, `forge`, `calendar`, `download` or `backup`,
  and the service (`imap`, `slack`, `discord`, `gh`, `glab`, `caldav`,
  `google-calendar`, `huggingface`, ...);
- the **host** only, such as `mail.example.com`: never a full address, a path,
  a query, a port, a login or a token;
- the **size** in bytes each way when it is known (a `git clone` has none);
- the **switch** that allowed it (`mail-integration`, `slack-reads`,
  `forge-integration`, `calendar-google`, ...), or `setup command` for a download
  you started by typing its command.

It never has any content: no message, subject, sender or address, no channel
or event title, no repository name, no file name, no word you wrote. Nothing is
sent in private mode or with a switch off, so nothing is logged then (a call
that was refused before any request leaves no line). `friday forget sent`
clears the file; `friday report` does not include it.

Two flows stay on this computer by construction: speech in (Moonshine, Parakeet or
whisper.cpp: your recording goes to a program on this computer and is deleted
right after) and speech out (sherpa-onnx voices) both run locally, and `friday sync` writes
age-encrypted bundles to a folder you name for your own sync tool to move;
FRIDAY itself sends nothing.

### What never leaves

- **Screenshots**, without your OK for that use. Pressing the key and typing the
  question is the consent, and the daemon's `ContextGate` still enforces it.
  `screen-secret-check` keeps a screenshot back when the window shows a key or
  password. Answer-provider CLIs and the fenced public tiers never get one.
- **Secrets**, masked before any send: private keys, connection-string
  passwords, bearer tokens, `key=...` and `password=...` assignments and the
  well-known key shapes are replaced with `[secret masked]` in the question,
  memory lines, tool output and search words (`services/goal-execution/src/mask.rs`).
  It is pattern-based: a secret written as plain prose is not caught.
- **Window titles, in private mode**: a window title is content, and private
  mode never shows one to a model (even a local one): FRIDAY tells it the app
  name only, in the desktop steps, the window "this window" meant, the page in
  front, the selected text's source, a screen or point ask and what is read
  inside an app (window names left out), and the action log does not write down
  which window a step named. Screen recall is not attached to an ask, and a
  title that an older client wrote into the ask is taken out of the copy sent to
  models (the ask itself stays as it was), and a conversation's earlier turns
  replay no such title either. A title is taken out of an accessibility
  tool's error text wherever it appears, except a title of fewer than four
  characters (it would eat ordinary words), and one under eight only as a
  whole word. Every part reads private mode the
  same way and fails closed: a `friday.env` or state file that exists but can't
  be read counts as private.
- **Anything, in private mode**: answers come from a local model, no web
  search, page read, research or page watch is made, no coding agent is started,
  and mail text stays on this computer. A goal's own steps follow the same rule:
  the web search, the page fetch, the web assistant and the YouTube lookup each
  check private mode and `friday panic` on every call and refuse with a plain
  sentence ("Private mode is on, so FRIDAY didn't reach the web; nothing leaves
  this computer."); the `r.jina.ai` gateway is never used in private mode. Two
  things are not stopped by default, because they are yours: a page you ask
  FRIDAY to open opens in your own browser (the browser contacts the site,
  FRIDAY sends nothing), and a command or package install you confirm yourself
  runs as you confirmed it (installs contact the package mirrors; they are hard
  stops that always ask first). If you want nothing to leave this computer,
  installs included, turn on `private-blocks-installs` (off by default): while
  private mode or `friday panic` is on, FRIDAY then refuses to install or update
  a package, or to run a package-manager command that fetches from a mirror
  (`pacman -S`, `apt install`, `pip install`, `npm install`, `cargo install`,
  `go get` and their update and download forms), from a terminal step, before it
  asks ("Private mode is on and you asked it to block installs, so FRIDAY didn't
  install htop; nothing leaves this computer."). Ordinary builds and runs
  (`cargo build`, `go test`, `yarn build`, `npm run build`) and read-only
  queries (`pacman -Qs`, `pip list`) are not refused by this switch; they ask
  as they always did. It reads the command's text (it is not a sandbox): a
  package manager started inside another program or a script is not seen, and
  a build that fetches missing dependencies on its own is not seen either. A
  removal contacts no mirror and is not blocked.
- **Your voice**: audio is turned into text on this computer.
- **The words, in the log**: `friday sent` records counts, kinds and hosts only.
- **A typed question goes as typed.** What a public free tier gets is the
  question exactly as typed, including anything you type or paste into it
  yourself; a `[docs]` block written by hand is your own words, not FRIDAY's.
  Only the `friday` command marks an ask as typed, and never for a selection,
  the clipboard, a page, the screen, memory or spoken text. The daemon
  re-checks the shape of the one block the command may add (public
  documentation) and closes the gate on anything else.
- **Bug reports**: `friday report` writes a redacted file (home folder, login
  name and computer name masked) that you read and share yourself.
- **Telemetry**: none found. A search of the Rust, C#, QML and shell sources for
  analytics and crash-reporting libraries (Sentry, PostHog, Mixpanel,
  Amplitude, Application Insights, OpenTelemetry and similar) found none;
  `core/src/telemetry.rs` only sets up local logging. The vendored shells are
  covered in their own row above.

### Show me where and point asks

`friday where` (the `ui.where` command) and `friday ask --point` read the
names and roles of the controls of the window in front, and only that window,
from its accessibility tree (UI Automation on Windows): never a screenshot,
never the values of fields, text boxes, list items or documents, and never a
password field at all (the real sources drop it before listing, so asking for
it finds nothing and nothing is sent; a control whose name looks like a key or
card number is only compared on this computer, to say "that field looks like a
password or key"). Names are cut at 80 characters and
masked first. A private window (a password manager, a private browser window, a
bank, your own list) and `friday panic` refuse before any control is read, and
a point ask in private mode needs a local model. `friday where` answers from
the control names on this computer when its own words settle the question, and
sends nothing then; in private mode it still reads the names that way, but only
a local model may be asked about them. Anything that did go to a model is a
line in `friday sent` (host and size, never a name). The ring and the anchored
answer are drawn on this computer from a place the app reported and are never
sent. Switches: `show-me`, `point-ask`.

## Supply chain

- Target: plugins are signed; unsigned plugins rejected in release builds
  (enforcement lands with packaging / installer).
- Dependencies are pinned (`Cargo.lock`) and audited in CI as the pipeline
  hardens.
- What leaves the release build: when the maintainer adds the repository
  secret `VT_API_KEY`, `.github/workflows/virustotal.yml` sends the release's
  public files (the Windows MSI, the Linux tarball and the Arch package; not
  the ISO) to VirusTotal and links the reports at the end of the release notes.
  Those files are already public on the release; nothing else is sent, and
  without the key nothing is. VirusTotal shares uploaded files with its
  security partners, which is why only released files go.

## Status

| Control | State |
| ------- | ----- |
| PermissionEngine + always-deny list | ✅ In AgentKernel |
| Audit trail (in-memory ring) | ✅ |
| Secrets not committed | ✅ Policy |
| Plugin signing / constrained sandbox | ⏳ Packaging / hardening |

