# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Test means for choosing the OCX version.

The second build of ``ocx``, processes with a time limit, and the log of the starts of ``ocx``.
Means only: no expected value and no comparison of a result with an expectation belongs here.
"""

from __future__ import annotations

import contextlib
import ctypes
import dataclasses
import filecmp
import itertools
import json
import os
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import threading
import time
import traceback
from collections.abc import Callable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import IO, Any
from uuid import uuid4

import pytest

from src import static_index
from src.helpers import resolved_metadata_path, walk_dirs_no_links
from src.launcher_fixtures import (
    build_recorder,
    compile_native,
    python_script,
    recorder_copy,
    stub_calls,
    write_stub_ocx,
)
from src.registry import fetch_manifest_raw, put_manifest
from src.runner import OcxRunner, current_platform, registry_dir
from src.toolchain_fixtures import is_link, make_link, read_link

PROCESS_LIMIT_SECONDS = 30.0
"""How long one started process may run before its test fails."""

RUNNER_LIMIT_SECONDS = 120.0
"""The same for a start through ``OcxRunner``, which also publishes and installs packages."""

START_LOG_VARIABLE = "__OCX_TESTING_START_LOG"

SECOND_VERSION = "0.7.99"
"""What the second build reports, set on ``//crates/ocx_cli:ocx_cli_next``."""

_TEST_DIR = Path(__file__).resolve().parents[1]


@dataclasses.dataclass(frozen=True)
class SecondBuild:
    """The second build of ``ocx`` and the schema generator built against it."""

    program: Path
    schema: Path


def second_build() -> SecondBuild:
    """Bazel's runfiles, else the copies in ``test/bin``, built first unless ``CI`` is set."""
    if program := os.environ.get("OCX_NEXT_COMMAND"):
        return SecondBuild(Path(program), Path(os.environ["OCX_NEXT_SCHEMA_BINARY"]))
    suffix = ".exe" if sys.platform == "win32" else ""
    build = SecondBuild(
        _TEST_DIR / "bin" / f"ocx-next{suffix}",
        _TEST_DIR / "bin" / "schema" / f"ocx_schema_next{suffix}",
    )
    if not os.environ.get("CI"):
        _bazel_publish(
            {
                "//crates/ocx_cli:ocx_next": build.program,
                "//crates/ocx_schema:ocx_schema_bin_next": build.schema,
            }
        )
    for path in (build.program, build.schema):
        if not path.is_file():
            pytest.fail(
                f"the second build of ocx is missing {path}; with CI set the tests do not build it, `task rust:build` does",
                pytrace=False,
            )
    return build


def _bazel(*args: str) -> str:
    result = subprocess.run(
        ["ocx", "exec", "bazel", "--", "bazel", *args],
        cwd=_TEST_DIR.parent,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=1800,
        check=False,
    )
    if result.returncode != 0:
        pytest.fail(
            f"bazel {args[0]} failed ({result.returncode}):\n{result.stderr}",
            pytrace=False,
        )
    return result.stdout


def _bazel_publish(wanted: dict[str, Path]) -> None:
    """Builds every label and puts its output at the given path with one rename."""
    _bazel("build", *wanted)
    for label, target in wanted.items():
        outputs = _bazel("cquery", "--output=files", label).split()
        if not outputs:
            pytest.fail(f"bazel reports no output file for {label}", pytrace=False)
        source = _TEST_DIR.parent / outputs[-1]
        # Unchanged bytes stay: Windows refuses to replace a program that another worker is running.
        if target.is_file() and filecmp.cmp(source, target, shallow=False):
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        staged = target.with_name(f"{target.name}.{os.getpid()}.new")
        shutil.copyfile(source, staged)
        staged.chmod(0o755)
        os.replace(staged, target)


# ---------------------------------------------------------------------------
# Processes with a limit
# ---------------------------------------------------------------------------

Argument = str | bytes | Path


