#!/usr/bin/env bash
# Record at press, the protocol of `friday-ctl listen hold --at-press` (the Windows tray's way of
# listening from the key press), on a fake microphone and a stand-in recognizer: the first word is
# heard when it opens at the press and lost when it opens after the delay, a tap keeps nothing, a
# Bluetooth microphone waits for the hold. The same driver runs on Windows with the real recognizer
# (tests/e2e/hold_press.py, CI's Windows job). Needs friday-ctl and python3; no audio device.
#
# Usage: bash tests/e2e/hold-press.sh [bin-dir]   (default: target/debug)
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN="${1:-target/debug}"
CTL="$PWD/$BIN/friday-ctl"
[[ -x "$CTL" ]] || { echo "no friday-ctl in $BIN (cargo build -p friday-mobile --bin friday-ctl)" >&2; exit 2; }
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
mkdir -p "$W/bin" "$W/home/.local/share/friday/whisper"
touch "$W/home/.local/share/friday/whisper/ggml-base.en.bin"
# The stand-in recognizer: says how many samples it was given and how many of the first three
# tenths of a second were loud (the "first word").
cat >"$W/bin/whisper-cli" <<'SH'
#!/bin/sh
f=""; while [ $# -gt 0 ]; do [ "$1" = "-f" ] && f=$2; shift; done
python3 - "$f" <<'PY'
import sys
d = open(sys.argv[1], "rb").read()[44:]
s = [int.from_bytes(d[i : i + 2], "little", signed=True) for i in range(0, len(d) - 1, 2)]
loud = sum(1 for k in range(3) if s[k * 1600 : k * 1600 + 1600] and max(map(abs, s[k * 1600 : k * 1600 + 1600])) > 1000)
print(f"heard samples={len(s)} first-word-frames={loud}")
PY
SH
chmod +x "$W/bin/whisper-cli"
# A second and a half at 16 kHz: a loud tone for the first 0.3 s (the first word), then quiet noise.
python3 - "$W/in.wav" <<'PY'
import math, sys
rate = 16000
s = [int(8000 * math.sin(2 * math.pi * 220 * i / rate)) if i < 4800 else int(30 * math.sin(i)) for i in range(rate * 3)]
d = b"".join(v.to_bytes(2, "little", signed=True) for v in s)
h = (b"RIFF" + (36 + len(d)).to_bytes(4, "little") + b"WAVEfmt " + (16).to_bytes(4, "little")
     + (1).to_bytes(2, "little") + (1).to_bytes(2, "little") + rate.to_bytes(4, "little")
     + (rate * 2).to_bytes(4, "little") + (2).to_bytes(2, "little") + (16).to_bytes(2, "little")
     + b"data" + len(d).to_bytes(4, "little"))
open(sys.argv[1], "wb").write(h + d)
PY
HOME="$W/home" XDG_DATA_HOME="$W/home/.local/share" XDG_CONFIG_HOME="$W/home/.config" \
  XDG_STATE_HOME="$W/home/.local/state" PATH="$W/bin:$PATH" \
  python3 -u tests/e2e/hold_press.py "$CTL" "$W/in.wav" --marks
