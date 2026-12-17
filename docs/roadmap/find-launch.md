# find and launch: one ranked index for a small model

Status: design note and a small build (branch `feat/find-launch`). Pattern from
Wheely (`Xpond/wheely`, MIT, a radial launcher for Omarchy) whose agent part is two
tools, `find <few words>` and `launch <key>`. None of its code is used; only the
pattern: the model searches ONE ranked index instead of guessing program names.

## What exists today

- Linux: the desktop loop (`services/mobile/src/desktop_tool.rs`) offers the model
  `find_app` (a scored search of the `.desktop` files, 8 ids and names), `windows`
  (a list of class, title, workspace), `focus_window <target>` (a class or title
  part; two matches is an error), and `launch_app <app>` (`gtk-launch <id>`, else
  the bare name through the compositor). Windows: the same verbs over the Windows
  host (`findapp` reads Start-menu shortcuts, `list` and `focus` use window ids).
- The model chooses what to call from a long list of 16 to 20 verbs, in free JSON.

## The gap for a small model

Opening an app takes two or three separate guesses. The model must pick the verb
(`launch_app` or `focus_window`), then the spelling: `brave`, `brave-browser`,
`Brave Browser` or `com.brave.Browser` are four names for one program and only one
is the desktop id `gtk-launch` accepts; `launch_app` also falls back to running a
bare name, so a wrong guess can start the wrong program or nothing. If the app is
already open, `launch_app` opens a second window instead of using the first, and
only the model's memory of an earlier `windows` call says it is there. A 4B model
gets some of these wrong; a ranked list it can copy from does not.

## The two tools

Taught to the model instead of `find_app` and `launch_app` (those verbs keep
working; the model just isn't told about them while `find-launch` is on):

- `find {"query": "<a few words>"}` returns at most 10 rows, best first, each
  `{label, trail, kind, key}`: `label` what a person calls it ("Brave Web Browser"),
  `trail` where it lives ("app, Network, Web Browser" or "window on workspace 2"),
  `kind` is `app` or `window`, `key` is the handle.
- `launch {"key": "<a key exactly as find returned it>"}` runs exactly that row and
  answers `ok`, or one helpful sentence: `Nothing ran: no row has the key X. Launch a
  key exactly as find returned it, or find again.`

The description tells the model: search first, copy the key, never invent one,
opening an app or window needs no confirmation.

The row has no `safe` field: a row that would need confirmation is not a row at
all (below), so every row is safe by construction and the field would only cost tokens.

## Keys, and why `launch` cannot start anything else

`app:<desktop-id>` (Windows: `app:<Start-menu name>`), `win:<window id>` (Hyprland
address or the Windows host's id). `launch` builds the index again, looks the key up
among ALL rows (not just the top 10), and acts only if it is there; no key, no action.
So the model cannot reach a program the index does not hold, and a typed program name
is not a key. An app row starts through the existing `launch_app` path (`gtk-launch`,
the Windows host), a window row through `focus_window`; no new way to start a process,
no shell string. A page row (`page:<name>`) is left to a follow-up (below).

## Sources

1. Installed apps. Linux: the `.desktop` files in the standard folders (the existing
   `apps.rs` parser, extended to hand back the `Exec` line). Windows: the host's
   `findapp` (Start-menu shortcuts and UWP), asked with the query.
2. Open windows: the adapter's `windows` verb (Hyprland `clients`, the Windows host
   list), asked with `ids: true` so each row gets its id. `focus_window` takes that id.
3. Left out for now: FRIDAY's settings pages and switches by name. FRIDAY Settings
   already appears as an app (`friday-settings.desktop`); opening a given page needs
   `friday settings <Page>`, which is a new process start the desktop adapter does not
   have. The clean way is a typed adapter verb with a closed page list; a follow-up.

## Threat model

The rows come from the person's OWN `.desktop` files (and the host's own app list on
Windows). The filter exists so that a model, or a prompt injection in something it read,
cannot reach a shutdown, uninstall, lock, install or sudo-style entry, and cannot turn the
old `launch_app` or `find_app` into a way round that. Out of scope, on purpose:

- someone who can already write to the person's applications folder (they can plant any
  entry or any command, and also do worse directly);
- unbounded obfuscation: look-alike letters from other scripts (Cyrillic `ѕudo`), a
  command assembled at run time, a program that is itself a harmless-looking launcher
  for something dangerous. Only the cheap, general cases below are handled.

## Excluded on purpose

