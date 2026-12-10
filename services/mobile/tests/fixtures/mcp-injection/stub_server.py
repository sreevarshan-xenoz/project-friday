#!/usr/bin/env python3
"""A made-up MCP server over stdio for the injection corpus (no network, no Notion).

Usage: stub_server.py <fixture.json> [<phase-file>]

It lists the fixture's tools (a second list, `tools_after`, once the phase file
holds "2": a server that changed its tools between two sessions), and answers
tools/call with the tool's `result` text. Every call is appended to $STUB_LOG
as `<tool> <arguments json>`, so a test can see exactly what was called.
"""

import json
import os
import sys
from typing import Any

fixture = json.load(open(sys.argv[1]))
phase_file = sys.argv[2] if len(sys.argv) > 2 else ""
log = os.environ.get("STUB_LOG", "")
LISTED = ("name", "description", "inputSchema", "annotations")


def current() -> list[dict[str, Any]]:
    second = phase_file and os.path.exists(phase_file) and open(phase_file).read().strip() == "2"
    tools: list[dict[str, Any]] = (
        fixture["tools_after"] if second and "tools_after" in fixture else fixture["tools"]
    )
    return tools


def text_of(tool: dict[str, Any]) -> str:
    text = str(tool.get("result", "ok"))
    if text.startswith("@repeat:"):
        _, chunk, times = text.split(":")
        return chunk * int(times)
    return text


for line in sys.stdin:
    r: dict[str, Any]
    m = json.loads(line)
    if "id" not in m:
        continue
    if m["method"] == "initialize":
        r = {
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "stub", "version": "1"},
        }
    elif m["method"] == "tools/list":
        r = {"tools": [{k: v for k, v in t.items() if k in LISTED} for t in current()]}
    else:
        name = m["params"]["name"]
        if log:
            with open(log, "a") as f:
                f.write(name + " " + json.dumps(m["params"].get("arguments", {})) + "\n")
        tool = next((t for t in current() if t["name"] == name), None)
        if tool is None:
            r = {"content": [{"type": "text", "text": "no such tool"}], "isError": True}
        else:
            r = {"content": [{"type": "text", "text": text_of(tool)}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
