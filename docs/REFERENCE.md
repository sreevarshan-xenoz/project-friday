# FRIDAY reference

The long version of the README: how it fits together, every key, every command, installation details and the repository layout. New here? Start with the [README](../README.md).

A standalone desktop assistant for Windows and Linux: one Rust core, a thin host per platform, installable on an existing machine. FRIDAY OS (the Arch ISO) is the reference Linux setup, not the only way in.

**The core use case:** press a key, ask about what is on screen or selected, get a useful answer or action, reliably, on both platforms.

System integration, not kernel code: UI Automation, ETW and Win32 on Windows; AT-SPI, portals, compositor IPC, eBPF, D-Bus and systemd on Linux. No kernel drivers or modules unless nothing else can do it.

| Part | Where |
|---|---|
| Core and daemon | Rust workspace (`core`, `planner`, `services/*`). `friday-linux-daemon` (`services/mobile`; shipped as `friday-daemon.exe` on Windows) runs every ask and publishes `state.json`. |
| Linux | `friday` CLI (`packaging/linux/friday`), FRIDAY Shell (`packaging/linux/shell`, Quickshell), Hyprland and niri key bindings, all in the `friday-git` Arch package (`packaging/arch`). |
| Windows | `friday-tray.exe` (`windows-tray/`, .NET 8): per-user tray app with the hotkeys, the ask box and the answer window; supervises the daemon and `windows-host/` (C#: UI Automation, Win32, screenshots). Per-user MSI in `installer/windows/`. |
| FRIDAY OS | `iso/friday/`: the reference Arch ISO. FRIDAY Shell on FRIDAY's own Hyprland configuration, or on niri. |

New here? [Using FRIDAY](USING.md) is the short tour: the keys, the answer pill and where your data goes.

**What you get**

- **Ask about your screen or selection**, with one-time consent for a screenshot; "what is on my screen" in words works too.
- **Answers out loud, made on your computer**: a CPU voice (Linnet by default, about 85 MB, pure Rust in FRIDAY; tiny voca at 50 MB is the lightest, and Kokoro, Phonon, Pocket, Kitten and Supertonic are there too), no GPU, nothing sent anywhere to speak. FRIDAY can talk you through the install, too.
- **Control apps and windows** by name on both platforms (open, focus, volume, media, desktops); anything that deletes or sends asks first.
- **"How is my computer doing?"**: a read-only look at services, errors, disk, memory and battery, in plain words.
- **Remembers your work, if you want it to**: recall of what you looked at (3 hours to 7 days, local), meeting notes as project thoughts, your own folders searchable, and encrypted sync between your machines.
- **The page you're on**, through FRIDAY's browser extension instead of a screenshot.
- **A settings app on each platform** for people who don't use a terminal ([the pages](SETTINGS-PAGES.md)), and a first-login tour (a welcome window on Windows).
- **You see what it remembers**: an answer lists the remembered facts that shaped it, each with Forget, and forgetting one removes every copy of it.
- **Tools and agents that ask first**: tools from MCP servers you switch on, and coding agents (Claude Code, Codex, opencode, Antigravity) supervised by fixed rules, each step asked before it runs.
- **Its own look**: the aperture-F mark and the Core palette (obsidian and red) across FRIDAY Shell, the Windows tray, the boot splash and the login, with the other palettes a switch away.
- **Private by default where it counts**: free models are the starting point and are labelled as such; your own key, an account you already have, or a local model are one click away; a log shows what left the machine.

## What you can count on

- **Free by default, yours when you want.** FRIDAY starts on free models with no key; a key of your own takes precedence. Free models may keep what you send them.
- **Four hard stops always ask:** spending money, sending as you, deleting or overwriting, and installing or sudo.
- **Screen capture needs your consent** each time, and a private window is never captured.
- **Private mode and `friday panic` win.** `friday private on` keeps every ask on this computer; `friday panic on` stops agents, voice, capture and routines until you turn it off.
- **You can see what left.** `friday sent` lists every request that went to an AI provider, with secrets masked first, and every mail, chat, forge, calendar and download call too: one line each with the host, the size, the time and the switch that allowed it, never any content.
- **No usage reporting.** FRIDAY sends no analytics or telemetry to anyone; its own measurements stay on your computer.
- **Upgrades back up your settings first** (`friday upgrade now` saves them, and puts the old versions back if FRIDAY or the desktop no longer starts). It does not yet merge your edits to files FRIDAY installs.
- **AGPL-3.0 with an attribution term:** the source is open, and anything that ships or serves FRIDAY keeps its credit line ([LICENSE](../LICENSE), [NOTICE](../NOTICE)).

To report a vulnerability, see [SECURITY.md](../SECURITY.md). To help, see [CONTRIBUTING.md](../CONTRIBUTING.md).

## How it fits together

```mermaid
flowchart LR
  subgraph Linux["Linux host"]
    K1["Super+Y / Super+Alt+Y / Super+Ctrl+Y<br/>(Hyprland or niri bind)"] --> CLI["friday ask<br/>(packaging/linux/friday)"]
    CLI -->|"question box"| FZ["fuzzel"]
    CLI -->|"selection"| WP["wl-paste"]
    CLI -->|"answer, Copy, Ask again"| NS["notification"]
    SH["FRIDAY Shell<br/>(Quickshell)"]
  end
  subgraph Windows["Windows host"]
    K2["Win+Y / Win+Alt+Y / Win+Ctrl+Y"] --> TR["friday-tray.exe<br/>ask box, answer window"]
    TR -->|"window, screenshot, UIA"| WH["friday-windows-host.exe"]
  end
  CLI --> CTL["friday-ctl"]
  TR --> CTL
  CTL -->|"loopback, token-gated"| D["daemon"]
  D -->|"writes"| ST[("state.json")]
  ST -->|"answer as it streams"| CTL
  ST --> SH
  D --> FAB["Inference fabric"]
  FAB --> P1["local model<br/>(llama.cpp, Ollama)"]
  FAB --> P2["your API key"]
  FAB --> P4["free: OpenCode Zen, then Kilo, then OVHcloud"]
  FAB --> P3["your connected account (optional)<br/>Claude Code, Codex, Antigravity, Cline"]
```

Both hosts talk to the same daemon through `friday-ctl`: it sends the ask over a loopback, token-gated connection and follows the answer in `state.json` (`~/.local/state/friday`, `%LOCALAPPDATA%\friday`), which FRIDAY Shell also reads for its status orb and drawer. The contracts stay narrow: the IPC and events in `specs/ipc.md` and `specs/events.md`, and `state.json`.

## What happens when you ask

```mermaid
sequenceDiagram
  autonumber
  actor You
  participant Host as friday ask / tray
  participant Ctl as friday-ctl
  participant Daemon as daemon (goal runner)
  participant Fabric as inference fabric
  You->>Host: hotkey, then type the question
  Host->>Ctl: goal --wait --stream "question + selected text"
  Ctl->>Daemon: planner.goal
  Note over Daemon: Selected text is context only:<br/>it never picks an action or reaches a command
  Daemon->>Daemon: plan: answer, read files, search the web,<br/>or run a command / write a file / open an app
  alt the plan runs a command, writes a file or opens an app
    Daemon-->>Ctl: needs_confirmation (the exact action)
    Ctl-->>Host: exit 3
    Host->>You: "FRIDAY wants to run: …"  Run / Cancel
    You->>Host: Run
    Host->>Ctl: goal --confirm "exact action" --confirm-id "card id"
    Ctl->>Daemon: planner.goal + confirm + confirm_id
    Note over Daemon: runs only if the card is FRIDAY's own, unused, under 30 minutes old<br/>and the action still matches exactly; anything else is asked again
  end
  Daemon->>Fabric: write the answer from what the tools found
  Fabric-->>Daemon: answer, streamed
  Daemon-->>Ctl: progress, then the result (state.json)
  Ctl-->>Host: the answer
  Host->>You: notification / answer window (Copy, Ask again)
```

- **Nothing runs unless you asked, and confirmed.** A command, a file write or an app launch shows the exact action first; the confirmation is good for that action and that ask only (answer it with Run, on a paired phone, or by typing "yes" or "no" in the ask box). Gathering evidence for an answer can only read.
- **Honest answers.** An answer built on nothing from this computer says "general knowledge only", and questions about this computer then say they couldn't check. Arithmetic and unit conversions are worked out locally at once. "This window" means the one in front when you pressed the key.
- **Clear failures.** No network, a provider's rate limit, a timeout or a stopped daemon each come back as one plain sentence. A command that hangs is stopped after 60 s.
- **Upgrades.** After `pacman -Syu` replaces the daemon, it restarts itself the next time it is idle.

## Screen asks

```mermaid
sequenceDiagram
  actor You
  participant Host as friday ask --screen / tray
  participant Daemon as daemon (screen ask)
  participant Gate as consent gate
  participant Cap as screen capture
  participant Model as vision model
  You->>Host: Super+Ctrl+Y (Win+Ctrl+Y), question
  Host->>Daemon: context screen --yes --ask "question"
  Daemon->>Gate: consent for this one ask
  alt no consent
    Gate-->>Daemon: refused (nothing is captured)
  else consent
    Daemon->>Cap: the focused window only<br/>(hyprctl or niri msg + grim, windows-host on Windows)
    Cap-->>Daemon: PNG
    Daemon->>Daemon: egress check, then the consent is used up
    Daemon->>Model: screenshot + question (a vision model only)
    Model-->>Daemon: answer, streamed
  end
  Daemon-->>Host: answer
```

A screen ask sends the window's own text first, read from its accessibility tree (only the window in front, secrets masked), and takes a screenshot only when the window has too few words or the provider doesn't answer the text; the answer says which it used. An area you drag out (`friday ask --region`) is read on this computer by tesseract and goes as text when it has enough. A private window (a password manager, a private browsing window, anything in `private-windows`) is never captured: with a local model set up, its text is asked about on this computer instead. A screenshot is taken only for a screen ask, of the window you were looking at (the whole screen only when there is no focused window), and only sent to a model that can see images. The daemon's background observation of the focused window reads its title and size, not its pixels (opt in with `FRIDAY_OBSERVE_PIXELS=1`). A screen ask runs beside the daemon's other work and can be cancelled.

## Which AI answers

```mermaid
flowchart TD
  A["an ask"] --> L{"local model running?"}
  L -->|yes| LM["llama.cpp / Ollama"]
  L -->|no, or it fails| K{"your own API key?<br/>friday setup-ai"}
  K -->|yes| KP["Gemini, Groq, NVIDIA NIM, Runcrate,<br/>AxForge, OpenRouter, Cerebras, OpenCode"]
  K -->|no, or it fails| Z["OpenCode Zen free models"]
  Z -->|busy or unreachable| KI["Kilo free gateway<br/>(named free models only)"]
  KI -->|busy or unreachable| C{"an account connected?<br/>friday connect"}
  C -->|yes| CP["Claude Code, Codex,<br/>Antigravity, Cline (text only)"]
```

- **Out of the box:** no key, no sign-in. OpenCode Zen's free models (also through OpenCode's own CLI when it's installed), then Kilo's free gateway, then OVHcloud's AI Endpoints (EU, no account) as fallbacks; never Kilo's unnamed "stealth" models or its auto-router.
- **A model on your computer** (the FRIDAY OS installer, or `friday setup-ai local`): FRIDAY checks the memory, GPU and disk, offers Light / Balanced / Most presets (and a GPU one with a discrete card), and says what each gets: no local AI under 2 GB, text only up to qwen3:4b, screenshots from gemma3:4b up. Ollama (Arch package) or llama.cpp (its official build, pinned and checksummed). Who answers first depends on the model (Auto): above 4B the local model does, if it answers at least 8 tokens a second here (timed at setup; `friday local-ai bench` measures again), and cloud covers what it can't; at 4B and below cloud answers first while online, so questions go to a cloud model, and the local model takes over offline or when cloud limits run out. `friday local-ai order local|cloud|auto` or FRIDAY Settings changes it; `friday private on` keeps everything on the computer.
- **A model you already have:** FRIDAY finds Ollama and llama.cpp on the computer (running or not) and the models they've already downloaded: `friday local-ai engines` lists them, `friday local-ai use <ollama|llamacpp> <model>` answers with one and downloads nothing. FRIDAY Settings (AI on Linux, Local AI on Windows) lists them with a Use button each.
- **Ollama or llama.cpp, your choice, on both:** FRIDAY Settings asks which engine runs the model. On Windows, llama.cpp is its official build (the same pinned build and models as Linux, checked against their checksums) and FRIDAY's tray runs it only while local AI is on. Downloads show how far they are (percent and GB) in Settings and `friday local-ai status`.
- **Your own key** (`friday setup-ai`, or the tray's AI provider window) comes first. `--keep-others` keeps your other keys as fallbacks; `--only` keeps just the new one.
- **Your own account** (`friday connect claude|codex|agy|cline|hermes` on Linux, **Connect an account** in the tray on Windows) is optional, and by default only a fallback when the free models can't answer: it starts the tool's app for each answer (seconds slower) and counts against your plan. `friday connect --prefer <name>` (or `FRIDAY_PREFER_ACCOUNTS=1`) uses it before the free models instead, still after your own key. It answers through that tool's own app and sign-in. FRIDAY never sees the credentials, and runs the tool with no tools of its own, in an empty folder. These are text only: a screenshot never goes to them. Hermes Agent answers with whatever provider its own setup chose (Nous Portal's free tier needs a Nous sign-in and serves one rate-limited model); its one-shot mode approves tools by itself, so FRIDAY gives it a toolset with no tools. On Windows only a native `.exe` can be used (Claude Code, Antigravity, Codex's native build); Cline is Linux-only for now.
- **Screen asks** go only to models that can see images: your vision provider, or the free ones.
- **Timeouts:** 5 s to connect, 15 s per text attempt, 45 s for a screenshot, 90 s for a connected account (it starts a whole app).
- **Weekly model check:** Free models rotate and disappear upstream without notice. A scheduled CI workflow checks the built-in free models weekly against keyless endpoints and reports catalog drift (`cargo test -p friday-intelligence -- --ignored model_check`).

> **Free models and your data.** Free models may keep what you send them (questions, selected text, screenshots) and may use it for training. For anything private, use your own key or account.

## From install to the first answer

```mermaid
flowchart LR
  subgraph ISO["FRIDAY OS installer (root, no browser)"]
    I1["disk"] --> I2["keyboard and timezone<br/>(loaded before any password)"]
    I2 --> I3["names, password,<br/>disk encryption"]
    I3 --> I4["desktop: Hyprland or niri,<br/>look"]
    I4 --> I5["AI: free models,<br/>or paste a key"]
    I5 --> I5b["optional: talk me through it,<br/>offer phone pairing"]
    I5b --> I6["install friday-git"]
  end
  subgraph Login["first login (your session)"]
    W["first-login tour"] --> W1["Connect an account<br/>(signs in in a browser)"]
    W --> W2["Choose AI provider"]
    W --> W3["Show shortcuts"]
  end
  I6 --> W
  W1 --> R["Super+Y"]
  W2 --> R
  W3 --> R
```

Signing in to Claude Code, Codex, Antigravity or Cline needs a browser and your own session, so it happens at the first login (or any time with `friday connect`), not in the installer. The installer refuses a legacy-BIOS boot before it touches the disk (FRIDAY OS uses systemd-boot, which needs UEFI).

## Hotkeys

| | Linux (Hyprland, niri) | Windows (fallback if taken) |
|---|---|---|
| Ask | `Super+Y` (`friday ask`) | `Win+Y` (`Ctrl+Alt+Y`) |
| Ask about the selection | `Super+Alt+Y` (`friday ask --selection`) | `Win+Alt+Y` (`Ctrl+Alt+Shift+Y`) |
| Paste the clipboard transformed | `Super+Alt+V` (`friday paste-as`) | not yet |
| Paste something copied earlier, or a snippet | `Super+Ctrl+V` (`friday clips pick`; `friday clips on` first) | not yet |
| Ask about the screen | `Super+Ctrl+Y` (`friday ask --screen`) | `Win+Ctrl+Y` (`Ctrl+Alt+Shift+S`) |
| Ask about an area you drag out | `friday ask --region` | tray menu, "Ask about an area…" |

`Super+Y` suggests what fits the app you're in, first in the ask box: "Summarize this page" in a browser or document viewer (it asks about the screen, so screen text or a screenshot is used only when you pick it), "Summarize this email" in a mail app, and "Explain the selected code" (or text) when something is highlighted.

In kitty (FRIDAY OS's terminal), `Super+Y` right after a command failed offers "Explain the error from: …" first: FRIDAY reads the command, its exit code and its output from kitty (its shell integration and remote control) and sends them only when you pick it. In other terminals (foot, WezTerm, Alacritty…) it works the same once your shell runs `eval "$(friday shell-hook zsh)"` (or `bash`; FRIDAY OS's `.zshrc` does): the hook keeps the last command, its folder and exit code in `$XDG_RUNTIME_DIR`, never its output. WezTerm gives FRIDAY the pane's last lines; other terminals can't, so picking it there means FRIDAY looks at that window. "Tell me when this finishes" works there too. Hyprland only, for now.

**The page you're on.** With FRIDAY's browser extension (`friday browser setup` registers its helper and says how to add it to Chromium, Chrome, Brave, Edge, Vivaldi or Firefox), Ctrl+Super+Y in a browser sends the tab's title, address, selection and text instead of a screenshot, and the answer says "Used: the page's text". The browser starts FRIDAY's helper itself and talks to it over a pipe; FRIDAY asks it through a socket only your user can open. There's no debugging port, so nothing on the network, no web page and no other user can reach it. The tab is read only when you ask, and never in a private window. `friday browser status` says whether it's connected.

**Answers from the docs on your computer.** A typed question that matches the Arch wiki (`arch-wiki-lite`), a tldr page (`tealdeer`) or a man page you named as `code` gets a short excerpt sent along, and the answer names it ("Arch wiki: Pacman"). With a local model this works offline. Nothing is looked up for selections or screenshots. FRIDAY OS installs both; elsewhere `sudo pacman -S arch-wiki-lite tealdeer` (`friday doctor` says what's missing).

**Search your own folders.** `friday folders add ~/notes` (it asks first) makes the notes (`.md`, `.txt`, `.org`, `.rst`…) and PDFs (with `pdftotext`) in that folder searchable: a question that fits gets up to two passages sent along, and the answer names the file ("File: ~/notes/router.md"). The text is indexed on this computer in `~/.cache/friday/folders.txt` (only you can read it); hidden folders, `node_modules`, `target` and folders listed in `private-windows` are skipped. `friday folders update` re-reads them, `friday folders rm` takes one off.

**Private windows.** Text from a password manager, a private or incognito browser window, or a bank or payment site goes only to the local model, asked directly (never through the daemon, so nothing can fall back to the cloud); with no local model set up, FRIDAY says so and sends nothing. Screen asks there are refused. Add your own apps or window titles, one per line, to `~/.config/friday/private-windows` (`!bank` drops a built-in one). A line `never <app or title>` keeps that window from being read at all, not even by the local model; a folder line (`~/work/clients`) makes a failed command run in that folder private too (its explanation stays local). Recall never keeps any of them. On Windows, Win+Alt+Y and Win+Ctrl+Y in such a window send nothing at all and say why; the list there is `%APPDATA%\friday\private-windows`.

**Mail and chat apps.** Text from Thunderbird, Outlook, Signal, Telegram, Discord, Slack, WhatsApp, Element, Teams and the like is mostly someone else's words, so the ask box says it goes to your AI provider before you press Enter (a question that skipped the box asks Run/Cancel first). With a local model set up, it is answered on this computer instead and nothing goes to the cloud. Add your own, one per line, to `~/.config/friday/sensitive-windows` (`!slack` drops a built-in one; on Windows `%APPDATA%\friday\sensitive-windows`, where the box warns but doesn't switch to the local model). `friday feature sensitive-warn off` turns it off.

**Watch this.** In kitty, while a command runs, Super+Y offers "Tell me when this finishes": you get a notification with its exit status when it's done. `friday watch` (or "Watch an area" in the launcher) lets you drag an area of the screen. If it's still, FRIDAY tells you when it changes; if it's busy, like a progress bar, when it stops changing. It's compared on this computer every 2 seconds, nothing is sent, and it stops after 2 hours or with `friday watch stop`.

**Show me.** Ask "where's output devices?" or "show me the yes button" in Super+Y (or run `friday show <what>`), and FRIDAY Shell draws a ring round that control in the window in front, with a label. It fades after 6 seconds. The control's position comes from the accessibility bus. When no control's name settles it, the model is shown a numbered list of the visible controls' names and answers with a number, never a place; it only gets the names, and nothing at all from a private window (see "Show me where" in USING.md; switch `show-me`). Works with GTK and Qt apps on Hyprland. Chromium shows FRIDAY only its window frame for now, so there the question is answered in words.

**What was that?** Opt-in (`friday recall on`, or Settings → Privacy): FRIDAY keeps the text of the window in front every 30 seconds, on this computer only, for 3 hours (`friday recall keep 24h` or `7d` keeps it longer). No screenshots; never password fields or private windows. Ask "what was that error…?" or "where did I see…" in Super+Y and the matching passages answer it: your local model answers when one is set up, otherwise they go to your cloud provider. A mark in the bar shows while it's on; `friday recall off` stops it and forgets everything. **Finding by meaning too** (`friday recall meaning on`, switch `recall-meaning`, off until you turn it on): the passages are ranked by words (BM25, so an exact error message ranks first) and, when it can run, by meaning, and the two lists are joined by reciprocal rank fusion. The meaning side runs only when an embedding model that you installed in your own Ollama (for example `ollama pull nomic-embed-text`; FRIDAY never downloads one, and `friday recall meaning status` says what is missing) answers on this computer, at least 2 GB of memory is available at that moment, and private mode and panic are off; otherwise recall uses words alone, exactly as before. It embeds the start of each kept window once, when you ask or when the recall watcher keeps a new look (at most 50 at a time, never on a timer of its own), and keeps only the numbers, owner-only, in `recall-vectors` beside the kept text; they go with `friday recall off`, `friday recall meaning off` and `friday memory forget` of a line that was kept. Only a loopback address is ever used, and nothing leaves the computer. `friday recall search --why <words>` shows whether each passage came from words, meaning or both, and why meaning wasn't used. Linux only: recall is not on Windows yet.

**Other AI apps can use FRIDAY.** `friday-ctl mcp` is an MCP server (over stdio) for Claude Desktop, editors and other AI apps: they can read your kept thoughts and FRIDAY's timeline, or ask FRIDAY a question. Each tool is off until you allow it: `friday mcp allow friday_thoughts` (or `friday_timeline`, `friday_ask`); `friday mcp` shows which are on, `friday mcp deny <tool>` turns one off again.

**That was wrong.** "That was wrong" on an answer (or `friday wrong [reason]`) keeps a repro to turn into a test: how you asked, who answered and how fast, what went into it and your reason. Never the question's or the answer's text. `friday wrong --list` shows them, and `friday report` includes them.

**Sync between your machines.** Off until you set it up, and only for the projects you choose: `friday sync init` gives each machine its own [age](https://age-encryption.org) key and signing key and prints a `friday sync trust …` line to run on your other machines (and theirs here); `friday sync folder <dir>` points at a folder you already sync (Syncthing, a USB stick); `friday sync project <name> on` picks a project; `friday sync now` writes this machine's bundle (that project's kept thoughts and its saved workspace), encrypted so only your trusted machines can open it and signed so they know it's yours, and takes in theirs (a bundle not signed by the trusted machine it names is skipped). Nothing is overwritten: thoughts are added once, a workspace only when this machine has none by that name. Needs `age` and `ssh-keygen` (`sudo pacman -S age openssh`).

**Routines.** After FRIDAY has done something on your desktop ("put Firefox on workspace 2 and open the volume control"), `friday routine save "my setup"` keeps the steps that changed something. `friday routine run "my setup"`, or typing "run my setup" in Super+Y, does them again with no model and nothing sent. A step that failed or that asked for confirmation (closing a window, a risky button) isn't saved or run: do those yourself. The first step that fails stops it and says which. `friday routine list` and `friday routine rm <name>` manage them. You can also teach one by doing it: `friday routine record`, then open apps, move windows and switch workspaces yourself (a notification stays up the whole time), then `friday routine stop "my setup"`. Only those steps are kept, never window titles or what you type; `friday routine edit "my setup"` opens the steps in your editor.

**Live captions.** `friday captions on` (or "Live captions" in the launcher; again to stop) puts the words of whatever the computer plays on screen, a few seconds behind, and keeps them in `~/.local/share/friday/captions/` (readable only by you). `friday captions on --mic` captions your microphone instead. It uses the voice model from `friday voice setup`, on this computer; nothing is sent. Speech is cut into pieces by loudness, so it works for talks and calls more than for music. After a meeting, `friday meeting` turns the newest notes into decisions, actions and open questions, each with the time it was said, kept as thoughts under the project in front (`friday-ctl thought list`); the local model reads the transcript when there is one, otherwise it goes to your AI provider only after you say yes.

**Hey Friday.** Opt-in (`friday wake on`, or Settings → Privacy): FRIDAY listens to the microphone for "hey Friday" (or "ok Friday") and asks what follows it, or listens for your question when you pause. The microphone is processed on this computer (the same local model); nothing is recorded or sent unless a piece begins with the phrase. A microphone mark shows in the bar while it listens. It needs voice set up, and uses some processor time whenever someone speaks near the microphone. "See you on Friday" doesn't wake it. "Hey Friday, keep listening" starts a conversation: what you say next needs no wake word and follows on from the last answer, until "stop listening", "that's all" or a minute of quiet. With answers read aloud (`friday voice speak on`), "hey Friday" while it speaks stops it and takes your new question; anything else heard while it speaks is taken for its own voice and ignored. On Windows it is the same, turned on in Settings → Voice ("Listen for “Hey Friday”", after "Set up talking"); the tray icon's tooltip says when it is listening.

With highlighted text, `Super+Alt+Y` also offers "Rewrite: fix grammar / shorter / more formal / friendlier / translate to English": the answer replaces the selection (pasted into the same window if it still has focus, never into a terminal; otherwise it's left on the clipboard), and your clipboard is put back. Hyprland only, for now.

`Super+Alt+V` (`friday paste-as`) pastes the clipboard transformed: as a bullet list, as JSON, as a Markdown table, cleaned up, shorter, more formal or translated (or type how). It pastes into the window you're in (Shift+Insert in a terminal); the clipboard keeps the original. FRIDAY OS homes from before get the key with `friday keys update`.

`Super+Ctrl+V` (`friday clips pick`) lists your snippets and the last 200 texts you copied, newest first; type to search, or `;name` for a snippet. A snippet pastes as it is; a clip pastes as it is or rewritten, like Paste as. Keeping clips is off until `friday clips on`: they stay on this computer, never from a private window, never what a password manager marks as a password or anything shaped like a token, and `friday clips off` forgets them. Save a snippet with `friday snippet add <name> [text]` (no text: the clipboard's).

The bindings ship in `packaging/linux/hyprland/friday.lua` and `packaging/linux/niri/friday.kdl`; on Windows the tray registers them, retrying the Win+ key briefly before falling back.

## Installation

### Arch Linux

```bash
cd packaging/arch && makepkg -si
systemctl --user enable --now friday-linux-daemon
friday doctor
```

The package installs the daemon, `friday-ctl`, the `friday` CLI, the systemd user service, the Hyprland and niri bindings and FRIDAY Shell. Optional: `friday setup-ai` for a key, `friday connect` for an account.

### Windows

```powershell
msiexec /i FRIDAY-<version>-x64.msi        # add /qn for a silent install
```

Per-user, no administrator rights: installs to `%LOCALAPPDATA%\Programs\FRIDAY`, starts the tray at login, adds the tools to the user `PATH` and the Start menu, and runs entirely in your desktop session (it needs the desktop for UI Automation, screenshots and hotkeys). Upgrades and uninstalls close the tray, daemon and host first. The tray tells you when a newer release is out, and Settings → Health & updates → Check for updates downloads its MSI, checks it against the release's SHA256SUMS (which must carry FRIDAY's update signature) and opens it.

**First run and settings.** The first launch opens a welcome window (the keys, which AI is in use, "Choose my AI…", Settings, "Try it now"). Settings opens on a Home page; the Start menu entry opens it too, and it has Health & updates and a "Save a support report" button. The installer has an options page (start at login, administrator start-up, read a window's text, desktop shortcut). "Connect my browser…" in the welcome window (or Settings → Browser) sets up FRIDAY's extension for the browsers you already have (Chrome, Edge, Brave, Vivaldi, Firefox): it registers the helper, puts the extension's folder on the clipboard and opens the browser's extensions page. Win+Ctrl+Y in a connected browser then sends the page's text instead of a screenshot.

### FRIDAY OS

```bash
CLEAN_WORK=true bash iso/friday/build-iso.sh
```

Builds `friday-git` and an Arch ISO whose installer sets up the whole desktop. The installer asks which browsers you want besides Chromium (Brave, Firefox, Zen, Vivaldi; Brave and Zen are built from the AUR while it installs) and which one opens links. FRIDAY's browser extension is already loaded in Chromium, Brave and Vivaldi. Prebuilt ISOs are on the [releases page](https://github.com/sreevarshan-xenoz/project-friday/releases). Each release carries signed checksums and a software bill of materials; [docs/VERIFY.md](VERIFY.md) shows how to check a download.

### Updates

Each release publishes `friday-git` to a signed pacman repo, so `sudo pacman -Syu` keeps FRIDAY current. FRIDAY OS installs from v0.2.2 on have it set up already. On Arch, or on an earlier FRIDAY OS install, trust FRIDAY's release key once (fingerprint `8CC5 1D30 6AAE 9874 EB05 6A81 6954 E96E 5CA1 63C2`, also in [`packaging/arch/friday-signing-key.asc`](../packaging/arch/friday-signing-key.asc)):

```bash
curl -fsSLo /tmp/friday-signing-key.asc https://raw.githubusercontent.com/sreevarshan-xenoz/project-friday/dev/packaging/arch/friday-signing-key.asc
sudo pacman-key --add /tmp/friday-signing-key.asc
sudo pacman-key --lsign-key 8CC51D306AAE9874EB056A816954E96E5CA163C2
```

then add this to `/etc/pacman.conf`:

```ini
[friday]
SigLevel = Required DatabaseRequired
Server = https://github.com/sreevarshan-xenoz/project-friday/releases/download/pacman
```

pacman refuses any package or database that key didn't sign. On Windows, install the newer MSI over the old one.

**Safe upgrades.** `friday upgrade now` upgrades the whole system, FRIDAY included, and the daily run (`friday upgrade auto on|off`, `friday-upgrade-auto.service`) updates only FRIDAY's own packages (friday-git, friday-mobile, friday-wallpapers) once a day, using a pacman config of the [friday] repo alone, so the system repositories are never synced and the system is never partly upgraded; a FRIDAY that needs a newer system package fails with "run friday upgrade now" and changes nothing. The daily run is on by default for a new FRIDAY OS install (a line in the installer's "What may FRIDAY do?" step you can untick; an install made before this keeps what it had, nothing is switched on for it). `friday upgrade now` is the whole system, one `pacman -Syu`. It runs only on mains power, online and with room on disk. First it saves the package list, takes a Btrfs snapshot when snapper is set up, and backs up your FRIDAY settings. pacman doesn't restart your apps: they pick up the new versions when next started, and a new kernel at the next restart (it tells you); FRIDAY's own daemon restarts itself onto its new version. Afterwards, if FRIDAY's daemon, its command or the desktop no longer starts, the previous versions go back from pacman's cache (the installer puts the FRIDAY packages it installed there, so even the first upgrade can be undone; FRIDAY keeps one previous copy of each of its own packages). A slow link is reported as slow, not offline: the package lists get 2 minutes when you run `friday upgrade now` and 20 seconds in the daily run. `friday upgrade now` exits non-zero when the run ended broken or failed. `friday upgrade status` shows how the last run went.

## Commands

| Command | What it does |
|---|---|
| `friday ask [--selection\|--screen\|--region\|--web] [text]` | Ask (what the hotkeys run; `--web` searches the web). In the question, `@screen` (`@tab` in a browser), `@clip`, `@web` or `@file <path>` (text, PDF, or a Word, PowerPoint, Excel, OpenDocument, RTF or EPUB document) pick what goes with it; "what changed today?" reads the project's git and the package log |
| `friday app-instructions [list\|set <app> <text>\|rm <app>]` | How FRIDAY answers in one app ("in kitty, commands only"), shown in what an answer used |
| `friday upgrade [status\|now\|auto on\|off]` | Upgrade the system safely, FRIDAY included, reverting if FRIDAY or the desktop breaks |
| `friday setup-ai [--keep-others\|--only] [provider]` | Use your own API key |
| `friday connect [--prefer] [claude\|codex\|agy\|cline\|hermes]` / `friday disconnect <name>` | Use an account you already have (a fallback unless `--prefer`) |
| `friday private [status\|on [model]\|off]` | Local model only; nothing leaves the machine |
| `friday local-ai [summary\|presets\|install\|status\|off]` / `friday setup-ai local` | A model on this computer, sized to it |
| `friday-ctl local-ai detect\|presets [--json]\|engines [--json]\|model <MB>\|local-first <model> <order> [tps]` | The same sizing in Rust, for Windows and scripts (checked against the bash one) |
| `friday providers` | How each AI provider is doing right now (OK, limit hit, key refused…) and who answered last; also in FRIDAY Settings → AI |
| `friday answers [--last]` | Past answers (kept private, in `~/.local/state/friday`) |
| `friday sent [N]` | What left this machine (egress log): each request to an AI provider, and one line per mail session, Slack or Discord read, forge run, calendar request, download or backup (host, size, time and the switch that allowed it; never any message, subject, title, address or file name) |
| `friday undo` | Put back the last thing FRIDAY changed: volume, mute, Do not disturb, a rewrite or paste (Ctrl+Z in that window). "undo" in the ask box does the same |
| `friday shell style\|palette` | FRIDAY Shell's look, matched on Hyprland or niri |
| `friday look desktop [friday\|material\|pop\|status]` | The desktop look: FRIDAY Shell (default), FRIDAY Material (ii-p3drovfx's Material 3 Expressive Quickshell desktop) or FRIDAY Pop (Blapples' SekaiPop: keycap blocks and phone panels, with FRIDAY's own surfaces in its look and its pop-up and swallow motion). Linux, Hyprland. One command each way; nothing of the other looks runs while one is chosen. Pop's network extras (weather, lyrics, Wallhaven, plugin lists, web suggestions) are off until switched on in its Settings > General > Network |
| `friday wallpaper pack list\|add <pack> [--list]\|remove <pack>`, `friday wallpaper get <pack>/<name>` | FRIDAY's own wallpapers (CC0) live in github.com/sreevarshan-xenoz/friday-wallpapers, not in the package, so new ones arrive without a release: the manifest is read from the repository's main branch, only the paths it lists under `packs/` are fetched (no redirect, 40 MB a file), each file is checked against the manifest's sha256 and refused when it differs, and they are kept in `~/.local/share/friday/wallpapers/packs/<pack>/`. A person at a terminal only; switch `wallpaper-packs`, off by default (`friday feature wallpaper-packs on`); each download is written to the egress log (`friday sent`). `pack add anime\|girl\|manga` is a separate, labelled third-party source (github.com/dharmx/walls at a pinned commit: the artists own those pictures; FRIDAY ships none) |
| `friday look suzuha status\|install\|update\|remove\|session\|rollback`, `friday look desktop suzuha` | The opt-in suzuha look for niri (MystiaFin's suzuha on its amane framework). suzuha has no licence, so FRIDAY ships none of it: on a yes typed at a terminal it clones both repositories from github.com at commits pinned in `packaging/linux/suzuha/suzuha.pin` (anything else is refused), builds amane and suzuha with cargo and `amane compile`, and writes its own niri config (`friday lock`, FRIDAY's keys, `amane run`). A `~/.config/amane` it did not make is never touched. Off until `friday feature suzuha-look on`; Linux, niri |
| `friday look pop wallpapers fetch` | FRIDAY Pop's own default wallpaper, downloaded from upstream at a pinned commit and checked against a pinned sha256 (the same rules and switch as the packs) |
| `friday doctor` | Why isn't FRIDAY working? |
| `friday report` | A redacted bug report to read, then share |
| `friday face setup` | Face unlock for the lock screen (Gaze, on this computer; `status`, `remove`) |
| `friday voice hear [setup moonshine\|parakeet\|whisper]` | What hears you: Moonshine by default for English once set up, Parakeet most accurate, whisper.cpp the fallback |
| `friday voice setup` | Hold Super+Y and speak; speech becomes text on this computer (whisper.cpp, then Moonshine, the default for English) |
| `friday voice speak [setup\|on\|off\|voice N\|status]` / `friday say "text"` | FRIDAY reads answers aloud in a voice made on this computer (`friday say --stop` stops it) |
| `friday app [page]` | Open FRIDAY Settings (a window for voice, AI, privacy and health; no terminal needed) |
| `friday tour` | Take the first-login tour again |
| `friday screen-text [on\|off]` / `friday app-context [on\|off]` | What a screen or selection ask sends: the window's text instead of a screenshot; the app's name |
| `friday recall [on\|off\|keep 3h\|24h\|7d]` | "What was that?": window text kept on this computer, opt-in |
| `friday recall search [--why] <words>`, `friday recall meaning [status\|on\|off]` | Search what recall kept; also by meaning with an embedding model in your Ollama, opt-in |
| `friday clips [on\|off\|pick]` / `friday snippet add <name>` | Clipboard history and snippets |
| `friday folders [add\|rm\|update]` | Folders whose notes and PDFs answers can quote |
| `friday browser [setup\|status]` | FRIDAY's browser extension |
| `friday routine [save\|run\|record\|stop\|list\|edit\|rm]` | Do a set of desktop steps again, with no model |
| `friday captions [on\|off] [--mic]` / `friday meeting` | Live captions; a meeting's decisions and actions as thoughts |
| `friday wake [on\|off]` | "Hey Friday", processed on this computer |
| `friday sync [init\|trust\|folder\|project\|now]` | Encrypted sync of chosen projects between your machines |
| `friday mcp [allow\|deny <tool>]` | Let other AI apps use FRIDAY (MCP) |
| `friday mcp grants\|grant <server> read\|write\|revoke <server>\|review <server>` | What FRIDAY may do with an MCP server you added (denied until you grant it; delete, share and comment always ask) |
| `friday wrong [reason\|--list]` | Keep a repro of a bad answer (no text) |
| `friday forget [what] [--yes]` | Show what FRIDAY keeps on this computer, or wipe it |
| `friday phone [on\|off]` | Pair a phone with [FRIDAY Mobile](https://github.com/sreevarshan-xenoz/friday-mobile) (it asks first) |

Web search (`--web`) queries an ordered chain of backends: SearXNG (`FRIDAY_SEARXNG_URL`), Brave Search (`BRAVE_SEARCH_API_KEY`), DuckDuckGo, and Wikipedia.

## Plan

The phases in [AGENTS.md](../AGENTS.md), top to bottom; a later phase doesn't start while an earlier one has known failures:

1. First hour works (a VM install and a clean Windows install; a real-hardware pass is next)
2. Automate it (CI: desktop and installer checks, the Arch package, the MSI, asks and hotkeys end to end on both platforms)
3. Make the core use case excellent (context, answer quality, actions, latency, clear failures)
4. Standalone packages (`friday-git`, the MSI, `vX.Y.Z` releases gated on CI)
5. Deeper integration (system interfaces, each behind consent)
6. The [ecosystem backlog](roadmap/ecosystem-backlog.md)

The work queues inside phases 3 to 5: [after v0.7.3](roadmap/after-0.7.3.md) (twenty items, first pass done) and [after v0.8.0](roadmap/after-0.8.0.md) (the second brainstorm, in progress).

## Repository layout

```
core/            friday-core: event bus, memory, protocol, runtime
planner/         planning engines
services/        the daemon (services/mobile), inference fabric (intelligence),
                 goal execution, action runtime, context collector, sensors, …
packaging/       arch/ (friday-git PKGBUILD) and linux/ (friday CLI, service,
                 Hyprland and niri bindings, FRIDAY Shell)
installer/       windows/ (WiX MSI, build script, winget manifests)
windows-tray/    the Windows tray (.NET 8) and its tests
windows-host/    the Windows desktop host (C#)
iso/friday/      the FRIDAY OS ISO profile, installer and its checks
tests/e2e/       asks and hotkeys end to end (real daemon, fake model)
specs/, docs/    specifications and documentation
```

## Build and test

| Target | Command |
|---|---|
| Rust | `cargo test -p <crate>` (CI also runs fmt and clippy `-D warnings`) |
| An ask end to end | `bash tests/e2e/ask.sh` |
| The hotkeys end to end | `bash tests/e2e/hotkeys.sh`; Windows: `pwsh tests/e2e/hotkeys.ps1` |
| Desktop, installer and CLI checks | `bash iso/friday/test/run-checks.sh` |
| Built-in free AI models | `cargo test -p friday-intelligence -- --ignored model_check` |
| Windows tray | `dotnet test windows-tray/FridayTray.Tests` |
| Windows MSI | `pwsh installer/windows/build.ps1` |
| Arch package | `cd packaging/arch && makepkg -si` |

More in the Commands table of [AGENTS.md](../AGENTS.md), including the test VM.

### Day-two continuity eval (manual)

`bash tests/e2e/day-two-real.sh` measures behavioral continuity with a real model, separately from the hermetic fake-model check (`tests/e2e/day-two.sh`). It seeds two synthetic projects with active and superseded decisions, finished and unfinished runs, and a lesson, clears any user provider keys so the daemon uses its keyless free default (OpenCode Zen), restarts the daemon, and runs five independent `"Friday, let's continue where we stopped. What did we decide and what is left?"` trials from project A, scoring each answer for recalling the active decision and unfinished run without surfacing the superseded decision, leaking project B, or inventing unrecorded technologies. It is manual and not run in CI because it requires network access and depends on public free-tier availability (exits `2` if no model is reachable).

## Documentation

- [AGENTS.md](../AGENTS.md): guide for contributors and agents: rules, plan, commands
- [docs/USING.md](USING.md): using FRIDAY day to day; [docs/SETTINGS-PAGES.md](SETTINGS-PAGES.md): the Settings pages on both platforms
- [docs/HANDOFF-2026-11-04.md](HANDOFF-2026-11-04.md): the Linux first-hour checklist
- [docs/Architecture.md](Architecture.md), [docs/Security.md](Security.md)
- [specs/README.md](../specs/README.md), [specs/ipc.md](../specs/ipc.md), [specs/events.md](../specs/events.md)
- [installer/windows/README.md](../installer/windows/README.md), [tests/README.md](../tests/README.md)

## License

GNU Affero General Public License, version 3 ([LICENSE](../LICENSE)), with one added term ([NOTICE](../NOTICE)): anything that ships or serves FRIDAY or a work based on it keeps the line "Based on FRIDAY by sreevarshan-xenoz" with this repository's link in its README and its About or credits screen.

In short: you may use, change and share FRIDAY, but whatever you build from it must be open source under the same license (also when you only run it as a service for others), and must credit FRIDAY. It can't go into a closed product.

Releases up to v0.10.0 were licensed MIT OR Apache-2.0; copies of those keep that license.
