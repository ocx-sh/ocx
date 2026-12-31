"""`accept_floor.py`'s proofs, on synthetic JUnit shards and synthetic limits."""

from __future__ import annotations

from pathlib import Path

import accept_floor as floor
import pytest


def _limits(tmp_path: Path, suite: int = 8, skip: int = 1, xfail: int = 1) -> Path:
    d = tmp_path / "limits"
    d.mkdir(exist_ok=True)
    for name, value in (("SUITE_FLOOR", suite), ("SKIP_CEILING", skip), ("XFAIL_CEILING", xfail)):
        (d / name).write_text(f"{value}\n", encoding="utf-8")
    return d


def _shard(tmp_path: Path, name: str, passed: int, extra: str = "") -> None:
    cases = "".join(f'<testcase classname="t" name="p{i}"/>' for i in range(passed))
    out = tmp_path / "junit" / f"{name}.xml"
    out.parent.mkdir(exist_ok=True)
    out.write_text(f"<testsuites><testsuite>{cases}{extra}</testsuite></testsuites>", encoding="utf-8")


def _four_shards(tmp_path: Path) -> None:
    for i in range(4):
        _shard(tmp_path, f"shard-{i}-of-4", 2)


def _run(tmp_path: Path, **limits: int) -> int:
    return floor.run(tmp_path / "junit", _limits(tmp_path, **limits))


