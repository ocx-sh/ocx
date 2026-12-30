# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A blob cache that this machine can only read.

Two ways to make one: a directory without write permission, and a read-only mount
in a container. A third case is two users on one directory that both may write.
"""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import stat
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from pathlib import Path
from uuid import uuid4

import pytest

from src.cache_fixtures import (
    DAY,
    MARK,
    assert_only_times_of,
    set_age,
    snapshot,
    write_entry,
)
from src.export_dir import blob_data_files
from src.helpers import make_package, skip_without_docker
from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner

pytestmark = pytest.mark.command("cache", "cache_prune", "package_pull", "exec")

# Needs the glibc of a locally built binary.
IMAGE = "ubuntu@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09"

posix_permissions = pytest.mark.skipif(
    sys.platform == "win32" or os.geteuid() == 0,
    reason="needs permission bits that bind: not Windows, and root ignores them",
)
linux_containers = pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux only: the macOS and Windows runners have no containers",
)

Run = Callable[..., "subprocess.CompletedProcess[str]"]


def _local(ocx: OcxRunner, *args: str) -> subprocess.CompletedProcess[str]:
    return ocx.run(*args, check=False)


class Box:
    """One running container. `base` is mounted at its own path, `base/ro` read-only."""

    def __init__(self, name: str, base: Path) -> None:
        self.name, self.base = name, base

    def exec(
        self, *command: str, user: str | None = None, env: dict[str, str] | None = None
    ) -> subprocess.CompletedProcess[str]:
        options = ["--user", user] if user else []
        for key, value in (env or {}).items():
            options += ["-e", f"{key}={value}"]
        return subprocess.run(
            ["docker", "exec", *options, self.name, *command],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            encoding="utf-8",
            timeout=60,
            check=False,
        )

    def ocx(
        self, ocx: OcxRunner, *args: str, user: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        env = {k: v for k, v in ocx.env.items() if k != "PATH"}
        env["HOME"] = str(ocx.ocx_home)
        # A group-writable umask, as a team that shares a directory sets it.
        script = 'umask 002; exec ocx --format json "$@"'
        return self.exec("sh", "-c", script, "sh", *args, user=user, env=env)


@pytest.fixture(scope="module")
def box(ocx_binary: Path, tmp_path_factory: pytest.TempPathFactory) -> Iterator[Box]:
    skip_without_docker("the container with the read-only mount")
    base = tmp_path_factory.mktemp("box")
    base.chmod(0o755)  # the two users of one case must pass through it
    (base / "ro").mkdir()
    name = f"ocx-cache-ro-{uuid4().hex[:12]}"
    subprocess.run(
        [
            "docker", "run", "--rm", "--detach", "--name", name,
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "--memory", "1g", "--network", "host",
            "--user", f"{os.getuid()}:{os.getgid()}",
            "--volume", f"{base}:{base}",
            "--volume", f"{base / 'ro'}:{base / 'ro'}:ro",
            "--volume", f"{ocx_binary.resolve()}:/usr/local/bin/ocx:ro",
            IMAGE, "sleep", "900",
        ],
        check=True,
        capture_output=True,
        timeout=300,
    )  # fmt: skip
    try:
        yield Box(name, base)
    finally:
        subprocess.run(
            ["docker", "rm", "--force", name], capture_output=True, check=False
        )


@contextlib.contextmanager
def _without_write_permission(root: Path) -> Iterator[None]:
    paths = [root, *root.rglob("*")]
    modes = [stat.S_IMODE(path.stat().st_mode) for path in paths]
    try:
        for path, mode in zip(paths, modes, strict=True):
            path.chmod(mode & ~0o222)
        yield
    finally:
        for path, mode in zip(paths, modes, strict=True):
            path.chmod(mode)


@dataclass
class Place:
    """Where one case keeps its cache and homes, and how `ocx` reaches them."""

    cache_parent: Path
    home_parent: Path
    run: Run
    lock: Callable[[], contextlib.AbstractContextManager[None]]
    refusal: tuple[int, str] | None

    def home(self, ocx: OcxRunner, cache: Path, read_only: bool) -> OcxRunner:
        """A new empty home that uses `cache`, with a limit that every old entry is over."""
        path = self.home_parent / f"home-{uuid4().hex[:8]}"
        path.mkdir()
        flag = "read_only = true\n" if read_only else ""
        (path / "config.toml").write_text(
            f'[cache]\ndir = {json.dumps(str(cache))}\nmax_age = "30 days"\n{flag}',
            encoding="utf-8",
        )
        return OcxRunner(ocx.binary, path, ocx.registry)


def _place(kind: str, request: pytest.FixtureRequest, tmp_path: Path) -> Place:
    if kind == "mount":
        box: Box = request.getfixturevalue("box")
        name = uuid4().hex[:8]
        parent, homes = box.base / "ro" / name, box.base / name
        parent.mkdir()
        homes.mkdir()
        return Place(
            parent, homes, box.ocx, contextlib.nullcontext, (74, "cache_lock_io")
        )
    parent = tmp_path / "parent"
    parent.mkdir()
    if kind == "writable":
        return Place(parent, tmp_path, _local, contextlib.nullcontext, None)
    return Place(
        parent,
        tmp_path,
        _local,
        lambda: _without_write_permission(parent),
        (77, "cache_lock_denied"),
    )


KINDS = [
    pytest.param("permission", marks=posix_permissions),
    pytest.param("mount", marks=linux_containers),
]


def _publish(ocx: OcxRunner, tmp_path: Path) -> str:
    """A published package as a digest-pinned reference, so no pull needs a tag."""
    repo = f"t_{uuid4().hex[:8]}_ro"
    package = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    digest = fetch_platform_manifest_digest(ocx.registry, package.repo, package.tag)
    return f"{ocx.registry}/{package.repo}@{digest}"


def _warm(ocx: OcxRunner, cache: Path, ref: str, tmp_path: Path) -> None:
    """Fill `cache` through a pull from a home that may write it."""
    home = tmp_path / f"warm-{uuid4().hex[:8]}"
    home.mkdir()
    writer = OcxRunner(ocx.binary, home, ocx.registry)
    writer.run("--cache-dir", str(cache), "package", "pull", ref)


def _age_all(cache: Path) -> None:
    for data in blob_data_files(cache):
        set_age(data, 40)


def _data_paths(cache: Path) -> set[str]:
    return {data.relative_to(cache).as_posix() for data in blob_data_files(cache)}


def _warnings(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [line for line in result.stderr.splitlines() if line.startswith("warning:")]


def _assert_prune(
    result: subprocess.CompletedProcess[str], refusal: tuple[int, str] | None
) -> None:
    """A refused prune is its exit code and slug, and no report."""
    document = json.loads(result.stdout)
    if refusal is None:
        assert result.returncode == 0, result.stderr
        assert document["items"] == [], document
    else:
        assert result.returncode == refusal[0], result.stderr
        assert document["error"]["detail"] == refusal[1], document
        assert "items" not in document, document


@pytest.mark.parametrize("read_only", [False, True], ids=["plain", "read_only"])
@pytest.mark.parametrize("fill", ["full", "half", "empty"])
@pytest.mark.parametrize("kind", KINDS)
def test_every_command_on_a_cache_it_can_only_read(
    kind: str,
    fill: str,
    read_only: bool,
    ocx: OcxRunner,
    tmp_path: Path,
    request: pytest.FixtureRequest,
) -> None:
    """Exit code, warnings, and the names, bytes and times of the cache, for each command."""
    place = _place(kind, request, tmp_path)
    cache = place.cache_parent / "cache"
    ref = _publish(ocx, tmp_path)
    if fill == "empty":
        (cache / "blobs").mkdir(parents=True)
        (cache / MARK).write_text('{"schema_version":1}', encoding="utf-8")
        package = set()
    else:
        _warm(ocx, cache, ref, tmp_path)
        if fill == "half":
            # The layer is the one blob that is not a JSON document.
            [layer] = [d for d in blob_data_files(cache) if d.read_bytes()[:1] != b"{"]
            shutil.rmtree(layer.parent)
        package = _data_paths(cache)
        write_entry(cache, "unused", 100, age_days=40)
    _age_all(cache)
    entries = len(blob_data_files(cache))
    # An owner may set the time of its own file without write permission, so a hit records the use.
    recorded = package if kind == "permission" and not read_only else set()

    with place.lock():
        before = snapshot(cache)

        def run(*args: str) -> subprocess.CompletedProcess[str]:
            return place.run(place.home(ocx, cache, read_only), *args)

        dry = run("cache", "prune", "--dry-run")
        assert dry.returncode == 0, dry.stderr
        report = json.loads(dry.stdout)
        assert [i["status"] for i in report["items"]] == ["would_delete"] * entries
        assert report["remaining_count"] == 0
        warnings = _warnings(dry)
        assert len(warnings) == 1 and "clock of this machine" in warnings[0], dry.stderr
        assert_only_times_of(before, snapshot(cache), set())

        refusal = (81, "cache_read_only") if read_only else place.refusal
        prune = run("cache", "prune")
        _assert_prune(prune, refusal)
        assert _warnings(prune) == []
        assert_only_times_of(before, snapshot(cache), set())

        offline = run("--offline", "package", "pull", ref)
        # 81: the manifest is there and a layer is not. 79: nothing of the package is there.
        expected = {"full": 0, "half": 81, "empty": 79}[fill]
        assert offline.returncode == expected, offline.stderr
        assert _warnings(offline) == []
        assert_only_times_of(before, snapshot(cache), recorded)

        _age_all(cache)
        before = snapshot(cache)
        pulled = run("package", "pull", ref)
        assert pulled.returncode == 0, pulled.stderr
        warnings = _warnings(pulled)
        if fill == "full" or read_only:
            assert warnings == []
        else:
            assert len(warnings) == 1 and "new blobs are not kept" in warnings[0], (
                pulled.stderr
            )
        assert_only_times_of(before, snapshot(cache), recorded)


@pytest.mark.parametrize(
    ("kind", "read_only"),
    [
        # Only a parent that may be written shows that `read_only` creates nothing.
        pytest.param("writable", True),
        pytest.param("permission", False, marks=posix_permissions),
        pytest.param("permission", True, marks=posix_permissions),
        pytest.param("mount", False, marks=linux_containers),
        pytest.param("mount", True, marks=linux_containers),
    ],
)
def test_a_cache_directory_that_does_not_exist(
    kind: str,
    read_only: bool,
    ocx: OcxRunner,
    tmp_path: Path,
    request: pytest.FixtureRequest,
) -> None:
    place = _place(kind, request, tmp_path)
    cache = place.cache_parent / "absent"
    ref = _publish(ocx, tmp_path)

    with place.lock():
        before = snapshot(place.cache_parent)

        def run(*args: str) -> subprocess.CompletedProcess[str]:
            return place.run(place.home(ocx, cache, read_only), *args)

        dry = run("cache", "prune", "--dry-run")
        assert dry.returncode == 0, dry.stderr
        assert json.loads(dry.stdout)["items"] == []
        missing = [str(cache / "blobs")] if read_only else []
        assert len(_warnings(dry)) == len(missing), dry.stderr

        prune = run("cache", "prune")
        _assert_prune(prune, (81, "cache_read_only") if read_only else None)
        assert len(_warnings(prune)) == len(missing), prune.stderr

        offline = run("--offline", "package", "pull", ref)
        assert offline.returncode == 79, offline.stderr
        pulled = run("package", "pull", ref)
        assert pulled.returncode == 0, pulled.stderr

        assert len(_warnings(offline)) == len(missing), offline.stderr
        warnings = _warnings(pulled)
        assert len(warnings) == 1, pulled.stderr
        expected = missing[0] if read_only else "new blobs are not kept"
        assert expected in warnings[0], pulled.stderr
        assert all(expected in line for line in _warnings(offline)), offline.stderr
        assert_only_times_of(before, snapshot(place.cache_parent), set())


@posix_permissions
@pytest.mark.parametrize("read_only", [False, True], ids=["plain", "read_only"])
def test_a_nested_ocx_under_clean_reads_the_same_cache(
    read_only: bool,
    ocx: OcxRunner,
    tmp_path: Path,
    request: pytest.FixtureRequest,
) -> None:
    """`--cache-dir` reaches the inner `ocx`: offline, it has no other source for the blobs."""
    place = _place("permission", request, tmp_path)
    cache = place.cache_parent / "cache"
    tool, wanted = _publish(ocx, tmp_path), _publish(ocx, tmp_path)
    _warm(ocx, cache, wanted, tmp_path)
    package = _data_paths(cache)
    _age_all(cache)
    home = place.home(ocx, tmp_path / "unused", read_only)
    # The tool is in the home before the outer command, without any cache.
    home.run("--cache-dir", str(tmp_path / "other"), "package", "pull", tool)

    with place.lock():
        before = snapshot(cache)
        result = _local(
            home,
            "--cache-dir", str(cache), "--offline",
            "package", "exec", "--clean", tool, "--",
            str(ocx.binary), "--format", "json", "--offline", "package", "pull", wanted,
        )  # fmt: skip

        assert result.returncode == 0, result.stderr
        assert json.loads(result.stdout)["items"], result.stdout
        assert _warnings(result) == []
        recorded = set() if read_only else package
        assert_only_times_of(before, snapshot(cache), recorded)


@pytest.mark.parametrize(
    "kind", ["read_only", pytest.param("mount", marks=linux_containers)]
)
def test_a_reader_beside_a_writer_that_prunes(
    kind: str,
    ocx: OcxRunner,
    tmp_path: Path,
    request: pytest.FixtureRequest,
) -> None:
    read_only = kind == "read_only"
    place = _place("writable" if read_only else "mount", request, tmp_path)
    cache = place.cache_parent / "cache"
    ref = _publish(ocx, tmp_path)
    _warm(ocx, cache, ref, tmp_path)
    _age_all(cache)

    def read(*args: str) -> subprocess.CompletedProcess[str]:
        return place.run(
            place.home(ocx, cache, read_only), *args, "package", "pull", ref
        )

    before = snapshot(cache)
    first = read("--offline")
    assert (first.returncode, _warnings(first)) == (0, []), first.stderr
    assert_only_times_of(before, snapshot(cache), set())

    writer = place.home(ocx, cache, False)
    pruned = _local(writer, "cache", "prune", "--max-size", "1 B")
    assert pruned.returncode == 0, pruned.stderr
    assert blob_data_files(cache) == []

    before = snapshot(cache)
    offline = read("--offline")
    assert (offline.returncode, _warnings(offline)) == (79, []), offline.stderr
    online = read()
    assert online.returncode == 0, online.stderr
    # `read_only` is silent about a miss; a mount without the key says once that nothing is kept.
    warnings = _warnings(online)
    if read_only:
        assert warnings == []
    else:
        assert len(warnings) == 1 and "new blobs are not kept" in warnings[0]
    assert_only_times_of(before, snapshot(cache), set())


@linux_containers
def test_a_second_user_records_a_use_of_an_entry_of_the_first(
    box: Box, ocx: OcxRunner, tmp_path: Path
) -> None:
    """Both users are in one group; the second may write the file but does not own it."""
    first, second = "2001:3000", "2002:3000"
    root = box.base / f"users-{uuid4().hex[:8]}"
    cache, homes = root / "cache", [root / "first", root / "second"]
    for path in [root, cache, *homes]:
        path.mkdir()
        path.chmod(0o777)
    ref = _publish(ocx, tmp_path)
    one, two = (OcxRunner(ocx.binary, home, ocx.registry) for home in homes)
    try:
        filled = box.ocx(
            one, "--cache-dir", str(cache), "package", "pull", ref, user=first
        )
        assert filled.returncode == 0, filled.stderr
        data = blob_data_files(cache)
        assert data and {path.stat().st_uid for path in data} == {2001}
        old = int(time.time() - 40 * DAY)
        # Only the owner may set a time of its choice.
        aged = box.exec("touch", "-d", f"@{old}", *map(str, data), user=first)
        assert aged.returncode == 0, aged.stderr
        before = snapshot(cache)

        used = box.ocx(
            two, "--cache-dir", str(cache), "--offline", "package", "pull", ref,
            user=second,
        )  # fmt: skip

        assert (used.returncode, _warnings(used)) == (0, []), used.stderr
        assert_only_times_of(before, snapshot(cache), _data_paths(cache))
        assert all(path.stat().st_mtime > time.time() - 3600 for path in data)
        assert {path.stat().st_uid for path in data} == {2001}
    finally:
        # The test's own user cannot remove what the two users made.
        for user in (first, second):
            box.exec(
                "find", str(root), "-user", user.split(":")[0], "!", "-type", "l",
                "-exec", "chmod", "a+rwX", "{}", "+",
                user=user,
            )  # fmt: skip