def _start_group(
    args: Sequence[Argument], **kwargs: Any
) -> tuple[subprocess.Popen[bytes], Callable[[], None]]:
    """Starts ``args`` and returns the process with what ends it and everything it started."""
    if sys.platform != "win32":
        process = subprocess.Popen(args, start_new_session=True, **kwargs)

        def end() -> None:
            # No such group once every process of it is gone and reaped.
            with contextlib.suppress(OSError):
                os.killpg(process.pid, signal.SIGKILL)

        return process, end

    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateJobObjectW.restype = wintypes.HANDLE
    kernel32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    kernel32.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
    job = kernel32.CreateJobObjectW(None, None)
    assert job, ctypes.WinError(ctypes.get_last_error())
    # Suspended until it is in the job: a program it starts before that would be outside it.
    create_suspended = 0x4
    process = subprocess.Popen(
        args,
        creationflags=create_suspended | subprocess.CREATE_NEW_PROCESS_GROUP,
        **kwargs,
    )
    handle = wintypes.HANDLE(int(process._handle))
    assigned = kernel32.AssignProcessToJobObject(job, handle)
    assert assigned, ctypes.WinError(ctypes.get_last_error())
    ctypes.WinDLL("ntdll").NtResumeProcess(handle)

    def end() -> None:
        kernel32.TerminateJobObject(job, 1)

    return process, end


@contextlib.contextmanager
def limited(
    args: Sequence[Argument],
    *,
    env: Mapping[str, str],
    cwd: Path | None = None,
    stdin: int | IO[Any] = subprocess.DEVNULL,
    stdout: int | IO[Any] = subprocess.PIPE,
    stderr: int | IO[Any] = subprocess.PIPE,
    limit: float = PROCESS_LIMIT_SECONDS,
) -> Iterator[subprocess.Popen[bytes]]:
    """A running process whose whole group is ended at the limit, and at the latest when the block ends.

    Reaching the limit fails the test and names the command; a read that was waiting returns first.
    On POSIX the group id is ``process.pid``; on Windows the process leads a new console process
    group, so ``CTRL_BREAK_EVENT`` can be sent to it.
    """
    process, end = _start_group(
        args, env=dict(env), cwd=cwd, stdin=stdin, stdout=stdout, stderr=stderr
    )
    late = threading.Event()

    def expire() -> None:
        late.set()
        end()

    watchdog = threading.Timer(limit, expire)
    watchdog.daemon = True
    watchdog.start()
    try:
        yield process
    finally:
        watchdog.cancel()
        end()
        for stream in (process.stdin, process.stdout, process.stderr):
            if stream is not None:
                with contextlib.suppress(OSError):
                    stream.close()
        process.wait(timeout=10)
        if late.is_set():
            ran = shlex.join(os.fsdecode(arg) for arg in args)
            pytest.fail(
                f"ran longer than {limit} s, its process group was ended: {ran}"
            )


def run_limited(
    args: Sequence[Argument],
    *,
    env: Mapping[str, str],
    cwd: Path | None = None,
    stdin: str | bytes | None = None,
    limit: float = PROCESS_LIMIT_SECONDS,
) -> subprocess.CompletedProcess[str]:
    """Runs ``args`` to its end within the limit, whatever the exit code.

    Output is UTF-8 with other bytes kept as surrogates, line ends untouched, so equal text means equal
    bytes. ``stdin`` is piped in; omitted, the input is empty.
    """
    data = stdin.encode("utf-8", "surrogateescape") if isinstance(stdin, str) else stdin
    pipe = subprocess.DEVNULL if data is None else subprocess.PIPE
    with limited(args, env=env, cwd=cwd, stdin=pipe, limit=limit) as process:
        out, err = process.communicate(data)
    return subprocess.CompletedProcess(args, process.returncode, _text(out), _text(err))


@contextlib.contextmanager
def ends_a_hang(deadline: float, log: IO[str]) -> Iterator[None]:
    """Fails the running test at 80 % of ``deadline`` and shows where every thread is.

    That reaches a loop in Python, not a call that waits in the system: a test still there at 95 % loses its
    process, with the same stacks in ``log``. ``faulthandler`` at the full deadline stays the last resort,
    but it left a Windows worker in one test for an hour.
    """
    test = threading.get_ident()
    over = threading.Event()

    def watch() -> None:
        if over.wait(deadline * 0.8):
            return
        stacks = "".join(
            f"\n\nthread {ident}, latest call last:\n{''.join(traceback.format_stack(frame, limit=12))}"
            for ident, frame in sys._current_frames().items()
            if ident != threading.get_ident()
        )
        print(stacks, file=log, flush=True)

        class RanTooLong(pytest.fail.Exception):
            def __init__(self) -> None:
                super().__init__(f"the test ran longer than {deadline * 0.8:g} s{stacks}", pytrace=False)

        ctypes.pythonapi.PyThreadState_SetAsyncExc(ctypes.c_ulong(test), ctypes.py_object(RanTooLong))
        if not over.wait(deadline * 0.15):
            # On Windows this is TerminateProcess; `_exit` would first run the exit code of every loaded library.
            os.kill(os.getpid(), signal.SIGTERM if sys.platform == "win32" else signal.SIGKILL)

    watcher = threading.Thread(target=watch, daemon=True)
    watcher.start()
    try:
        yield
    finally:
        over.set()
        watcher.join()