def test_union_of_four_shards_is_green(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _four_shards(tmp_path)
    assert _run(tmp_path) == 0
    assert "8 cases (floor 8)" in capsys.readouterr().out


def test_dropping_a_shard_reds_the_suite_floor(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _four_shards(tmp_path)
    (tmp_path / "junit" / "shard-3-of-4.xml").unlink()
    assert _run(tmp_path) == 1
    assert "6 cases ran, limits/SUITE_FLOOR is 8" in capsys.readouterr().err


def test_one_failure_reds(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "shard-3-of-4", 2, '<testcase name="bad"><failure message="x"/></testcase>')
    assert _run(tmp_path) == 1
    assert "1 failed or errored" in capsys.readouterr().err


def test_error_reds(tmp_path: Path) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "shard-3-of-4", 2, '<testcase name="bad"><error message="x"/></testcase>')
    assert _run(tmp_path) == 1


def test_skip_over_ceiling_reds_but_xfail_is_counted_apart(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _four_shards(tmp_path)
    skips = '<testcase name="s1"><skipped/></testcase><testcase name="s2"><skipped/></testcase>'
    _shard(tmp_path, "shard-3-of-4", 2, skips)
    assert _run(tmp_path) == 1
    assert "2 skipped exceeds limits/SKIP_CEILING (1)" in capsys.readouterr().err
    xf = '<testcase name="x1"><skipped type="pytest.xfail"/></testcase>'
    _shard(tmp_path, "shard-3-of-4", 2, xf)
    assert _run(tmp_path) == 0


def test_xfail_over_ceiling_reds_and_is_not_counted_as_a_skip(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _four_shards(tmp_path)
    xfails = '<testcase name="x1"><skipped type="pytest.xfail"/></testcase>' * 2
    _shard(tmp_path, "shard-3-of-4", 2, xfails)
    assert _run(tmp_path, xfail=1) == 1
    err = capsys.readouterr().err
    assert "2 xfailed exceeds limits/XFAIL_CEILING (1)" in err
    assert "skipped exceeds" not in err


def test_empty_dir_reds_the_reader_floor(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    (tmp_path / "junit").mkdir()
    assert _run(tmp_path) == 1
    assert "nothing was read" in capsys.readouterr().err


def test_expect_shards_reds_naming_the_missing_report(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _four_shards(tmp_path)
    (tmp_path / "junit" / "shard-2-of-4.xml").unlink()
    _shard(tmp_path, "shard-9-of-9", 2)  # enough cases for the floor: only the name check can red
    assert floor.run(tmp_path / "junit", _limits(tmp_path, suite=6), 4) == 1
    assert "shard-2-of-4.xml" in capsys.readouterr().err


def test_expect_shards_green_when_all_present_extras_tolerated(tmp_path: Path) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "extra", 0)
    assert floor.run(tmp_path / "junit", _limits(tmp_path), 4) == 0


def test_expect_shards_wants_index_zero_and_rejects_the_one_based_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    for i in range(1, 5):
        _shard(tmp_path, f"shard-{i}-of-4", 2)
    assert floor.run(tmp_path / "junit", _limits(tmp_path), 4) == 1
    assert "shard-0-of-4.xml" in capsys.readouterr().err


def test_missing_limits_print_the_counts_the_first_run_commits_them_from(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _four_shards(tmp_path)
    skips = '<testcase name="s1"><skipped/></testcase><testcase name="x1"><skipped type="pytest.xfail"/></testcase>'
    _shard(tmp_path, "shard-3-of-4", 2, skips)
    empty = tmp_path / "no-limits"
    empty.mkdir()
    assert floor.run(tmp_path / "junit", empty, 4) == 1
    err = capsys.readouterr().err
    assert "10 cases, 1 skipped, 1 xfailed, 0 failed or errored" in err
    assert all(str(empty / name) in err for name in floor.LIMIT_FILES)


def test_one_missing_limit_file_reds_with_the_counts_though_the_others_exist(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _four_shards(tmp_path)
    limits = _limits(tmp_path)
    (limits / "XFAIL_CEILING").unlink()
    assert floor.run(tmp_path / "junit", limits, 4) == 1
    err = capsys.readouterr().err
    assert str(limits / "XFAIL_CEILING") in err and str(limits / "SUITE_FLOOR") not in err
    assert "8 cases, 0 skipped" in err


def _skips(n: int, kind: str = "") -> str:
    mark = f'<skipped type="{kind}"/>' if kind else "<skipped/>"
    return "".join(f'<testcase name="m{i}">{mark}</testcase>' for i in range(n))


def test_skip_ceiling_loose_by_more_than_the_slack_reds_and_prints_the_measured_count(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "shard-3-of-4", 2, _skips(2))
    assert _run(tmp_path, skip=5) == 1
    assert "limits/SKIP_CEILING (5) sits above the 2 measured" in capsys.readouterr().err


def test_skip_ceiling_loose_by_exactly_the_slack_is_green(tmp_path: Path) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "shard-3-of-4", 2, _skips(2))
    assert _run(tmp_path, skip=4) == 0


def test_xfail_ceiling_loose_by_more_than_the_slack_reds_and_prints_the_measured_count(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _four_shards(tmp_path)
    _shard(tmp_path, "shard-3-of-4", 2, _skips(1, "pytest.xfail"))
    assert _run(tmp_path, xfail=4) == 1
    assert "limits/XFAIL_CEILING (4) sits above the 1 measured" in capsys.readouterr().err
    assert _run(tmp_path, xfail=3) == 0


def test_a_profile_ceiling_above_the_measured_zero_reds_naming_its_own_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The macOS smoke selection skips nothing; its profile once carried the Windows ceiling of 3."""
    _shard(tmp_path, "shard-0-of-1", 8)
    assert floor.run(tmp_path / "junit", _limits(tmp_path, skip=3, xfail=0)) == 1
    assert "limits/SKIP_CEILING (3) sits above the 0 measured" in capsys.readouterr().err
    assert floor.run(tmp_path / "junit", _limits(tmp_path, skip=0, xfail=0)) == 0


def test_the_message_names_the_repo_path_of_a_committed_profile(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    profile = floor.REPO_ROOT / "test" / "limits" / "macos-smoke"
    ceiling = int((profile / "SKIP_CEILING").read_text())
    _shard(tmp_path, "shard-0-of-1", 30)
    assert floor.run(tmp_path / "junit", profile) == 0
    capsys.readouterr()
    _shard(tmp_path, "shard-1-of-1", 0, _skips(ceiling + 3))
    assert floor.run(tmp_path / "junit", profile) == 1
    said = capsys.readouterr().err
    assert f"{ceiling + 3} skipped exceeds test/limits/macos-smoke/SKIP_CEILING ({ceiling})" in said
