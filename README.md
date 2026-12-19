<p align="center">
  <img src="packaging/linux/brand/friday.svg" alt="" width="112">
</p>

<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="packaging/linux/brand/friday-wordmark.svg">
    <img src="packaging/linux/brand/friday-wordmark-dark.svg" alt="FRIDAY" width="360">
  </picture>
</h1>

<p align="center"><b>Press a key. Ask about what's on your screen. Get an answer or an action.</b><br>
A desktop assistant for Linux and Windows. Free AI models out of the box, and your data stays where you say.</p>

<p align="center">
  <a href="https://github.com/sreevarshan-xenoz/project-friday/releases/latest"><img src="https://img.shields.io/github/v/release/sreevarshan-xenoz/project-friday?label=release&color=D42D51" alt="Latest release"></a>
  <a href="https://github.com/sreevarshan-xenoz/project-friday/actions/workflows/ci.yml"><img src="https://github.com/sreevarshan-xenoz/project-friday/actions/workflows/ci.yml/badge.svg?branch=dev" alt="CI"></a>
  <a href="#install"><img src="https://img.shields.io/badge/Linux%20%C2%B7%20Windows-111318" alt="Linux and Windows"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-111318" alt="License: AGPL-3.0"></a>
  <a href="https://sreevarshan-xenoz.github.io/project-friday/"><img src="https://img.shields.io/badge/website-live-D42D51" alt="Website"></a>
</p>

<p align="center">
  <img src="docs/assets/mascots/cookie.gif" alt="Cookie" height="170"><img src="docs/assets/mascots/say-cookie.png" alt="Cookie says: Hi, I'm Cookie! Press a key, ask about your screen, and I'll help." height="170">
</p>

<p align="center">
  <a href="https://sreevarshan-xenoz.github.io/project-friday/#demo"><img src="docs/assets/demo/friday-demo-short.gif" alt="A 40 second motion demo of FRIDAY: press a key, ask about your screen, get an answer; it asks first before anything risky; the six pets." width="720"></a><br>
  <sub><a href="https://sreevarshan-xenoz.github.io/project-friday/media/friday-demo-full.mp4">Watch the full demo (5 min 40 s)</a> · <a href="https://github.com/sreevarshan-xenoz/project-friday/releases/tag/demo-media">1080p with sound</a></sub>
</p>

## In ten seconds

<p>
  <img src="docs/assets/mascots/bolt.gif" alt="Bolt" height="150"><img src="docs/assets/mascots/say-bolt.png" alt="Bolt says: Select some text, press Super+Alt+Y, and I'll explain it." height="150">
</p>

| You want to… | Press (Linux) | Press (Windows) |
|---|---|---|
| Ask anything | `Super+Y` | `Win+Y` |
| Ask about the text you selected | `Super+Alt+Y` | `Win+Alt+Y` |
| Ask about your screen | `Super+Ctrl+Y` | `Win+Ctrl+Y` |

Type the question, and the answer shows up in a small card with **Copy** and **Ask again**. No account and no key: FRIDAY starts on free models. Add your own key, an account you already have, or a local model whenever you like.

## Why people like it

<p>
  <img src="docs/assets/mascots/ferro.gif" alt="Ferro" height="150"><img src="docs/assets/mascots/say-ferro.png" alt="Ferro says: Free models to start. Bring your own key whenever you like." height="150">
</p>

- **Free to start, yours when you want.** Free models by default, clearly labelled. Your own key always takes precedence. Local models work too.
- **It asks before anything risky.** Four hard stops always ask first: spending money, sending as you, deleting or overwriting, and installing or using admin rights.
- **Your data stays yours.** Screen capture needs your OK every time, private windows are never captured, `friday private on` keeps every ask on your computer, and `friday sent` shows everything that left. No telemetry.

## Install

<p>
  <img src="docs/assets/mascots/iris.gif" alt="Iris" height="150"><img src="docs/assets/mascots/say-iris.png" alt="Iris says: Want the full experience? Boot FRIDAY OS. Or add me to Arch or Windows." height="150">
</p>

**FRIDAY OS: the full experience.** A complete Arch-based desktop with FRIDAY built in: FRIDAY Shell (the bar, the answer card, settings and the pets), Hyprland or niri, and a first-login tour that walks you through it.

1. Download `friday-os-<version>-x86_64.iso` (about 1.9 GB) from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest), and check it against `SHA256SUMS` ([how](docs/VERIFY.md)).
2. Write it to a USB stick with your usual tool (Ventoy, balenaEtcher or `dd`), or boot it in a virtual machine first to try it.
3. Boot it and follow the installer: disk (it can install **alongside Windows**), keyboard, your name and password, optional disk encryption, desktop and look, then your AI (free models, or paste a key). It needs a UEFI computer. The Apps step also offers riff, a music player: it is ticked by default, downloaded from its own release, checked against a pinned checksum during setup (it is not on the ISO), opens in the tray at login unless you untick that line (or turn the `riff-autostart` switch off later in Settings, Features), and updates itself.

**Already on Arch Linux?** Install just FRIDAY from the AUR. `friday` builds the latest release; `friday-git` builds the newest development code, which may be unfinished.

```bash
yay -S friday                # or paru -S friday; use friday-git for the newest code
systemctl --user enable --now friday-linux-daemon
friday doctor                # checks that everything works
```