def _text(data: bytes) -> str:
    return data.decode("utf-8", "surrogateescape")


def process_alive(pid: int) -> bool:
    """Whether ``pid`` still runs; a process that ended and was not yet reaped does not."""
    if sys.platform == "win32":
        from ctypes import wintypes

        kernel32 = ctypes.WinDLL("kernel32")
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        handle = kernel32.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
        if not handle:
            return False
        try:
            return kernel32.WaitForSingleObject(handle, 0) == 0x102  # WAIT_TIMEOUT
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    try:
        return (
            Path(f"/proc/{pid}/stat")
            .read_text(encoding="utf-8")
            .rpartition(")")[2]
            .split()[0]
            != "Z"
        )
    except OSError:
        return sys.platform != "linux"


def wait_gone(pid: int, limit: float = 5.0) -> bool:
    """Waits up to ``limit`` seconds for ``pid`` to end; a killed process takes a moment."""
    deadline = time.monotonic() + limit
    while process_alive(pid):
        if time.monotonic() > deadline:
            return False
        time.sleep(0.05)
    return True


# ---------------------------------------------------------------------------
# The start log
# ---------------------------------------------------------------------------


def _marker_state(marker: str) -> str | None:
    parts = marker.split(" ", 4)
    return parts[2] if len(parts) == 5 and parts[0] == "1" else None


def _is_version_query(state: str | None, words: Sequence[str]) -> bool:
    words = tuple(words)
    return state == "installed" and (
        words[:1] == ("version",) or words[:3] == ("--format", "json", "version")
    )


@dataclasses.dataclass(frozen=True, slots=True)
class Start:
    """One line of the start log."""

    pid: int
    version: str
    program: Path
    """Real path of the file that started."""
    marker: str
    """The handover marker as it came in, empty without one."""
    words: tuple[str, ...]
    """The first eight arguments; tabs and line breaks inside one are spaces."""

    @property
    def state(self) -> str | None:
        """``call``, ``locked``, ``resolved`` or ``installed``; ``None`` without a readable marker."""
        return _marker_state(self.marker)

    @property
    def is_version_query(self) -> bool:
        return _is_version_query(self.state, self.words)


@dataclasses.dataclass(frozen=True, slots=True)
class StartLog:
    """The file that each start of ``ocx`` appends a line to; hand ``env`` to the first process."""

    path: Path

    @property
    def env(self) -> dict[str, str]:
        return {START_LOG_VARIABLE: str(self.path)}

    def lines(self) -> list[Start]:
        """Every line, in the order written."""
        if not self.path.exists():
            return []
        data = self.path.read_bytes()
        assert data.endswith(b"\n"), (
            f"the start log ends in half a line: {data[-200:]!r}"
        )
        return [_start(line) for line in data[:-1].split(b"\n")]

    def starts(self) -> list[Start]:
        """The starts, version queries left out."""
        return [line for line in self.lines() if not line.is_version_query]

    def queries(self) -> list[Start]:
        """The version queries alone."""
        return [line for line in self.lines() if line.is_version_query]


def _start(line: bytes) -> Start:
    pid, version, program, marker, *words = (
        _text(field) for field in line.split(b"\t")
    )
    return Start(int(pid), version, Path(program), marker, tuple(words))


# ---------------------------------------------------------------------------
# A starter for programs that write no start log
# ---------------------------------------------------------------------------

_STARTER_PY = """\
import os, sys

env = dict(os.environb)
env.pop(b"PYTHONCOERCECLOCALE", None)
here = os.path.realpath(os.fsencode(sys.argv[0]))
argv = [os.fsencode(arg) for arg in sys.argv[1:]]
fields = [str(os.getpid()).encode(), VERSION, here, env.get(b"__OCX_HANDOVER", b""), *argv[:8]]
line = b"\\t".join(f.replace(b"\\t", b" ").replace(b"\\n", b" ").replace(b"\\r", b" ") for f in fields)
log = os.open(env.get(b"__OCX_TESTING_START_LOG") or LOG, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o644)
os.write(log, line + b"\\n")
os.close(log)
real = os.path.join(os.path.dirname(here), REAL)
os.execve(real, [real, *argv], env)
"""

