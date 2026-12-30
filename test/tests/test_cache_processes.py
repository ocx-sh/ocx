# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Several `ocx` processes on one cache of a local disk: pulls, installs and prunes together.

Processes wait for each other through the files of the prune pause seam and through
what they leave on disk, never through a fixed sleep.
"""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from uuid import uuid4

import pytest

from src.cache_fixtures import (
    MARK,
    Pause,
    StallingRegistry,
    assert_entries_whole,
    configure,
    homes,
    largest_blob,
    set_age,
    staged,
    started,
    wait_for,
    write_entry,
)
from src.export_dir import blob_data_files, run_together
from src.helpers import make_package
from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo

pytestmark = pytest.mark.command("cache", "cache_prune", "package_pull")

YEAR = 365 * 86_400
linux_only = pytest.mark.skipif(
    sys.platform != "linux", reason="stops a process and reads its open files in /proc"
)


def _publish(ocx: OcxRunner, tmp_path: Path, size_mb: int = 0) -> PackageInfo:
    repo = f"t_{uuid4().hex[:8]}_cache"
    return make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, size_mb=size_mb)


def _pull(ocx: OcxRunner, *args: str, **env: str) -> subprocess.CompletedProcess[str]:
    """A pull that must end within 30 s, whatever its exit code."""
    return subprocess.run(
        [str(ocx.binary), "--format", "json", *args],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, **env},
        timeout=30,
        check=False,
    )


def _assert_installed(
    result: subprocess.CompletedProcess[str], package: PackageInfo
) -> None:
    """The pull succeeded and the script it installed is the published one."""
    assert result.returncode == 0, result.stderr
    root = Path(json.loads(result.stdout)["items"][0]["path"])
    scripts = list((root / "content" / "bin").glob("hello*"))
    assert scripts and package.marker in scripts[0].read_text(encoding="utf-8")


def _report(ocx: OcxRunner, cache: Path, *args: str, **env: str) -> dict:
    result = ocx.run(
        "--cache-dir",
        str(cache),
        "cache",
        "prune",
        *args,
        check=False,
        env_overrides=env,
    )
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def test_ten_pulls_beside_a_prune_loop_all_succeed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path, size_mb=1)
    cache = tmp_path / "cache"
    first, *runners, pruner, cached, late = homes(ocx, tmp_path, 14)
    pull = ("--cache-dir", str(cache), "package", "pull", package.short)
    _assert_installed(_pull(first, *pull), package)
    # By digest: an offline pull of a tag from an empty home fails with or without the entries.
    digest = fetch_platform_manifest_digest(ocx.registry, package.repo, package.tag)
    pinned = f"{ocx.registry}/{package.repo}@{digest}"
    offline = ("--offline", "--cache-dir", str(cache), "package", "pull", pinned)
    _assert_installed(_pull(cached, *offline), package)
    # Emptied, so whatever the loop removes was published by one of the ten pulls.
    _report(ocx, cache, "--max-size", "1B")
    done = threading.Event()
    prunes: list[subprocess.CompletedProcess[str]] = []

    def prune_loop() -> None:
        while not done.is_set():
            prunes.append(
                _pull(
                    pruner,
                    "--cache-dir",
                    str(cache),
                    "cache",
                    "prune",
                    "--max-size",
                    "1B",
                )
            )

    with ThreadPoolExecutor(max_workers=1) as pool:
        loop = pool.submit(prune_loop)
        try:
            results = run_together(
                [lambda home=home: _pull(home, *pull) for home in runners]
            )
        finally:
            done.set()
        # Raises what the loop raised, a hung prune included.
        loop.result()

    for result in results:
        _assert_installed(result, package)
    assert [p.stderr for p in prunes if p.returncode != 0] == []
    assert any(json.loads(p.stdout)["items"] for p in prunes), (
        "the loop never removed anything"
    )
    assert_entries_whole(cache)

    # A job that may not download still fails on a blob that is gone.
    _report(ocx, cache, "--max-size", "1B")
    gone = _pull(late, *offline)
    assert gone.returncode == 79, gone.stderr


@pytest.mark.requires_testing_build
def test_a_second_prune_gives_up_after_60_seconds(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    cache = tmp_path / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    pause = Pause(tmp_path / "pause")
    prune = ("--cache-dir", str(cache), "cache", "prune", "--max-age", "30 days")
    first_home, second_home = homes(ocx, tmp_path, 2)

    with started(first_home, *prune, **pause.env) as first:
        pause.wait("go-listed", first)
        begun = time.monotonic()
        # The limit of this test: a second prune that waits without end fails here.
        second = subprocess.run(
            [str(second_home.binary), "--format", "json", *prune],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            encoding="utf-8",
            env=second_home.env,
            timeout=90,
            check=False,
        )
        waited = time.monotonic() - begun

        assert second.returncode == 75, second.stderr
        assert json.loads(second.stdout)["error"]["detail"] == "cache_prune_locked"
        assert 60 <= waited < 75, waited
        assert old.exists()

        pause.go("go-listed")
        pause.go("go-removed")
        _, stderr = first.communicate(timeout=30)

    assert first.returncode == 0, stderr
    assert not old.exists()


@pytest.mark.requires_testing_build
def test_a_pull_beside_a_running_prune_is_not_delayed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    pause = Pause(tmp_path / "pause")
    pruner, puller = homes(ocx, tmp_path, 2)
    configure(puller, cache, 'max_age = "30 days"\n')

    with started(
        pruner, "--cache-dir", str(cache), "cache", "prune", **pause.env
    ) as holder:
        pause.wait("go-listed", holder)
        result = _pull(puller, "package", "pull", package.short)

        _assert_installed(result, package)
        assert "prune" not in result.stderr, result.stderr
        assert old.exists()


@pytest.mark.requires_testing_build
@pytest.mark.parametrize("step", ["go-listed", "go-removed"], ids=["before", "midway"])
def test_the_prune_after_a_killed_one_finishes(
    ocx: OcxRunner, tmp_path: Path, step: str
) -> None:
    cache = tmp_path / "cache"
    entries = [write_entry(cache, name, 100, age_days=40) for name in ("a", "b", "c")]
    pause = Pause(tmp_path / "pause")
    prune = ("--cache-dir", str(cache), "cache", "prune", "--max-age", "30 days")

    with started(ocx, *prune, **pause.env) as killed:
        pause.wait("go-listed", killed)
        if step == "go-removed":
            pause.go("go-listed")
            pause.wait(step, killed)
        killed.kill()

    left = 3 if step == "go-listed" else 2
    assert assert_entries_whole(cache) == left
    # Or the next pull would think this prune was done.
    assert "last_pruned_at" not in (cache / MARK).read_text(encoding="utf-8")

    report = _report(ocx, cache, "--max-age", "30 days")

    assert [item["status"] for item in report["items"]] == ["deleted"] * left
    assert not any(entry.exists() for entry in entries)
    assert staged(cache) == []


@linux_only
def test_a_prune_does_not_break_a_pull_that_reads_the_layer(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path, size_mb=8)
    digest = fetch_platform_manifest_digest(ocx.registry, package.repo, package.tag)
    cache = tmp_path / "cache"
    first, reader = homes(ocx, tmp_path, 2)
    pull = ("--cache-dir", str(cache), "package", "pull", f"{package.repo}@{digest}")
    _assert_installed(_pull(first, *pull), package)
    layer = largest_blob(cache)

    # Offline, so the bytes can only come from the entry the prune removes.
    with started(reader, "--format", "json", "--offline", *pull) as reading:

        def has_layer_open() -> bool:
            for fd in Path(f"/proc/{reading.pid}/fd").glob("*"):
                try:
                    if os.readlink(fd) == str(layer):
                        return True
                except OSError:
                    pass
            return False

        wait_for("the open layer", has_layer_open, reading)
        os.kill(reading.pid, signal.SIGSTOP)
        try:
            assert has_layer_open(), "the pull had read the layer before it stopped"
            _report(ocx, cache, "--max-size", "1B")
            assert not layer.exists()
        finally:
            os.kill(reading.pid, signal.SIGCONT)
        stdout, stderr = reading.communicate(timeout=30)

    _assert_installed(
        subprocess.CompletedProcess([], reading.returncode, stdout, stderr), package
    )


@pytest.mark.requires_testing_build
def test_an_entry_used_after_the_listing_stays(ocx: OcxRunner, tmp_path: Path) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    first, user, pruner = homes(ocx, tmp_path, 3)
    pull = ("--cache-dir", str(cache), "package", "pull", package.short)
    _assert_installed(_pull(first, *pull), package)
    for data in blob_data_files(cache):
        set_age(data, 40)
    layer = largest_blob(cache)
    unused = write_entry(cache, "unused", 100, age_days=40)
    pause = Pause(tmp_path / "pause")
    prune = ("--cache-dir", str(cache), "cache", "prune", "--max-age", "30 days")

    with started(pruner, *prune, **pause.env) as pruning:
        pause.wait("go-listed", pruning)
        _assert_installed(_pull(user, *pull), package)
        used = [
            d for d in blob_data_files(cache) if time.time() - d.stat().st_mtime < 3600
        ]
        assert layer in used, "the pull did not record that it used the layer"
        pause.go("go-listed")
        pause.go("go-removed")
        _, stderr = pruning.communicate(timeout=30)

    assert pruning.returncode == 0, stderr
    assert not unused.exists()
    assert [data for data in used if not data.exists()] == []
    assert_entries_whole(cache)


@pytest.mark.requires_testing_build
def test_a_lock_request_that_hangs_does_not_keep_a_pull_running(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    configure(ocx, cache, 'max_age = "30 days"\n')

    lock = {"__OCX_TESTING_CACHE_LOCK": "hang"}
    # `_pull` fails this test when the process does not end.
    result = _pull(ocx, "package", "pull", package.short, **lock)

    _assert_installed(result, package)
    assert result.stderr.count("its lock did not answer within 5s") == 1, result.stderr
    assert old.exists()


def test_a_prune_takes_abandoned_files_and_leaves_a_running_download(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    package = _publish(ocx, tmp_path, size_mb=4)
    cache = tmp_path / "cache"
    write_entry(cache, "kept", 100, age_days=1)
    staging = cache / "blobs" / ".tmp"
    staging.mkdir()
    for name, age in ((".tmpOld123", 2), (".tmpNew123", 0.5), ("notes", 2)):
        (staging / name).write_bytes(b"left")
        set_age(staging / name, age)
    abandoned = staging / "prune-Old123"
    abandoned.mkdir()
    set_age(abandoned, 2)
    planted = staged(cache)

    with StallingRegistry(ocx.registry, after=1024 * 1024) as relay:
        downloader = OcxRunner(
            ocx.binary, homes(ocx, tmp_path, 1)[0].ocx_home, relay.address
        )
        pull = ("--cache-dir", str(cache), "package", "pull", package.short)
        with started(downloader, *pull) as downloading:

            def running() -> list[str]:
                return [name for name in staged(cache) if name not in planted]

            wait_for(
                "a download in the staging directory",
                lambda: (
                    relay.stalled.is_set()
                    and any((staging / name).stat().st_size > 0 for name in running())
                ),
                downloading,
            )
            download = running()

            report = _report(ocx, cache)

            assert sorted(Path(item["path"]).name for item in report["items"]) == [
                ".tmpOld123",
                "prune-Old123",
            ]
            assert {item["kind"] for item in report["items"]} == {"temp"}
            assert staged(cache) == sorted([".tmpNew123", "notes", *download])
            relay.release()
            _, stderr = downloading.communicate(timeout=30)

    assert downloading.returncode == 0, stderr
    assert largest_blob(cache).stat().st_size > 1024 * 1024, (
        "the download is not in the cache"
    )
    assert_entries_whole(cache)


def test_of_two_machines_the_smaller_limit_wins(ocx: OcxRunner, tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    entries = [
        write_entry(cache, f"e{age}", 2000, age_days=age) for age in (1, 2, 3, 4)
    ]
    large, small = homes(ocx, tmp_path, 2)
    configure(large, cache, 'max_size = "7 kB"\n')
    configure(small, cache, 'max_size = "3 kB"\n')

    def left_after(machine: OcxRunner) -> list[bool]:
        machine.run("cache", "prune")
        return [entry.exists() for entry in entries]

    assert left_after(large) == [True, True, True, False]
    assert left_after(small) == [True, False, False, False]
    assert left_after(large) == [True, False, False, False]


@pytest.mark.requires_testing_build
def test_ten_installs_at_once_prune_once(ocx: OcxRunner, tmp_path: Path) -> None:
    package = _publish(ocx, tmp_path)
    cache = tmp_path / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    pause = Pause(tmp_path / "pause")
    # Open from the start: the seam only counts here.
    pause.go("go-listed")
    pause.go("go-removed")
    runners = homes(ocx, tmp_path, 10)
    for runner in runners:
        configure(runner, cache, 'max_age = "30 days"\n')

    results = run_together(
        [
            lambda runner=runner: _pull(
                runner, "package", "install", package.short, **pause.env
            )
            for runner in runners
        ]
    )

    assert [r.stderr for r in results if r.returncode != 0] == []
    assert pause.reached().count("go-listed") == 1, pause.reached()
    assert not old.exists()
    assert_entries_whole(cache)


@pytest.mark.requires_testing_build
@pytest.mark.parametrize("offset", [-YEAR, 0, YEAR], ids=["behind", "right", "ahead"])
def test_the_clock_of_the_pruning_machine_does_not_change_what_goes(
    ocx: OcxRunner, tmp_path: Path, offset: int
) -> None:
    cache = tmp_path / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    used = write_entry(cache, "used", 100, age_days=1)
    staging = cache / "blobs" / ".tmp"
    staging.mkdir()
    for name, age in ((".tmpOld123", 2), (".tmpNew123", 0.5)):
        (staging / name).write_bytes(b"left")
        set_age(staging / name, age)
    clock = {"__OCX_TESTING_CACHE_CLOCK_OFFSET": str(offset)}

    # The control: a read-only dry run judges by this machine's clock, so the offset shows.
    configure(ocx, cache, "read_only = true\n")
    dry = _report(ocx, cache, "--dry-run", "--max-age", "30 days", **clock)
    selected = {Path(i["path"]) for i in dry["items"] if i["kind"] == "blob"}
    assert selected == {-YEAR: {old, used}, 0: {old}, YEAR: {old, used}}[offset]
    (ocx.ocx_home / "config.toml").unlink()

    _report(ocx, cache, "--max-age", "30 days", **clock)

    assert (old.exists(), used.exists()) == (False, True)
    assert staged(cache) == [".tmpNew123"]
