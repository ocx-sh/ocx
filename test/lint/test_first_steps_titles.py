"""First-steps pages are titled by goal: the title opens with an imperative verb.

A page declaring `doc_tier: first-steps` names what the reader gets done ("Install a package"),
never a feature ("Packages") or a topic ("The package manager"). `scan` reports `page: title`
for each page whose title does not open with a verb from `GOAL_VERBS`. Add a verb to the set
when a new goal title needs one. The lean-reference check is `test_reference_shape.py`.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "website" / "src" / "content" / "docs"

GOAL_VERBS = frozenset(
    ["add", "build", "choose", "configure", "connect", "create", "find", "get", "install", "pin", "publish", "pull", "run", "set", "start", "try", "update", "use", "verify", "write"]
)

_DECLARATION = re.compile(r"^\s*(?:<!--|\{/\*)\s*doc_tier\s*:\s*first-steps\b")
_DECLARATION_LINES = 12
_TITLE = re.compile(r"""^title:\s*["']?(.*?)["']?\s*$""")


def _read(page: Path) -> tuple[str | None, list[str]]:
    """(front-matter title, the lines after the front matter)."""
    lines = page.read_text(encoding="utf-8", errors="replace").splitlines()
    title = None
    if lines and lines[0].strip() == "---":
        end = next((i for i in range(1, len(lines)) if lines[i].strip() == "---"), 0)
        for line in lines[1:end]:
            match = _TITLE.match(line)
            if match:
                title = match.group(1)
        lines = lines[end + 1 :]
    return title, lines


def first_steps_pages(root: Path) -> list[Path]:
    """Every markdown file under `root` that declares `doc_tier: first-steps`, sorted."""
    return sorted(
        p
        for p in root.rglob("*")
        if p.is_file()
        and p.suffix in (".md", ".mdx")
        and any(_DECLARATION.match(line) for line in _read(p)[1][:_DECLARATION_LINES])
    )


def scan(root: Path) -> list[str]:
    """`page: title` for each first-steps page not titled by goal, `page` relative to `root`."""
    findings = []
    for page in first_steps_pages(root):
        title = _read(page)[0] or ""
        first = title.split(maxsplit=1)[0].lower() if title.split() else ""
        if first not in GOAL_VERBS:
            findings.append(f"{page.relative_to(root).as_posix()}: {title!r}")
    return findings


def _page(root: Path, name: str, title: str, tier: str = "first-steps") -> None:
    (root / name).write_text(
        f'---\ntitle: "{title}"\n---\n{{/* doc_tier: {tier} */}}\n\nBody.\n'
    )


def test_titles_by_goal_are_green_and_the_pages_were_read(tmp_path: Path) -> None:
    _page(tmp_path, "a.mdx", "Install a package")
    _page(tmp_path, "b.mdx", "Pin a toolchain")
    assert len(first_steps_pages(tmp_path)) == 2, "the scanner read nothing"
    assert scan(tmp_path) == []


def test_a_feature_or_topic_title_is_red(tmp_path: Path) -> None:
    _page(tmp_path, "noun.mdx", "Packages")
    _page(tmp_path, "topic.mdx", "The package manager")
    assert scan(tmp_path) == [
        "noun.mdx: 'Packages'",
        "topic.mdx: 'The package manager'",
    ]


def test_a_page_of_another_tier_is_not_read(tmp_path: Path) -> None:
    _page(tmp_path, "everyday.mdx", "Packages", tier="everyday")
    assert first_steps_pages(tmp_path) == []
    assert scan(tmp_path) == []


def test_every_first_steps_page_of_the_site_is_titled_by_goal() -> None:
    assert first_steps_pages(DOCS), (
        "the site declares no first-steps page, so the check read nothing"
    )
    assert scan(DOCS) == []
