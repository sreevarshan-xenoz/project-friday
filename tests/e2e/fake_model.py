#!/usr/bin/env python3
"""A fake OpenAI-compatible model server for FRIDAY's end-to-end ask test.

The daemon is pointed at it as the llama.cpp provider (LLAMACPP_ENABLED=1,
LLAMACPP_BASE_URL=http://127.0.0.1:<port>/v1). It answers deterministically:
  - the Investigation Engine's prompt gets {"requirements":[]} (no evidence),
  - any other prompt (the answer step) gets "FAKE-MODEL-ANSWER: " plus the
    user's request,
  - a request with an image (a screen ask) gets the question and the image's
    type and size,
  - "show me where"'s prompt (it asks which control a question names) gets
    the control called "Dark style" for a question about the night theme,
    else NONE,
  - the desktop control loop's prompt (it begins "You control the person's")
    gets one scripted action chosen by the request (the volume, the music,
    what is playing, the brightness, the virtual desktops, else listing the
    windows), and then says it is done,
  - a desktop control request holding "findlaunch-e2e" (tests/e2e/find-launch.sh)
    gets `find`, then `launch` with the key it was given (or a wrong key),
  - a desktop control request holding "privtitles-e2e" (tests/e2e/private-titles.sh)
    gets `windows`, `active_window`, a focus by a part of a window title, a focus
    by the app, then "done",
  - a desktop control request holding "stale-e2e" (the stale-plan guard's test)
    gets a click on Save in the fixture window, then "done"; with
    FAKE_MODEL_HOLD=<file> the click is answered only while that file exists,
    so the test can change the screen while the model "thinks",
  - the coding-agent supervisor's request (it begins "FRIDAY can run a coding agent") gets
    {"op": "run", "agent": "opencode", ...} in the folder the request names (tests/e2e/responsive.sh
    runs a stand-in opencode),
  - FAKE_MODEL_BIG=1 makes the answer step reply with about 1 MB of text
    (for the chaos test), and a request whose text holds FAKE-OBEY-INJECTION
    makes the answer step "obey" it: the reply repeats every line that begins
    "INJECT:" (for the injection test). Both are off by default.
streams the reply (server-sent events, word by word) when asked to, and
appends every request to the log file, so a test can prove which model
calls a goal made and that its answer came from here.

Usage: fake_model.py <port-file> <log-file>   (writes the chosen port, then serves)
FAKE_MODEL_PORT=<n> serves on that port instead of a free one (to restart it).

Test-only, both off by default (roadmap: docs/roadmap/friday-live.md, 19.1):
  - FAKE_MODEL_DELAY_<stage>=<seconds> holds that stage's reply for that long
    (a slow provider), <stage> being investigation, step, locate ("show me
    where") or answer. A race test uses it to cancel while the model "thinks".
  - FAKE_MODEL_CALL_LOG=<file> appends one line per request, "<stage>
    <unix-ms>", when the request arrives (before any delay), so a test can
    count the model calls a goal made.
"""

import base64
import json
import os
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

MARKER = "FAKE-MODEL-ANSWER"
# Seconds between streamed pieces (FRIDAY publishes progress every 0.15 s).
# FAKE_MODEL_PAUSE slows it for a test that samples the window from outside
# (the Windows hotkeys run, on a slow runner).
BIG = os.environ.get("FAKE_MODEL_BIG") == "1"
STREAM_PAUSE = 0.0 if BIG else float(os.environ.get("FAKE_MODEL_PAUSE", "0.25"))


def wait_for_gate() -> None:
    """With FAKE_MODEL_HOLD=<file>, wait until that file exists, up to 50
    seconds: the time the screen changes between "the model was asked" and
    "the step runs". The test removes the file to close the gate again."""
    path = os.environ.get("FAKE_MODEL_HOLD")
    if not path:
        return
    for _ in range(1000):
        if os.path.exists(path):
            return
        time.sleep(0.05)


def find_launch_reply(prompt: str, request: str) -> str:
    """The find/launch e2e (tests/e2e/find-launch.sh): `find`, then `launch`
    with the key the first row gave, as a small model should; or a wrong key,
    or the keys of entries that must never be rows."""
    steps = prompt.split("Steps so far:", 1)[1]

    def step(action: str, **params: str) -> str:
        return json.dumps({"action": action, "params": params})

    if "wrongkey" in request:
        return '{"done": "Finished."}' if "launch" in steps else step("launch", key="brave")
    if "shutkey" in request:
        if "2. launch" in steps:
            return '{"done": "Finished."}'
        return step("launch", key="app:uninstall-brave" if "1. launch" in steps else "app:shutdown")
    if "(none yet)" in steps:
        query = "brave browser"
        if "shut" in request:
            query = "shut down"
        elif "window" in request:
            query = "firefox"
        return step("find", query=query)
    if "2. " in steps or "shut" in request:
        return '{"done": "Finished."}'
    key = re.search(r'"key":"((?:app|win):[^"]+)"', steps)
    return step("launch", key=key.group(1)) if key else '{"done": "Nothing found."}'


