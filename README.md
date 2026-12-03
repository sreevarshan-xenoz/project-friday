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
</p>

<p align="center">
  <img src="docs/assets/mascots/crew.png" alt="FRIDAY's six desktop pets: Mote, Bolt, Ferro, Iris, Kiri and Nox" width="760">
</p>

<!-- A short demo clip goes here once it is recorded. -->

## In ten seconds

<img align="right" src="docs/assets/mascots/mote.png" alt="Mote" width="150">

| You want to… | Press (Linux) | Press (Windows) |
|---|---|---|
| Ask anything | `Super+Y` | `Win+Y` |
| Ask about the text you selected | `Super+Alt+Y` | `Win+Alt+Y` |
| Ask about your screen | `Super+Ctrl+Y` | `Win+Ctrl+Y` |

Type the question, and the answer shows up in a small card with **Copy** and **Ask again**. No account and no key: FRIDAY starts on free models. Add your own key, an account you already have, or a local model whenever you like.

## Why people like it

- **Free to start, yours when you want.** Free models by default, clearly labelled. Your own key always takes precedence. Local models work too.
- **It asks before anything risky.** Four hard stops always ask first: spending money, sending as you, deleting or overwriting, and installing or using admin rights.
- **Your data stays yours.** Screen capture needs your OK every time, private windows are never captured, `friday private on` keeps every ask on your computer, and `friday sent` shows everything that left. No telemetry.

## Install

**Arch Linux** (from the AUR)

```bash
yay -S friday-git            # or paru -S friday-git
systemctl --user enable --now friday-linux-daemon
friday doctor                # checks that everything works
```

**Windows 10 or 11**: download `FRIDAY-<version>-x64.msi` from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest) and run it. It installs just for you (no administrator rights) and starts from the tray. Windows may warn about an "unknown publisher": the installer is not code-signed yet, and we have applied for free signing.

**FRIDAY OS**: a full Arch-based desktop with FRIDAY built in. Download the ISO from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest) and boot it.

Then press the key. More detail in [the reference](docs/REFERENCE.md#installation).

## What it can do

<img align="right" src="docs/assets/mascots/kiri.png" alt="Kiri" width="130">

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

<img align="right" src="docs/assets/mascots/bolt.png" alt="Bolt" width="130">

- **Four hard stops always ask**, however the request arrives. A page or file FRIDAY read cannot talk it into doing more.
- **Private mode and `friday panic` always win.** Panic stops agents, voice, capture and routines until you turn it off.
- **Everything that left is listed** (`friday sent`), with secrets masked, and each answer says what it sent.
- **Open source, AGPL-3.0**, with continuous tests on every change. Report a vulnerability privately through [SECURITY.md](SECURITY.md).

## The crew

FRIDAY Shell has six desktop pets: **Mote, Bolt, Ferro, Iris, Kiri and Nox**. A new install starts with a random pet as an egg that hatches in about three days, and it lives its own small life (`friday feature pet-life off` turns that off). Meet them in [Using FRIDAY](docs/USING.md).

<table align="center">
  <tr>
    <td align="center"><img src="docs/assets/mascots/mote.png" alt="Mote" width="100"><br><sub><b>Mote</b></sub></td>
    <td align="center"><img src="docs/assets/mascots/bolt.png" alt="Bolt" width="100"><br><sub><b>Bolt</b></sub></td>
    <td align="center"><img src="docs/assets/mascots/ferro.png" alt="Ferro" width="100"><br><sub><b>Ferro</b></sub></td>
    <td align="center"><img src="docs/assets/mascots/iris.png" alt="Iris" width="100"><br><sub><b>Iris</b></sub></td>
    <td align="center"><img src="docs/assets/mascots/kiri.png" alt="Kiri" width="100"><br><sub><b>Kiri</b></sub></td>
    <td align="center"><img src="docs/assets/mascots/nox.png" alt="Nox" width="100"><br><sub><b>Nox</b></sub></td>
  </tr>
</table>

## Help build it

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) gets you from clone to a passing test in about fifteen minutes and lists ten good first tasks. The plan is in [docs/roadmap](docs/roadmap).

If FRIDAY is useful to you, a star helps other people find it.

## Learn more

- [Using FRIDAY](docs/USING.md): the short tour: the keys, the answer card and where your data goes.
- [Reference](docs/REFERENCE.md): how it fits together, every key and command, installation details, the repository layout.
- [Settings pages](docs/SETTINGS-PAGES.md), [Security](docs/Security.md), [Roadmap](docs/roadmap).

AGPL-3.0 with an attribution term: the source is open, and anything that ships or serves FRIDAY keeps its credit line ([LICENSE](LICENSE), [NOTICE](NOTICE)).
