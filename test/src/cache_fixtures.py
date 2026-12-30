# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Shared parts for tests that run several `ocx` processes on one blob cache."""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import socket
import subprocess
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Self

from src.export_dir import blob_data_files
from src.runner import OcxRunner

DAY = 86_400
MARK = "ocx-cache.json"


def write_entry(cache: Path, name: str, size: int, age_days: float) -> Path:
    """One cache entry in the layout a pull leaves, last used `age_days` ago; returns its directory."""
    content = name.encode().ljust(size, b"x")
    digest = hashlib.sha256(content).hexdigest()
    entry = cache / "blobs" / "reg.example" / "sha256" / digest[:2] / digest[2:32]
    entry.mkdir(parents=True)
    (entry / "data").write_bytes(content)
    (entry / "digest").write_text(f"sha256:{digest}", encoding="utf-8")
    set_age(entry / "data", age_days)
    if not (cache / MARK).exists():
        (cache / MARK).write_text('{"schema_version":1}', encoding="utf-8")
    return entry


def set_age(path: Path, days: float) -> None:
    used = time.time() - days * DAY
    os.utime(path, (used, used))


def configure(ocx: OcxRunner, cache: Path, extra: str) -> None:
    """Make `cache` the cache of this home, with `extra` lines in its `[cache]` table."""
    (ocx.ocx_home / "config.toml").write_text(
        f"[cache]\ndir = {json.dumps(str(cache))}\n{extra}", encoding="utf-8"
    )


def homes(ocx: OcxRunner, root: Path, count: int) -> list[OcxRunner]:
    """`count` runners, each with its own empty home."""
    runners = []
    for index in range(count):
        home = root / f"home{index}"
        home.mkdir()
        runners.append(OcxRunner(ocx.binary, home, ocx.registry))
    return runners


Snapshot = dict[str, tuple[bytes | None, int]]


def snapshot(root: Path) -> Snapshot:
    """Every path at and below `root` with its bytes and modification time; empty when `root` is missing."""
    if not root.exists():
        return {}
    return {
        path.relative_to(root).as_posix(): (
            path.read_bytes() if path.is_file() else None,
            path.stat().st_mtime_ns,
        )
        for path in [root, *root.rglob("*")]
    }


def assert_only_times_of(before: Snapshot, after: Snapshot, touched: set[str]) -> None:
    """The same names and bytes, and a new time on exactly the paths in `touched`."""
    assert sorted(before) == sorted(after)
    assert [p for p in before if before[p][0] != after[p][0]] == [], "bytes changed"
    assert {p for p in before if before[p][1] != after[p][1]} == touched


def assert_entries_whole(cache: Path) -> int:
    """Every entry left has `data` and `digest`, and they agree; returns how many there are."""
    entries = sorted((cache / "blobs").glob("[!.]*/*/??/*"))
    for entry in entries:
        names = sorted(path.name for path in entry.iterdir())
        assert {"data", "digest"} <= set(names), f"{entry} is half an entry: {names}"
        algorithm, expected = (
            (entry / "digest").read_text(encoding="utf-8").strip().split(":", 1)
        )
        actual = hashlib.new(algorithm, (entry / "data").read_bytes()).hexdigest()
        assert actual == expected, f"{entry} does not match its digest"
    return len(entries)


def largest_blob(cache: Path) -> Path:
    return max(blob_data_files(cache), key=lambda data: data.stat().st_size)


def staged(cache: Path) -> list[str]:
    """The names directly below the staging directory of the cache."""
    staging = cache / "blobs" / ".tmp"
    return sorted(path.name for path in staging.iterdir()) if staging.is_dir() else []


def wait_for(
    what: str, ready: Callable[[], bool], process: subprocess.Popen[str]
) -> None:
    """Wait until `ready`, failing when `process` ends first or nothing happens for 30 s."""
    deadline = time.monotonic() + 30
    while not ready():
        assert process.poll() is None, (
            f"ocx ended before {what}: {process.communicate()}"
        )
        assert time.monotonic() < deadline, f"never saw {what}"
        time.sleep(0.001)


@contextlib.contextmanager
def started(ocx: OcxRunner, *args: str, **env: str) -> Iterator[subprocess.Popen[str]]:
    """`ocx` running in the background; killed on the way out if it still runs."""
    process = subprocess.Popen(
        [str(ocx.binary), *args],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        encoding="utf-8",
        env={**ocx.env, **env},
    )
    try:
        yield process
    finally:
        if process.poll() is None:
            process.kill()
        process.communicate()


class Pause:
    """The files through which a paused prune and a test wait for each other."""

    def __init__(self, base: Path) -> None:
        self.base = base
        self.env = {"__OCX_TESTING_CACHE_PRUNE_PAUSE": str(base)}

    def reached(self) -> list[str]:
        log = Path(f"{self.base}.reached")
        return log.read_text(encoding="utf-8").split() if log.exists() else []

    def wait(self, step: str, process: subprocess.Popen[str]) -> None:
        wait_for(step, lambda: step in self.reached(), process)

    def go(self, step: str) -> None:
        Path(f"{self.base}.{step}").touch()


class StallingRegistry:
    """A TCP relay to `registry` that stops answering one connection after `after` bytes, until `release`."""

    def __init__(self, registry: str, after: int) -> None:
        host, port = registry.rsplit(":", 1)
        self._upstream = (host, int(port))
        self._after = after
        self._release = threading.Event()
        self.stalled = threading.Event()
        self._server = socket.create_server(("127.0.0.1", 0))
        self.address = f"127.0.0.1:{self._server.getsockname()[1]}"

    def __enter__(self) -> Self:
        threading.Thread(target=self._accept, daemon=True).start()
        return self

    def __exit__(self, *_: object) -> None:
        self._release.set()
        self._server.close()

    def release(self) -> None:
        self._release.set()

    def _accept(self) -> None:
        while True:
            try:
                client, _ = self._server.accept()
            except OSError:
                return
            upstream = socket.create_connection(self._upstream)
            for source, sink, limit in (
                (client, upstream, None),
                (upstream, client, self._after),
            ):
                threading.Thread(
                    target=self._copy, args=(source, sink, limit), daemon=True
                ).start()

    def _copy(
        self, source: socket.socket, sink: socket.socket, limit: int | None
    ) -> None:
        sent = 0
        with contextlib.suppress(OSError):
            while chunk := source.recv(16 * 1024):
                sink.sendall(chunk)
                sent += len(chunk)
                if limit is not None and sent > limit and not self._release.is_set():
                    self.stalled.set()
                    self._release.wait()
            sink.shutdown(socket.SHUT_WR)
