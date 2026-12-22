#!/usr/bin/env python3
"""A stand-in for `pw-record --raw ... -` that makes its own sound: generated
tones and quiet, paced in real time like a microphone, never a real device and
never a recording of anyone. Writes 16 kHz mono s16le to stdout.

  fake_mic.py PLAN [--repeat N]

PLAN is comma-separated: silence:SECS, tone:SECS, stall:SECS. A stall sends
nothing for that long and does not send the audio it covers (what a capture
that dropped samples looks like); the audio after it is the audio that came next.
"""

import math
import sys
import time

RATE = 16000
FRAME = RATE // 10


def frames(kind, secs):
    for k in range(round(secs * 10)):
        if kind == "tone":
            yield b"".join(
                int(4000 * math.sin(2 * math.pi * 220 * (k * FRAME + i) / RATE)).to_bytes(
                    2, "little", signed=True
                )
                for i in range(FRAME)
            )
        else:
            yield b"".join(
                int(20 * math.sin(i)).to_bytes(2, "little", signed=True) for i in range(FRAME)
            )


def main():
    plan = sys.argv[1].split(",")
    repeat = int(sys.argv[sys.argv.index("--repeat") + 1]) if "--repeat" in sys.argv else 1
    out = sys.stdout.buffer
    due = time.monotonic()
    for _ in range(repeat):
        for step in plan:
            kind, secs = step.split(":")
            if kind == "stall":
                time.sleep(float(secs))
                due += float(secs)
                continue
            for frame in frames(kind, float(secs)):
                due += 0.1
                wait = due - time.monotonic()
                if wait > 0:
                    time.sleep(wait)
                try:
                    out.write(frame)
                    out.flush()
                except BrokenPipeError:
                    return


if __name__ == "__main__":
    main()