# The same line, written by a program of its own: Windows has no `exec`, so it starts and waits.
_STARTER_RS = r"""
use std::io::Write;
use std::ffi::OsString;
fn main() {
    let me = std::env::current_exe().expect("own path");
    let config = std::fs::read_to_string(me.with_extension("start")).expect("the .start file beside this program");
    let mut config = config.lines();
    let (version, real, baked) = (config.next().unwrap_or(""), config.next().unwrap_or(""), config.next().unwrap_or(""));
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let log = std::env::var_os("__OCX_TESTING_START_LOG").filter(|v| !v.is_empty()).unwrap_or_else(|| baked.into());
    let mut fields = vec![
        std::process::id().to_string(),
        version.to_owned(),
        me.to_string_lossy().into_owned(),
        std::env::var_os("__OCX_HANDOVER").unwrap_or_default().to_string_lossy().into_owned(),
    ];
    fields.extend(args.iter().take(8).map(|a| a.to_string_lossy().into_owned()));
    let mut line = fields.iter().map(|f| f.replace(['\t', '\n', '\r'], " ")).collect::<Vec<_>>().join("\t");
    line.push('\n');
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).expect("open the start log");
    file.write_all(line.as_bytes()).expect("write the start log");
    let real = me.parent().expect("a directory").join(real);
    let status = std::process::Command::new(real).args(&args).status().expect("start the program");
    std::process::exit(status.code().unwrap_or(1));
}
"""


def write_starter(
    directory: Path, real: Path | str, *, version: str, log: StartLog
) -> Path:
    """Writes ``directory/ocx`` (``ocx.exe``), which appends the line ``ocx`` itself would and becomes ``real``.

    For programs that write no start log: the previous release, stand-ins, scripts. A relative ``real``
    counts from the starter's directory, so the pair can be packed. ``version`` is the one the line
    names. The log named at run time wins; ``log`` serves a start that gets no environment.
    """
    directory.mkdir(parents=True, exist_ok=True)
    if sys.platform == "win32":
        starter = directory / "ocx.exe"
        shutil.copy2(compile_native("starter", _STARTER_RS), starter)
        starter.with_suffix(".start").write_text(
            f"{version}\n{real}\n{log.path}\n", encoding="utf-8"
        )
        return starter
    constants = f"VERSION = {version.encode()!r}\nLOG = {os.fsencode(log.path)!r}\nREAL = {os.fsencode(real)!r}\n"
    return python_script(directory / "ocx", constants + _STARTER_PY)


# ---------------------------------------------------------------------------
# Stand-ins
# ---------------------------------------------------------------------------


def write_stand_in(
    directory: Path,
    *,
    version: str | None,
    exit_code: int = 0,
    log: Path | None = None,
    installed: Path | None = None,
    name: str = "ocx",
) -> tuple[Path, Path]:
    """Writes the stand-in ``ocx`` of this platform into ``directory``; returns ``(program, its log)``.

    Settings as ``write_stub_ocx``: the version it answers, its exit code, where it records, and the
    installed OCX it calls after dropping the marker. On Windows the program is ``<name>.exe``, its
    settings ``<name>.cfg`` beside it, and both have to travel together.
    """
    settings: dict[str, Any] = {
        "version": version,
        "exit_code": exit_code,
        "log": log,
        "installed": installed,
    }
    if sys.platform == "win32":
        return recorder_copy(build_recorder(), directory, f"{name}.exe", **settings)
    return write_stub_ocx(directory, name, **settings)


def recorded(log: Path, *, queries: bool = False) -> list[dict]:
    """What a stand-in recorded (``stub_calls``), version queries left out unless ``queries``."""
    calls = stub_calls(log)
    if sys.platform == "darwin":
        for call in calls:
            # CoreFoundation sets it in the process that records, so it never arrived.
            call["env"].pop("__CF_USER_TEXT_ENCODING", None)
    return [
        call
        for call in calls
        if queries
        or not _is_version_query(
            _marker_state(call["env"].get("__OCX_HANDOVER", "")), call["argv"]
        )
    ]


# ---------------------------------------------------------------------------
# Programs as packages
# ---------------------------------------------------------------------------

