"""`contract_rotation_check.py` on scratch repositories: one commit per case."""

from __future__ import annotations

import subprocess
from pathlib import Path

import contract_rotation_check as check
import pytest

BASELINE = "crates/ocx_schema/contract/baseline/"
LEDGER = "crates/ocx_schema/contract/ledger.toml"
ROTATION = "chore(contract): rotate the baseline to v0.7.0"


def _run(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(repo), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    ).stdout.strip()


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    _run(tmp_path, "init", "-q")
    _run(tmp_path, "config", "user.email", "t@example.com")
    _run(tmp_path, "config", "user.name", "t")
    _run(tmp_path, "config", "commit.gpgsign", "false")
    _write(tmp_path, BASELINE + "reports.json", "{}")
    _write(tmp_path, LEDGER, "")
    _commit(tmp_path, "chore: seed")
    return tmp_path


def _write(repo: Path, rel: str, text: str) -> None:
    path = repo / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _commit(repo: Path, subject: str) -> str:
    _run(repo, "add", "-A")
    _run(repo, "commit", "-q", "-m", subject)
    return _run(repo, "rev-parse", "HEAD")


def _check(repo: Path, base: str) -> int:
    return check.main([base, "HEAD"], repo=repo)


def test_non_rotation_commit_editing_the_baseline_fails(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, BASELINE + "reports.json", '{"a": 1}')
    sha = _commit(repo, "feat: x")
    assert _check(repo, base) == 1
    assert f"{sha[:12]} feat: x: {BASELINE}reports.json" in capsys.readouterr().out


def test_rotation_commit_touching_only_baseline_and_ledger_passes(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, BASELINE + "reports.json", '{"a": 1}')
    _write(repo, LEDGER, "x = 1")
    _commit(repo, ROTATION)
    assert _check(repo, base) == 0


def test_rotation_commit_touching_source_fails(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, BASELINE + "reports.json", '{"a": 1}')
    _write(repo, "src/lib.rs", "")
    sha = _commit(repo, ROTATION)
    assert _check(repo, base) == 1
    # the path that made the rotation illegal, not the baseline path that was fine
    assert capsys.readouterr().out == f"{sha[:12]} {ROTATION}: src/lib.rs\n"


def test_near_miss_rotation_subject_fails(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, BASELINE + "reports.json", '{"a": 1}')
    _commit(repo, "chore(contract): rotate the baseline to v0.7")
    assert _check(repo, base) == 1


def test_non_rotation_commit_touching_only_the_ledger_passes(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, LEDGER, "[[break]]\n")
    _commit(repo, "feat: ack a break")
    assert _check(repo, base) == 0


def test_a_quoted_baseline_path_is_not_missed(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, BASELINE + "\u00e9.json", "{}")
    assert _commit(repo, "feat: x")
    assert _check(repo, base) == 1


def _side_branch(repo: Path) -> str:
    """Leave `repo` on main with one commit; return a side branch that has one too."""
    _run(repo, "branch", "side")
    _write(repo, "src/main.rs", "")
    _commit(repo, "feat: main work")
    _run(repo, "checkout", "-q", "side")
    _write(repo, "src/side.rs", "")
    _commit(repo, "feat: side work")
    _run(repo, "checkout", "-q", "-")
    return "side"


def test_merge_resolution_editing_the_baseline_fails(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    side = _side_branch(repo)
    _run(repo, "merge", "-q", "--no-ff", "--no-commit", side)
    _write(repo, BASELINE + "reports.json", '{"evil": 1}')
    sha = _commit(repo, "Merge side")
    assert _check(repo, base) == 1
    assert f"{sha[:12]} Merge side: {BASELINE}reports.json" in capsys.readouterr().out


def test_clean_merge_passes(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    side = _side_branch(repo)
    _run(repo, "merge", "-q", "--no-ff", "-m", "Merge side", side)
    assert _check(repo, base) == 0


def test_commit_outside_the_baseline_passes(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    _write(repo, "src/lib.rs", "")
    _commit(repo, "feat: y")
    assert _check(repo, base) == 0


def test_baseline_file_deleted_by_a_non_rotation_commit_fails(repo: Path) -> None:
    base = _run(repo, "rev-parse", "HEAD")
    (repo / BASELINE / "reports.json").unlink()
    _commit(repo, "fix: drop")
    assert _check(repo, base) == 1


def test_unresolvable_sha_is_a_usage_error(repo: Path) -> None:
    assert _check(repo, "0" * 40) == 2
