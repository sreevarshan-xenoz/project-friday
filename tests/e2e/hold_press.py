#!/usr/bin/env python3
"""Record at press (F18, slices I3/I4): the protocol between the Windows tray and
`friday-ctl listen hold --at-press`, driven the way the tray drives it, against a fake
microphone (FRIDAY_TEST_MIC_WAV, a WAV that "plays" in real time from the press: no real
microphone or speaker is opened and nobody is recorded).

  hold_press.py CTL WAV --first-word WORD   what is heard is read as words (real recognizer);
                                            WAV may be a folder of WAVs to join
  hold_press.py CTL WAV --marks             a stand-in recognizer says what the recording held

The tray itself is not driven here (key events do not reach it on the runner); its decision
(windows-tray/FridayTray.Core/PressArbiter.cs) has its own tests, and this drives the child
process through the very words the tray writes: started at the press, `open` once the press is
still alive, `hold` after the delay, `end` and the input closed at the release, or the process
killed for a tap. A round the machine was too slow for (the recorder opened late, a hold heard
as more than nothing) is done again, up to three times; a hold taken for a tap always fails.
"""

import argparse
import itertools
import os
import re
import subprocess
import sys
import tempfile
import time
import wave
from collections.abc import Callable
from typing import IO

DELAY = 0.4  # the hold delay
EXIT_TAP = 5
EXIT_NO_MIC = 4
EXIT_NOTHING_HEARD = 1
SLOW = 0.09  # a recorder that opened later than this after the press missed the first word's start


COUNT = itertools.count()


class Press:
    """One press at t=0: everything is timed from it, and the fake microphone began then."""

    def __init__(
        self, ctl: str, wav: str, scratch: str, notes: str, extra_env: dict[str, str] | None = None
    ) -> None:
        self.ctl, self.wav, self.scratch = ctl, wav, scratch
        # Numbered, not named by the clock: two presses inside one tick of Windows' clock shared a
        # note, and the second one's microphone read as the first one's.
        self.note = os.path.join(notes, f"opened-{next(COUNT)}")
        # A microphone known to be built in unless a scenario says otherwise (the runner has no
        # real one to ask: not known would wait for the hold, like a Bluetooth one).
        self.extra_env = {"FRIDAY_TEST_MIC_BUS": "wired", **(extra_env or {})}
        self.t0 = time.time()
        self.proc: subprocess.Popen[bytes] | None = None

    def at(self, secs: float) -> None:
        wait = self.t0 + secs - time.time()
        if wait > 0:
            time.sleep(wait)

    def start(self, at_press: bool = True, say_open: bool = True) -> subprocess.Popen[bytes]:
        env = dict(os.environ)
        env.update(
            FRIDAY_TEST_MIC_WAV=self.wav,
            FRIDAY_TEST_MIC_T0=str(int(self.t0 * 1_000_000)),
            FRIDAY_TEST_MIC_NOTE=self.note,
            TEMP=self.scratch,
            TMP=self.scratch,
            XDG_RUNTIME_DIR=self.scratch,
        )
        env.update(self.extra_env)
        args = [self.ctl, "listen", "hold"] + (["--at-press"] if at_press else [])
        self.proc = subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
        )
        if at_press and say_open:
            self.say(b"open\n")
        return self.proc

    def stdin(self) -> IO[bytes]:
        assert self.proc is not None and self.proc.stdin is not None
        return self.proc.stdin

    def say(self, word: bytes) -> None:
        self.stdin().write(word)
        self.stdin().flush()

    def opened_at(self) -> float | None:
        """When the fake microphone was opened (seconds after the press), or None if it was not."""
        try:
            with open(self.note) as f:
                return int(f.read()) / 1_000_000 - self.t0
        except (OSError, ValueError):
            return None

    def kill(self) -> None:
        assert self.proc is not None
        self.proc.kill()
        self.proc.wait(timeout=10)

    def finish(self, timeout: float = 60) -> tuple[int, str]:
        assert self.proc is not None and self.proc.stdout is not None
        out = self.proc.stdout.read().decode(errors="replace").strip()
        self.proc.wait(timeout=timeout)
        return self.proc.returncode, out