EXECUTABLE = "ocx.exe" if sys.platform == "win32" else "ocx"
"""The name of the program in a package of OCX, below ``bin/``."""

_SIDECARS = (".cfg", ".start")


def program_files(program: Path, directory: str = "bin") -> dict[str, Path]:
    """The package files that make ``program`` into ``<directory>/ocx``, a compiled one with its settings file."""
    files = {f"{directory}/{EXECUTABLE}": program}
    for suffix in _SIDECARS:
        if (sidecar := program.with_suffix(suffix)).is_file():
            files[f"{directory}/ocx{suffix}"] = sidecar
    return files


def behind_starter(work: Path, program: Path, *, version: str, log: StartLog) -> dict[str, Path]:
    """The package files of a program that writes no start log: a starter as ``bin/ocx``, the program in ``libexec``."""
    starter = write_starter(work, f"../libexec/{EXECUTABLE}", version=version, log=log)
    return {**program_files(starter), **program_files(program, "libexec")}


# ---------------------------------------------------------------------------
# Versions published as `ocx.sh/ocx/cli`
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True, slots=True)
class Published:
    """One publication, as the registry serves it."""

    tag: str
    repository: str
    digest: str
    """Of the image index: what a lock and ``use-version`` name."""
    leaf: str
    """Of the manifest of this platform."""
    body: bytes
    """The image index, byte for byte."""


