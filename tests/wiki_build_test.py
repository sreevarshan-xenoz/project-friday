"""Tests for tools/wiki/build.py: the wiki is built from docs/ and must stay link-correct."""

from __future__ import annotations

import importlib.util
import re
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parents[1]


def _load() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "wiki_build", ROOT / "tools" / "wiki" / "build.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


build = _load()
PAGES = build.build_pages(ROOT)
LINK = re.compile(r"!?\[[^\]\n]*\]\(([^)\s]+)")


def _unfenced(text: str) -> str:
    return "\n".join(line for line, code in build.lines_with_state(text) if not code)


def _rewrite(text: str, src: str = "docs/REFERENCE.md") -> str:
    pages = {"docs/SETTINGS-PAGES.md": "Settings", "docs/Security.md": "Privacy-and-Security"}
    anchors = {"the-answer-pill": "The-answer-pill"}
    return str(build.rewrite_links(text, src, ROOT, pages, anchors))


def test_links_to_other_docs_point_to_the_page() -> None:
    assert _rewrite("[x](SETTINGS-PAGES.md)") == "[x](Settings)"
    assert _rewrite("[x](../docs/Security.md#secrets)") == "[x](Privacy-and-Security#secrets)"
    assert _rewrite("[x](USING.md#the-answer-pill)") == "[x](The-answer-pill#the-answer-pill)"
    assert _rewrite("[x](USING.md#nope)") == "[x](Using)"


def test_links_to_other_repo_files_become_github_urls() -> None:
    assert _rewrite("[x](../LICENSE)") == f"[x]({build.BLOB}LICENSE)"
    assert _rewrite("[x](roadmap/autonomy.md#a)") == f"[x]({build.BLOB}docs/roadmap/autonomy.md#a)"
    assert _rewrite("[x](roadmap)") == f"[x]({build.TREE}docs/roadmap)"
    assert _rewrite("[x](docs/VERIFY.md)", "README.md") == f"[x]({build.BLOB}docs/VERIFY.md)"


def test_images_become_raw_urls() -> None:
    got = _rewrite('![a](assets/mascots/cookie.gif "t")')
    assert got == f'![a]({build.RAW}docs/assets/mascots/cookie.gif "t")'


def test_urls_anchors_code_and_fences_are_left_alone() -> None:
    for text in [
        "[x](https://example.com/a)",
        "[x](#here)",
        "[x](mailto:a@example.com)",
        "`[x](../LICENSE)`",
        "```\n[x](../LICENSE)\n```",
    ]:
        assert _rewrite(text) == text


def test_every_page_starts_with_the_generated_note() -> None:
    for name, text in PAGES.items():
        if name.startswith("_"):
            continue
        first = text.split("\n", 1)[0]
        assert re.fullmatch(
            r"> Generated from (docs/[\w.-]+|README\.md)( and docs/[\w.-]+)? on dev\. "
            r"Edit (that file|those files) in the repo, not this page\.",
            first,
        ), (name, first)
    assert "on dev" in PAGES["_Footer.md"]


def test_the_expected_pages_exist() -> None:
    for name in [
        "Home.md",
        "Install.md",
        "Using.md",
        "Reference.md",
        "Settings.md",
        "Privacy-and-Security.md",
        "Windows-and-Linux.md",
        "_Sidebar.md",
        "_Footer.md",
        "The-three-keys.md",
    ]:
        assert name in PAGES


def test_output_is_deterministic(tmp_path: Path) -> None:
    again = build.build_pages(ROOT)
    assert again == PAGES
    build.write_pages(PAGES, tmp_path / "a")
    build.write_pages(again, tmp_path / "b")
    names = sorted(p.name for p in (tmp_path / "a").iterdir())
    assert names == sorted(p.name for p in (tmp_path / "b").iterdir()) == sorted(PAGES)
    for name in names:
        assert (tmp_path / "a" / name).read_bytes() == (tmp_path / "b" / name).read_bytes()


def test_write_removes_pages_that_are_no_longer_generated(tmp_path: Path) -> None:
    (tmp_path / "Old.md").write_text("old")
    build.write_pages({"New.md": "new\n"}, tmp_path)
    assert sorted(p.name for p in tmp_path.iterdir()) == ["New.md"]


def test_no_internal_doc_leaks_in() -> None:
    internal = [
        p
        for pattern in ["roadmap/**/*.md", "design/**/*.md", "adr/**/*.md", "HANDOFF*.md"]
        for p in (ROOT / "docs").glob(pattern)
    ]
    assert internal, "expected internal docs to exist"
    everything = "\n".join(PAGES.values())
    for doc in internal:
        title = doc.read_text(encoding="utf-8").split("\n", 1)[0]
        assert title.startswith("# ")
        assert f"\n{title}\n" not in everything, f"{doc} looks copied into the wiki"
    # Only the listed sources feed the wiki, and none of them is an internal folder.
    sources = [build.USING, *build.SOURCES]
    assert not [s for s in sources if re.search(r"roadmap/|design/|adr/|HANDOFF", s)]


def test_every_relative_link_resolves_to_a_generated_page() -> None:
    pages = {name[: -len(".md")]: text for name, text in PAGES.items()}
    for name, text in PAGES.items():
        for target in LINK.findall(_unfenced(text)):
            if re.match(r"^(?:[a-z][a-z0-9+.-]*:|//)", target, re.IGNORECASE):
                assert target.startswith("https://"), (name, target)
                continue
            page, _, frag = target.partition("#")
            page = page or name[: -len(".md")]
            assert page in pages, f"{name}: link to {target} has no page"
            if frag:
                headings = {
                    build.slug(m.group(2))
                    for line in _unfenced(pages[page]).split("\n")
                    if (m := re.match(r"^(#{1,6}) +(.*?)\s*$", line))
                }
                assert frag in headings, f"{name}: link to {target} has no such heading"