def hold(
    press: Press,
    start: float = 0.0,
    say_hold: float = DELAY,
    release: float = 1.6,
    plain: bool = False,
) -> tuple[int, str]:
    """A hold: the recorder starts at `start` (late if it is after the press), the tray says hold
    at `say_hold`, the key is let go at `release`. `plain`: the old order, no words on stdin."""
    press.at(start)
    press.start(at_press=not plain)
    if not plain:
        press.at(say_hold)
        press.say(b"hold\n")
    press.at(release)
    if not plain:
        press.say(b"end\n")
    press.stdin().close()
    return press.finish()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("ctl")
    ap.add_argument("wav")
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--first-word")
    mode.add_argument("--marks", action="store_true")
    ap.add_argument("--late-word", help="a word spoken after 0.7 s: a late hold must still have it")
    a = ap.parse_args()
    fails: list[str] = []
    if os.path.isdir(a.wav):
        out = os.path.join(tempfile.mkdtemp(prefix="friday-said-"), "in.wav")
        with wave.open(out, "wb") as joined:
            for i, name in enumerate(sorted(n for n in os.listdir(a.wav) if n.endswith(".wav"))):
                with wave.open(os.path.join(a.wav, name)) as part:
                    if i == 0:
                        joined.setparams(part.getparams())
                    joined.writeframes(part.readframes(part.getnframes()))
        a.wav = out

    def check(ok: bool, what: str) -> None:
        print(("  ok   " if ok else "  FAIL ") + what, flush=True)
        if not ok:
            fails.append(what)

    def has_first_word(text: str) -> bool:
        if a.marks:
            return "first-word-frames=3" in text
        return re.search(rf"\b{re.escape(a.first_word or '')}\b", text, re.I) is not None

    def wait_opened(p: Press) -> bool:
        """True once the fake microphone has been opened (the process is up and running)."""
        deadline = time.time() + 10
        while p.opened_at() is None and time.time() < deadline:
            time.sleep(0.02)
        return p.opened_at() is not None

    def samples_heard(text: str) -> int | None:
        found = re.search(r"samples=(\d+)", text)
        return int(found.group(1)) if found else None

    scratch = tempfile.mkdtemp(prefix="friday-hold-press-")
    notes = tempfile.mkdtemp(prefix="friday-hold-notes-")

    def make(wav: str | None = None, env: dict[str, str] | None = None) -> Press:
        return Press(a.ctl, wav or a.wav, scratch, notes, env)

    def leftovers() -> list[str]:
        return sorted(os.listdir(scratch))

    def again(round_: Callable[[], tuple[bool, str]], what: str) -> None:
        """A round the machine may be too slow for is done again (three tries); the last counts."""
        ok, note = False, ""
        for _ in range(3):
            ok, note = round_()
            if ok:
                break
        check(ok, f"{what} ({note})")

    # 1. The first word: heard with the microphone open from the press, lost when it opens after
    # the delay (the old order).
    def on_round() -> tuple[bool, str]:
        p = make()
        code, text = hold(p)
        opened = p.opened_at()
        if opened is None or opened > SLOW:
            return False, f"too slow: opened at {opened}"
        return code == 0 and has_first_word(text), f"{code}, {text!r}"

    again(on_round, "opened at the press: the first word is heard")

    p = make()
    code, text = hold(p, start=DELAY, release=1.6, plain=True)
    check(
        code == 0 and not has_first_word(text),
        f"opened after the delay (the old order): the first word is lost ({code}, {text!r})",
    )

    # 2. A Bluetooth microphone, or one not known, is not opened before the hold: proved by the
    # fake microphone's own note of when it opened (none before hold), and the first word is lost.
    for name, env in (
        ("a Bluetooth microphone", {"FRIDAY_TEST_MIC_BUS": "bluetooth"}),
        ("a microphone that is not known", {"FRIDAY_TEST_MIC_BUS": "unknown"}),
    ):
        p = make(env=env)
        p.at(0.0)
        p.start()
        p.at(0.3)
        before = p.opened_at()
        p.at(DELAY)
        p.say(b"hold\n")
        deadline = time.time() + 10
        while p.opened_at() is None and time.time() < deadline:
            time.sleep(0.02)
        after = p.opened_at()
        p.at(1.6)
        p.say(b"end\n")
        p.stdin().close()
        code, text = p.finish()
        check(
            before is None and after is not None and after >= DELAY - 0.01,
            f"{name} is not opened before the hold (opened at {before} / {after})",
        )
        check(
            code == 0 and not has_first_word(text),
            f"{name}: the first word is lost, as before ({code}, {text!r})",
        )
        p = make(env=env)
        p.start()
        p.at(0.25)
        p.stdin().close()
        code, text = p.finish(timeout=10)
        check(
            code == EXIT_TAP and text == "" and p.opened_at() is None,
            f"a tap on {name}: exit 5 and the microphone was never opened ({code})",
        )

    # 3. A tap keeps nothing: ended two ways (its input closed with no hold, or killed by the tray).
    p = make()
    p.start()
    p.at(0.3)
    p.stdin().close()
    code, text = p.finish(timeout=10)
    check(code == EXIT_TAP and text == "", f"a tap whose input closes: exit 5, nothing ({code})")
    p = make()
    p.start()
    p.at(0.3)
    p.kill()
    check(p.proc is not None and p.proc.poll() is not None, "a tap ended by the tray: it is gone")

    # 4. A process killed before the tray said open never opens the microphone, however
    # late it starts.
    # A second process, started after the first and told `open`, opens its microphone: that
    # shows the first has had time to start too (a slow start cannot make this pass for nothing).
    p = make()
    p.start(say_open=False)
    q = make()
    q.start()
    started = wait_opened(q)
    p.at(0.5)
    never = p.opened_at() is None
    p.kill()
    q.kill()
    check(
        started and never and p.opened_at() is None,
        "killed before `open`, started and waiting: the microphone was never opened"
        f" (the other one opened: {started}, this one at {p.opened_at()})",
    )

    # 5. Twenty taps, ended both ways at different moments: no process, no file, no transcript.
    procs: list[subprocess.Popen[bytes]] = []
    said: list[tuple[int, str]] = []
    for n in range(20):
        p = make()
        p.start()
        p.at((0.0, 0.05, 0.15, 0.3)[n % 4])
        if n % 2:
            p.kill()
            assert p.proc is not None
            procs.append(p.proc)
        else:
            p.stdin().close()
            said.append(p.finish(timeout=10))
    check(all(q.poll() is not None for q in procs), "20 taps: every process killed has ended")
    check(all(c == EXIT_TAP and t == "" for c, t in said), f"20 taps: the others exit 5 ({said})")
    check(leftovers() == [], f"20 taps: no file is left ({leftovers()})")

    # 6. A hold whose recorder starts late (0.7 s after the press): whole from its start, not cut
    # short (the length is checked where the recognizer reports it).
    p = make()
    p.at(0.7)
    p.start()
    p.say(b"hold\n")
    p.at(1.8)
    p.say(b"end\n")
    p.stdin().close()
    code, text = p.finish()
    heard = samples_heard(text)
    check(code == 0 and text != "", f"a hold after a late start is heard ({code}, {text!r})")
    if a.late_word:
        check(
            re.search(rf"\b{re.escape(a.late_word)}\b", text, re.I) is not None,
            f"a hold after a late start has its first word ({a.late_word}) ({text!r})",
        )
    if a.marks:
        check(
            heard is not None and heard >= int((1.8 - 0.7 - 0.35) * 16_000),
            f"a hold after a late start is whole from its start ({heard} samples)",
        )

    # 7. A hold that heard nothing (told hold and end at once, long after the press) is not a tap.
    def nothing_round() -> tuple[bool, str]:
        q = make()
        q.at(1.0)
        q.start()
        q.say(b"hold\nend\n")
        q.stdin().close()
        c, t = q.finish()
        return c == EXIT_NOTHING_HEARD and t == "", f"{c}, {t!r}"

    again(nothing_round, "a hold that heard nothing is not a tap")

    # 8. The tray crashes after hold (input closes with no `end`): nothing is transcribed.
    p = make()
    p.start()
    up = wait_opened(p)
    p.at(DELAY)
    p.say(b"hold\n")
    p.at(1.0)
    p.stdin().close()
    code, text = p.finish(timeout=20)
    check(
        up and code == EXIT_TAP and text == "",
        f"the tray is gone after hold: nothing is transcribed ({code})",
    )

    # 9. No microphone (a file that cannot be read stands for it): exit 4 at once for a built-in
    # one, after the hold for one that is not known.
    p = make(wav=a.wav + ".missing")
    p.start()
    code, _ = p.finish(timeout=20)
    check(code == EXIT_NO_MIC, f"no microphone: exit 4 ({code})")
    p = make(wav=a.wav + ".missing", env={"FRIDAY_TEST_MIC_BUS": "unknown"})
    p.start()
    p.say(b"hold\n")
    code, _ = p.finish(timeout=20)
    check(code == EXIT_NO_MIC, f"no microphone, not known: exit 4 after the hold ({code})")
    check(leftovers() == [], f"nothing is left in the temporary folder ({leftovers()})")

    if fails:
        print(f"hold press: {len(fails)} failure(s)")
        return 1
    print("hold press: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
