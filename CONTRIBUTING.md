# Contributing

A 15-minute path from clone to a tested change. Read [AGENTS.md](AGENTS.md)
first for what FRIDAY is and its rules; this page is the short version.

## Clone and build

```bash
git clone https://github.com/sreevarshan-xenoz/project-friday.git
cd project-friday
git checkout dev
cargo test -p friday-mobile --lib
```

The Rust workspace builds on Linux and Windows. The Linux CLI is the bash
script `packaging/linux/friday`; the shell is QML in `packaging/linux/shell`;
the Windows tray is .NET 8 in `windows-tray/`.

## One command per part

| What | Command |
|---|---|
| Rust | `cargo test -p <crate>`; CI also runs fmt and clippy `-D warnings` |
| End-to-end ask | `bash tests/e2e/ask.sh` (after `cargo build -p friday-mobile --bin friday-linux-daemon --bin friday-ctl`) |
| Idle budget | `bash tests/e2e/idle.sh` (after `cargo build -p friday-mobile --bin friday-linux-daemon`; Linux) |
| Core-ask eval | `bash tests/e2e/core-eval.sh` (same build; Linux) |
| End-to-end hotkeys | `bash tests/e2e/hotkeys.sh` (same build; needs lua, jq) |
| Desktop/installer checks | `bash iso/friday/test/run-checks.sh` (Arch; deps in the script header) |
| Arch package | `cd packaging/arch && makepkg -si` |
| Windows tray tests | `dotnet test windows-tray/FridayTray.Tests` (any OS) |
| Windows MSI | `pwsh installer/windows/build.ps1` (Windows) |

## The CLI checks

The `friday` command has checks that need no desktop:

```bash
bash iso/friday/test/run-checks.sh cli
```

It must print `All checks passed (cli)`. A new or changed command gets a
check in `iso/friday/test/checks/cli.sh`: copy one nearby. A command also needs
its line in the `friday help` text; the check fails when help and the command's
case arms disagree.

## Where the tests live

- Rust unit tests sit beside the code (`#[cfg(test)]`), mostly in
  `services/mobile/src`.
- `tests/e2e/`: the end-to-end scripts above, with a fake model.
- `iso/friday/test/checks/`: CLI, shell, installer and package checks.
- `windows-tray/FridayTray.Tests`: the tray's tests.

Every bug found by hand becomes a test.

## Branches, commits, pull requests

- Branch from `dev`, one change per branch (`feat/<name>`, `fix/<name>`).
- Conventional commit messages, one change per commit: `feat(shell): ...`,
  `fix(cli): ...`, `docs: ...`.
- Open the pull request into `dev` and say what changed, how you checked it
  and what you could not check.
- Stage files by name. Never commit keys, tokens, emails, hostnames, IPs or
  your own data; use placeholders (`example.com`, `192.0.2.x`) in tests and
  docs.
- No build output in git (ISOs, `target/`, `bin/`, `obj/`, packages).

## The switch rule

Every feature gets an on/off switch: one line `name|description` in
`FRIDAY_FEATURES` in `packaging/linux/friday` (plain words, no double quotes),
read with `friday_feature_on name` in bash or `crate::features::on("name")` in
Rust. It shows in Settings and in `friday feature`.

## Good first tasks

Small and self-contained, each from a gap listed in the roadmap:

- A local "what is used" count per switch, shown on the Usage page
  (`docs/roadmap/brainstorm-2026-12-02.md`, idea 2).
- An egress receipt per answer: "sent 2 KB of text to X, no image"
  (`docs/roadmap/brainstorm-2026-12-02.md`, idea 7).
- Make watchers, research, tidy and backups wait on battery saver
  (`docs/roadmap/brainstorm-2026-12-02.md`, idea 11).
- Chaos tests: kill the model, drop the network, fill the disk, and assert a
  plain message and recovery (`docs/roadmap/brainstorm-2026-12-02.md`, idea 15).
- A dry run for any goal: the steps and risk classes, no side effects
  (`docs/roadmap/brainstorm-2026-12-02.md`, idea 16).
- Prompt-injection replay cases in the core eval (`tests/e2e/core-eval.tsv`;
  `docs/roadmap/brainstorm-2026-12-02.md`, idea 17).
- A `friday report` redaction diff and a test that plants a canary secret and
  checks it is masked (`docs/roadmap/brainstorm-2026-12-02.md`, idea 18).
- One command that exports everything FRIDAY knows as readable files
  (`docs/roadmap/brainstorm-2026-12-02.md`, idea 19).
- A test over the palette files: every text and background pair meets WCAG AA
  4.5:1 (`docs/roadmap/echo-ui-ideas.md`, idea 2).
- Audit the shell for hard-coded animation durations and list them, the first
  step of a single `Motion` setting (`docs/roadmap/echo-ui-ideas.md`, idea 4).
