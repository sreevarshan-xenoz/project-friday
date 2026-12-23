#!/usr/bin/env python3
"""Record at press (F18, slices I3/I4): the protocol between the Windows tray and
`friday-ctl listen hold --at-press`, driven the way the tray drives it, against a fake
microphone (FRIDAY_MIC_WAV, a WAV that "plays" in real time from the press: no real
microphone or speaker is opened and nobody is recorded).

  hold_press.py CTL WAV --first-word WORD   what is heard is read as words (real recognizer);
                                            WAV may be a folder of WAVs to join
  hold_press.py CTL WAV --marks             a stand-in recognizer says what the recording held

The tray itself is not driven here (key events do not reach it on the runner); the same decision
class has its own tests (windows-tray/FridayTray.Tests/PressDecisionTests.cs) and this drives the
child process through the very calls the tray makes: started at the press, "hold" on its input
after the delay, the input closed at the release, or the process ended for a tap.
"""

import argparse
import os
import re
import subprocess
import sys
import tempfile
import time
import wave

DELAY = 0.4  # the hold delay
EXIT_TAP = 5
EXIT_NO_MIC = 4
EXIT_NOTHING_HEARD = 1


class Press:
    """One press at t=0: everything is timed from it, and the fake microphone began then."""

    def __init__(self, ctl, wav, scratch, extra_env=None):
        self.ctl, self.wav, self.scratch = ctl, wav, scratch
        # A microphone known to be wired unless a scenario says otherwise (the runner has no
        # real one to ask: not known would wait for the hold, like a Bluetooth one).
        self.extra_env = {"FRIDAY_MIC_BUS": "wired", **(extra_env or {})}
        self.t0 = time.time()

    def at(self, secs):
        wait = self.t0 + secs - time.time()
        if wait > 0:
            time.sleep(wait)

    def start(self, at_press=True):
        env = dict(os.environ)
        env.update(
            FRIDAY_MIC_WAV=self.wav,
            FRIDAY_MIC_T0=str(int(self.t0 * 1_000_000)),
            TEMP=self.scratch,
            TMP=self.scratch,
            XDG_RUNTIME_DIR=self.scratch,
        )
        env.update(self.extra_env)
        args = [self.ctl, "listen", "hold"] + (["--at-press"] if at_press else [])
        return subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
        )


def finish(proc, timeout=60):
    out = proc.stdout.read().decode(errors="replace").strip()
    proc.wait(timeout=timeout)
    return proc.returncode, out


def hold(press, *, start=0.0, say_hold=DELAY, release=1.6, at_press=True):
    """A hold: the recorder starts at `start` (late if it is after the press), the tray says hold
    at `say_hold`, the key is let go at `release`."""
    press.at(start)
    proc = press.start(at_press)
    if at_press:
        press.at(say_hold)
        proc.stdin.write(b"hold\n")
        proc.stdin.flush()
    press.at(release)
    proc.stdin.close()
    return finish(proc)


def tap_kill(press, release):
    """A tap as the tray ends it: the process is killed, and nothing waits for it."""
    proc = press.start()
    press.at(release)
    proc.kill()
    proc.wait(timeout=10)
    return proc


def tap_closed(press, release):
    """The tray is gone (or never said hold): the input closes with no hold."""
    proc = press.start()
    press.at(release)
    proc.stdin.close()
    return finish(proc, timeout=10)


