"""One module reads and writes the referrer list kept beside a blob.

A second reader or writer would miss its size limits, its lock and the rule that a planted `accepted` is dropped, so
production code outside that module may not spell the file name or an annotation key.
"""

from __future__ import annotations

import re
from pathlib import Path

from src.helpers import PROJECT_ROOT

OWNER = "crates/ocx_oci/src/blob_lookup/referrers.rs"
SPELLING = re.compile(r'"[^"\n]*(?:referrers\.json|sh\.ocx\.referrers)[^"\n]*"')
TEST_MODULE = re.compile(r"^#\[cfg\(test\)\]\n(?:#\[.*\]\n)*(?:pub(?:\(\w+\))? )?mod ", re.MULTILINE)


def _spellings(source: str) -> list[str]:
    """The string literals of production code that name the file or a key; comments do not count."""
    production = TEST_MODULE.split(source, maxsplit=1)[0]
    code = "\n".join(line for line in production.splitlines() if not line.lstrip().startswith("//"))
    return SPELLING.findall(code)


def test_only_the_owner_spells_the_list():
    sources = {
        path.relative_to(PROJECT_ROOT).as_posix(): path.read_text(encoding="utf-8")
        for path in Path(PROJECT_ROOT / "crates").glob("*/src/**/*.rs")
    }
    found = {name: spelled for name, source in sources.items() if (spelled := _spellings(source))}
    assert len(found.pop(OWNER, [])) >= 3, f"{OWNER} no longer spells the list, so this check lost its subject"
    assert not found, f"read and write the list through {OWNER}: {found}"


def test_the_scan_sees_code_and_skips_comments_and_tests():
    assert _spellings('let path = dir.join("referrers.json");') == ['"referrers.json"']
    assert _spellings('key("sh.ocx.referrers.accepted")') == ['"sh.ocx.referrers.accepted"']
    assert not _spellings('/// writes "referrers.json"\nfn f() {}\n#[cfg(test)]\nmod tests { "referrers.json" }')
