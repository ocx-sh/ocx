"""`website/scripts/check_budget.py`: green under budget, red over either limit, 2 on no input."""

from __future__ import annotations

import importlib.util
import os
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location(
    "check_budget", ROOT / "website" / "scripts" / "check_budget.py"
)
assert _spec is not None and _spec.loader is not None
check_budget = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_budget)


def _run(root: Path) -> int:
    return check_budget.main(["check_budget.py", str(root)])


def test_small_page_is_clean(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "index.html").write_text("<html><body><p>hi</p></body></html>")
    assert _run(tmp_path) == 0
    assert "1 pages, 0 findings" in capsys.readouterr().out


def test_too_many_elements_is_red(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "a").mkdir()
    (tmp_path / "a" / "many.html").write_text(
        "<p>x</p>" * (check_budget.MAX_ELEMENTS + 1)
    )
    assert _run(tmp_path) == 1
    assert "many.html" in capsys.readouterr().out


def test_too_many_gzip_bytes_is_red(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # Random bytes do not compress, so the gzip size tracks the raw size.
    noise = os.urandom(check_budget.MAX_GZIP_BYTES).hex()
    (tmp_path / "big.html").write_text(f"<p>{noise}</p>")
    assert _run(tmp_path) == 1
    assert "gzip" in capsys.readouterr().out


def test_no_pages_exits_two(tmp_path: Path) -> None:
    assert _run(tmp_path) == 2


def test_wrong_argument_count_exits_two() -> None:
    assert check_budget.main(["check_budget.py"]) == 2
