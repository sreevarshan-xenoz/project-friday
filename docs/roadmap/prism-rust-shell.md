# Prism: a Rust shell as an option for FRIDAY (looked at 2026-12-04)

Source: <https://github.com/Hellcat5011/prism> (GPL-3.0-or-later, 42 stars,
first commit 2026-10-29, one squashed commit, "fully vibe-coded" by its own
README). Read only, nothing built or run on the owner's laptop.

## What it is

A whole Wayland shell in one Rust workspace, about 92,000 lines: bar, dock,
launcher and search, notification server and center, desktop widgets, lock
screen, greeter, polkit agent, its own Secret Service keyring, screenshots,
recording and OCR, phone sync through KDE Connect, a settings app. It draws
with cairo and pango straight into Wayland layer surfaces (`wayland-client`,
`wlr` layer shell, `zbus`, `pipewire`), runs one resident process
(`prismd`), and claims 0% CPU at rest. It started as a Quickshell/QML shell,
like FRIDAY Shell. Targets MangoWM; Niri and Hyprland get config snippets
(`deploy/prism-hyprland.lua`).

## Against FRIDAY Shell today

| | FRIDAY Shell | Prism |
|---|---|---|
| Language | QML on Quickshell, 10.5k lines, 89 files | Rust, 92k lines, own cairo drawing code |
| Process model | Quickshell plus separate daemon, state read from `state.json` | one resident process |
| Memory | about 60 MB per always-on surface measured in the VM | not measured here; native drawing should be lighter |
| Talks to FRIDAY core | files and the socket | could call the Rust core in the same process |
| Motion, blur, layout | QML gives them for free | has to be drawn by hand |
| Accessibility | Qt/AT-SPI | none seen |
| Windows | no | no (Windows stays WPF) |

## Measured in the VM (2026-12-04)

Installed FRIDAY OS v0.21.0 in the test VM (4 GB, 2 CPUs), pinned Hyprland,
no windows open, 60 s idle windows from `/proc` deltas. Prism v0.3.2 was run
from the extracted release package (checksum matched), never installed;
its greeter, lock screen and keyring were not run. VM only.

| | FRIDAY Shell | Prism |
|---|---|---|
| Shell RSS | quickshell 500 MB (PSS 443 MB) + daemon 31 MB | prismd 29 MB + prism-ui 67 MB = 96 MB |
| Shell CPU | 1.55% | 0.06% |
| Shell context switches/s | 53 | 0.1 |
| Hyprland CPU | 6.1% | 0.07% |
| Whole system | 5.4% of 2 CPUs | 0.29% of 2 CPUs |
| Used memory | about 1220 MB | 925 MB (about 300 MB less) |

Not like for like: Prism showed desktop widgets only, with no always-on bar,
dock or pet, while FRIDAY Shell had its bar, pet and widgets. Prism's first-run
guide, animating under a full-screen scrim, cost Hyprland 116% CPU until it
was dismissed. Prism's notification server took over the moment FRIDAY Shell
stopped and has no off switch. Cold start time and `perf` wakeups were not
measured. The single quickshell process at 500 MB is far above the 60 MB per
surface noted earlier and is worth its own look.

### The 500 MB was mostly the VM (follow-up, same day)

quickshell's memory is software OpenGL. The VM has no GPU, so Qt renders
through Mesa llvmpipe (about 80 to 95 MB of CPU buffers per GL context, four
contexts, plus libLLVM). Forcing Qt's own software backend
(`QT_QUICK_BACKEND=software`) took quickshell from 507 MB to 164 MB RSS
(anonymous memory 386 MB to 68 MB). Switching the pet off, `MALLOC_ARENA_MAX=2`
and `LP_NUM_THREADS=0` changed nothing; `QSG_RENDER_LOOP=basic` cut anonymous
memory by about 70 MB but not total RSS. The shell source has no blur effects
or oversized images. Prism draws with cairo on the CPU and never creates a GL
context, so the first table compares a software-GL shell with a CPU-drawn one;
it says little about a machine with a real GPU, which was not measured.

Reading: the 5x gap is mostly a VM artifact and is not by itself a reason to
rewrite. The cheap fixes are to use the software scenegraph when the renderer
is llvmpipe (extend `shell_software_render` in `packaging/linux/friday`) and
to keep fewer full-screen always-up surfaces (`friday-corner`,
`friday-desktop`). A fair comparison needs a real GPU and a bar and pet on
Prism's side.

## Is it worth it

Worth keeping as an option, not worth a rewrite now.

For: the resource budget is a hard rule here, and a native single process is
the clearest way to cut the per-surface cost. FRIDAY's core is already Rust,
so a Rust shell could use it directly. The licence allows porting (AGENTS.md:
GPL/AGPL/MIT rices may be ported with the upstream header kept and a line in
`CREDITS.md`, each port switchable).

Against: rewriting FRIDAY Shell's 89 QML files on a hand-drawn cairo toolkit
is months of work, and the spring motion and blur would have to be rebuilt.
The project is five weeks old, one commit, no review history. Its lock
screen, greeter and keyring replacement are security-sensitive and not
something to ship unaudited. Hyprland support is a snippet, and it is not
checked that it works with the Hyprland pinned in Omarchy's config.

## Plan (small, behind a switch)

1. **Measured twice (above).** Next, only if wanted: measure FRIDAY Shell on
   a real GPU, give Prism a bar and pet-sized surface, count wakeups with
   `perf`, and time a cold start.
2. **If it wins:** offer it the way end-4's Dots-Hyprland is offered, a
   vendored non-default option switchable in FRIDAY Settings, with its
   copyright header and a CREDITS.md line. FRIDAY's ask box, answer card and
   pet would need a small Rust or layer-shell front end; that is the real
   cost, not the bar or launcher.
3. **If it does not:** borrow single ideas (the 0%-idle redraw rule, the
   Material You colours from matugen) into FRIDAY Shell and stop.

Not decided: whether FRIDAY's own ask UI should ever be native Rust. That
waits on step 1.
