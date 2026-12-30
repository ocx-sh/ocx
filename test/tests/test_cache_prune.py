# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx cache prune` and for the prune after an install.

Each cache entry is written by hand in the layout a pull leaves, so a test can set
the time of last use with `os.utime`.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest

from src.helpers import make_package
from src.runner import OcxRunner

pytestmark = pytest.mark.command("cache", "cache_prune")

DAY = 86_400
posix_permissions = pytest.mark.skipif(
    sys.platform == "win32" or os.geteuid() == 0,
    reason="needs file permissions that bind: not Windows, not root",
)


def _entry(cache: Path, name: str, size: int, age_days: float) -> Path:
    """One cache entry of `size` data bytes, last used `age_days` ago; returns its directory."""
    digest = hashlib.sha256(name.encode()).hexdigest()
    entry = cache / "blobs" / "reg.example" / "sha256" / digest[:2] / digest[2:32]
    entry.mkdir(parents=True)
    (entry / "data").write_bytes(b"x" * size)
    (entry / "digest").write_text(f"sha256:{digest}", encoding="utf-8")
    used = time.time() - age_days * DAY
    os.utime(entry / "data", (used, used))
    mark = cache / "ocx-cache.json"
    # Kept when there, or the time of the last prune would be lost.
    if not mark.exists():
        mark.write_text('{"schema_version":1}', encoding="utf-8")
    return entry


def _prune(
    ocx: OcxRunner, cache: Path, *args: str, format: str | None = "json"
) -> subprocess.CompletedProcess[str]:
    return ocx.run(
        "--cache-dir", str(cache), "cache", "prune", *args, format=format, check=False
    )


def _report(result: subprocess.CompletedProcess[str]) -> dict[str, Any]:
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def _refusal(result: subprocess.CompletedProcess[str], code: int, slug: str) -> None:
    assert result.returncode == code, result.stderr
    error = json.loads(result.stdout)["error"]
    assert error["detail"] == slug, error


def _configure(ocx: OcxRunner, text: str) -> None:
    (ocx.ocx_home / "config.toml").write_text(text, encoding="utf-8")


