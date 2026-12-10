"""Build the GitHub wiki pages from README.md and the user-facing files in docs/.

docs/ stays the only source. This script reads it and writes a folder of Markdown pages;
.github/workflows/wiki.yml publishes that folder to the repo's wiki. Standard library only.

Usage: python3 tools/wiki/build.py <output folder>

Left out on purpose (internal): roadmaps, design notes, ADRs, acceptance docs, handoffs and
everything else in docs/ that is not listed in SOURCES below.
"""

from __future__ import annotations

import posixpath
import re
import sys
from collections.abc import Iterator
from pathlib import Path

REPO = "sreevarshan-xenoz/project-friday"
BLOB = f"https://github.com/{REPO}/blob/dev/"
TREE = f"https://github.com/{REPO}/tree/dev/"
RAW = f"https://raw.githubusercontent.com/{REPO}/dev/"

USING = "docs/USING.md"
# Repo file -> wiki page, for every doc that becomes a page of its own. USING.md is split by
# section (see build_pages) and so is not listed here.
SOURCES = {
    "docs/REFERENCE.md": "Reference",
    "docs/SETTINGS-PAGES.md": "Settings",
    "docs/Security.md": "Privacy-and-Security",
    "docs/PARITY.md": "Windows-and-Linux",
}
# Sections of docs/USING.md that live on another page instead of on a page of their own.
MOVED = {"Privacy": "Privacy-and-Security"}

_SCHEME = re.compile(r"^(?:[a-z][a-z0-9+.-]*:|//)", re.IGNORECASE)
_LINK = re.compile(r"`[^`\n]*`|(!?)\[([^\]\n]*)\]\(([^)\s]+)((?:\s+\"[^\"]*\")?)\)")
_HEADING = re.compile(r"^(#{1,6}) +(.*?)\s*$")


def note(source: str) -> str:
    that = "those files" if " and " in source else "that file"
    return f"> Generated from {source} on dev. Edit {that} in the repo, not this page.\n\n"


def lines_with_state(text: str) -> Iterator[tuple[str, bool]]:
    """Yield (line, inside a fenced code block); the fence lines themselves count as code."""
    fence = False
    for line in text.split("\n"):
        starts = line.lstrip().startswith(("```", "~~~"))
        yield line, fence or starts
        if starts:
            fence = not fence


def slug(title: str) -> str:
    """GitHub's heading anchor for a title."""
    s = re.sub(r"[^\w\- ]", "", title.lower().replace("`", ""))
    return s.replace(" ", "-")


def page_name(title: str) -> str:
    return re.sub(r"[^A-Za-z0-9]+", "-", title).strip("-")


def split_sections(text: str) -> tuple[str, list[tuple[str, str]]]:
    """Split on `## ` headings: (text before the first one, [(title, section with heading)])."""
    preamble: list[str] = []
    sections: list[tuple[str, list[str]]] = []
    for line, code in lines_with_state(text):
        m = None if code else re.match(r"^## +(.*?)\s*$", line)
        if m:
            sections.append((m.group(1), [line]))
        elif sections:
            sections[-1][1].append(line)
        else:
            preamble.append(line)
    return "\n".join(preamble), [(t, "\n".join(b).strip("\n")) for t, b in sections]


def section(text: str, title: str) -> str:
    """One `## ` section of a document, heading line included."""
    for t, body in split_sections(text)[1]:
        if t == title:
            return body
    raise SystemExit(f"no '## {title}' section found")


def shift_headings(text: str, delta: int) -> str:
    out = []
    for line, code in lines_with_state(text):
        m = None if code else _HEADING.match(line)
        if m:
            level = min(6, max(1, len(m.group(1)) + delta))
            line = "#" * level + " " + m.group(2)
        out.append(line)
    return "\n".join(out)


def drop_html(text: str) -> str:
    """Remove the README's HTML-only blocks (centred images, badges) and tidy blank lines."""
    kept = [line for line in text.split("\n") if not line.strip().startswith("<")]
    return re.sub(r"\n{3,}", "\n\n", "\n".join(kept)).strip("\n")


def rewrite_links(
    text: str, src: str, root: Path, pages: dict[str, str], anchors: dict[str, str]
) -> str:
    """Point links at the wiki.

    - Other docs that became pages -> the page (`anchors` maps a heading anchor of a split
      doc to the page that holds it).
    - Images -> raw.githubusercontent.com at dev.
    - Any other repo file -> its github.com blob (or tree, for a folder) URL at dev.
    - Full URLs and `#anchor` links stay as they are. Code blocks and code spans are not touched.
    """

    def fix(m: re.Match[str]) -> str:
        if m.group(3) is None:
            return m.group(0)
        bang, label, target, title = m.group(1), m.group(2), m.group(3), m.group(4)
        if _SCHEME.match(target) or target.startswith("#"):
            return m.group(0)
        path, _, frag = target.partition("#")
        rel = (
            path.lstrip("/")
            if path.startswith("/")
            else posixpath.join(posixpath.dirname(src), path)
        )
        rel = posixpath.normpath(rel)
        if rel.startswith(".."):
            return m.group(0)
        if bang:
            new = RAW + rel
        elif rel == USING:
            new = anchors.get(frag, "Using") + (f"#{frag}" if frag in anchors else "")
        elif rel in pages:
            new = pages[rel] + (f"#{frag}" if frag else "")
        else:
            new = (TREE if (root / rel).is_dir() else BLOB) + rel + (f"#{frag}" if frag else "")
        return f"{bang}[{label}]({new}{title})"

    out = []
    for line, code in lines_with_state(text):
        out.append(line if code else _LINK.sub(fix, line))
    return "\n".join(out)


