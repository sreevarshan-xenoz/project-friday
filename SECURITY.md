# Security

## Report a vulnerability

Please report it privately: open the repository's **Security** tab on GitHub
and choose **Report a vulnerability** (GitHub's private vulnerability
reporting). There is no email address for this. Please don't open a public
issue or pull request for something that can be exploited.

Say what you found, the version (the release tag), how to
reproduce it, and what it lets someone do. Use made-up data in examples, never
your own keys or files.

## In scope

- the daemon (`friday-linux-daemon`, `friday-daemon.exe`) and its socket
- the `friday` CLI and `friday-ctl`
- FRIDAY Shell (Linux) and the tray app (Windows)
- the installers: the `friday-git` package, the per-user MSI
- the FRIDAY OS ISO and its installer
- FRIDAY's browser extension and its native helper

## Out of scope

- bugs in upstream projects FRIDAY uses (Hyprland, Quickshell, Omarchy, Ollama,
  the AI providers): report those upstream
- what a free model does with the text you send it (documented in the
  README); a model's wrong answer on its own
- attacks that need you to already have run code as your user or as root
- denial of service by someone who already controls your session

## What to expect

An acknowledgement within 7 days, and a fix or a written plan within 30. We
will tell you when it is fixed and credit you if you want.

## The model, in five lines

- Four hard stops always ask: spending money, sending as you, deleting or
  overwriting, installing or sudo.
- Screen capture needs your consent each time.
- Private mode (`friday private`) and `friday panic` always win.
- Model requests are what leave the computer, and `friday sent` lists each
  one; there is no telemetry. (Web search, page reading and update checks reach
  the network only when you turn them on or ask.)
- Secrets are masked before anything is sent.

Details: [docs/Security.md](docs/Security.md),
[docs/roadmap/autonomy.md](docs/roadmap/autonomy.md) (the hard stops and
trust levels), [docs/USING.md](docs/USING.md#privacy) (privacy) and
[docs/VERIFY.md](docs/VERIFY.md) (checking a download).
