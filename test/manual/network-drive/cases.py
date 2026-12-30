"""Pulls and prunes of two clients on one drive. Each case gets an empty share and fails by raising.

Homes, pause files and the registry are on the machine's local disk; only the cache is on the drive. Entries
are planted and checked through the server's own view of the share.
"""

from __future__ import annotations

import contextlib
import functools
import gzip
import hashlib
import io
import json
import os
import shutil
import signal
import subprocess
import tarfile
import tempfile
import threading
import time
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from errno import EINVAL
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from drives import EXPORT, MOUNT, SERVER, Client, Drive, Machine, sh

CACHE = MOUNT / "cache"  # as a client sees it
SHARED = EXPORT / "cache"  # the same directory as the server sees it
STAGING = SHARED / "blobs" / ".tmp"
MARK = "ocx-cache.json"
DAY = 86_400
# Programs run several times slower than on real hardware. Every wait has a limit.
LIMIT = 300
MAX_AGE = 'max_age = "30 days"\n'
PRUNE_OLD = ("cache", "prune", "--max-age", "30 days")


@dataclass(frozen=True)
class Context:
    machine: Machine
    drive: Drive  # mounted at `MOUNT` on both clients
    first: Client
    second: Client
    ocx: Path | None  # the binary under test


class Registry:
    """A read-only registry over plain HTTP with one small and one large package.

    While `holding`, each download of the large layer stops half way until its event in `held` is set.
    """

    def __init__(self) -> None:
        self.documents: dict[str, tuple[str, bytes]] = {}
        self.markers: dict[str, str] = {}
        self.pinned: dict[
            str, str
        ] = {}  # by digest, the only reference an offline pull resolves
        self.layers: dict[str, str] = {}
        self.holding = False
        self.held: list[threading.Event] = []
        self.downloads = 0  # of the large layer
        for name, megabytes in (("small", 1), ("large", 24)):
            self.publish(name, megabytes)

        registry = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                registry.answer(self, body=True)

            def do_HEAD(self) -> None:
                registry.answer(self, body=False)

            def log_message(self, *_arguments) -> None:
                pass

        self.server = ThreadingHTTPServer((SERVER, 0), Handler)
        self.server.handle_error = lambda *_: (
            None
        )  # a killed pull resets its connection
        self.address = f"{SERVER}:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def publish(self, name: str, megabytes: int) -> None:
        self.markers[name] = f"marker-{name}"
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w") as tar:
            files = (("bin/hello", f"#!/bin/sh\necho marker-{name}\n".encode(), 0o755),)
            for path, content, mode in (
                *files,
                ("lib/data.bin", os.urandom(megabytes << 20), 0o644),
            ):
                info = tarfile.TarInfo(path)
                info.size, info.mode = len(content), mode
                tar.addfile(info, io.BytesIO(content))
        metadata = {"type": "bundle", "version": 1, "env": []}

        def add(kind: str, media: str, content: bytes, *references: str) -> dict:
            digest = f"sha256:{hashlib.sha256(content).hexdigest()}"
            for reference in (digest, *references):
                self.documents[f"/v2/{name}/{kind}/{reference}"] = (media, content)
            return {"mediaType": media, "digest": digest, "size": len(content)}

        def manifest(media: str, document: dict, *tags: str) -> dict:
            head = {
                "schemaVersion": 2,
                "mediaType": media,
                "artifactType": "application/vnd.sh.ocx.package.v1",
            }
            return add("manifests", media, json.dumps(head | document).encode(), *tags)

        config = add(
            "blobs",
            "application/vnd.sh.ocx.package.v1+json",
            json.dumps(metadata).encode(),
        )
        layer = add(
            "blobs",
            "application/vnd.oci.image.layer.v1.tar+gzip",
            gzip.compress(archive.getvalue(), 1),
        )
        self.layers[name] = layer["digest"]
        image = manifest(
            "application/vnd.oci.image.manifest.v1+json",
            {"config": config, "layers": [layer]},
        )
        platform = {"os": "linux", "architecture": "amd64"}
        index = manifest(
            "application/vnd.oci.image.index.v1+json",
            {"manifests": [image | {"platform": platform}]},
            "1.0.0",
        )
        self.pinned[name] = f"{name}@{index['digest']}"

    def answer(self, request: BaseHTTPRequestHandler, *, body: bool) -> None:
        media, content = self.documents.get(request.path, ("", b""))
        if not media and request.path != "/v2/":
            request.send_error(404)
            return
        request.send_response(200)
        if media:
            request.send_header("Content-Type", media)
            request.send_header(
                "Docker-Content-Digest", f"sha256:{hashlib.sha256(content).hexdigest()}"
            )
        request.send_header("Content-Length", str(len(content)))
        request.end_headers()
        if not body:
            return
        if request.path == f"/v2/large/blobs/{self.layers['large']}":
            self.downloads += 1
            if self.holding:
                release = threading.Event()
                request.wfile.write(content[: len(content) // 2])
                request.wfile.flush()
                self.held.append(release)
                release.wait(LIMIT)
                content = content[len(content) // 2 :]
        request.wfile.write(content)


@functools.cache
def registry() -> Registry:
    """One for the whole run; the server address exists only once the machine is set up."""
    return Registry()


class Node:
    """`ocx` on one client, or on the server, with a home of its own on local disk."""

    def __init__(self, bench: Bench, client: Client | None, config: str) -> None:
        self.bench, self.client = bench, client
        self.home = Path(tempfile.mkdtemp(prefix="home-", dir=bench.root))
        if config:
            (self.home / "config.toml").write_text(f"[cache]\n{config}")
        self.env = {
            "OCX_HOME": str(self.home),
            "HOME": str(self.home),
            "XDG_CONFIG_HOME": str(self.home / "xdg"),
            "PATH": os.environ.get("PATH", ""),
            "OCX_DEFAULT_REGISTRY": registry().address,
            "OCX_INSECURE_REGISTRIES": registry().address,
            "OCX_NO_UPDATE_CHECK": "1",
        }

    def start(self, *args: str, **env: str) -> subprocess.Popen[str]:
        cache = CACHE if self.client else SHARED
        command = [
            str(self.bench.context.ocx),
            "--format",
            "json",
            "--cache-dir",
            str(cache),
            *args,
        ]
        process = subprocess.Popen(
            self.client.command(*command) if self.client else command,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=self.env | env,
            start_new_session=True,
        )
        self.bench.processes.append(process)
        return process

    def run(self, *args: str, **env: str) -> subprocess.CompletedProcess[str]:
        return finish(self.start(*args, **env))

    def pull(self, package: str, *before: str, **env: str) -> str:
        """A pull that must succeed and install the published script; returns what it warned."""
        return installed(
            self.run(*before, "package", "pull", f"{package}:1.0.0", **env), package
        )


class Stuck(AssertionError):
    """A process that did not end in time; the message holds where each of its threads waits in the kernel."""


def finish(process: subprocess.Popen[str]) -> subprocess.CompletedProcess[str]:
    try:
        stdout, stderr = process.communicate(timeout=LIMIT)
    except subprocess.TimeoutExpired:
        waits = []
        for task in Path(f"/proc/{process.pid}/task").glob("*"):
            with contextlib.suppress(OSError):
                waits.append((task / "stack").read_text())
        raise Stuck(f"no end after {LIMIT} s, waiting in: {waits}") from None
    return subprocess.CompletedProcess(process.args, process.returncode, stdout, stderr)


def succeeded(
    result: subprocess.CompletedProcess[str],
) -> subprocess.CompletedProcess[str]:
    assert result.returncode == 0, (
        f"exit {result.returncode}: {result.stderr.strip()} {result.stdout.strip()}"
    )
    return result


def installed(result: subprocess.CompletedProcess[str], package: str) -> str:
    root = Path(json.loads(succeeded(result).stdout)["items"][0]["path"])
    script = (root / "content" / "bin" / "hello").read_text()
    assert registry().markers[package] in script, (
        f"installed the wrong script: {script!r}"
    )
    return result.stderr


def pruned(result: subprocess.CompletedProcess[str]) -> list[dict]:
    return json.loads(succeeded(result).stdout)["items"]


class Bench:
    """What a case works with: nodes, seeded and planted entries, pause files, all removed after it."""

    def __init__(self, context: Context) -> None:
        assert context.ocx, "needs --ocx"
        self.context = context
        self.root = Path(tempfile.mkdtemp(prefix="ocx-netdrive-"))
        self.processes: list[subprocess.Popen[str]] = []

    def close(self) -> None:
        registry().holding = False
        for release in registry().held:
            release.set()
        registry().held.clear()
        # A process stuck on a stopped server dies only once the server answers again.
        self.context.machine.start_server(self.context.drive)
        for process in self.processes:
            if process.poll() is None:
                process.kill()
                try:
                    process.communicate(timeout=30)
                except subprocess.TimeoutExpired:
                    print(f"ocx {process.pid} did not die", flush=True)
        shutil.rmtree(self.root, ignore_errors=True)

    def first(self, config: str = "") -> Node:
        return Node(self, self.context.first, config)

    def second(self, config: str = "") -> Node:
        return Node(self, self.context.second, config)

    def seed(self, package: str) -> Path:
        """Fill the cache from the server itself, so no client has seen an entry yet; returns the layer."""
        Node(self, None, "").pull(package)
        return layer(package)


def layer(package: str) -> Path:
    """The `data` file of the layer, as the server sees it."""
    digest = registry().layers[package].removeprefix("sha256:")
    found = list((SHARED / "blobs").glob(f"*/sha256/{digest[:2]}/{digest[2:32]}/data"))
    assert found, f"the layer of {package} is not in the cache"
    return found[0]


def entries() -> list[Path]:
    return sorted((SHARED / "blobs").glob("[!.]*/*/??/*"))


def assert_whole(*, misses_allowed: bool = False) -> None:
    """Every entry holds the bytes its `digest` names."""
    for entry in entries():
        names = sorted(path.name for path in entry.iterdir())
        if misses_allowed and "data" not in names:
            continue
        assert {"data", "digest"} <= set(names), f"{entry} is half an entry: {names}"
        algorithm, expected = (entry / "digest").read_text().strip().split(":", 1)
        actual = hashlib.new(algorithm, (entry / "data").read_bytes()).hexdigest()
        assert actual == expected, f"{entry} does not match its digest"


def set_age(path: Path, days: float) -> None:
    used = time.time() - days * DAY
    os.utime(path, (used, used))


def age(path: Path) -> float:
    return time.time() - path.stat().st_mtime


def mark() -> None:
    SHARED.mkdir(exist_ok=True)
    if not (SHARED / MARK).exists():
        (SHARED / MARK).write_text('{"schema_version":1}')


def plant(name: str, days: float, size: int = 100) -> Path:
    """One entry in the layout a pull leaves, last used `days` ago; returns its directory."""
    content = name.encode().ljust(size, b"x")
    digest = hashlib.sha256(content).hexdigest()
    mark()
    entry = SHARED / "blobs" / "reg.example" / "sha256" / digest[:2] / digest[2:32]
    entry.mkdir(parents=True)
    (entry / "data").write_bytes(content)
    (entry / "digest").write_text(f"sha256:{digest}")
    set_age(entry / "data", days)
    return entry


def plant_staged(name: str, days: float) -> None:
    mark()
    STAGING.mkdir(parents=True, exist_ok=True)
    (STAGING / name).write_bytes(b"left")
    set_age(STAGING / name, days)


def staged() -> list[str]:
    return sorted(path.name for path in STAGING.iterdir()) if STAGING.is_dir() else []


def wait_for(
    what: str, ready: Callable[[], bool], process: subprocess.Popen[str] | None = None
) -> None:
    deadline = time.monotonic() + LIMIT
    while not ready():
        if process and process.poll() is not None:
            raise AssertionError(f"ocx ended before {what}: {finish(process)}")
        assert time.monotonic() < deadline, f"never saw {what}"
        time.sleep(0.001)


def stop_while_reading(process: subprocess.Popen[str], data: Path) -> None:
    """Stop `process` while it holds the cache file `data` open and has not read all of it."""
    target, size = str(MOUNT / data.relative_to(EXPORT)), data.stat().st_size

    def reading() -> bool:
        for descriptor in Path(f"/proc/{process.pid}/fd").glob("*"):
            try:
                if os.readlink(descriptor) == target:
                    information = Path(
                        f"/proc/{process.pid}/fdinfo/{descriptor.name}"
                    ).read_text()
                    return int(information.split()[1]) < size
            except OSError:
                continue
        return False

    wait_for("the layer open", reading, process)
    os.kill(process.pid, signal.SIGSTOP)
    assert reading(), "the pull had read the layer before it stopped"


class Pause:
    """The files through which a paused prune and a case wait for each other."""

    def __init__(self, bench: Bench) -> None:
        self.base = Path(tempfile.mkdtemp(prefix="pause-", dir=bench.root)) / "prune"
        self.env = {"__OCX_TESTING_CACHE_PRUNE_PAUSE": str(self.base)}

    def reached(self) -> list[str]:
        log = Path(f"{self.base}.reached")
        return log.read_text().split() if log.exists() else []

    def wait(self, step: str, process: subprocess.Popen[str], times: int = 1) -> None:
        wait_for(step, lambda: self.reached().count(step) >= times, process)

    def go(self, *steps: str) -> None:
        for step in steps:
            Path(f"{self.base}.{step}").touch()


# Each case runs once per drive; what it returns goes into the detail column of the result table.
CASES: list[tuple[str, Callable[[Context], str]]] = []


def case(name: str) -> Callable:
    def register(body: Callable[[Bench], str | None]) -> Callable:
        def run(context: Context) -> str:
            bench = Bench(context)
            try:
                return body(bench) or ""
            finally:
                bench.close()

        CASES.append((name, run))
        return body

    return register


def has_locks(bench: Bench) -> bool:
    return bench.context.drive.lock_errno is not None


@case("ten pulls beside a prune loop")
def pulls_beside_a_prune_loop(bench: Bench) -> str:
    prunes, removed, notes, rounds = 0, 0, [], 0
    smb = bench.context.drive.fstype == "cifs"
    # Under this load an SMB server sometimes never answers a request, so one round is enough there.
    until = time.monotonic() + (0 if smb else 20)
    while not rounds or time.monotonic() < until:
        rounds += 1
        try:
            statuses, note = pulls_beside_prunes(bench, first=rounds == 1)
        except Stuck as error:
            # The same file operations without `ocx` hang there too. Any other wait is a failure.
            if smb and "wait_for_response" in str(error):
                return "not finished: the SMB server never answered a request"
            raise
        prunes += len(statuses)
        removed += sum(status.count("deleted") for status in statuses)
        notes += [f"round {rounds}: {note}"] if note else []
    assert removed, "the loop never removed anything"
    return "; ".join([f"{rounds} rounds, {prunes} prunes, {removed} removals", *notes])


def pulls_beside_prunes(bench: Bench, *, first: bool) -> tuple[list[list[str]], str]:
    """What each prune did to its items, and how long the clients disagreed in the end, if they did."""
    nodes = [bench.first() if index % 2 else bench.second() for index in range(10)]
    pruner = bench.first()
    bench.second().pull("small")
    offline = ("--offline", "package", "pull", registry().pinned["small"])
    if first:  # later, the pull can have read a layer the last round removed, which SMB still shows for a second
        installed(bench.second().run(*offline), "small")
    # Emptied, so whatever the loop removes was published by one of the ten pulls.
    pruned(pruner.run("cache", "prune", "--max-size", "1B"))
    done = threading.Event()
    prunes: list[subprocess.CompletedProcess[str]] = []

    def prune_loop() -> None:
        while not done.is_set():
            prunes.append(pruner.run("cache", "prune", "--max-size", "1B"))

    with ThreadPoolExecutor(max_workers=1) as pool:
        loop = pool.submit(prune_loop)
        try:
            pulls = [node.start("package", "pull", "small:1.0.0") for node in nodes]
            results = [finish(process) for process in pulls]
        finally:
            done.set()
        # Raises what the loop raised, a hung prune included.
        loop.result()

    for result in results:
        installed(result, "small")
    assert_whole()
    # A client can see what the other one did up to a minute later, so ask until both see an empty cache.
    begun, seen = time.monotonic(), []
    while True:
        pruned(pruner.run("cache", "prune", "--max-size", "1B"))
        left = [str(entry.relative_to(SHARED)) for entry in entries()]
        # A job that may not download fails on a blob that is gone: 79 without the index, 81 without the manifest.
        # A new home each time: the first try keeps the index it found.
        gone = bench.second().run(*offline)
        assert gone.returncode in (79, 81), (
            f"offline pull of a removed package: exit {gone.returncode}: {gone.stderr}"
        )
        if not left and gone.returncode == 79:
            break
        kept = [str(data.relative_to(STAGING)) for data in STAGING.glob("*/entry/data")]
        seen.append(f"exit {gone.returncode}, left {left}, set aside {kept}")
        assert time.monotonic() - begun < 90, f"still after 90 s: {seen[-1]}"
        time.sleep(1)
    note = f"{time.monotonic() - begun:.0f} s until {seen[0]} was over" if seen else ""
    statuses = []
    for prune in prunes:
        # SMB refuses to remove what a pull on the pruning client has open.
        if bench.context.drive.fstype == "cifs" and prune.returncode in (74, 77):
            assert_refused(prune, seldom=os.strerror(EINVAL))
        else:
            succeeded(prune)
        statuses.append([row["status"] for row in json.loads(prune.stdout)["items"]])
    return statuses, note


@case("two prunes at once")
def two_prunes(bench: Bench) -> str:
    old = [plant(f"old{index}", days=40) for index in range(6)]
    pause = Pause(bench)
    first = bench.first().start(*PRUNE_OLD, **pause.env)
    pause.wait("go-listed", first)

    if has_locks(bench):
        begun = time.monotonic()
        second = bench.second().run(*PRUNE_OLD, **pause.env)
        waited = time.monotonic() - begun
        assert second.returncode == 75, (
            f"second prune: exit {second.returncode}: {second.stderr}"
        )
        assert json.loads(second.stdout)["error"]["detail"] == "cache_prune_locked", (
            second.stdout
        )
        assert 60 <= waited < 150, f"gave up after {waited:.0f} s"
        assert all(entry.exists() for entry in old), (
            "the refused prune removed something"
        )
        pause.go("go-listed", "go-removed")
        pruned(finish(first))
        note = f"second exit 75 after {waited:.0f} s"
    else:
        # No lock: both remove the same entries, while a pull runs.
        second = bench.second().start(*PRUNE_OLD, **pause.env)
        pause.wait("go-listed", second, times=2)
        pull = bench.second().start("package", "pull", "small:1.0.0")
        pause.go("go-listed", "go-removed")
        counts = [len(pruned(finish(process))) for process in (first, second)]
        installed(finish(pull), "small")
        note = f"both ran, {counts[0]} and {counts[1]} removals of {len(old)} entries"
    assert not any(entry.exists() for entry in old), "old entries are left"
    assert_whole()
    return note


@case("an install beside a held lock")
def install_beside_a_held_lock(bench: Bench) -> None:
    old = plant("old", days=40)
    pause = Pause(bench)
    holder = bench.first().start("cache", "prune", "--max-age", "30 days", **pause.env)
    pause.wait("go-listed", holder)

    other = bench.second(MAX_AGE)
    # Open for the install: without a lock it prunes too.
    open_pause = Pause(bench)
    open_pause.go("go-listed", "go-removed")
    warned = installed(
        other.run("package", "install", "small:1.0.0", **open_pause.env), "small"
    )

    assert holder.poll() is None, "the holder ended during the install"
    if has_locks(bench):
        assert "prune" not in warned, warned
        assert not open_pause.reached(), "the install pruned beside the lock"
        assert old.exists(), "the install removed an entry beside the lock"
    pause.go("go-listed", "go-removed")
    pruned(finish(holder))


@case("client 1 killed while it prunes, client 2 finishes")
def killed_prune(bench: Bench) -> None:
    for step in ("go-listed", "go-removed"):
        old = [plant(f"{step}-{index}", days=40) for index in range(3)]
        (SHARED / MARK).write_text('{"schema_version":1}')
        pause = Pause(bench)
        killed = bench.first().start(*PRUNE_OLD, **pause.env)
        pause.wait("go-listed", killed)
        if step == "go-removed":
            pause.go("go-listed")
            pause.wait(step, killed)
        killed.kill()
        killed.communicate(timeout=60)

        left = sum(entry.exists() for entry in old)
        assert left == (3 if step == "go-listed" else 2), (
            f"{left} entries left by the killed prune"
        )
        assert_whole()
        # Or the next pull would think this prune was done.
        assert "last_pruned_at" not in (SHARED / MARK).read_text(), (
            "the killed prune recorded itself"
        )

        items = pruned(bench.second().run(*PRUNE_OLD))
        assert [item["status"] for item in items] == ["deleted"] * left, items
        assert not any(entry.exists() for entry in old), "old entries are left"
        assert staged() == [], staged()


def assert_refused(
    prune: subprocess.CompletedProcess[str], *, seldom: str | None = None
) -> None:
    """A prune that left entries for lack of permission. Only the first failure's reason is in the output.

    `seldom` is an error SMB gave once in place of the refusal, while ten pulls ran (exit 74).
    """
    denied = (
        prune.returncode == 77 and "no permission to remove or list" in prune.stderr
    )
    odd = (
        seldom is not None
        and prune.returncode == 74
        and f": {seldom} (os error" in prune.stderr
    )
    assert denied or odd, f"exit {prune.returncode}: {prune.stderr}"
    statuses = [row["status"] for row in json.loads(prune.stdout)["items"]]
    assert "failed" in statuses, statuses


def remove_while_reading(bench: Bench, pruner: Node) -> int:
    """`pruner` removes the large layer while a pull on client 2 reads it; returns how often it came again."""
    data = bench.seed("large")
    entry = str(MOUNT / data.parent.relative_to(EXPORT))
    reading = bench.second().start("package", "pull", "large:1.0.0")
    stop_while_reading(reading, data)
    before = registry().downloads
    # SMB refuses to remove what the same client has open; the next prune takes it.
    refused = (
        bench.context.drive.fstype == "cifs" and pruner.client is bench.context.second
    )
    try:
        prune = pruner.run("cache", "prune", "--max-size", "1B")
        # The server's view while the file is still open.
        staging = [str(path.relative_to(STAGING)) for path in STAGING.rglob("*")]
        left = data.exists()
        if refused:
            assert_whole()
    finally:
        os.kill(reading.pid, signal.SIGCONT)
    installed(finish(reading), "large")
    again = registry().downloads - before

    status = [
        row["status"]
        for row in json.loads(prune.stdout)["items"]
        if row["path"] == entry
    ]
    seen = (
        f"prune on {pruner.client.name}: exit {prune.returncode}: {prune.stderr.strip()}; layer listed {status}, "
        f"still in place: {left}; in staging: {staging}"
    )
    if refused:
        assert_refused(prune)
        assert status == ["failed"] and left, seen
        pruned(pruner.run("cache", "prune", "--max-size", "1B"))
        assert not data.exists(), "the next prune left the layer"
    else:
        assert prune.returncode == 0 and status == ["deleted"] and not left, seen
    # What the drive keeps of a removed file waits in a holder for a later prune.
    assert all(path.startswith("prune-") for path in staging), seen
    assert_whole()
    return again


@case("an entry removed while the other client reads it")
def removed_while_read(bench: Bench) -> str:
    again = remove_while_reading(bench, bench.first())
    # NFS 4 and SMB keep a removed file readable for the client that has it open; NFS 3 does not.
    if bench.context.drive.name in ("nfs4", "smb"):
        assert again == 0, f"the layer was downloaded {again} times again"
    return "downloaded again" if again else "read to the end from the removed entry"


@case("an entry removed while the same client reads it")
def removed_while_read_here(bench: Bench) -> str:
    remove_while_reading(bench, bench.second())
    return (
        "refused, the next prune removed it"
        if bench.context.drive.fstype == "cifs"
        else ""
    )


@case("an entry used between listing and removal")
def used_after_the_listing(bench: Bench) -> str:
    data = bench.seed("small")
    for entry in entries():
        set_age(entry / "data", 40)
    unused = plant("unused", days=40)
    pause = Pause(bench)
    pruning = bench.first().start(*PRUNE_OLD, **pause.env)
    pause.wait("go-listed", pruning)
    bench.second().pull("small")
    used = [entry / "data" for entry in entries() if age(entry / "data") < 3600]
    assert data in used, "the pull did not record that it used the layer"
    if bench.context.drive.fstype == "cifs":
        time.sleep(5)  # on SMB another client sees a new time only after some seconds
    pause.go("go-listed", "go-removed")
    pruned(finish(pruning))

    assert not unused.exists(), "the unused entry is left"
    gone = [path for path in used if not path.exists()]
    assert not gone, f"the prune removed {len(gone)} of {len(used)} used entries"
    assert_whole()
    return f"{len(used)} used entries stayed"


@case("a lock request that hangs")
def hanging_lock(bench: Bench) -> None:
    old = plant("old", days=40)
    # `run` fails the case when the process does not end.
    warned = bench.second(MAX_AGE).pull("small", __OCX_TESTING_CACHE_LOCK="hang")
    assert warned.count("its lock did not answer within 5s") == 1, warned
    assert old.exists(), "pruned without the lock"


@case("abandoned files and a running download")
def abandoned_files(bench: Bench) -> None:
    plant("kept", days=1)
    for name, days in ((".tmpOld123", 2), (".tmpNew123", 0.5), ("notes", 2)):
        plant_staged(name, days)
    (STAGING / "prune-Old123").mkdir()
    set_age(STAGING / "prune-Old123", 2)
    planted = staged()

    registry().holding = True
    downloading = bench.first().start("package", "pull", "large:1.0.0")
    wait_for("a download", lambda: bool(registry().held), downloading)
    wait_for(
        "its staging file", lambda: set(staged()) - set(planted) != set(), downloading
    )
    download = sorted(set(staged()) - set(planted))

    items = pruned(bench.second().run("cache", "prune"))
    names = sorted(Path(item["path"]).name for item in items)
    assert names == [".tmpOld123", "prune-Old123"], names
    assert staged() == sorted([".tmpNew123", "notes", *download]), staged()
    registry().held[0].set()
    installed(finish(downloading), "large")
    assert layer("large").stat().st_size > 1 << 20
    assert_whole()


@case("of two limits the smaller wins")
def two_limits(bench: Bench) -> None:
    old = [plant(f"e{days}", days=days, size=2000) for days in (1, 2, 3, 4)]
    large, small = (
        bench.first('max_size = "7 kB"\n'),
        bench.second('max_size = "3 kB"\n'),
    )

    def left_after(node: Node) -> list[bool]:
        pruned(node.run("cache", "prune"))
        return [entry.exists() for entry in old]

    for node, left in (
        (large, [True, True, True, False]),
        (small, [True, False, False, False]),
        (large, [True, False, False, False]),
    ):
        assert (got := left_after(node)) == left, (
            f"{node.client.name}: {got}, expected {left}"
        )


@case("ten installs at once")
def installs_at_once(bench: Bench) -> str:
    old = plant("old", days=40)
    pause = Pause(bench)
    pause.go("go-listed", "go-removed")  # the pause only counts the prunes here
    nodes = [
        bench.first(MAX_AGE) if index % 2 else bench.second(MAX_AGE)
        for index in range(10)
    ]
    installs = [
        node.start("package", "install", "small:1.0.0", **pause.env) for node in nodes
    ]
    for process in installs:
        installed(finish(process), "small")
    prunes = pause.reached().count("go-listed")
    # Without a lock across clients, each client may prune once. Seen once on SMB too, where a client can read an old
    # version of the mark although it holds the lock.
    twice = not has_locks(bench) or bench.context.drive.fstype == "cifs"
    assert prunes == 1 or (prunes == 2 and twice), f"{prunes} prunes"
    assert not old.exists(), "the old entry is left"
    assert_whole()
    return f"{prunes} prune(s)"


@case("client clocks a year apart")
def clocks_apart(bench: Bench) -> str:
    library = Path("/usr/lib/x86_64-linux-gnu/faketime/libfaketime.so.1")
    if not library.exists():
        environment = os.environ | {
            "DEBIAN_FRONTEND": "noninteractive",
            "NEEDRESTART_MODE": "l",
        }
        sh(
            "apt-get",
            "-qq",
            "install",
            "-y",
            "libfaketime",
            env=environment,
            timeout=1800,
        )

    def clock(offset: str) -> dict[str, str]:
        # File times stay as the drive reports them; only the client's own clock is off.
        return {
            "LD_PRELOAD": str(library),
            "FAKETIME": offset,
            "NO_FAKE_STAT": "1",
            "FAKETIME_DONT_FAKE_MONOTONIC": "1",
            # Without this libfaketime sends a time set to "now" as the faked date; 1 passes it on.
            "FAKE_UTIME": "1",
        }

    clients = (
        (bench.first(), clock("-365d"), "001"),
        (bench.second(), clock("+365d"), "002"),
    )
    for node, env, number in clients:
        old, used = plant(f"old{number}", days=40), plant(f"used{number}", days=1)
        plant_staged(f".tmpOld{number}", 2)
        plant_staged(f".tmpNew{number}", 0.5)
        pruned(node.run(*PRUNE_OLD, **env))
        assert not old.exists(), f"{env['FAKETIME']}: the old entry is left"
        assert used.exists(), f"{env['FAKETIME']}: the entry used yesterday is gone"
        assert f".tmpOld{number}" not in staged() and f".tmpNew{number}" in staged(), (
            staged()
        )

    data = bench.seed("small")
    set_age(data, 1 / 24)
    bench.first().pull("small")
    assert age(data) > 1800, "a right clock refreshed an entry used an hour ago"
    for node, env, _ in clients:
        set_age(data, 1 / 24)
        node.pull("small", **env)
        # Only a clock that far off takes an hour for more than a day, and the time set is the drive's.
        assert -60 < age(data) < 1800, (
            f"{env['FAKETIME']}: the time of use is {age(data):.0f} s old"
        )


@case("the server stops during a pull")
def server_stops(bench: Bench) -> str:
    data = bench.seed("large")
    seeded = [entry / "data" for entry in entries()]
    reading = bench.second().start("package", "pull", "large:1.0.0")
    stop_while_reading(reading, data)
    bench.context.machine.stop_server(bench.context.drive)
    os.kill(reading.pid, signal.SIGCONT)
    try:
        # A long outage on purpose: longer than a soft SMB mount waits before it gives an error.
        reading.wait(30)
    except subprocess.TimeoutExpired:
        pass
    else:
        raise AssertionError(f"the pull ended during the outage: {finish(reading)}")
    bench.context.machine.start_server(bench.context.drive)
    installed(finish(reading), "large")

    gone = [path for path in seeded if not path.exists()]
    assert not gone, f"{len(gone)} of {len(seeded)} good entries are gone"
    assert_whole()
    installed(
        bench.first().run("--offline", "package", "pull", registry().pinned["large"]),
        "large",
    )
    return "the pull waited for the server"


@case("two processes of one client publish a blob while it is read")
def publish_while_read(bench: Bench) -> str:
    data = bench.seed("large")
    with data.open("ab") as file:
        file.write(b"x")  # too long: skipped by a pull, replaced by its download
    registry().holding = True
    writers = []
    for count in (1, 2):
        writers.append(bench.first().start("package", "pull", "large:1.0.0"))
        wait_for(
            "its download",
            lambda count=count: len(registry().held) == count,
            writers[-1],
        )
    registry().held[1].set()
    installed(finish(writers[1]), "large")
    assert_whole()

    reading = bench.first().start(
        "--offline", "package", "pull", registry().pinned["large"]
    )
    stop_while_reading(reading, data)
    try:
        registry().held[0].set()
        installed(finish(writers[0]), "large")
    finally:
        os.kill(reading.pid, signal.SIGCONT)
    installed(finish(reading), "large")
    # Only SMB may lose the entry: a miss, never half an entry with wrong bytes.
    may_miss = bench.context.drive.fstype == "cifs"
    missed = not data.exists()
    assert may_miss or not missed, "the entry was lost"
    assert_whole(misses_allowed=may_miss)
    registry().holding = False  # a miss downloads again, and nothing releases that one
    bench.second().pull("large")
    assert_whole(misses_allowed=may_miss)
    return "the entry was lost, a miss" if missed else "the entry stayed"


@case("a damaged entry")
def damaged_entry(bench: Bench) -> None:
    data = bench.seed("small")
    path = str(MOUNT / data.relative_to(EXPORT))
    size = data.stat().st_size
    damage = bench.context.first.agent()
    offline = ("--offline", "package", "pull", registry().pinned["small"])
    for what, code, warning, discarded in (
        (
            "wrong bytes",
            f"open({path!r}, 'r+b').write(bytes(64))",
            "discarding cached blob",
            True,
        ),
        (
            "too short",
            f"os.truncate({path!r}, {size // 2})",
            "discarding cached blob",
            True,
        ),
        (
            "too long",
            f"open({path!r}, 'ab').write(b'x')",
            "skipping cached blob",
            False,
        ),
    ):
        damage(code)
        # Offline first: nothing can publish a new copy over what the rejection left.
        refused = bench.second().run(*offline)
        assert refused.returncode != 0, f"{what}: installed from a damaged entry"
        assert refused.stderr.count(warning) == 1, f"{what}: {refused.stderr!r}"
        assert data.exists() != discarded, (
            f"{what}: the entry is {'left' if discarded else 'gone'}"
        )
        warned = bench.second().pull("small")
        assert warned.count(warning) == (not discarded), f"{what}: {warned!r}"
        assert data.exists(), f"{what}: the entry is not repaired"
        assert_whole()
