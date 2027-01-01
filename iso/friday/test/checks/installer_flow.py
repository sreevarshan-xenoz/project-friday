#!/usr/bin/env python3
"""Drive the live-ISO configurator through a pty with scripted keystrokes.

Covers the paths that once broke: invalid hostname/username and a mismatched
password must re-prompt (not exit), timezone/keymap search must pick real
values, the review screen must allow editing, and the final spec must reach
the installer. Disks, the installer and network are stubbed.

usage: installer_flow.py <configurator> <stub_dir> [multi]

multi: pick Gemini, Groq (no key) and local AI (Ollama, Light) instead of
the default free models.
alongside: the disk has Windows (STUB_WINDOWS=1): install next to it.
"""

import atexit
import fcntl
import os
import pty
import re
import select
import shutil
import struct
import sys
import tempfile
import termios
import time

configurator, stub_dir = sys.argv[1], sys.argv[2]
MULTI = sys.argv[3:] == ["multi"]
ALONGSIDE = sys.argv[3:] == ["alongside"]
UP, DOWN, ENTER, CTRL_U = "\x1b[A", "\x1b[B", "\r", "\x15"

# (seconds to wait for the screen, keys to send)
STEPS = [
    (6, ENTER),  # welcome: Let's begin
    (8, ENTER),  # disk: first (vda)
    *(
        [
            (4, ENTER),  # install alongside Windows (first)
            (3, "y"),  # BitLocker: I have the key
            (4, ENTER),  # size: the suggested one
            (3, ENTER),  # use it
            (3, ENTER),  # Windows starts as now
        ]
        if ALONGSIDE
        else []
    ),
    (4, "kolkata"),
    (2, ENTER),  # timezone search
    (4, "uk"),
    (2, ENTER),  # keymap search: before any password, which is typed with it
    (3, CTRL_U + "My Box" + ENTER),  # invalid hostname (space)
    (2, CTRL_U + "mybox" + ENTER),
    (2, CTRL_U + "Bob" + ENTER),  # invalid username (uppercase)
    (2, CTRL_U + "alice" + ENTER),
    *(
        [
            (2, "Alice Example" + ENTER),  # git name
            (2, "not-an-email" + ENTER),  # rejected
            (2, CTRL_U + "alice@example.com" + ENTER),
            (2, "alice-gh" + ENTER),  # GitHub username
            (2, "y"),  # back up to GitHub: yes
        ]
        if MULTI
        else [
            (2, ENTER),  # git name: skip
            (2, ENTER),  # email: skip
            (2, ENTER),  # GitHub username: skip
            (2, ENTER),  # GitHub backup: default No
        ]
    ),
    (2, "abc" + ENTER),
    (2, "abd" + ENTER),  # mismatch
    (2, "secret1" + ENTER),
    (2, "secret1" + ENTER),
    (3, ENTER),  # autologin? default No
    (3, ENTER),  # encrypt the disk? default Yes
    (3, "n"),  # FRIDAY's look? choose my own
    (3, ENTER),  # desktop colours: FRIDAY Shell Core (default)
    (2, DOWN),
    (1, ENTER),  # window manager: niri
    (2, DOWN * 3),
    (1, ENTER),  # style: Island (after Aperture, the default, Lean and Ember)
    (2, DOWN * 5 + ENTER),  # desktop pet: Nox (after Cookie, the default, and four more)
    (2, ENTER),  # login theme
    (
        (3, DOWN + ENTER) if MULTI else (3, ENTER)
    ),  # wallpaper engine: Skwd-wall in multi, default (swaybg) otherwise
    (4, "x"),  # features: desktop control off
    (1, DOWN * 3),
    (1, "x"),  # window text off (on by default)
    *([(1, DOWN * 2), (1, "x")] if MULTI else []),  # automatic upgrades off (on by default)
    (1, ENTER),
    *(
        [
            (3, "y"),  # accessibility: set it up
            (3, DOWN + ENTER),  # text size: Large
            (2, "y"),  # high contrast
            (2, "y"),  # reduce motion
            (2, "n"),  # reduce transparency: no
            (2, "y"),  # Orca
        ]
        if MULTI
        else [(3, ENTER)]  # accessibility: skip
    ),
    *(
        [
            (4, "x"),  # browsers: Brave
            (1, DOWN * 2 + "x"),  # Zen
            (1, ENTER),
            (3, DOWN + ENTER),  # links: Zen
            (3, DOWN * 3 + "x"),  # editors: Zed (after All, VS Code, Code - OSS)
            (1, ENTER),
            (3, "x"),  # agents: All of these
            (1, ENTER),
            (3, DOWN + ENTER),  # files: Thunar
            (2, ENTER),  # terminal: Kitty
            (2, DOWN * 3 + ENTER),  # videos: None
            (2, ENTER),  # pictures: Loupe
            (2, DOWN + ENTER),  # PDFs: Zathura
            (3, DOWN + ENTER),  # music: riff, not at login
            (3, DOWN * 3 + "x"),  # more apps: Obsidian
            (1, ENTER),
            (6, DOWN + "x"),  # AI: Gemini
            (1, DOWN + "x"),  # Groq
            (
                1,
                DOWN * 7 + "x",
            ),  # Local AI (last, after NVIDIA NIM, Runcrate, AxForge, Empero, OpenRouter, Cerebras)
            (1, ENTER),
            (3, "gem-key-123456" + ENTER),  # Gemini key
            (3, ENTER),  # Groq: no key, skipped
            (5, ENTER),  # engine: Ollama
            (4, ENTER),  # preset: Light (first; no GPU)
            (3, UP + ENTER),  # free AI models: Yes (may train)
        ]
        if MULTI
        else [
            (4, ENTER),  # browsers: default (Chromium only)
            (3, ENTER),  # editors: none
            (3, ENTER),  # agents: none
            (3, ENTER),  # files: Nautilus
            (2, ENTER),  # terminal: Kitty
            (2, ENTER),  # videos: mpv
            (2, ENTER),  # pictures: Loupe
            (2, ENTER),  # PDFs: Papers
            (3, ENTER),  # music: riff, opening in the tray (the default)
            (3, ENTER),  # more apps: none
            (6, ENTER),  # AI: OpenCode Zen (first, default)
            (3, ENTER),  # no key: free models
            (3, ENTER),  # free AI models: default highlighted No
        ]
    ),
    (4, DOWN * 2),
    (1, ENTER),  # review: Change names
    (3, ENTER),
    (2, ENTER),  # keep names
    (4, ENTER),  # review: Install
    (2, "y"),  # confirm erase
    (6, ""),
]

