"""``ocx login --verify`` / ``--no-verify`` are hidden aliases of ``--probe`` / ``--no-probe`` until 1.0.0.

The old spellings behave like the new ones and print exactly one stderr line
``warning: <old> is deprecated and will be removed in 1.0.0; use <new>``; stdout
never carries it. This is the one module that may type the old spellings in an
invocation (``test/lint/test_deprecated_spellings.py`` allows it here and nowhere
else).
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest

from src.runner import OcxRunner

pytestmark = [
    pytest.mark.skipif(sys.platform == "win32", reason="login tests isolate DOCKER_CONFIG with POSIX paths"),
    pytest.mark.command("login"),
]

# One argv line per old spelling: the sweep's positive control finds them here.
VERIFY_ARGV = ["login", "--verify"]
NO_VERIFY_ARGV = ["login", "--no-verify"]

NOTICE = "warning: {old} is deprecated and will be removed in 1.0.0; use {new}"


def _login(
    ocx: OcxRunner, tmp_path: Path, *flags: str, global_flags: tuple[str, ...] = ()
) -> subprocess.CompletedProcess[str]:
    docker_config_dir = tmp_path / "docker"
    docker_config_dir.mkdir(parents=True, exist_ok=True)
    env = dict(ocx.env)
    env["DOCKER_CONFIG"] = str(docker_config_dir)
    cmd = [str(ocx.binary), *global_flags, "login", *flags, "-u", "u", "--password-stdin", "--allow-insecure-store", "ghcr.io"]
    return subprocess.run(cmd, capture_output=True, text=True, env=env, input="tok\n", timeout=40, check=False)


def _notices(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [line for line in result.stderr.splitlines() if "deprecated" in line]


def test_no_probe_and_no_verify_agree_and_only_the_old_one_warns(ocx: OcxRunner, tmp_path: Path) -> None:
    new = _login(ocx, tmp_path / "new", "--no-probe")
    old = _login(ocx, tmp_path / "old", *NO_VERIFY_ARGV[1:])

    assert new.returncode == 0, new.stderr
    assert old.returncode == new.returncode, old.stderr
    assert old.stdout == new.stdout
    assert _notices(new) == []
    assert _notices(old) == [NOTICE.format(old="--no-verify", new="--no-probe")]


def test_the_notice_survives_json_quiet_and_log_level_and_never_reaches_stdout(ocx: OcxRunner, tmp_path: Path) -> None:
    expected = NOTICE.format(old="--no-verify", new="--no-probe")
    for index, global_flags in enumerate((("--format", "json"), ("--quiet",), ("--log-level", "error"))):
        result = _login(ocx, tmp_path / str(index), "--no-verify", global_flags=global_flags)
        assert result.returncode == 0, result.stderr
        assert _notices(result) == [expected], global_flags
        assert "deprecated" not in result.stdout

    result = _login(ocx, tmp_path / "json", "--no-verify", global_flags=("--format", "json"))
    assert json.loads(result.stdout) == {"schema_version": 1, "registry": "ghcr.io", "username": "u"}


def test_verify_alone_warns_once_naming_probe(ocx: OcxRunner, tmp_path: Path) -> None:
    # The registry is unreachable, so the probe fails: only the notice is under test.
    result = _login(ocx, tmp_path, *VERIFY_ARGV[1:], global_flags=("--offline",))
    assert _notices(result) == [NOTICE.format(old="--verify", new="--probe")], result.stderr
    assert "deprecated" not in result.stdout


def test_old_and_new_spellings_resolve_last_wins(ocx: OcxRunner, tmp_path: Path) -> None:
    # --no-* stores without the registry round trip (exit 0); a probe against ghcr.io offline fails.
    for index, (flags, probes) in enumerate(
        (
            (("--verify", "--no-probe"), False),
            (("--no-probe", "--verify"), True),
            (("--no-verify", "--probe"), True),
            (("--probe", "--no-verify"), False),
        )
    ):
        result = _login(ocx, tmp_path / str(index), *flags, global_flags=("--offline",))
        assert (result.returncode != 0) == probes, (flags, result.stderr)


def test_an_old_spelling_overridden_by_a_later_flag_still_warns_once(ocx: OcxRunner, tmp_path: Path) -> None:
    for index, (flags, old, new) in enumerate(
        (
            (("--no-verify", "--probe"), "--no-verify", "--no-probe"),
            (("--verify", "--no-probe"), "--verify", "--probe"),
        )
    ):
        result = _login(ocx, tmp_path / str(index), *flags, global_flags=("--offline",))
        assert _notices(result) == [NOTICE.format(old=old, new=new)], (flags, result.stderr)


def test_the_new_spellings_alone_print_no_notice(ocx: OcxRunner, tmp_path: Path) -> None:
    for index, flag in enumerate(("--probe", "--no-probe")):
        result = _login(ocx, tmp_path / str(index), flag, global_flags=("--offline",))
        assert _notices(result) == [], result.stderr