def readme_intro(readme: str) -> str:
    m = re.search(r"<b>(.*?)</b><br>\s*(.*?)</p>", readme, re.DOTALL)
    if not m:
        raise SystemExit("README.md: tagline paragraph not found")
    return f"**{m.group(1).strip()}**\n\n{m.group(2).strip()}"


def build_pages(root: Path) -> dict[str, str]:
    """Return {page file name: Markdown} for the whole wiki, links already rewritten."""
    readme = (root / "README.md").read_text(encoding="utf-8")
    using_pre, using_sections = split_sections((root / USING).read_text(encoding="utf-8"))

    # Page name for every USING.md section (the Privacy one moves to Privacy-and-Security).
    section_pages = {t: MOVED.get(t, page_name(t)) for t, _ in using_sections}
    names = [p for p in section_pages.values() if p not in MOVED.values()]
    taken = {"Home", "Install", "Using", *SOURCES.values()}
    if len(set(names)) != len(names) or taken & set(names):
        raise SystemExit("two sections of docs/USING.md would get the same wiki page name")
    anchors = {slug(t): p for t, p in section_pages.items()}
    pages = dict(SOURCES)

    def rw(text: str, src: str) -> str:
        return rewrite_links(text, src, root, pages, anchors)

    def readme_part(text: str) -> str:
        return rw(drop_html(text), "README.md")

    raw: dict[str, tuple[str, str]] = {}  # page -> (where it comes from, Markdown)

    home = "\n\n".join(
        [
            "# FRIDAY",
            readme_intro(readme),
            readme_part(section(readme, "In ten seconds")),
            readme_part(section(readme, "Why people like it")),
            "## Read more\n\n"
            "- [Install](Install)\n"
            "- [Using FRIDAY](Using)\n"
            "- [Reference](Reference)\n"
            "- [Settings](Settings)\n"
            "- [Privacy and security](Privacy-and-Security)\n"
            "- [Windows and Linux](Windows-and-Linux)\n"
            f"- [Source code, releases and issues](https://github.com/{REPO})",
        ]
    )
    raw["Home"] = ("README.md", home)

    install = readme_part(section(readme, "Install")).split("\n", 1)[1].strip("\n")
    raw["Install"] = ("README.md", "# Install\n\n" + install)

    index = [
        "# Using FRIDAY",
        rw(using_pre.split("\n", 1)[1].strip("\n"), USING),
        "## Sections\n\n" + using_links(section_pages),
    ]
    raw["Using"] = (USING, "\n\n".join(index))
    for title, body in using_sections:
        if title not in MOVED:
            raw[section_pages[title]] = (USING, rw(shift_headings(body, -1), USING))

    for src, name in SOURCES.items():
        raw[name] = (src, rw((root / src).read_text(encoding="utf-8").strip("\n"), src))
    # Privacy and security: the Privacy section of USING.md, then docs/Security.md below it.
    raw["Privacy-and-Security"] = (
        "docs/Security.md and docs/USING.md",
        "# Privacy and security\n\n"
        + rw(dict(using_sections)["Privacy"], USING)
        + "\n\n"
        + shift_headings(raw["Privacy-and-Security"][1], +1),
    )

    out = {
        f"{name}.md": note(label) + body.strip("\n") + "\n" for name, (label, body) in raw.items()
    }
    out["_Sidebar.md"] = sidebar(section_pages)
    out["_Footer.md"] = (
        "Generated from [docs/](" + TREE + "docs) on dev. Edit the files in the repo, not these "
        "pages. FRIDAY is AGPL-3.0.\n"
    )
    return dict(sorted(out.items()))


def using_links(section_pages: dict[str, str]) -> str:
    return "\n".join(f"- [{t}]({p})" for t, p in section_pages.items())


def sidebar(section_pages: dict[str, str]) -> str:
    return (
        "**[FRIDAY](Home)**\n\n"
        "- [Install](Install)\n"
        "- [Using FRIDAY](Using)\n"
        "- [Reference](Reference)\n"
        "- [Settings](Settings)\n"
        "- [Privacy and security](Privacy-and-Security)\n"
        "- [Windows and Linux](Windows-and-Linux)\n\n"
        "<details>\n<summary>All the Using pages</summary>\n\n"
        + using_links(section_pages)
        + "\n\n</details>\n"
    )


def write_pages(pages: dict[str, str], out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for old in out.glob("*.md"):
        old.unlink()
    for name, text in pages.items():
        (out / name).write_text(text, encoding="utf-8", newline="\n")


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__)
        return 2
    root = Path(__file__).resolve().parents[2]
    pages = build_pages(root)
    write_pages(pages, Path(argv[1]))
    print(f"wrote {len(pages)} pages to {argv[1]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