class ServedImage:
    """One image of OCX on the session registry, with or without a package index; no testing variable names it.

    With an index the namespace is ``localhost`` (no port) and the index names the registry; without
    one the namespace is the registry itself. ``apply`` makes a runner see it.
    """

    def __init__(self, ocx: OcxRunner, work: Path, server: static_index.StaticIndexServer | None) -> None:
        self.work = work
        self.server = server
        """The index server, its ``requests`` and ``root``; ``None`` without an index."""
        self.registry = ocx.registry
        self.repository = f"ocx-cli-{uuid4().hex[:8]}"
        self.namespace = "localhost" if server else ocx.registry
        self.identifier = f"{self.namespace}/{self.repository}"
        self.publishers: object = None
        """Written into the root document from the next tag on, when set."""
        self._tags: dict[str, Published] = {}
        self._publications = 0
        # A home of its own, so publishing leaves nothing in the home under test.
        self._publisher = OcxRunner(ocx.binary, work / "publisher-home", ocx.registry)

    @property
    def env(self) -> dict[str, str]:
        hosts = [self.registry, *([self.server.host] if self.server else [])]
        return {"OCX_INSECURE_REGISTRIES": ",".join(hosts)}

    @property
    def config(self) -> str:
        """The ``config.toml`` table that names the index; empty without one."""
        if self.server is None:
            return ""
        return (
            f'[registries."{self.namespace}"]\nindex = "{self.server.base_url}"\n'
            f'index_signature = "off"\ntrusted_hosts = ["{self.registry.split(":", 1)[0]}"]\n'
        )

    def apply(self, ocx: OcxRunner) -> None:
        """Sets the environment of ``ocx`` and appends ``config`` to the ``config.toml`` of its home."""
        hosts = f"{ocx.env.get('OCX_INSECURE_REGISTRIES', '')},{self.env['OCX_INSECURE_REGISTRIES']}".split(",")
        ocx.env.update(self.env, OCX_INSECURE_REGISTRIES=",".join(dict.fromkeys(filter(None, hosts))))
        path = Path(ocx.env["OCX_HOME"]) / "config.toml"
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("a", encoding="utf-8") as config:
            config.write(self.config)

    def ref(self, version: str) -> str:
        """The package identifier of a tag or of a ``sha256:`` digest."""
        return f"{self.identifier}{'@' if version.startswith('sha256:') else ':'}{version}"

    def publish(
        self,
        tag: str,
        files: Mapping[str, Path | bytes],
        *,
        also: Sequence[str] = (),
        modes: Mapping[str, int] | None = None,
        repository: str | None = None,
        bin_scan: bool = False,
    ) -> Published:
        """Publishes ``files`` under ``tag`` and ``also``; every call has a digest of its own.

        Files are executable unless ``modes`` says otherwise. Leave ``bin/ocx`` out, give it other
        bytes or mode ``0o644`` for a package whose program is missing, damaged or not executable.
        Another ``repository`` makes a package that is not OCX: it is pushed and never listed. With
        ``bin_scan`` it claims the programs it finds, which a toolchain needs to render a launcher.
        """
        repository = repository or self.repository
        self._publications += 1
        build = self.work / f"build-{self._publications}"
        package = build / "package"
        for name, source in files.items():
            target = package / name
            target.parent.mkdir(parents=True, exist_ok=True)
            if isinstance(source, bytes):
                target.write_bytes(source)
            else:
                shutil.copyfile(source, target)
            target.chmod((modes or {}).get(name, 0o644 if name.endswith(_SIDECARS) else 0o755))
        # A file of its own, so one program published twice has two digests, whatever else is equal.
        (package / "share").mkdir(parents=True, exist_ok=True)
        (package / "share" / "build").write_text(uuid4().hex, encoding="utf-8")
        metadata = build / "metadata.json"
        path = {"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public", "required": True}
        metadata.write_text(json.dumps({"type": "bundle", "version": 1, "env": [path]}), encoding="utf-8")
        bundle = build / "bundle.tar.zst"
        platform = current_platform()
        _ocx(
            self._publisher,
            "package", "create", "-p", platform, "-m", metadata, "-o", bundle,
            "--compression-level", "fast", *([] if bin_scan else ["--no-bin-scan"]), "--no-libc-lint", package,
        )  # fmt: skip
        _ocx(
            self._publisher,
            "package", "push", "-p", platform, "-m", resolved_metadata_path(bundle),
            "-i", f"{self.registry}/{repository}:{tag}", bundle,
            env={"OCX_FROZEN": "1"},
        )  # fmt: skip
        shutil.rmtree(build)
        body, digest = fetch_manifest_raw(self.registry, repository, tag)
        published = Published(tag, repository, digest, json.loads(body)["manifests"][0]["digest"], body)
        for name in (tag, *also):
            self.move(name, published)
        return published

    def move(self, tag: str, published: Published) -> None:
        """Points ``tag`` at a publication, in the registry and, for OCX itself, in the index."""
        put_manifest(
            self.registry, published.repository, tag, published.body, "application/vnd.oci.image.index.v1+json"
        )
        if published.repository != self.repository:
            return
        self._tags[tag] = published
        if self.server:
            self.write_index(self.server.root, self._tags)

    def write_index(self, root: Path, tags: Mapping[str, Published]) -> None:
        """Writes an index that lists ``tags`` for this image under ``root``, in the served layout.

        ``--index`` reads that layout only one level down, under ``<dir>/<namespace>/``: hand it the
        parent of ``root`` and name ``root`` after the namespace. Such a directory proves nothing.
        """
        root.mkdir(parents=True, exist_ok=True)
        static_index.write_config(root)
        objects = root / "p" / self.repository / "o" / "sha256"
        objects.mkdir(parents=True, exist_ok=True)
        rows = {}
        for tag, published in tags.items():
            (objects / f"{published.digest.removeprefix('sha256:')}.json").write_bytes(published.body)
            rows[tag] = {"content": published.digest, "observed": "2026-01-01T00:00:00Z"}
        document: dict[str, Any] = {"repository": f"oci://{self.registry}/{self.repository}", "tags": rows}
        if self.publishers is not None:
            document["publishers"] = self.publishers
        (root / "p" / f"{self.repository}.json").write_text(json.dumps(document), encoding="utf-8")


class OcxImage(ServedImage):
    """What one test offers as ``ocx.sh/ocx/cli``: a testing variable makes OCX look for itself there."""

    @property
    def env(self) -> dict[str, str]:
        return {"__OCX_TESTING_SELF_IMAGE": self.identifier, **super().env}


@contextlib.contextmanager
def ocx_image(ocx: OcxRunner, work: Path, *, indexed: bool = True) -> Iterator[OcxImage]:
    """An ``OcxImage`` for the length of the block; ``indexed=False`` leaves the registry as the only source."""
    work.mkdir(parents=True, exist_ok=True)
    if not indexed:
        yield OcxImage(ocx, work, None)
        return
    root = work / "index"
    root.mkdir()
    static_index.write_config(root)
    with static_index.running(root) as server:
        yield OcxImage(ocx, work, server)


def _ocx(ocx: OcxRunner, *args: Argument, env: Mapping[str, str] | None = None) -> str:
    """Runs a setup step with the build under test; its output, or a failure that shows its error."""
    where = Path(ocx.env["OCX_HOME"]).parent
    result = run_limited([ocx.binary, *args], env={**ocx.env, **(env or {})}, cwd=where)
    assert result.returncode == 0, f"ocx {[str(arg) for arg in args]} failed:\n{result.stderr}"
    return result.stdout