# The configurator ends in a menu with "Reboot" and "Power off". A scripted run
# that lands there must never reach the real machine (a stray keypress once
# rebooted a developer's laptop): the power commands are replaced here, first
# on PATH, whatever the stub directory holds.
POWER_COMMANDS = ("systemctl", "reboot", "poweroff", "shutdown", "halt")
power_guard = tempfile.mkdtemp(prefix="friday-power-guard-")
for name in POWER_COMMANDS:
    stub = os.path.join(power_guard, name)
    log = f"{power_guard}/blocked.log"
    with open(stub, "w") as f:
        f.write(f'#!/bin/bash\necho "blocked in the test: {name} $*" >> "{log}"\nexit 0\n')
    os.chmod(stub, 0o755)
atexit.register(shutil.rmtree, power_guard, True)
guarded_path = power_guard + ":" + stub_dir + ":" + os.environ["PATH"]
for name in POWER_COMMANDS:
    found = shutil.which(name, path=guarded_path)
    if found != os.path.join(power_guard, name):
        sys.exit(f"installer_flow: {name} would resolve to {found}, not the guard: refusing to run")

# The configurator calls the friday wrapper (local-ai, free-models-train...): it
# must write into a temporary home, never the real one.
test_home = tempfile.mkdtemp(prefix="friday-flow-home-")
atexit.register(shutil.rmtree, test_home, True)

