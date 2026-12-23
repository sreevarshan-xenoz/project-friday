#!/usr/bin/env python3
"""A stand-in for `pw-record --raw ... -` that makes its own sound: generated
tones and quiet, paced in real time like a microphone, never a real device and
never a recording of anyone. Writes 16 kHz mono s16le to stdout.

  fake_mic.py PLAN [--repeat N]       raw samples to stdout (pw-record --raw ... -)
  fake_mic.py PLAN --wav FILE         a WAV file written when it is stopped (pw-record FILE)

PLAN is comma-separated: silence:SECS, tone:SECS, stall:SECS. A stall sends
nothing for that long and does not send the audio it covers (what a capture
that dropped samples looks like); the audio after it is the audio that came next.

With FAKE_MIC_T0 (epoch seconds, the key press) the microphone has been running
since then: the plan is the sound from T0 on, in frames of a tenth of a second on
a grid from T0, and a recorder that starts late joins at the frame it starts in,
so the sound before that is lost to it (no stalls in such a plan).
"""

import math
import os
import signal
import sys
import time
from collections.abc import Iterator

RATE = 16000
FRAME = RATE // 10


def frames(kind: str, secs: float) -> Iterator[bytes]:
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


def wav_header(n: int) -> bytes:
    return (
        b"RIFF"
        + (36 + n).to_bytes(4, "little")
        + b"WAVEfmt "
        + (16).to_bytes(4, "little")
        + (1).to_bytes(2, "little")
        + (1).to_bytes(2, "little")
        + RATE.to_bytes(4, "little")
        + (RATE * 2).to_bytes(4, "little")
        + (2).to_bytes(2, "little")
        + (16).to_bytes(2, "little")
        + b"data"
        + n.to_bytes(4, "little")
    )


def since_press(plan: list[str], t0: float, wav: str | None) -> None:
    """A microphone that has been on since t0: this recorder gets what comes from its start."""
    grid: list[bytes] = []
    for step in plan:
        kind, secs = step.split(":")
        grid.extend(frames(kind, float(secs)))
    quiet = next(frames("silence", 0.1))
    first = max(0, int((time.time() - t0) / 0.1))
    kept: list[bytes] = []
    out = sys.stdout.buffer
    if wav:

        def stop(*_: object) -> None:
            data = b"".join(kept)
            with open(wav, "wb") as f:
                f.write(wav_header(len(data)) + data)
            sys.exit(0)

        signal.signal(signal.SIGTERM, stop)
    j = first
    while True:
        wait = t0 + (j + 1) * 0.1 - time.time()
        if wait > 0:
            time.sleep(wait)
        frame = grid[j] if j < len(grid) else quiet
        j += 1
        if wav:
            kept.append(frame)
            continue
        try:
            out.write(frame)
            out.flush()
        except BrokenPipeError:
            return


def main() -> None:
    plan = sys.argv[1].split(",")
    if os.environ.get("FAKE_MIC_LOG"):
        # When this microphone began (epoch seconds): what a test can expect to have heard.
        with open(os.environ["FAKE_MIC_LOG"], "w") as f:
            f.write(f"{time.time():.6f}")
    if os.environ.get("FAKE_MIC_T0"):
        since_press(
            plan,
            float(os.environ["FAKE_MIC_T0"]),
            sys.argv[sys.argv.index("--wav") + 1] if "--wav" in sys.argv else None,
        )
        return
    repeat = int(sys.argv[sys.argv.index("--repeat") + 1]) if "--repeat" in sys.argv else 1
    wav = sys.argv[sys.argv.index("--wav") + 1] if "--wav" in sys.argv else None
    out = sys.stdout.buffer
    kept: list[bytes] = []
    if wav:

        def stop(*_: object) -> None:
            data = b"".join(kept)
            with open(wav, "wb") as f:
                f.write(wav_header(len(data)) + data)
            sys.exit(0)

        signal.signal(signal.SIGTERM, stop)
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
                if wav:
                    kept.append(frame)
                    continue
                try:
                    out.write(frame)
                    out.flush()
                except BrokenPipeError:
                    return
    if wav:
        # The plan is over: go on recording quiet until stopped.
        while True:
            due += 0.1
            time.sleep(max(0.0, due - time.monotonic()))
            kept.append(next(frames("silence", 0.1)))


if __name__ == "__main__":
    main()