def install_version(ocx: OcxRunner, reference: str, *, select: bool = False) -> Path:
    """Installs a published version with ``ocx package install``; returns its ``content/bin/ocx``."""
    _ocx(ocx, "package", "install", *(["--select"] if select else []), reference)
    report = json.loads(_ocx(ocx, "--format", "json", "package", "which", reference))
    return Path(report["items"][0]["path"]) / "content" / "bin" / EXECUTABLE


@contextlib.contextmanager
def _writable(directory: Path) -> Iterator[None]:
    """A store directory, read-only by design, may be written to inside the block."""
    mode = stat.S_IMODE(directory.stat().st_mode)
    directory.chmod(mode | stat.S_IWUSR)
    try:
        yield
    finally:
        directory.chmod(mode)


def break_program(program: Path, how: str) -> None:
    """Makes an installed program ``"missing"``, ``"damaged"`` or ``"not_executable"``.

    The file is replaced, never changed in place: a layer or another home may share it.
    """
    content = program.read_bytes()
    replacement = {"missing": None, "damaged": (b"#!/nonexistent\n", 0o755), "not_executable": (content, 0o644)}[how]
    with _writable(program.parent):
        program.chmod(0o755)
        program.unlink()
        if replacement is not None:
            program.write_bytes(replacement[0])
            program.chmod(replacement[1])
    if how == "not_executable" and sys.platform == "win32":
        # Windows has no mode bit; a denied execute right is its form of this.
        deny = ["icacls", str(program), "/deny", "*S-1-1-0:(X)"]
        subprocess.run(deny, check=True, capture_output=True, timeout=30)


def write_record(home: Path, digest: str, leaf: str, version: str) -> Path:
    """Writes the version record of an image index digest for this platform, by hand."""
    path = home / "state" / "ocx" / f"{digest.replace(':', '-')}.{current_platform().replace('/', '-')}.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"v": 1, "leaf": leaf, "version": version}), encoding="utf-8")
    return path


# ---------------------------------------------------------------------------
# Projects
# ---------------------------------------------------------------------------


def self_table(declared: str, version: str, digest: str, extra: str = "") -> str:
    """The ``[self]`` table of a lock; ``extra`` adds lines."""
    return f"[self]\ndeclared = {json.dumps(declared)}\nversion = {json.dumps(version)}\ndigest = {json.dumps(digest)}\n{extra}"


def write_project(
    ocx: OcxRunner,
    directory: Path,
    *,
    use_version: str | None = None,
    lock_self: str | None = None,
    body: str = "[tools]\n",
) -> Path:
    """Writes ``ocx.toml`` and ``ocx.lock`` and returns the first.

    ``body`` is locked by the build under test as it stands; ``use-version`` and the ``[self]``
    table (``self_table``) are put in by hand afterwards, so the two may disagree on purpose. No
    consent follows the added lines. Lines end as OCX ends them, on Windows too.
    """
    directory.mkdir(parents=True, exist_ok=True)
    project = directory / "ocx.toml"
    project.write_text(body, encoding="utf-8", newline="\n")
    _ocx(ocx, "--project", project, "lock", env={"OCX_USE_VERSION": "none"})
    if use_version is not None:
        project.write_text(f"use-version = {json.dumps(use_version)}\n{body}", encoding="utf-8", newline="\n")
    if lock_self is not None:
        lock = directory / "ocx.lock"
        text = lock.read_text(encoding="utf-8")
        at = text.find("[[tool]]")
        at = len(text) if at < 0 else at
        lock.write_text(f"{text[:at]}{lock_self}\n{text[at:]}", encoding="utf-8", newline="\n")
    return project


# ---------------------------------------------------------------------------
# The 120 starting points
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True, slots=True)
class Case:
    """One combination; ``A`` and ``B`` stand for the two published versions."""

    flag: str | None
    variable: str | None
    project: str | None
    installed: str

    def __str__(self) -> str:
        names = (self.flag, self.variable, self.project, self.installed)
        return "-".join("absent" if name is None else name or "empty" for name in names)


MATRIX = tuple(
    Case(*values)
    for values in itertools.product(
        (None, "A", "B", "none"), (None, "", "A", "B", "none"), (None, "A", "B"), ("A", "B")
    )
)