@pytest.mark.smoke
def test_an_old_entry_goes_and_a_used_one_stays(ocx: OcxRunner, tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    used = _entry(cache, "used", 100, age_days=1)

    report = _report(_prune(ocx, cache, "--max-age", "30 days"))

    assert not old.exists() and used.exists()
    [item] = report["items"]
    assert (item["kind"], item["status"], item["path"]) == ("blob", "deleted", str(old))
    assert item["last_used_at"].endswith("Z")
    assert report["schema_version"] == 1
    assert report["remaining_count"] == 1
    assert report["remaining_bytes"] >= 100


def test_the_size_limit_removes_the_longest_unused(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    older = _entry(cache, "older", 2000, age_days=3)
    newer = _entry(cache, "newer", 2000, age_days=2)

    report = _report(_prune(ocx, cache, "--max-size", "3 kB"))

    assert not older.exists() and newer.exists()
    assert report["remaining_bytes"] <= 3000


def test_dry_run_changes_nothing(ocx: OcxRunner, tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)

    result = _prune(ocx, cache, "--dry-run", "--max-age", "30 days", format=None)

    assert result.returncode == 0, result.stderr
    assert old.exists()
    assert "would_delete" in result.stdout
    assert "0 B in 0 entries would remain" in result.stderr


def test_without_a_limit_entries_stay_and_stderr_says_why(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=400)

    result = _prune(ocx, cache)

    assert _report(result)["items"] == []
    assert old.exists()
    assert "no limit is set" in result.stderr


def test_a_directory_that_is_not_there_is_an_empty_report(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    report = _report(_prune(ocx, tmp_path / "absent", "--max-size", "1 B"))

    assert (report["items"], report["remaining_count"], report["remaining_bytes"]) == (
        [],
        0,
        0,
    )


def test_a_home_as_cache_directory_is_refused(ocx: OcxRunner, tmp_path: Path) -> None:
    user = tmp_path / "user"
    (user / "blobs").mkdir(parents=True)
    keep = user / "blobs" / "photo"
    keep.write_text("mine", encoding="utf-8")
    _configure(ocx, '[cache]\ndir = "~"\n')

    result = ocx.run(
        "cache",
        "prune",
        "--max-size",
        "1 B",
        check=False,
        env_overrides={"HOME": str(user), "USERPROFILE": str(user)},
    )

    _refusal(result, 78, "cache_dir_refused")
    assert keep.exists()


def test_the_first_refusal_in_order_wins(ocx: OcxRunner, tmp_path: Path) -> None:
    """Each step makes two neighbouring refusals true at once; the earlier one answers."""
    cache = tmp_path / "cache"
    invalid = '[cache]\nmax_age = "3 dayz"\n'

    # A bad flag value before no directory.
    result = ocx.run("cache", "prune", "--max-size", "0", check=False)
    assert result.returncode == 64, result.stderr
    # No directory before `read_only`.
    _configure(ocx, "[cache]\nread_only = true\n")
    _refusal(ocx.run("cache", "prune", check=False), 78, "cache_not_configured")
    # `read_only` before an invalid limit.
    _configure(ocx, invalid + "read_only = true\n")
    _refusal(_prune(ocx, cache), 81, "cache_read_only")
    # An invalid limit before a directory that is not there.
    _configure(ocx, invalid)
    _refusal(_prune(ocx, cache), 78, "cache_limit_invalid")
    plain = _prune(ocx, cache, format=None)
    assert '[cache] max_age = "3 dayz" is not a duration' in plain.stderr
    assert "help: https://ocx.sh/docs/reference/value-formats/#duration" in plain.stderr
    # No `blobs/` before a refused directory.
    _configure(ocx, "")
    assert _report(_prune(ocx, ocx.ocx_home / "nowhere"))["items"] == []


@posix_permissions
def test_a_mark_that_cannot_be_written_is_refused_before_the_lock(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    import fcntl

    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    mark = cache / "ocx-cache.json"
    mark.chmod(0o444)
    with mark.open("rb") as held:
        fcntl.flock(held, fcntl.LOCK_EX)

        # A refused directory comes before the mark that cannot be written.
        _configure(ocx, f"[blobs]\ndirs = [{json.dumps(str(cache))}]\n")
        _refusal(_prune(ocx, cache), 78, "cache_dir_refused")
        # The mark that cannot be written comes before the held lock.
        _configure(ocx, "")
        _refusal(_prune(ocx, cache, "--max-size", "1 B"), 77, "cache_lock_denied")

    assert old.exists()


def test_read_only_refuses_a_prune_but_not_a_dry_run(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _configure(ocx, "[cache]\nread_only = true\n")

    _refusal(_prune(ocx, cache, "--max-age", "30 days"), 81, "cache_read_only")
    report = _report(_prune(ocx, cache, "--dry-run", "--max-age", "30 days"))

    assert [item["status"] for item in report["items"]] == ["would_delete"]
    assert old.exists()


@posix_permissions
def test_an_entry_that_cannot_be_removed_is_reported_then_fails(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    stuck = _entry(cache, "stuck", 100, age_days=40)
    stuck.parent.chmod(0o555)
    try:
        result = _prune(ocx, cache, "--max-age", "30 days")
    finally:
        stuck.parent.chmod(0o755)

    assert result.returncode == 77, result.stderr
    # One document: the report, and no error document after it.
    report = json.loads(result.stdout)
    assert [item["status"] for item in report["items"]] == ["failed"]
    assert report["remaining_count"] == 1
    assert "1 entry was not removed" in result.stderr


def test_quiet_and_json_print_no_remaining_line(ocx: OcxRunner, tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    _entry(cache, "old", 100, age_days=40)
    prune = (
        "--cache-dir",
        str(cache),
        "cache",
        "prune",
        "--dry-run",
        "--max-age",
        "30 days",
    )

    def output(*flags: str, format: str | None = None) -> str:
        result = ocx.run(*flags, *prune, format=format, check=False)
        assert result.returncode == 0, result.stderr
        return result.stdout + result.stderr

    assert "would remain" in output()
    assert "would remain" not in output("--quiet")
    assert "would remain" not in output(format="json")


@posix_permissions
def test_a_directory_that_cannot_be_listed_does_not_stop_the_prune(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    locked = cache / "blobs" / "locked.example"
    locked.mkdir()
    locked.chmod(0o000)
    try:
        result = _prune(ocx, cache, "--max-age", "30 days")
    finally:
        locked.chmod(0o755)

    assert result.returncode == 77, result.stderr
    assert not old.exists()
    statuses = {
        item["path"]: item["status"] for item in json.loads(result.stdout)["items"]
    }
    assert statuses == {str(old): "deleted", str(locked): "failed"}

    blobs = cache / "blobs"
    blobs.chmod(0o000)
    try:
        nothing_listed = _prune(ocx, cache, "--max-age", "30 days")
    finally:
        blobs.chmod(0o755)
    _refusal(nothing_listed, 77, "cache_entry_denied")


@pytest.mark.skipif(
    sys.platform == "win32", reason="Windows names cannot hold control characters"
)
def test_control_characters_are_escaped_in_the_table_and_exact_in_json(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "a\x1b[31mcache"
    old = _entry(cache, "old", 100, age_days=40)

    plain = _prune(ocx, cache, "--dry-run", "--max-age", "30 days", format=None)
    report = _report(_prune(ocx, cache, "--dry-run", "--max-age", "30 days"))

    assert "\x1b" not in plain.stdout and "\\u{1b}" in plain.stdout, plain.stdout
    assert report["items"][0]["path"] == str(old)


# Prints whether the entry named by the first argument is still there when the tool runs.
SEES_ENTRY = "import os, sys; print('ENTRY=' + str(os.path.exists(sys.argv[1])))"


def _publish(ocx: OcxRunner, tmp_path: Path) -> str:
    repo = f"t_{uuid4().hex[:8]}_prune"
    return make_package(ocx, repo, "1.0.0", tmp_path, cascade=False).short


def _limited(ocx: OcxRunner, cache: Path, extra: str = 'max_age = "30 days"\n') -> None:
    _configure(ocx, f"[cache]\ndir = {json.dumps(str(cache))}\n{extra}")


def _pull(ocx: OcxRunner, package: str) -> subprocess.CompletedProcess[str]:
    result = ocx.plain("package", "pull", package, check=False)
    assert result.returncode == 0, result.stderr
    return result


def _project(ocx: OcxRunner, tmp_path: Path) -> Path:
    """A locked project with one tool that is not installed yet."""
    package = _publish(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    name = package.split(":")[0]
    (project / "ocx.toml").write_text(
        f'[tools]\n{name} = "{ocx.registry}/{package}"\n', encoding="utf-8"
    )
    lock = subprocess.run(
        [str(ocx.binary), "lock", "--no-pull"],
        cwd=project,
        capture_output=True,
        encoding="utf-8",
        env=dict(ocx.env),
        check=False,
    )
    assert lock.returncode == 0, lock.stderr
    return project


def test_a_pull_prunes_and_the_next_one_waits_for_the_interval(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    first, second = _publish(ocx, tmp_path), _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache)

    _pull(ocx, first)
    assert not old.exists()

    later = _entry(cache, "later", 100, age_days=40)
    _pull(ocx, second)
    assert later.exists()


def test_a_pull_of_something_present_does_not_prune(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    _pull(ocx, package)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache)

    _pull(ocx, package)

    assert old.exists()


def test_never_turns_the_prune_off(ocx: OcxRunner, tmp_path: Path) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache, 'max_age = "30 days"\nprune_interval = "never"\n')

    _pull(ocx, package)

    assert old.exists()


def test_package_exec_prunes_before_the_tool_starts(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache)

    result = ocx.plain(
        "package", "exec", package, "--", sys.executable, "-c", SEES_ENTRY, str(old)
    )

    assert "ENTRY=False" in result.stdout, result.stderr


def test_exec_prunes_before_the_tool_starts(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _project(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache)

    result = subprocess.run(
        [str(ocx.binary), "exec", "--", sys.executable, "-c", SEES_ENTRY, str(old)],
        cwd=project,
        capture_output=True,
        encoding="utf-8",
        env=dict(ocx.env),
        check=False,
    )

    assert result.returncode == 0, result.stderr
    assert "ENTRY=False" in result.stdout, result.stderr


def test_shell_prunes_before_the_shell_starts(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _project(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache)

    # The shell is this Python reading its script from stdin.
    result = subprocess.run(
        [str(ocx.binary), "shell"],
        cwd=project,
        input=f"import os\nprint('ENTRY=' + str(os.path.exists({str(old)!r})))\n",
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, "SHELL": sys.executable},
        check=False,
    )

    assert result.returncode == 0, result.stderr
    assert "ENTRY=False" in result.stdout, result.stderr


@posix_permissions
def test_a_failed_prune_is_one_warning_and_keeps_exit_zero(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    stuck = _entry(cache, "stuck", 100, age_days=40)
    _limited(ocx, cache)
    stuck.parent.chmod(0o555)
    try:
        result = _pull(ocx, package)
    finally:
        stuck.parent.chmod(0o755)

    assert result.stderr.count("pruned") == 1, result.stderr
    assert stuck.exists()


def test_a_wrong_limit_warns_once_on_a_pull_and_never_on_about(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = _entry(cache, "old", 100, age_days=40)
    _limited(ocx, cache, 'max_age = "3 dayz"\nmax_size = "1 B"\n')

    about = ocx.plain("about")
    assert "dayz" not in about.stderr, about.stderr

    result = ocx.run("package", "pull", package)

    json.loads(result.stdout)
    assert result.stderr.count('[cache] max_age = "3 dayz"') == 1, result.stderr
    assert "config.toml" in result.stderr
    assert old.exists()