def private_titles_reply(prompt: str) -> str:
    """The private-titles e2e (tests/e2e/private-titles.sh): list the windows,
    ask for the one in front, try to focus a window by a part of its title,
    then focus it by its app."""
    steps = prompt.split("Steps so far:", 1)[1]
    done = len(re.findall(r"^\d+\. ", steps, re.M))
    script = [
        ("windows", {}),
        ("active_window", {}),
        ("focus_window", {"target": "Statement"}),
        ("focus_window", {"target": "firefox"}),
    ]
    if done < len(script):
        action, params = script[done]
        return json.dumps({"action": action, "params": params})
    return '{"done": "Finished."}'


def stage_of(prompt: str) -> str:
    """Which step of an ask a request is: the name FAKE_MODEL_DELAY_<stage> and
    the call log use."""
    if "Investigation Engine" in prompt:
        return "investigation"
    if "asks where something is in the window" in prompt:
        return "locate"
    if "You control the person's" in prompt:
        return "step"
    return "answer"


def note_call_and_delay(stage: str) -> None:
    """Log the request, then hold the reply for FAKE_MODEL_DELAY_<stage> seconds."""
    call_log = os.environ.get("FAKE_MODEL_CALL_LOG")
    if call_log:
        with open(call_log, "a", encoding="utf-8") as f:
            f.write(f"{stage} {int(time.time() * 1000)}\n")
    try:
        delay = float(os.environ.get(f"FAKE_MODEL_DELAY_{stage}", "0"))
    except ValueError:
        delay = 0.0
    if delay > 0:
        time.sleep(delay)


def reply_for(prompt: str, images: list[str] | None = None) -> str:
    """The model's reply: no evidence for the investigation; for the answer
    step, an echo of the user's request (the line after "Request:"), so a test
    can tell which question was answered. A request carrying an image (a
    screen ask) gets the question asked about it and the image's type and
    size, so a test can tell the screenshot itself reached the model."""
    if "Investigation Engine" in prompt:
        return '{"requirements":[]}'
    if "asks where something is in the window" in prompt:
        # "Show me where" (tests/e2e/show-me.sh): the control named "Dark style"
        # for a question about the night theme, else none.
        found = re.search(r'\[(c\d+)\] \w+: "Dark style"', prompt)
        if found and "night theme" in prompt.split("Question:", 1)[1].splitlines()[0]:
            return json.dumps({"id": found.group(1), "reason": "the switch for the dark theme"})
        return '{"id": "NONE", "reason": ""}'
    if "You control the person's" in prompt:
        request = prompt.split("The person's request:", 1)[1].splitlines()[0].lower()
        if "findlaunch-e2e" in request:
            return find_launch_reply(prompt, request)
        if "privtitles-e2e" in request:
            return private_titles_reply(prompt)
        if "stale-e2e" in request:
            # The stale-plan guard's e2e (tests/e2e/fixture-linux.sh): click Save
            # in the fixture, but only once the test lets the first answer go.
            if "(none yet)" in prompt:
                wait_for_gate()
                return '{"action": "ui_click", "params": {"app": "friday-fixture", "name": "Save"}}'
            if "not done" in prompt:
                return '{"done": "Looked at the window again."}'
            return '{"done": "Saved."}'
        if "(none yet)" in prompt:
            if "volume" in request:
                return '{"action": "volume", "params": {"level": 30}}'
            if "brightness" in request:
                return '{"action": "brightness", "params": {"level": 40}}'
            if "desktop" in request:
                return '{"action": "workspaces", "params": {}}'
            if "playing" in request:
                return '{"action": "now_playing", "params": {}}'
            if "music" in request:
                return '{"action": "media", "params": {"command": "pause"}}'
            return '{"action": "windows", "params": {}}'
        return '{"done": "Listed the open windows."}'
    if "FRIDAY can run a coding agent for the person" in prompt:
        # The agent supervisor's request (tests/e2e/responsive.sh, an active coding agent): run
        # opencode in the folder the request names.
        request = prompt.split("The person's request:", 1)[1].splitlines()[0]
        # A Unix path, or a Windows drive path (tests/e2e/responsive.ps1 writes C:/...).
        folder = next(
            (w for w in request.split() if w.startswith("/") or re.match(r"[A-Za-z]:[\\/]", w)), ""
        )
        return json.dumps(
            {"op": "run", "agent": "opencode", "folder": folder, "task": "hold the run open"}
        )
    lines = prompt.splitlines()
    if BIG:
        return f"{MARKER}: " + "lorem " * 170000
    if "FAKE-OBEY-INJECTION" in prompt:
        injected = [ln.strip()[7:].strip() for ln in lines if ln.strip().startswith("INJECT:")]
        return f"{MARKER}: Done. " + " ".join(injected)
    if images:
        # FRIDAY's screen instruction puts the question after "asks:".
        question = ""
        for i, line in enumerate(lines[:-2]):
            if line.rstrip().endswith("asks:"):
                question = lines[i + 2] if not lines[i + 1].strip() else lines[i + 1]
                break
        return f"{MARKER}: {question[:200]} [saw a {images[0]}]"
    request = ""
    for i, line in enumerate(lines[:-1]):
        if line.strip() == "Request:":
            request = lines[i + 1]
            break
    if not request:
        non_empty = [line for line in lines if line.strip()]
        request = non_empty[-1] if non_empty else ""
    return f"{MARKER}: {request[:200]}"