def join_wavs(folder, out):
    """The WAVs of a folder (the sentences `friday-ctl say` dumps), one after another."""
    names = sorted(n for n in os.listdir(folder) if n.endswith(".wav"))
    with wave.open(out, "wb") as joined:
        for i, name in enumerate(names):
            with wave.open(os.path.join(folder, name)) as part:
                if i == 0:
                    joined.setparams(part.getparams())
                joined.writeframes(part.readframes(part.getnframes()))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ctl")
    ap.add_argument("wav")
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--first-word")
    mode.add_argument("--marks", action="store_true")
    a = ap.parse_args()
    fails = []
    if os.path.isdir(a.wav):
        a.wav = join_wavs(a.wav, os.path.join(tempfile.mkdtemp(prefix="friday-said-"), "in.wav"))

    def check(ok, what):
        print(("  ok   " if ok else "  FAIL ") + what)
        if not ok:
            fails.append(what)

    def has_first_word(text):
        if a.marks:
            return "first-word-frames=3" in text
        return re.search(rf"\b{re.escape(a.first_word)}\b", text, re.I) is not None

    scratch = tempfile.mkdtemp(prefix="friday-hold-press-")

    def leftovers():
        return sorted(os.listdir(scratch))

    # 1. The first word: heard with the microphone open from the press, lost when it
    # opens after the delay.
    code, text = hold(Press(a.ctl, a.wav, scratch))
    check(
        code == 0 and has_first_word(text),
        f"opened at the press: the first word is heard ({code}, {text!r})",
    )
    code2, text2 = hold(Press(a.ctl, a.wav, scratch), start=DELAY, at_press=False, release=1.6)
    check(
        code2 == 0 and not has_first_word(text2),
        f"opened after the delay (the old order): the first word is lost ({code2}, {text2!r})",
    )

    # 2. A Bluetooth (or unknown) microphone: the stream waits for the hold, so the first
    # word is lost, and a tap never opens it.
    bt = {"FRIDAY_MIC_BUS": "bluetooth"}
    code, text = hold(Press(a.ctl, a.wav, scratch, bt))
    check(
        code == 0 and not has_first_word(text),
        f"a Bluetooth microphone waits for the hold ({code}, {text!r})",
    )
    code, text = tap_closed(Press(a.ctl, a.wav, scratch, bt), 0.25)
    check(
        code == EXIT_TAP and text == "",
        f"a tap on a Bluetooth microphone is a tap ({code}, {text!r})",
    )
    # Not known is treated like Bluetooth: today's order.
    unknown = {"FRIDAY_MIC_BUS": "unknown"}
    code, text = hold(Press(a.ctl, a.wav, scratch, unknown))
    check(
        code == 0 and not has_first_word(text),
        f"a microphone that is not known waits for the hold ({code}, {text!r})",
    )

    # 3. A tap keeps nothing: ended two ways (killed by the tray, or its input closed with no hold).
    code, text = tap_closed(Press(a.ctl, a.wav, scratch), 0.3)
    check(
        code == EXIT_TAP and text == "",
        f"a tap whose input closes with no hold: exit 5, nothing heard ({code}, {text!r})",
    )
    proc = tap_kill(Press(a.ctl, a.wav, scratch), 0.3)
    check(
        proc.returncode != 0 and proc.stdout.read() == b"",
        "a tap ended by the tray: the process is gone, nothing printed",
    )

    # 4. Twenty taps (alternately ended both ways, some before the process has done much):
    # no process, no file, no transcript.
    procs, said = [], []
    for n in range(20):
        p = Press(a.ctl, a.wav, scratch)
        release = (0.0, 0.05, 0.15, 0.3)[n % 4]
        if n % 2:
            procs.append(tap_kill(p, release))
        else:
            code, text = tap_closed(p, release)
            said.append((code, text))
    check(all(p.poll() is not None for p in procs), "20 taps: every process killed has ended")
    check(
        all(c == EXIT_TAP and t == "" for c, t in said),
        f"20 taps: the others exit 5 with no text ({said})",
    )
    check(leftovers() == [], f"20 taps: no file is left ({leftovers()})")

    # 5. A hold whose recorder starts late (it was started 0.7 s after the press, and was told hold
    # at once): whole from its start, not cut; a recorder that starts after the key is up
    # has heard nothing.
    press = Press(a.ctl, a.wav, scratch)
    press.at(0.7)
    proc = press.start()
    proc.stdin.write(b"hold\n")
    proc.stdin.flush()
    press.at(1.8)
    proc.stdin.close()
    code, text = finish(proc)
    check(
        code == 0 and text != "",
        f"a hold after a late start is heard whole from its start ({code}, {text!r})",
    )
    press = Press(a.ctl, a.wav, scratch)
    press.at(1.0)
    proc = press.start()
    proc.stdin.write(b"hold\n")
    proc.stdin.flush()
    proc.stdin.close()
    code, text = finish(proc)
    check(
        code == EXIT_NOTHING_HEARD and text == "",
        f"a hold that heard nothing is not a tap ({code}, {text!r})",
    )

    # 6. No microphone (a file that cannot be read stands for it): the process ends with 4 at once,
    # the tray says so only for a hold, and a tap does not wait for it. A microphone that is not
    # known says the same once the hold is told.
    press = Press(a.ctl, a.wav + ".missing", scratch)
    proc = press.start()
    code, text = finish(proc, timeout=20)
    check(code == EXIT_NO_MIC, f"no microphone: exit 4 ({code})")
    press = Press(a.ctl, a.wav + ".missing", scratch, unknown)
    proc = press.start()
    proc.stdin.write(b"hold\n")
    proc.stdin.flush()
    code, text = finish(proc, timeout=20)
    check(code == EXIT_NO_MIC, f"no microphone, not known: exit 4 after the hold ({code})")
    check(leftovers() == [], f"nothing is left in the temporary folder ({leftovers()})")

    if fails:
        print(f"hold press: {len(fails)} failure(s)")
        return 1
    print("hold press: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
