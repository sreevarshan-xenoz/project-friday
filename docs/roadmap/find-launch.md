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

## Excluded on purpose

Anything that removes, shuts down, restarts, logs out, locks, suspends, installs or
runs as root is not a row. A `.desktop` entry is dropped before ranking when its name,
id, generic name, keywords or command, read as Unicode-normalised text without
zero-width characters (so full-width or split-up `sudo` is still `sudo`), holds a word
that is or starts with `uninstall`, `install`, `remove`, `delete`, `lock`, `reboot`,
`restart`, `suspend`, `sudo`, `pkexec`, `doas`, `kdesu`, `run0`, `systemctl`,
`loginctl`, `hyprlock`, `swaylock`, `xkill` and the like, or the pairs `shut down`,
`power off`, `log out`, `systemd run`; when its command starts a package manager
(`pacman`, `yay`, `apt`, `dnf`, `pip`, `npm`, `snap`...) or is a shell wrapper
(`sh -c`, `env X=1 bash -c`, `eval`); or when its `TryExec` program is missing. Over-
blocking is intended: a harmless entry that mentions one of these words is left out
too (a missing row costs a search, a wrong one a mistake). Look-alike letters from
other scripts are not caught. Keys are plain tokens only (`app:` letters, digits and
`. _ + -`, Windows names also space and `( ) & '`; `win:` is `0x<hex>` or
`win-<digits>`), so a quote, slash, `..` or control character is never a key.

While the switch is on, the old `launch_app` applies the same test to its target (a name
or a desktop entry with that id or name that is not safe is refused, with a sentence
that points at `find` then `launch`) and `find_app` leaves such entries out, so the old
pair is no way round the list. `launch` itself is strict: it never falls back to running
the id as a program (`gtk-launch` failing is "would not start"), passes `--` before the
id, and refuses an id that starts with `-`.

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
  second lock. This covers `find` and `launch` only: the loop's other verbs
  (`windows`, `active_window`, the front-window note) still show titles to the model
  in private mode, as before this change (a follow-up). A terminal reads private mode
  where the rest of FRIDAY does (environment, `friday.env`, `state.json`). Titles are cut to 60 characters and secret-like text in them is masked.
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

Left out: settings pages and switches by name as rows (above), the `safe` field (above),
a cache, and any Windows run on a real host.

## Windows

The shared module is written against the desktop adapter, so it has no Windows code
of its own: apps from `findapp`, windows from `list`. The adapter's `windows` verb
gains `ids: true` and `focus_window` gains `id`. It is built and unit-tested against
a stand-in host in CI, and never run on a real Windows host here (a follow-up pass).
