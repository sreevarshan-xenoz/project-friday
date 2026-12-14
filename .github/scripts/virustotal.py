#!/usr/bin/env python3
"""VirusTotal scan of a release's public files, and the "Scan reports" part of its notes.

  virustotal.py scan <folder>                  prints report=<one line of JSON> for $GITHUB_OUTPUT
  virustotal.py notes <body.md> <report.json>  prints the new release notes

Used by .github/workflows/virustotal.yml. The key comes from $VT_API_KEY and is only ever sent
to VirusTotal, as the x-apikey header; nothing here prints it or a response body.
"""

import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.request
import uuid
from typing import Any

API = "https://www.virustotal.com/api/v3"
MARK = "<!-- virustotal -->"
GAP = 16  # seconds between calls: the free key allows 4 a minute
BUDGET = 18 * 60  # the whole scan stops after this, whatever is still pending
DIRECT = 32 << 20  # larger files go to a one-time upload address

_last = 0.0
_deadline = 0.0


def call(
    url: str, data: bytes | None = None, headers: dict[str, str] | None = None
) -> tuple[int | None, Any]:
    """One paced request: (status, json or None); (None, None) when the time is up."""
    global _last
    wait = _last + GAP - time.monotonic()
    if time.monotonic() + max(wait, 0) >= _deadline:
        return None, None
    if wait > 0:
        time.sleep(wait)
    _last = time.monotonic()
    head = {"x-apikey": os.environ["VT_API_KEY"], **(headers or {})}
    req = urllib.request.Request(url, data=data, headers=head)
    try:
        with urllib.request.urlopen(req, timeout=300) as r:
            return r.status, json.load(r)
    except urllib.error.HTTPError as e:
        return e.code, None
    except (urllib.error.URLError, TimeoutError, ValueError):
        return 0, None


def stats_of(attrs: dict[str, Any]) -> tuple[int, int]:
    s = attrs.get("last_analysis_stats") or attrs.get("stats") or {}
    total = sum(s.get(k, 0) for k in ("harmless", "malicious", "suspicious", "undetected"))
    return s.get("malicious", 0) + s.get("suspicious", 0), total


def upload(path: str) -> tuple[int | None, Any]:
    url = f"{API}/files"
    if os.path.getsize(path) > DIRECT:
        code, j = call(f"{API}/files/upload_url")
        if code != 200 or not j:
            return code, None
        url = j["data"]
    b = uuid.uuid4().hex
    with open(path, "rb") as f:
        name = os.path.basename(path)
        body = (
            (
                f'--{b}\r\nContent-Disposition: form-data; name="file"; filename="{name}"\r\n'
                f"Content-Type: application/octet-stream\r\n\r\n"
            ).encode()
            + f.read()
            + f"\r\n--{b}--\r\n".encode()
        )
    return call(url, body, {"Content-Type": f"multipart/form-data; boundary={b}"})


def scan_file(path: str) -> dict[str, Any]:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    sha = h.hexdigest()
    row: dict[str, Any] = {
        "name": os.path.basename(path),
        "url": f"https://www.virustotal.com/gui/file/{sha}",
        "state": "pending",
    }
    # A file VirusTotal already knows keeps its report; only an unknown one is uploaded.
    code, j = call(f"{API}/files/{sha}")
    if code == 200 and j:
        row["flagged"], row["total"] = stats_of(j["data"]["attributes"])
        if row["total"]:
            row["state"] = "done"
            return row
    elif code != 404:
        row["state"] = "failed"
        row["note"] = "time ran out" if code is None else f"VirusTotal answered {code}"
        return row
    code, j = upload(path)
    if code == 200 and j:
        aid = j["data"]["id"]
        while True:
            code, j = call(f"{API}/analyses/{aid}")
            if code is None:
                return row  # still pending when the time ran out; the link shows it when done
            if code == 200 and j and j["data"]["attributes"].get("status") == "completed":
                row["flagged"], row["total"] = stats_of(j["data"]["attributes"])
                row["state"] = "done"
                return row
            time.sleep(14)
    elif code != 409:  # 409: already being analysed, so the link is still right
        row["state"] = "failed"
        row["note"] = "time ran out" if code is None else f"VirusTotal answered {code}"
    return row


def scan(folder: str) -> None:
    global _deadline
    _deadline = time.monotonic() + BUDGET
    rows = [scan_file(os.path.join(folder, n)) for n in sorted(os.listdir(folder))]
    print("report=" + json.dumps(rows, separators=(",", ":")))


def notes(body: str, rows: list[dict[str, Any]]) -> str:
    """The old notes without any earlier scan section, plus the new one at the end."""
    lines: list[str] = []
    for r in rows:
        if r["state"] == "done":
            what = f"flagged by {r['flagged']} of {r['total']} engines"
        elif r["state"] == "pending":
            what = "still being analysed; the report fills in when it finishes"
        else:
            what = f"not scanned ({r.get('note', 'failed')})"
        lines.append(
            f"- [`{r['name']}`]({r['url']}): {what}"
            if r["state"] != "failed"
            else f"- `{r['name']}`: {what}"
        )
    section = (
        f"{MARK}\n"
        "## Scan reports\n\n"
        "VirusTotal reports for the installer, the Linux tarball and the Arch package of this "
        "release (the ISO is too large to send). An unsigned installer is sometimes flagged by a "
        "few engines by mistake; compare the file with `SHA256SUMS` as well.\n\n"
        + "\n".join(lines)
        + "\n"
    )
    head = body.split(MARK)[0].rstrip()
    return (head + "\n\n" if head else "") + section


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "scan":
        scan(sys.argv[2])
    elif len(sys.argv) == 4 and sys.argv[1] == "notes":
        with open(sys.argv[2], encoding="utf-8") as f:
            body = f.read()
        with open(sys.argv[3], encoding="utf-8") as f:
            sys.stdout.write(notes(body, json.load(f)))
    else:
        sys.exit(__doc__)
