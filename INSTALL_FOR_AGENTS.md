# Installing FRIDAY with a coding agent

This file is for an AI coding agent (Claude Code, Codex, opencode and the like) that a person has asked to "install FRIDAY". It says what to run, what to check, and what to ask the person first. If you are a person, the plain steps are in the [README](README.md#install).

FRIDAY is a desktop assistant for Linux and Windows: press a key, ask about the screen, get an answer. Source: https://github.com/sreevarshan-xenoz/project-friday

## Rules for the agent

1. **Ask before anything privileged or persistent.** Always get the person's yes first for: admin rights (`sudo` on Linux), installing a package, enabling a background service, writing to a disk (the installer), and anything touching their account or keys.
2. **Never put a secret on a command line, in a log or in a file you create.** If the person wants their own AI key in FRIDAY, tell them to run `friday setup-ai` themselves in their terminal.
3. **Download only from this repository's releases or the AUR packages below.** Check a download against `SHA256SUMS` (see [docs/VERIFY.md](docs/VERIFY.md)) before you run it.
4. **Do not pipe a download into a shell, and do not run a script you have not read.** Nothing here needs it.
5. **Say what you did and what you did not verify**, in plain words, at the end.

## Pick the system

### Windows 10 or 11

1. Download `FRIDAY-<version>-x64.msi` and `SHA256SUMS` from the [latest release](https://github.com/sreevarshan-xenoz/project-friday/releases/latest). Check the file against `SHA256SUMS` (`Get-FileHash -Algorithm SHA256 <file>`).
2. Install for the current user, no administrator rights: `msiexec /i FRIDAY-<version>-x64.msi` (interactive), or add `/qn` for a silent install.
3. FRIDAY starts from the tray. The person presses **Win+Y** and types a question to try it.

The installer is not code-signed yet, so Windows may say "unknown publisher". Tell the person that, and that the checksum check above is how they know the file is genuine.

### Arch Linux (and Arch-based)

1. Ask the person which package they want: `friday` (the latest release) or `friday-git` (the newest development code, which may be unfinished). They conflict, so install one.
2. With their OK, install it with their AUR helper: `yay -S friday` (or `paru -S friday`). Installing the package needs admin rights: that is the step to get their yes for.
3. With their OK, enable the background program for their user (no admin rights): `systemctl --user enable --now friday-linux-daemon`.
4. Check it: `friday doctor` tells the person what works and what to do about anything that does not.
5. They press **Super+Y** and type a question to try it.

### Any other Linux

There is no package yet. Do not improvise an install. Tell the person that Arch and Windows are supported today, and that building from source is described in [CONTRIBUTING.md](CONTRIBUTING.md). If they want to try anyway, [issue #759](https://github.com/sreevarshan-xenoz/project-friday/issues/759) asks for reports from other distributions.

### The full experience: FRIDAY OS

An installable Arch-based desktop with FRIDAY built in. This one writes to a disk, so **never run it for the person**: point them to the README's FRIDAY OS steps and let them do it.

## After installing

- `friday doctor` (Linux) or the tray's settings (Windows) show the state of each part.
- FRIDAY starts on free models: no account and no key.
- Nothing leaves the computer unless the person asks; `friday sent` lists what did. `friday private on` keeps every ask on the computer.
- Report problems at https://github.com/sreevarshan-xenoz/project-friday/issues (remove personal details from any output first). Security problems go through [SECURITY.md](SECURITY.md), privately.