@dataclasses.dataclass(frozen=True, slots=True)
class StartingPoint:
    """One case made ready: start ``program`` with ``args`` ahead of the command word."""

    program: Path
    """The installed OCX, through ``current``."""
    args: list[str]
    env: dict[str, str]
    cwd: Path
    home: Path


@dataclasses.dataclass(frozen=True, slots=True)
class StartingPoints:
    """A prepared home and projects; ``case`` copies them, so preparing happens once."""

    directory: Path
    image: OcxImage
    published: Mapping[str, Published]
    env: Mapping[str, str]
    binary: Path

    def case(self, case: Case, directory: Path) -> StartingPoint:
        """A copy of the prepared state under ``directory``, set up as ``case`` says.

        The copy shares the store's files with the original, so change one by replacing it
        (``break_program``). ``OCX_CEILING_PATH`` keeps every project above ``directory`` out.
        """
        _clone(self.directory, directory)
        home = directory / "home"
        env = {**self.env, "OCX_HOME": str(home), "XDG_CONFIG_HOME": str(home / "xdg")}
        env["OCX_CEILING_PATH"] = str(directory)
        where = Path(os.path.realpath(home))
        program = where / "symlinks" / registry_dir(self.image.namespace) / self.image.repository / "current"
        installed = self.image.ref(self.published[case.installed].tag)
        selected = run_limited([self.binary, "package", "select", installed], env=env, cwd=directory)
        assert selected.returncode == 0, selected.stderr
        value = {name: published.tag for name, published in self.published.items()} | {"none": "none", "": ""}
        if case.variable is not None:
            env["OCX_USE_VERSION"] = value[case.variable]
        args = [] if case.flag is None else ["--use-version", value[case.flag]]
        cwd = directory / "projects" / (case.project or "none")
        return StartingPoint(program / "content" / "bin" / EXECUTABLE, args, env, cwd, home)


def _clone(source: Path, target: Path) -> None:
    """A copy of ``source`` that shares the store's files and whose links point into the copy."""
    roots = (source, Path(os.path.realpath(source)))
    directories, links = [Path(directory) for directory in walk_dirs_no_links(source)], []
    for directory in directories:
        to = target / directory.relative_to(source)
        to.mkdir(parents=True)
        for entry in os.scandir(directory):
            path = Path(entry.path)
            if is_link(path):
                aimed = Path(read_link(path))
                inside = next((aimed.relative_to(root) for root in roots if aimed.is_relative_to(root)), None)
                links.append((aimed if inside is None else target / inside, to / entry.name))
            elif entry.is_dir():
                continue
            elif {"blobs", "layers", "packages"} & set(path.relative_to(source).parts):
                os.link(path, to / entry.name)
            else:
                shutil.copy2(path, to / entry.name)
    # After every directory, because a junction is made to something that exists.
    for aimed, link in links:
        if sys.platform == "win32" and os.path.lexists(aimed):
            import _winapi

            _winapi.CreateJunction(str(aimed), str(link))
        else:
            make_link(aimed, link)
    # Last and from below, because a directory of the store is read-only.
    for directory in reversed(directories):
        shutil.copystat(directory, target / directory.relative_to(source))


def prepare_starting_points(
    directory: Path,
    ocx: OcxRunner,
    image: OcxImage,
    builds: Mapping[str, tuple[str, Mapping[str, Path | bytes], str]],
) -> StartingPoints:
    """Publishes ``A`` and ``B``, installs both with a record, and writes the three projects.

    ``builds`` maps ``"A"`` and ``"B"`` to ``(tag, package files, version it reports)``. The projects
    are ``none`` (no ``ocx.toml``), ``A`` and ``B`` (locked to that version).
    """
    runner = OcxRunner(ocx.binary, directory / "home", ocx.registry)
    (directory / "home").mkdir(parents=True)
    image.apply(runner)
    published = {}
    for name, (tag, files, version) in builds.items():
        published[name] = image.publish(tag, files)
        install_version(runner, image.ref(tag), select=True)
        write_record(directory / "home", published[name].digest, published[name].leaf, version)
    (directory / "projects" / "none").mkdir(parents=True)
    for name, (tag, _, version) in builds.items():
        table = self_table(tag, version, published[name].digest)
        write_project(runner, directory / "projects" / name, use_version=tag, lock_self=table)
    return StartingPoints(directory, image, published, dict(runner.env), ocx.binary)