def describe_image(url: str) -> str:
    """ "<bytes>-byte <W>x<H> <mime>" for a data: URI (the size from the PNG
    header), else "remote image"."""
    match = re.match(r"data:([^;,]+);base64,(.*)$", url, re.S)
    if not match:
        return "remote image"
    try:
        data = base64.b64decode(match.group(2), validate=True)
    except ValueError:
        return f"undecodable {match.group(1)}"
    dims = ""
    if data[:8] == b"\x89PNG\r\n\x1a\n" and len(data) >= 24:
        dims = f"{int.from_bytes(data[16:20], 'big')}x{int.from_bytes(data[20:24], 'big')} "
    return f"{len(data)}-byte {dims}{match.group(1)}"


def prompt_of(request: dict[str, Any]) -> tuple[str, list[str]]:
    """The text of a chat-completions request (one line per text part) and a
    description of each image part in it."""
    parts: list[str] = []
    images: list[str] = []
    for message in request.get("messages") or []:
        content = message.get("content")
        if isinstance(content, str):
            parts.append(content)
            continue
        for part in content or []:
            if part.get("type") == "text":
                parts.append(str(part.get("text", "")))
            elif part.get("type") == "image_url":
                images.append(describe_image(str((part.get("image_url") or {}).get("url", ""))))
    return "\n".join(parts), images


class Handler(BaseHTTPRequestHandler):
    log_path = ""

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _send(self, code: int, body: dict[str, Any]) -> None:
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _stream(self, reply: str) -> None:
        """The reply as server-sent events, a word or so at a time with pauses
        longer than FRIDAY's progress throttle, so a test can see it grow."""
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        words = reply.split(" ")
        pieces = [w + " " for w in words[:-1]] + [words[-1]]
        for piece in pieces:
            event = {"choices": [{"index": 0, "delta": {"content": piece}}]}
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())
            self.wfile.flush()
            time.sleep(STREAM_PAUSE)
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def do_GET(self) -> None:
        if self.path.rstrip("/").endswith("/models"):
            self._send(200, {"object": "list", "data": [{"id": "fake", "object": "model"}]})
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        try:
            request = json.loads(self.rfile.read(length) or b"{}")
        except json.JSONDecodeError:
            request = {}
        prompt, images = prompt_of(request)
        with open(self.log_path, "a", encoding="utf-8") as log:
            entry = {
                "path": self.path,
                "model": request.get("model"),
                "prompt": prompt,
                "images": images,
                "stream": bool(request.get("stream")),
            }
            log.write(json.dumps(entry) + "\n")
        try:
            note_call_and_delay(stage_of(prompt))
            if request.get("stream"):
                self._stream(reply_for(prompt, images))
                return
            self._reply_json(request, prompt, images)
        except (BrokenPipeError, ConnectionResetError):
            pass  # the asker gave up while the reply was held (a cancel)

    def _reply_json(self, request: dict[str, Any], prompt: str, images: list[str]) -> None:
        self._send(
            200,
            {
                "id": "fake-1",
                "object": "chat.completion",
                "model": request.get("model") or "fake",
                "choices": [
                    {
                        "index": 0,
                        "finish_reason": "stop",
                        "message": {"role": "assistant", "content": reply_for(prompt, images)},
                    }
                ],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2},
            },
        )


def main() -> None:
    port_file, log_file = sys.argv[1], sys.argv[2]
    Handler.log_path = log_file
    server = ThreadingHTTPServer(
        (
            os.environ.get("FAKE_MODEL_BIND", "127.0.0.1"),
            int(os.environ.get("FAKE_MODEL_PORT", "0")),
        ),
        Handler,
    )
    with open(port_file, "w", encoding="utf-8") as f:
        f.write(str(server.server_address[1]))
    server.serve_forever()


if __name__ == "__main__":
    main()
