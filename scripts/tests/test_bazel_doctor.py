"""`bazel_doctor.py`'s checks, each shown red and green on fixtures built here
(the module docstring covers what each check judges)."""

from __future__ import annotations

import tempfile
from pathlib import Path

import bazel_doctor as doctor
import pytest
from bazel_gate_proofs import REPO_ROOT

SCRATCH_PROOFS = [
    doctor.prove_host_block,
    doctor.prove_probe,
    doctor.prove_secret,
    doctor.prove_bep_modes,
]


@pytest.fixture
def repo_scratch() -> Path:
    """A scratch dir under this repo's own `.tmp/`, never under `/tmp` — a
    tmpfs on this host, and the very thing `prove_host_block` asserts a doctor
    fixture is NOT under. pytest's own `tmp_path` resolves under `/tmp` here,
    so it cannot stand in for this one."""
    root = REPO_ROOT / ".tmp"
    root.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root) as directory:
        yield Path(directory)


@pytest.mark.parametrize("prove", SCRATCH_PROOFS, ids=lambda f: f.__name__)
def test_scratch_proof(prove, repo_scratch: Path) -> None:
    assert prove(repo_scratch) > 0


def test_rc_reading() -> None:
    assert doctor.prove_rc_reading() > 0


def test_pure_checks() -> None:
    assert doctor.prove_pure_checks() > 0


def _base(root: Path, name: str, workspace: Path | str, *, read_only: bool = False) -> Path:
    base = root / name
    (base / "execroot").mkdir(parents=True)
    (base / "execroot" / "out.bin").write_bytes(b"x" * 100)
    (base / doctor.BASE_MARKER).write_text(str(workspace))
    if read_only:
        (base / "execroot" / "out.bin").chmod(0o444)
        (base / "execroot").chmod(0o555)
    return base


def test_orphan_detection_keeps_every_base_whose_workspace_exists(tmp_path: Path) -> None:
    live = tmp_path / "live-worktree"
    live.mkdir()
    root = tmp_path / "root"
    kept = _base(root, "aaa", live)
    gone = _base(root, "bbb", tmp_path / "removed-worktree")
    unattributed = root / "ccc"
    unattributed.mkdir()
    (root / "install").mkdir()

    orphans = doctor.find_orphans([root, root])

    assert [orphan.base for orphan in orphans] == [gone]
    assert orphans[0].workspace == str(tmp_path / "removed-worktree")
    assert orphans[0].size == 100 + len(str(tmp_path / "removed-worktree"))
    assert kept.exists()


def test_gc_removes_a_read_only_orphan_and_nothing_else(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    live = tmp_path / "live-worktree"
    live.mkdir()
    root = tmp_path / "root"
    kept = _base(root, "aaa", live, read_only=True)
    gone = _base(root, "bbb", tmp_path / "removed-worktree", read_only=True)

    assert doctor.collect_orphans(doctor.find_orphans([root])) == 0

    assert not gone.exists()
    assert (kept / doctor.BASE_MARKER).read_text() == str(live)
    out = capsys.readouterr().out
    assert f"removed {gone}" in out
    assert "1 output base(s) removed" in out
    # Restore write bits so tmp_path cleanup can remove the deliberately read-only kept base.
    doctor.make_writable(kept)


def test_doctor_reports_orphans_and_their_size(tmp_path: Path) -> None:
    root = tmp_path / "root"
    assert [check.code for check in doctor.check_orphans(doctor.find_orphans([root]))] == ["orphan-bases-none"]
    _base(root, "bbb", tmp_path / "removed-worktree")
    [check] = doctor.check_orphans(doctor.find_orphans([root]))
    assert (check.code, check.status) == ("orphan-bases", doctor.WARN)
    assert "1 output base(s)" in check.detail