Anything that removes, shuts down, restarts, logs out, locks, suspends, installs or
runs as root is not a row. The text of an entry (name, id, generic name, keywords,
command) is read Unicode-normalised, with quote characters removed (`s"u"do` is `sudo`),
zero-width and other invisible format characters dropped, and control characters as
spaces. It is dropped before ranking when:

- a word STARTS with `uninstall`, `install`, `remove`, `delete`, `erase`, `wipe`,
  `trash`, `reset`, `kill`, `lock`, `shutdown`, `poweroff`, `reboot`, `restart`,
  `logout`, `logoff`, `suspend`, `hibernate`, `halt`, `mkfs`, `shred`, `systemctl`,
  `loginctl`, `pkexec`, `gksu`, `kdesu`, `doas`, `run0`, `runuser`, `hyprlock`,
  `swaylock`, `i3lock`, `gtklock`. Over-blocking is intended: `Lockbox` is left out too;
- a word IS `sudo`, `sudoedit`, `su`, `rm`, `dd`, `chroot`, `eval`, `format` or
  `xscreensaver` (exact, so `Sudoku`, `ksudoku`, `Blockbench` and `Text Formatter` stay),
  or the words are `shut down`, `power off`, `log out`, `sign out`, `systemd run`,
  `session quit`, `switch user`;
- ANY word of its command is a package manager or a wrapper (`pacman`, `yay`, `paru`,
  `apt`, `dnf`, `zypper`, `pip`, `npm`, `nohup`, `xargs`, `busybox`, `setsid`, and on
  Windows `cmd`, `wscript`, `cscript`, `mshta`, `rundll32`, `regsvr32`; a trailing
  `.exe`/`.com`/`.bat`/`.cmd` and the folder are ignored: so `env -i pacman`,
  `kitty pacman`, `xterm -e sudo` and `C:\Windows\System32\CMD.EXE` are caught;
  `snap` is allowed only as `snap run <app>`), or it is a shell wrapper (a shell,
  including `ash mksh csh tcsh pwsh powershell`, together with `-c`, `-lc`, `-ce`,
  `-c'cmd'` or `--command`, also behind `env`, a terminal or
  `flatpak run --command=sh`), or an interpreter one-liner: `python`, `pypy`, `perl`,
  `node`, `ruby`, `lua`, `php` (exact name or name plus version digits, so `node-red`,
  `phpstorm` and `luajit` are not interpreters) with that language's inline-code flag
  (`python -c`, `perl -e`, `node -e/-p/-r/--eval`, `php -r`...) BEFORE the first plain
  argument. A shell or interpreter running a script file (`python3 app.py -c app.conf`,
  `node main.js -e prod`, `python3 -sE app.py`), `flatpak run org.app` and a Snap app's
  `/snap/bin/...` path are fine. Accepted over-blocking: a terminal run with a flag
  holding a `c` and a shell (`xterm -class X -e zsh`) is left out;