pid, fd = pty.fork()
if pid == 0:
    os.environ.update(
        TERM="xterm-256color",
        FRIDAY_FAST="1",
        FRIDAY_ASSUME_UEFI="1",
        PATH=guarded_path,
        HOME=test_home,
        XDG_CONFIG_HOME=test_home + "/.config",
        XDG_STATE_HOME=test_home + "/.local/state",
        XDG_CACHE_HOME=test_home + "/.cache",
        XDG_DATA_HOME=test_home + "/.local/share",
    )
    os.execv(configurator, [configurator])

fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 110, 0, 0))
out = b""


def pump(seconds: float) -> None:
    global out
    end = time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], 0.1)
        if ready:
            try:
                out += os.read(fd, 65536)
            except OSError:
                return


for wait, keys in STEPS:
    pump(wait)
    if keys:
        os.write(fd, keys.encode())
pump(2)
os.kill(pid, 9)

text = re.sub(
    r"\x1b\[[0-9;?<>=]*[A-Za-z]|\x1b\][^\x07]*\x07|\x1b[()][A-Z0-9]",
    "",
    out.decode("utf-8", "replace"),
)
env_lines = [line for line in text.splitlines() if "INSTALLER-ENV" in line]

checks = {
    "FRIDAY greets the user": "Hello. I'm FRIDAY." in text,
    "network check passes": "Online." in text,
    "invalid hostname re-prompts": "Use lowercase letters" in text,
    "invalid username re-prompts": "Start with a lowercase letter" in text,
    "password mismatch re-prompts": "didn't match" in text,
    "review screen shown": (
        "Last check: add FRIDAY next to Windows on /dev/vda"
        if ALONGSIDE
        else "Last check: erase /dev/vda"
    )
    in text,
    "autologin defaults to off": "Password required at login" in text,
    "encryption defaults to on": "Disk will be encrypted (LUKS2)" in text,
    "review shows encryption": "(encrypted)" in text,
    "review lists what FRIDAY may do": "Allowed" in text and "app name" in text,
    "review lists browsers": "Browsers" in text,
    "wallpaper engine step shows disclaimer": (
        "separate open-source program (MIT)" in text and "Wallhaven and Steam" in text
    ),
    "free AI models step shows disclaimer": "Free model providers may log your prompts" in text,
    "installer received the spec": bool(env_lines),
    "keyboard is chosen before the password": 0
    <= text.find("Keyboard: uk")
    < text.find("Choose a password"),
    "riff is offered before the list with Spotify in it": 0
    <= text.find("A music player?")
    < text.find("Music · Spotify"),
}
if MULTI:
    checks.update(
        {
            "a provider with no key is skipped, in words": "skipped Groq" in text,
            "the machine is described": "This computer: 16 GB memory" in text,
            "the preset says text only": "qwen3:4b" in text and "text only" in text,
            "review lists every choice": "Gemini (key ••••3456)" in text
            and "Local: qwen3:4b on Ollama (text only, backs up cloud)" in text,
            "review shows chosen browsers": "Zen (default)" in text and "Brave" in text,
            "review shows the editor picked": "Editors     Zed" in text,
            "All of these picks every agent": "OpenCode, Claude Code, Codex, Gemini CLI" in text,
            "a bad email is refused": "doesn't look like an email address" in text,
            "review shows git and the backup": (
                "Alice Example <alice@example.com> · GitHub alice-gh · backups to GitHub" in text
            ),
            "review shows the accessibility choices": (
                "Access      large text, high contrast, less motion, screen reader (Orca)" in text
            ),
            "the installer got the accessibility choices": "a11y=[2|true|true|false|true]" in text,
            "review shows everyday apps": "Everyday    Thunar · Kitty · Loupe · Zathura" in text,
            "review shows riff without the tray": "Music       riff " in text
            and "opens in the tray" not in text,
            "review shows wallpaper engine": (
                "Wallpaper   Skwd-wall (beta, animated wallpapers)" in text
            ),
            "review shows free AI choice": "Free AI     fast free models on" in text,
        }
    )
