"""The machine-interface page states the always-emitted rule and links the stability policy."""

from __future__ import annotations

from pathlib import Path

PAGE = (
    Path(__file__).resolve().parents[2]
    / "website/src/content/docs/reference/machine-interface.md"
)


def test_roots_table_says_booleans_and_counts_are_always_emitted() -> None:
    rows = [r for r in PAGE.read_text(encoding="utf-8").splitlines() if r.startswith("| ")]
    assert any(r.startswith("| Booleans and counts are always emitted |") for r in rows)
    absent = next(r for r in rows if r.startswith("| Absent means unset |"))
    assert "| Any other optional field" in absent


def test_versions_section_links_the_stability_page() -> None:
    text = PAGE.read_text(encoding="utf-8")
    assert "\n[stability]: ../stability.md#release-line\n" in text
    versions = text.split("## Versions", 1)[1].split("## Open Values", 1)[0]
    assert "[stability]" in versions