**Other Linux distros (x86_64 only):** download `friday-linux-x86_64-<version>.tar.gz` from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest) (not distro-signed; check it with `SHA256SUMS` and `SHA256SUMS.sig`, [how](docs/VERIFY.md)). Unpack it and run `./friday/install.sh` (installs into `~/.local` with no `sudo`, or pass `--prefix <dir>`); run `./friday/uninstall.sh` to remove it.

**Windows 10 or 11:** download `FRIDAY-<version>-x64.msi` from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest) and run it. It installs just for you (no administrator rights) and starts from the tray. The installer is not code-signed yet, so Microsoft Defender or SmartScreen may warn ("unknown publisher", or a wrong malware guess). Anyone can check the file: compare its hash with the line in the release's `SHA256SUMS` (in PowerShell, `Get-FileHash .\FRIDAY-<version>-x64.msi -Algorithm SHA256`, or `certutil -hashfile FRIDAY-<version>-x64.msi SHA256`; [more](docs/VERIFY.md)), and when the release notes end with "Scan reports", they link the VirusTotal results for the installer. See [Code signing policy](https://github.com/sreevarshan-xenoz/project-friday#code-signing-policy).

Then press the key. More install detail, updates and the signed package repository are in [the reference](docs/REFERENCE.md#installation). Using a coding agent? Tell it to follow [INSTALL_FOR_AGENTS.md](INSTALL_FOR_AGENTS.md): it asks you before anything that needs admin rights.

## What it can do

<p>
  <img src="docs/assets/mascots/kiri.gif" alt="Kiri" height="150"><img src="docs/assets/mascots/say-kiri.png" alt="Kiri says: I can open apps, read your page and tell you why your laptop is slow." height="150">
</p>

- **Ask about your screen or selection**, with a one-time OK for a screenshot. "What is on my screen?" works in plain words.
- **Explain errors, rewrite text, summarise pages**: the key knows which app you are in and suggests what fits.
- **Answer out loud**, on your computer: a voice that needs no GPU and sends nothing anywhere.
- **Control apps and windows** by name (open, focus, volume, media), and ask first for anything that deletes or sends.
- **Tell you how your computer is doing** in plain words: services, errors, disk, memory, battery.
- **Remember your work, only if you turn it on**: what you looked at, meeting notes, your own folders. You see what it remembered, and Forget removes it everywhere.
- **Read the page you are on** through a browser extension, instead of a screenshot.
- **Run tools and coding agents under rules**: MCP tools you switch on, and agents like Claude Code, Codex and opencode, each step asked first.
- **Come with a settings app** on each platform, for people who do not use a terminal.

## Can you trust it?

<p>
  <img src="docs/assets/mascots/nox.gif" alt="Nox" height="150"><img src="docs/assets/mascots/say-nox.png" alt="Nox says: I always ask before I spend, send, delete or install." height="150">
</p>

- **Four hard stops always ask**, however the request arrives. A page or file FRIDAY read cannot talk it into doing more.
- **Private mode and `friday panic` always win.** Panic stops agents, voice, capture and routines until you turn it off.
- **Everything that left is listed** (`friday sent`), with secrets masked, and each answer says what it sent.
- **Open source, AGPL-3.0**, with continuous tests on every change. Report a vulnerability privately through [SECURITY.md](SECURITY.md).

## Code signing policy

The Windows installer is not code-signed yet. FRIDAY applied to the SignPath Foundation's free program for open-source projects; the application was not accepted for now, and this section will be updated if a certificate is issued by them or anyone else. Until then no release file carries a publisher signature, and the release's `SHA256SUMS` (itself signed with FRIDAY's update key, see [docs/VERIFY.md](docs/VERIFY.md)) is how a download is checked.

Roles: the maintainer is the only person who builds and publishes releases, from the tagged source of this repository through its GitHub Actions workflow ([`release.yml`](.github/workflows/release.yml)); there is no other build path.

## Help build it

<p>
  <img src="docs/assets/mascots/cookie-happy.gif" alt="Cookie" height="150"><img src="docs/assets/mascots/say-cookie-help.png" alt="Cookie says: Want to help? Ten good first tasks are waiting for you." height="150">
</p>

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) gets you from clone to a passing test in about fifteen minutes and lists ten good first tasks. The plan is in [docs/roadmap](docs/roadmap).

If FRIDAY is useful to you, a star helps other people find it.

The pets are Cookie, Bolt, Ferro, Iris, Kiri and Nox. They live in FRIDAY Shell: a new install starts with a random pet as an egg that hatches in about three days, and `friday feature pet-life off` turns that life off.

## Learn more

- [The website](https://sreevarshan-xenoz.github.io/project-friday/): a live demo of the three keys, screenshots in every colour theme, and the install steps.
- [Using FRIDAY](docs/USING.md): the short tour: the keys, the answer card and where your data goes.
- [Reference](docs/REFERENCE.md): how it fits together, every key and command, installation details, the repository layout.
- [Settings pages](docs/SETTINGS-PAGES.md), [Security](docs/Security.md), [Roadmap](docs/roadmap).
- Browse the docs as a wiki: <https://github.com/sreevarshan-xenoz/project-friday/wiki> (generated from `docs/`).

AGPL-3.0 with an attribution term: the source is open, and anything that ships or serves FRIDAY keeps its credit line ([LICENSE](LICENSE), [NOTICE](NOTICE)).