else:
    checks["the review says upgrades are automatic by default"] = "automatic FRIDAY updates" in text
    checks["accessibility is skipped by default"] = (
        "Access      unchanged" in text and "a11y=[1|false|false|false|false]" in text
    )
    checks["AI defaults to OpenCode Zen free models"] = "OpenCode Zen free models (no key)" in text
    checks["review shows default browser"] = "Chromium (default)" in text
    checks["riff is on by default, opening in the tray"] = (
        "Music       riff, opens in the tray at login" in text
    )
    checks["review shows default wallpaper engine"] = "Wallpaper   FRIDAY default (swaybg)" in text
    checks["review shows free AI defaults to No"] = "Free AI     named free models only" in text
if ALONGSIDE:
    checks.update(
        {
            "the system on the disk is named": "This disk already has Windows on it." in text,
            "BitLocker is warned about": "encrypted with BitLocker" in text,
            "a size is suggested": "I'd use 80 GB" in text,
            "the size is judged": "Good: room for FRIDAY" in text,
            "the review says nothing is erased": "Windows and its files stay as they are" in text,
        }
    )
env = env_lines[-1] if env_lines else ""
ai_spec = (
    [
        ("ai", "[gemini]"),
        ("keys", "[gemini]"),
        ("local", "[ollama:qwen3:4b:4096]"),
        ("free_train", "yes"),
    ]
    if MULTI
    else [("ai", "[]"), ("keys", "[]"), ("local", "[::]"), ("free_train", "no")]
)
browser_spec = (
    [
        ("browsers", "[brave zen]"),
        ("default_browser", "zen"),
        ("editors", "[zed]"),
        ("agents", "[opencode claude codex gemini agy cline kilo]"),
        ("files", "thunar"),
        ("term", "kitty"),
        ("video", "none"),
        ("pdf", "zathura"),
        ("more", "[obsidian]"),
        ("riff", "[riff]"),
        ("git", "[Alice Example|alice@example.com|alice-gh]"),
        ("ghbackup", "true"),
    ]
    if MULTI
    else [
        ("browsers", "[]"),
        ("default_browser", "chromium"),
        ("editors", "[]"),
        ("agents", "[]"),
        ("files", "nautilus"),
        ("term", "kitty"),
        ("video", "mpv"),
        ("pdf", "papers"),
        ("more", "[]"),
        ("riff", "[riff riff-tray]"),
        ("git", "[||]"),
        ("ghbackup", "false"),
    ]
)
for key, want in (
    ai_spec
    + browser_spec
    + [
        ("disk", "/dev/vda"),
        *(
            [
                ("erase", ""),
                ("mode", "alongside"),
                ("alongside", "/dev/vda"),
                ("size", "81920"),
                ("bootdefault", "other"),
                ("bitlocker_ack", "1"),
            ]
            if ALONGSIDE
            else [("erase", "/dev/vda"), ("mode", "erase")]
        ),
        ("host", "mybox"),
        ("user", "alice"),
        ("pw", "secret1"),
        ("tz", "Asia/Kolkata"),
        ("kb", "uk"),
        ("autologin", "false"),
        ("encrypt", "true"),
        ("interactive", "1"),
        ("session", "niri"),
        ("style", "Island"),
        ("pet", "Nox"),
        ("wallpaper", "skwd" if MULTI else "swaybg"),
        ("desktop", "false"),
        ("tasks", "true"),
        ("appname", "true"),
        ("screentext", "false"),
        ("upgrade", "false" if MULTI else "true"),  # on by default; one run turns it off
    ]
):
    checks[f"spec {key}={want}"] = f"{key}={want}" in env

ok = True
for name, good in checks.items():
    print(("  \x1b[32m✓\x1b[0m " if good else "  \x1b[31m✗\x1b[0m ") + name)
    ok &= good
if not ok:
    print("---- screen tail ----")
    print("\n".join(text.splitlines()[-40:]))
sys.exit(0 if ok else 1)
