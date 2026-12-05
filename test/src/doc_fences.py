# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Find a fenced block of a docs page by its title, so a test runs the text the page shows.

A fence is titled with `title="..."` after the language, the key a test binds to. A missing or a
duplicate title is an error: a page that lost its example, or grew a second one, must fail the test
rather than leave it checking a stale copy.
"""

from __future__ import annotations

import re
from pathlib import Path

_OPENER = re.compile(r"^\s*(`{3,}|~{3,})\s*([A-Za-z0-9_-]*)(.*)$")
_TITLE = re.compile(r'title="([^"]+)"')


def fences(text: str) -> list[tuple[str, str, str]]:
    """`(language, title, body)` of every fenced block in `text`; the title is empty when the fence has none."""
    found: list[tuple[str, str, str]] = []
    lines = text.splitlines()
    index = 0
    while index < len(lines):
        opener = _OPENER.match(lines[index])
        index += 1
        if not opener:
            continue
        marker, language, rest = opener.groups()
        body: list[str] = []
        while index < len(lines) and not lines[index].strip().startswith(marker):
            body.append(lines[index])
            index += 1
        index += 1
        title = _TITLE.search(rest)
        found.append((language, title.group(1) if title else "", "\n".join(body)))
    return found


def fence_by_title(page: Path, title: str) -> str:
    """The body of the one fence of `page` titled `title`; fails when there is none or more than one."""
    bodies = [body for _language, found, body in fences(page.read_text(encoding="utf-8")) if found == title]
    assert bodies, f"{page.name} has no fence titled {title!r}"
    assert len(bodies) == 1, f"{page.name} has {len(bodies)} fences titled {title!r}"
    return bodies[0]