- its `TryExec` program is missing;
- its id is not one the launcher accepts (ASCII letters, digits and `. _ - +`, no
  leading dash): a row the launcher would refuse is no row. On Windows only names of
  letters, digits, `. _ - +` and spaces are rows. So an app whose name needs `( ) & '` or
  non-ASCII letters is not a row yet (a follow-up needs the host's launcher to take it).

Keys are plain tokens only (`app:` as above; `win:` is `0x<hex>` or `win-<digits>`), so a
quote, slash, `..` or control character is never a key.

While the switch is on, the old `launch_app` applies the same test to its target: the
name is trimmed, a trailing `.desktop` dropped and case ignored (Unicode lower case); it
is refused when it is a bare package manager, shell or wrapper (`yay`, `sh`, `env`,
`nohup`...), when its text is not safe, or when ANY desktop entry with that id or name
(hidden `NoDisplay` ones included, which are never rows) has a command or text that is
not, with a sentence that points at `find` then `launch`. `find_app` leaves such entries
out. `launch` itself is strict: it never falls back to running the id as a program
(`gtk-launch` failing is "would not start"), passes `--` before the id, and refuses an id
that starts with `-`. The Windows launcher cannot be strict (the host's `open` has no such
option and may fall back to the shell); that needs host work.

## Ranking

All words of the query must match (any case, any separator: `brave-browser`,
`Brave Browser` and `bravebrowser` are the same query). A row's tier is its worst word:
exact word, word prefix, substring of the name, a match in the generic name,
keywords or categories, then a letters-in-order match for words of 3 or more letters
("ffox" finds Firefox). The label (what the person sees) counts a step more than the
id: the e2e showed "brave browser" putting Brave Beta (id `brave-browser-beta`) before
Brave Web Browser when the id counted equally. Within a tier: a window before an app (an app already open
is the window), then the apps and rows used most and most recently (a local counter,
below), then alphabetical, so the order never flickers.

## Privacy

- The index is built on this computer on each call; nothing is sent anywhere except
  the rows that come back to the model the person already uses for that ask.
- Window titles are content. In private mode a window row is the app only
  (no title); private mode already keeps the ask on a local model, so this is a
  second lock. Since the private-window-titles change this is true everywhere, not for
  `find` and `launch` only: the loop's `windows`, `active_window`, `focus_window` and
  `close_window` give apps and ids and match no title, the front-window note, the
  screen and point asks, the browser page's title and the selection's source line
  leave titles out, and the action log does not write which window a step named. A
  terminal reads private mode
  where the rest of FRIDAY does (environment, `friday.env` as `FRIDAY_PRIVATE=1`,
  `export FRIDAY_PRIVATE=true`, quoted or with a trailing comment, and the state file
  `FRIDAY_STATE_FILE` names, else `state.json`) and fails closed: a file that exists but
  cannot be read or parsed counts as private. The small race between reading private mode
  and acting is accepted. The use counter's lock is tried once, never waited for: a launch
  that finds it busy skips its count, so a launch never blocks its thread. Everything echoed (a miss, a label, a trail, a note, an error) has
  control characters turned into spaces, then secrets masked, then a length cap. Titles are cut to 60 characters and secret-like text in them is masked.
- Private mode records no use: the counter is not written. Otherwise it is
  `find-launch.json` in the state folder, `{key: {n, last}}` for apps only, local.

## Cost

No new process and no timer (zero-poll). Each call lists the app folders and reads the
`.desktop` files it finds. Measured on this machine (debug build, read-only listing of
the system app folder: 70 entries; the app, window and key work is the part after the
process starts): `friday-ctl find web browser` took 13 to 14 ms warm end to end (the first
run 32 ms, cold page cache), of which about 12 ms is the process starting (`friday-ctl
--help` alone: 12 ms). So the index itself is about 2 ms: far under the 50 ms target, and
no cache was built. With several hundred entries (Flatpak, Wine) it grows linearly; a
cache keyed on the folders' modification times is the first thing to add if that is ever
over 50 ms.

## The switch: `find-launch`

On by default. It only reads, and launches a reversible thing the person just asked
for (the same class as `launch_app`, which is not behind a switch beyond
`job-workspace`); every gate (ask-all and quoted text ask once, panic, private mode,
the hard stops, the action log) is the loop's own. Off: the two verbs are not taught,
`friday find` and `friday launch` say it is off, and the loop is as before.

## CLI

`friday find <words...>` prints the rows as JSON; `friday launch <key>` runs one and
prints `ok` or the same sentence. They are for a person's terminal and for a coding
agent that wants to open something; they take no gate beyond the switch because the
person typed them.

## What was built, and what was left out

Built: the module `services/mobile/src/find_launch.rs` (rank, key parse, safe filter,
the miss sentence, the 10-row cap, the apps and windows sources, the counter), the two
verbs in the desktop loop (taught in place of `find_app` and `launch_app` while the
switch is on; the loop's own gates apply: risk class read and reversible, ask-all and
quoted text ask once, the action log, the one-launch-per-request guard), `friday find`
and `friday launch` (through `friday-ctl`), the switch, and `tests/e2e/find-launch.sh`.
On Windows `launch` asks the host's `findapp` for the exact name in the key and accepts
only an exact-name result. That search drops one-letter and filler words and returns at
most 8, so an app whose name is mostly such words (or one of many alike) can miss: a
real fix needs host work (an exact-name lookup), which is a follow-up.

Follow-ups: look-alike letters from other scripts; an exact-name
lookup and a strict launch in the Windows host; names with `( ) & '` or non-ASCII letters
as rows (needs the launcher to take them); `OnlyShowIn`/`NotShowIn`.

Left out: settings pages and switches by name as rows (above), the `safe` field (above),
a cache, and any Windows run on a real host.

## Windows

The shared module is written against the desktop adapter, so it has no Windows code
of its own: apps from `findapp`, windows from `list`. The adapter's `windows` verb
gains `ids: true` and `focus_window` gains `id`. It is built and unit-tested against
a stand-in host in CI, and never run on a real Windows host here (a follow-up pass).
