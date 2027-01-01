# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Which OCX version a project and a call choose.

The installed OCX is the build under test, outside the package store. The version that a project
names is published as ``ocx.sh/ocx/cli`` through the testing seam: a stand-in where only the start
counts, a real build where the started OCX has to do work of its own.
"""

from __future__ import annotations

import dataclasses
import hashlib
import itertools
import json
import os
import re
import statistics
import subprocess
import sys
import time
import tomllib
from collections.abc import Callable, Iterator, Mapping, Sequence
from pathlib import Path
from uuid import uuid4

import pytest

from src import documents
from src.cache_fixtures import MARK, set_age, snapshot, write_entry
from src.exec_state import default_state, encode
from src.export_dir import blob_data_files
from src.helpers import make_package, posix_shell_path, write_home_config
from src.launcher_fixtures import compile_native, install_entrypoint_package
from src.registry import delete_manifest
from src.runner import OcxRunner, current_platform
from src.shell_matrix import pty_session
from src.toolchain_fixtures import shell_bin, toolchain_home
from src.use_version import (
    SECOND_VERSION,
    OcxImage,
    Published,
    SecondBuild,
    StartLog,
    behind_starter,
    break_program,
    install_version,
    ocx_image,
    program_files,
    recorded,
    run_limited,
    self_table,
    write_project,
    write_record,
    write_stand_in,
)
from tests.fixtures import cosign

pytestmark = [
    pytest.mark.command("version", "exec", "pull"),
    pytest.mark.requires_testing_build,
]

_PYTHON = os.path.realpath(sys.executable)
_DUMP = "import json, os, sys; sys.stdout.write(json.dumps(dict(os.environ)))"
_OTHER_DIGEST = "sha256:" + "b" * 64


# ---------------------------------------------------------------------------
# Means
# ---------------------------------------------------------------------------


@dataclasses.dataclass
class World:
    """One test's installed OCX, its home, its projects and the log of the starts."""

    ocx: OcxRunner
    tmp: Path
    log: StartLog
    own: str
    """What the installed OCX reports."""
    numbers: Iterator[int] = dataclasses.field(default_factory=itertools.count)

    @property
    def home(self) -> Path:
        return self.ocx.ocx_home

    def run(
        self,
        *args: str,
        cwd: Path | None = None,
        env: Mapping[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        """Starts the installed OCX, with the start log, under the process limit."""
        return run_limited(
            [self.ocx.binary, *args],
            env={**self.ocx.env, **self.log.env, **(env or {})},
            cwd=cwd or self.tmp,
        )

    def setup(self, *args: str, cwd: Path | None = None) -> str:
        """A preparing step: the installed OCX alone, not logged."""
        result = run_limited(
            [self.ocx.binary, *args],
            env={**self.ocx.env, "OCX_USE_VERSION": "none"},
            cwd=cwd or self.tmp,
        )
        assert result.returncode == 0, f"setup {args} failed:\n{result.stderr}"
        return result.stdout

    def forget(self) -> None:
        self.log.path.unlink(missing_ok=True)

    def started(self) -> list[tuple[str, tuple[str, ...]]]:
        """Each start as ``(version, arguments)``, version queries left out."""
        return [(start.version, start.words) for start in self.log.starts()]

    def states(self) -> list[str | None]:
        return [start.state for start in self.log.starts()]

    def stand_in(
        self,
        image: OcxImage,
        version: str,
        *,
        tag: str | None = None,
        also: Sequence[str] = (),
        repository: str | None = None,
    ) -> tuple[Published, Path]:
        """Publishes a stand-in OCX that reports ``version``; also returns its record of calls."""
        number = next(self.numbers)
        program, calls = write_stand_in(
            self.tmp / f"stand-in-{number}", version=version
        )
        files = behind_starter(
            self.tmp / f"starter-{number}", program, version=version, log=self.log
        )
        published = image.publish(
            tag or version, files, also=also, repository=repository
        )
        return published, calls

    def install(self, image: OcxImage, published: Published, version: str) -> Path:
        """Puts a publication into the store with its record; returns its program."""
        program = install_version(self.ocx, image.ref(published.digest))
        write_record(self.home, published.digest, published.leaf, version)
        return program

    def project(
        self,
        name: str,
        *,
        tools: Mapping[str, str] | None = None,
        use_version: str | None = None,
        lock_self: str | None = None,
        pull: bool = False,
    ) -> Path:
        """Writes a locked project and returns its directory.

        With ``pull`` the tools are installed and the launchers rendered before the version is
        named, so no preparing step needs the version that the test is about.
        """
        body = "[tools]\n" + "".join(
            f'{binding} = "{identifier}"\n'
            for binding, identifier in (tools or {}).items()
        )
        directory = self.tmp / name
        write_project(self.ocx, directory, body=body)
        if pull:
            self.setup("pull", cwd=directory)
        if use_version is not None or lock_self is not None:
            write_project(
                self.ocx,
                directory,
                use_version=use_version,
                lock_self=lock_self,
                body=body,
            )
        return directory

    def locked(
        self,
        name: str,
        declared: str,
        version: str,
        digest: str,
        **kwargs: object,
    ) -> Path:
        """A project whose lock names ``version`` for the text ``declared``."""
        return self.project(
            name,
            use_version=declared,
            lock_self=self_table(declared, version, digest),
            **kwargs,  # type: ignore[arg-type]
        )


@pytest.fixture()
def world(ocx: OcxRunner, tmp_path: Path) -> World:
    # No project above the test's own directory may take part.
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    own = run_limited([ocx.binary, "--offline", "version"], env=ocx.env, cwd=tmp_path)
    assert own.returncode == 0, own.stderr
    return World(ocx, tmp_path, StartLog(tmp_path / "starts"), own.stdout.strip())


@pytest.fixture()
def image(world: World) -> Iterator[OcxImage]:
    with ocx_image(world.ocx, world.tmp / "image") as offered:
        offered.apply(world.ocx)
        yield offered


@dataclasses.dataclass(frozen=True)
class Builds:
    """The two real builds, published once for the module."""

    image: OcxImage
    older: Published
    """The build under test, published under the number it reports."""
    newer: Published
    """The second build."""


@pytest.fixture(scope="module")
def builds(
    ocx_binary: Path,
    registry: str,
    second_build: SecondBuild,
    tmp_path_factory: pytest.TempPathFactory,
) -> Iterator[Builds]:
    work = tmp_path_factory.mktemp("builds")
    publisher = OcxRunner(ocx_binary, work / "home", registry)
    own = run_limited(
        [ocx_binary, "--offline", "version"], env=publisher.env, cwd=work
    ).stdout.strip()
    with ocx_image(publisher, work / "image") as offered:
        older = offered.publish(own, program_files(ocx_binary))
        newer = offered.publish(SECOND_VERSION, program_files(second_build.program))
        yield Builds(offered, older, newer)


@pytest.fixture()
def newer_program(world: World, builds: Builds) -> Path:
    """The second build, installed in this test's home."""
    builds.image.apply(world.ocx)
    return world.install(builds.image, builds.newer, SECOND_VERSION)


def _error(result: subprocess.CompletedProcess[str]) -> dict:
    """The error object of the JSON document on stdout."""
    try:
        return json.loads(result.stdout)["error"]
    except (ValueError, KeyError):
        pytest.fail(
            f"no error document (exit {result.returncode})\n"
            f"stdout: {result.stdout!r}\nstderr: {result.stderr!r}"
        )


def _ok(result: subprocess.CompletedProcess[str]) -> str:
    assert result.returncode == 0, (result.returncode, result.stdout, result.stderr)
    return result.stdout


def _ocx_variables(env: Mapping[str, str]) -> dict[str, str]:
    return {
        key: value
        for key, value in env.items()
        if key.startswith(("OCX_", "__OCX_"))
    }


def _entries(env: Mapping[str, str]) -> list[str]:
    """``PATH`` as real paths, so two spellings of one directory compare equal."""
    return [os.path.realpath(entry) for entry in env["PATH"].split(os.pathsep)]


def _script(path: Path, source: str) -> list[str]:
    """A program for ``ocx exec`` to run, named by the absolute path of the interpreter."""
    path.write_text(source, encoding="utf-8")
    return [_PYTHON, str(path)]


_RUN_PY = """\
import json, os, shutil, subprocess, sys

def run(args, cwd=None, env=None):
    done = subprocess.run(args, cwd=cwd, env=env, capture_output=True, text=True, timeout=25,
                          stdin=subprocess.DEVNULL, check=False)
    return [done.returncode, done.stdout, done.stderr]
"""


# ---------------------------------------------------------------------------
# The version of a project
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_project_version_answers(world: World, image: OcxImage) -> None:
    published, _ = world.stand_in(image, "0.8.3")
    world.install(image, published, "0.8.3")
    project = world.locked("app", "0.8.3", "0.8.3", published.digest)

    result = world.run("version", cwd=project)

    assert (result.returncode, result.stdout, result.stderr) == (0, "0.8.3\n", "")
    assert world.started() == [(world.own, ("version",)), ("0.8.3", ("version",))]
    assert world.states() == [None, "locked"]


@pytest.mark.parametrize("locked", [True, False], ids=["locked", "drift"])
@pytest.mark.parametrize(
    "form", ["floating tag", "exact tag", "digest", "tag with digest"]
)
def test_use_version_file_forms(
    world: World, image: OcxImage, form: str, locked: bool
) -> None:
    """Each value form in ``ocx.toml``, with a lock that fits it and with none for it.

    Without an entry in the lock the text is resolved as for a tool; ``ocx version`` reads no
    lock, so it answers in both cases.
    """
    published, _ = world.stand_in(image, "0.8.3", also=["0.8"])
    text = {
        "floating tag": "0.8",
        "exact tag": "0.8.3",
        "digest": published.digest,
        "tag with digest": f"0.8.3@{published.digest}",
    }[form]
    if locked:
        world.install(image, published, "0.8.3")
        project = world.locked("app", text, "0.8.3", published.digest)
    else:
        project = world.project("app", use_version=text)

    result = world.run("version", cwd=project)

    assert (result.returncode, result.stdout) == (0, "0.8.3\n"), result.stderr
    assert world.started() == [(world.own, ("version",)), ("0.8.3", ("version",))]
    assert world.states() == [None, "locked" if locked else "resolved"]


@pytest.mark.parametrize(
    ("change", "slug"),
    [
        ("unknown key", "project_toml_invalid"),
        ("higher lock version", "unsupported_lock_version"),
    ],
    ids=["unknown key", "higher lock version"],
)
def test_future_files_hand_over(
    world: World, image: OcxImage, change: str, slug: str
) -> None:
    """A project written for a later OCX reaches the version it names.

    The same files without ``use-version`` fail as they do today.
    """
    published, calls = world.stand_in(image, "0.8.3")
    world.install(image, published, "0.8.3")
    named = world.locked("named", "0.8.3", "0.8.3", published.digest)
    silent = world.project("silent")
    for project in (named, silent):
        if change == "unknown key":
            manifest = project / "ocx.toml"
            manifest.write_text(
                "future-key = 1\n" + manifest.read_text(encoding="utf-8"),
                encoding="utf-8",
            )
        else:
            lock = project / "ocx.lock"
            text = lock.read_text(encoding="utf-8")
            assert "lock_version = 4" in text
            lock.write_text(
                text.replace("lock_version = 4", "lock_version = 9"), encoding="utf-8"
            )

    refused = world.run("--format", "json", "pull", cwd=silent)

    assert (refused.returncode, _error(refused)["detail"]) == (78, slug)
    assert recorded(calls) == []

    world.forget()
    handed = world.run("--format", "json", "pull", cwd=named)

    assert handed.returncode == 0, (handed.stdout, handed.stderr)
    assert [call["argv"] for call in recorded(calls)] == [["--format", "json", "pull"]]
    assert [version for version, _ in world.started()] == [world.own, "0.8.3"]


# ---------------------------------------------------------------------------
# A damaged project file
# ---------------------------------------------------------------------------


def _merge_conflict(ours: str, theirs: str) -> str:
    return f"<<<<<<< HEAD\n{ours}=======\n{theirs}>>>>>>> other\n"


# name -> (file, the text that replaces the sound part, the text on whose line the damage is)
_DAMAGE = {
    "conflict above the key": (
        "ocx.toml",
        lambda sound, digest: _merge_conflict(sound, 'use-version = "0.8.4"\n'),
        "<<<<<<<",
    ),
    "two keys": (
        "ocx.toml",
        lambda sound, digest: sound + 'use-version = "0.8.4"\n',
        'use-version = "0.8.4"',
    ),
    "open block above the key": (
        "ocx.toml",
        lambda sound, digest: "notes = [\n" + sound,
        "use-version",
    ),
    "value that is no string": (
        "ocx.toml",
        lambda sound, digest: "use-version = 0.8.3\n",
        "use-version",
    ),
    "conflict inside self": (
        "ocx.lock",
        lambda sound, digest: sound.replace(
            'version = "0.8.3"\n',
            _merge_conflict('version = "0.8.3"\n', 'version = "0.8.4"\n'),
        ),
        "<<<<<<<",
    ),
    "union of two versions": (
        "ocx.lock",
        lambda sound, digest: (
            sound + f'version = "0.8.4"\ndigest = "{_OTHER_DIGEST}"\n'
        ),
        'version = "0.8.4"',
    ),
    "union of two digests": (
        "ocx.lock",
        lambda sound, digest: sound + f'digest = "{_OTHER_DIGEST}"\n',
        _OTHER_DIGEST,
    ),
}


@pytest.mark.smoke
@pytest.mark.parametrize("damage", list(_DAMAGE))
def test_conflict_is_refused(world: World, image: OcxImage, damage: str) -> None:
    """A damaged key or ``[self]`` never runs a version, although one side of it could."""
    published, calls = world.stand_in(image, "0.8.3")
    world.install(image, published, "0.8.3")
    project = world.locked("app", "0.8.3", "0.8.3", published.digest)
    name, damaged, marker = _DAMAGE[damage]
    path = project / name
    text = path.read_text(encoding="utf-8")
    sound = (
        'use-version = "0.8.3"\n'
        if name == "ocx.toml"
        else self_table("0.8.3", "0.8.3", published.digest)
    )
    assert sound in text
    text = text.replace(sound, damaged(sound, published.digest))
    path.write_text(text, encoding="utf-8")
    line = next(n for n, row in enumerate(text.splitlines(), 1) if marker in row)

    plain = world.run("version", cwd=project)
    document = world.run("--format", "json", "version", cwd=project)

    assert (plain.returncode, plain.stdout) == (78, ""), plain.stderr
    error = _error(document)
    assert (document.returncode, error["detail"]) == (78, "use_version_unreadable")
    for message in (plain.stderr, error["message"]):
        assert str(path) in message and f"line {line}:" in message, message
    assert world.started() == [
        (world.own, ("version",)),
        (world.own, ("--format", "json", "version")),
    ]
    assert recorded(calls) == []


# ---------------------------------------------------------------------------
# The variable, and when the installed OCX already is the version
# ---------------------------------------------------------------------------


def test_a_later_form_of_the_key_starts_the_locked_version(world: World, image: OcxImage) -> None:
    """A lock that was written for the text says which version a text means that this OCX cannot read."""
    published, calls = world.stand_in(image, "1.2.0")
    project = world.locked("app", ">=1.0", "1.2.0", published.digest)

    assert _ok(world.run("version", cwd=project)) == "1.2.0\n"
    assert _ok(world.run("lock", cwd=project)) == ""
    assert [call["argv"] for call in recorded(calls)] == [["version"], ["lock"]]

    # Without a table for this very text nobody here knows what it means.
    for name, table in {
        "another text": self_table(">=1.1", "1.2.0", published.digest),
        "no table": None,
    }.items():
        world.forget()
        other = world.project(name.replace(" ", "-"), use_version=">=1.0", lock_self=table)
        for words in (["version"], ["lock"]):
            refused = world.run("--format", "json", *words, cwd=other)
            assert _document(refused) == (78, "use_version_invalid"), (name, refused.stderr)
        assert {version for version, _ in world.started()} == {world.own}, name


def test_a_lock_that_cannot_be_read_starts_nothing(world: World, image: OcxImage) -> None:
    """Without the lock nobody knows which version the project means, so the command reports the file itself."""
    project, _, calls, _ = _locked_stand_in(world, image, install=True)
    lock = project / "ocx.lock"
    lock.unlink()
    lock.mkdir()
    image.server.requests.clear()

    result = world.run("pull", cwd=project)

    assert result.returncode not in (0, 101), (result.stdout, result.stderr)
    assert "ocx.lock" in result.stderr, result.stderr
    assert world.started() == [(world.own, ("pull",))]
    assert image.server.paths() == []
    assert not calls.exists()


def test_bad_variable(world: World) -> None:
    """A value outside the grammar stops a command; beside ``self`` and ``--global`` it is not read.

    ``0.8.x`` is a legal tag for the grammar, so the value here is one that no tag can spell.
    """
    project = world.project("app")
    bad = {"OCX_USE_VERSION": ">=0.8"}

    plain = world.run("pull", cwd=project, env=bad)
    document = world.run("--format", "json", "pull", cwd=project, env=bad)

    assert plain.returncode == 78, (plain.stdout, plain.stderr)
    error = _error(document)
    assert (document.returncode, error["detail"]) == (78, "invalid_env")
    for message in (plain.stderr, error["message"]):
        assert "OCX_USE_VERSION" in message and "accepted:" in message, message
        assert ">=0.8" not in message, message

    assert _ok(world.run("self", "setup", "--help", cwd=project, env=bad))
    assert _ok(world.run("--global", "version", env=bad)) == f"{world.own}\n"
    assert world.started() == [
        (world.own, ("pull",)),
        (world.own, ("--format", "json", "pull")),
        (world.own, ("self", "setup", "--help")),
        (world.own, ("--global", "version")),
    ]


@pytest.mark.skipif(sys.platform == "win32", reason="Windows keeps a directory that a process works in")
def test_a_named_project_counts_in_a_deleted_directory(world: World, builds: Builds) -> None:
    """``--project`` names the file by its full path, so a working directory that is gone hides nothing."""
    builds.image.apply(world.ocx)
    world.install(builds.image, builds.newer, SECOND_VERSION)
    project = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
    gone = world.tmp / "gone"
    gone.mkdir()
    words = [str(world.ocx.binary), "--project", str(project / "ocx.toml"), "version"]

    result = run_limited(
        ["/bin/sh", "-c", 'rmdir "$1" && shift && exec "$@"', "sh", str(gone), *words],
        env=world.ocx.env,
        cwd=gone,
    )

    assert _ok(result) == f"{SECOND_VERSION}\n"


def test_same_number_outside_the_store_runs(world: World, image: OcxImage) -> None:
    """The installed OCX is outside the store and reports the locked number: nothing is fetched."""
    published, calls = world.stand_in(image, world.own)
    project = world.locked("app", world.own, world.own, published.digest)
    image.server.requests.clear()

    version = _ok(world.run("version", cwd=project))
    _ok(world.run("pull", cwd=project))
    chosen = _ok(world.run("--use-version", world.own, "version", cwd=project))

    assert (version, chosen) == (f"{world.own}\n", f"{world.own}\n")
    assert image.server.paths() == []
    assert not list((world.home / "packages").glob("*/*/*"))
    assert world.started() == [
        (world.own, ("version",)),
        (world.own, ("pull",)),
        (world.own, ("--use-version", world.own, "version")),
    ]
    assert recorded(calls, queries=True) == []


@pytest.mark.parametrize("form", ["digest", "tag with digest"])
@pytest.mark.parametrize("source", ["flag", "variable", "project"])
def test_typed_digest_beats_the_same_number(
    world: World, image: OcxImage, source: str, form: str
) -> None:
    """A digest names one file: the installed OCX does not stand for it, whatever number it reports."""
    published, calls = world.stand_in(image, world.own)
    program = world.install(image, published, world.own)
    value = published.digest if form == "digest" else f"{world.own}@{published.digest}"
    if source == "project":
        project = world.locked("app", value, world.own, published.digest)
    else:
        project = world.project("app")
    args = ["--use-version", value, "pull"] if source == "flag" else ["pull"]
    env = {"OCX_USE_VERSION": value} if source == "variable" else {}

    result = world.run(*args, cwd=project, env=env)

    ran = [start.program for start in world.log.starts()]
    assert ran == [world.ocx.binary.resolve(), program.resolve()], (value, ran)
    assert result.returncode == 0, result.stderr
    assert len(recorded(calls)) == 1


# ---------------------------------------------------------------------------
# What the started version and its children receive
# ---------------------------------------------------------------------------


def _tool(world: World, repo: str) -> str:
    return make_package(world.ocx, repo, "1.0.0", world.tmp).fq


@pytest.mark.parametrize("choice", ["project", "call"])
@pytest.mark.parametrize(
    "mode", [(), ("--isolate",), ("--clean",)], ids=["layer", "isolate", "clean"]
)
def test_child_environment(
    world: World,
    builds: Builds,
    newer_program: Path,
    unique_repo: str,
    mode: tuple[str, ...],
    choice: str,
) -> None:
    """Every ``OCX_*`` and ``__OCX_*`` variable of a tool, and every ``PATH`` entry.

    The measure is the same ``ocx exec`` run by the installed OCX before the version is named;
    only what the chosen version changes may differ.
    """
    tools = {"hello": _tool(world, unique_repo)}
    project = world.project("app", tools=tools, pull=True)
    ambient = str(world.tmp / "ambient")
    words = ["exec", *mode, "--", _PYTHON, "-c", _DUMP]
    before = json.loads(_ok(world.run(*words, cwd=project, env={"PATH": ambient})))
    if choice == "project":
        world.locked(
            "app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest, tools=tools
        )
        args = words
    else:
        args = ["--use-version", SECOND_VERSION, *words]
    world.forget()

    after = json.loads(_ok(world.run(*args, cwd=project, env={"PATH": ambient})))

    assert [version for version, _ in world.started()] == [world.own, SECOND_VERSION]
    expected = _ocx_variables(before)
    found = _ocx_variables(after)
    assert os.path.realpath(found.pop("OCX_BINARY_PIN")) == os.path.realpath(
        newer_program
    )
    expected["__OCX_INSTALLED"] = expected.pop("OCX_BINARY_PIN")
    expected["__OCX_LAUNCHER_DEPTH"] = "1"
    if choice == "call":
        expected["OCX_USE_VERSION"] = f"{SECOND_VERSION}@{builds.newer.digest}"
    # The state record differs with the composed `PATH`; both runs have one.
    assert expected.pop("__OCX_ENV_STATE") and found.pop("__OCX_ENV_STATE")
    assert found == expected

    composed = _entries(before)
    if mode == ("--clean",):
        assert _entries(after) == composed
    else:
        assert composed[-1] == os.path.realpath(ambient), composed
        assert _entries(after) == [
            *composed[:-1],
            os.path.realpath(newer_program.parent),
            composed[-1],
        ]


def test_isolate_below_a_tool_adds_the_directory_once(
    world: World,
    builds: Builds,
    newer_program: Path,
    unique_repo: str,
) -> None:
    """``--isolate`` removes what the outer call added, so the version's directory is there once."""
    tools = {"hello": _tool(world, unique_repo)}
    project = world.locked(
        "app",
        SECOND_VERSION,
        SECOND_VERSION,
        builds.newer.digest,
        tools=tools,
        pull=True,
    )
    inner = _script(
        world.tmp / "isolate.py",
        _RUN_PY + "code, out, err = run([os.environ['OCX_BINARY_PIN'], 'exec', '--isolate', '--', "
        f"sys.executable, '-c', {_DUMP!r}])\n"
        "print(json.dumps([dict(os.environ), code, out, err]))\n",
    )

    outer, code, out, err = json.loads(
        _ok(world.run("exec", "--", *inner, cwd=project))
    )

    assert code == 0, err
    directory = os.path.realpath(newer_program.parent)
    assert _entries(outer).count(directory) == 1, outer["PATH"]
    assert _entries(json.loads(out)) == _entries(outer)


def test_bare_ocx_below_a_tool(
    world: World,
    builds: Builds,
    newer_program: Path,
    unique_repo: str,
) -> None:
    """A tool's bare ``ocx`` is the version of the project; a printed environment does not hold it."""
    tools = {"hello": _tool(world, unique_repo)}
    project = world.locked(
        "app",
        SECOND_VERSION,
        SECOND_VERSION,
        builds.newer.digest,
        tools=tools,
        pull=True,
    )
    ambient = world.tmp / "ambient"
    write_stand_in(ambient, version="9.9.9")
    bare = _script(
        world.tmp / "bare.py",
        _RUN_PY + "os.chdir(os.path.abspath(os.sep))\n"
        "found = shutil.which('ocx')\n"
        "print(json.dumps([found, run([found, 'version']), os.environ['PATH']]))\n",
    )
    env = {"PATH": str(ambient)}

    found, answer, path = json.loads(
        _ok(world.run("exec", "--", *bare, cwd=project, env=env))
    )

    assert os.path.realpath(found) == os.path.realpath(newer_program)
    assert answer[:2] == [0, f"{SECOND_VERSION}\n"], answer
    assert world.started() == [
        (world.own, ("exec", "--", *bare)),
        (SECOND_VERSION, ("exec", "--", *bare)),
        (SECOND_VERSION, ("version",)),
    ]
    directory = os.path.realpath(newer_program.parent)
    composed = [
        entry
        for entry in path.split(os.pathsep)
        if os.path.realpath(entry) not in (directory, os.path.realpath(ambient))
    ]
    assert composed, path

    # As each form writes a path: escaped in a JSON text, and in the way of Git Bash for direnv on Windows.
    for words, spelled in (
        (["--format", "json", "env"], lambda entry: json.dumps(entry)[1:-1]),
        (["direnv", "export"], posix_shell_path),
    ):
        world.forget()
        printed = _ok(world.run(*words, cwd=project, env=env))

        assert [version for version, _ in world.started()] == [
            world.own,
            SECOND_VERSION,
        ], words
        assert all(spelled(entry) in printed for entry in composed), (words, printed)
        assert spelled(str(newer_program.parent)) not in printed, (words, printed)
        assert spelled(directory) not in printed, (words, printed)


@pytest.mark.parametrize("chooser", ["project", "flag", "variable"])
def test_handover_prints_nothing(
    world: World,
    builds: Builds,
    newer_program: Path,
    second_build: SecondBuild,
    chooser: str,
) -> None:
    """A handover adds no byte: a silent tool stays silent, a report equals a direct start."""
    if chooser == "project":
        project = world.locked(
            "app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest
        )
    else:
        project = world.project("app")
    flag = ["--use-version", SECOND_VERSION] if chooser == "flag" else []
    env = {"OCX_USE_VERSION": SECOND_VERSION} if chooser == "variable" else {}

    silent = world.run(
        *flag, "exec", "--", _PYTHON, "-c", "pass", cwd=project, env=env
    )

    assert (silent.returncode, silent.stdout, silent.stderr) == (0, "", "")
    assert [version for version, _ in world.started()] == [world.own, SECOND_VERSION]

    handed = world.run(*flag, "version", cwd=project, env=env)
    direct = run_limited(
        [second_build.program, "version"], env=world.ocx.env, cwd=world.tmp
    )

    assert (handed.returncode, handed.stdout, handed.stderr) == (
        direct.returncode,
        direct.stdout,
        direct.stderr,
    )
    assert handed.stdout == f"{SECOND_VERSION}\n"


def test_other_build_is_not_replaced(
    world: World,
    builds: Builds,
    newer_program: Path,
    second_build: SecondBuild,
) -> None:
    """A build that a tool starts by its own path does its work itself.

    The installed OCX, which the tool's environment names, does not take it over.
    """
    project = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
    (world.home / "ocx.toml").write_text("[tools]\n", encoding="utf-8")
    world.setup("--global", "lock")
    other = str(second_build.program)
    calls = [
        ["self", "setup", "--dry-run", "--no-modify-path"],
        ["--global", "pull"],
        ["--use-version", "none", "version"],
    ]
    tool = _script(
        world.tmp / "other.py",
        _RUN_PY + f"print(json.dumps([run([{other!r}, *args]) for args in {calls!r}]))\n",
    )
    # A home of its own for the shell profiles that `self setup` looks at.
    env = {"HOME": str(world.tmp / "shell-home")}

    results = json.loads(
        _ok(world.run("exec", "--", *tool, cwd=project, env=env))
    )

    assert [code for code, _, _ in results] == [0, 0, 0], results
    assert results[2][1] == f"{SECOND_VERSION}\n"
    starts = world.log.starts()
    outside = second_build.program.resolve()
    assert [start.words for start in starts[2:]] == [tuple(args) for args in calls]
    assert [(start.program, start.state) for start in starts] == [
        (world.ocx.binary.resolve(), None),
        (newer_program.resolve(), "locked"),
        (outside, None),
        (outside, None),
        (outside, None),
    ]


def test_launchers_below_a_tool(
    world: World,
    builds: Builds,
    newer_program: Path,
    unique_repo: str,
) -> None:
    """A tool of project A: project B's launcher runs B's version, the rest stays with A's."""
    older_program = world.install(builds.image, builds.older, world.own)
    package = install_entrypoint_package(world.ocx, f"{unique_repo}_entry", world.tmp)
    tool = make_package(
        world.ocx, f"{unique_repo}_b", "1.0.0", world.tmp, bins=["tool-of-b"]
    )
    first = world.locked("a", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
    second = world.locked(
        "b",
        world.own,
        world.own,
        builds.older.digest,
        tools={"b": tool.fq},
        pull=True,
    )
    plain = world.project("plain")
    name = "tool-of-b.exe" if sys.platform == "win32" else "tool-of-b"
    launcher = shell_bin(toolchain_home(second)) / name
    assert launcher.is_file(), launcher
    script = _script(
        world.tmp / "launchers.py",
        _RUN_PY + f"print(json.dumps([run([{str(launcher)!r}]), "
        f"run([{str(package.launcher)!r}]), "
        f"run([shutil.which('ocx'), 'version'], cwd={str(plain)!r})]))\n",
    )

    by_project, by_package, bare = json.loads(
        _ok(world.run("exec", "--", *script, cwd=first))
    )

    assert by_project[0] == 0 and tool.marker in by_project[1], by_project
    assert by_package[0] == 0, by_package
    assert bare[:2] == [0, f"{SECOND_VERSION}\n"], bare
    starts = world.log.starts()
    assert [start.version for start in starts] == [
        world.own,  # the installed OCX
        SECOND_VERSION,  # project A's version
        SECOND_VERSION,  # project B's launcher reaches it
        world.own,  # and it starts B's version
        SECOND_VERSION,  # the package launcher stays
        SECOND_VERSION,  # bare `ocx` in a project without the key
    ], [start.words for start in starts]
    assert [starts[2].words[0], starts[4].words[:2], starts[5].words] == [
        "--project",
        ("launcher", "exec"),
        ("version",),
    ]
    assert starts[3].program == older_program.resolve()


def test_package_launcher_ignores_the_project(
    world: World, image: OcxImage, unique_repo: str
) -> None:
    """``ocx launcher`` runs with the OCX that was started, whatever the project here names."""
    package = install_entrypoint_package(world.ocx, f"{unique_repo}_entry", world.tmp)
    published, calls = world.stand_in(image, "0.8.3")
    project = world.locked("app", "0.8.3", "0.8.3", published.digest)
    image.server.requests.clear()
    # A package launcher records no ocx: from a plain shell it takes the one on PATH.
    path = f"{world.ocx.binary.parent}{os.pathsep}{world.ocx.env['PATH']}"
    env = {**world.ocx.env, **world.log.env, "PATH": path}
    assert not {"OCX_USE_VERSION", "__OCX_HANDOVER", "OCX_BINARY_PIN"} & env.keys()

    result = run_limited([package.launcher, "word"], env=env, cwd=project)

    starts = world.log.starts()
    assert [(start.program, start.words[:2]) for start in starts] == [
        (world.ocx.binary.resolve(), ("launcher", "exec"))
    ], (starts, result.stderr)
    assert re.fullmatch(r"entry-point-hello marker-[0-9a-f]{12} word\r?\n", result.stdout), (
        result.returncode,
        result.stdout,
        result.stderr,
    )
    assert result.returncode == 0, result.stderr
    assert image.server.paths() == []
    assert recorded(calls, queries=True) == []


@pytest.mark.parametrize("source", ["flag", "variable"])
@pytest.mark.parametrize(
    "form", ["tag", "digest", "tag with digest", "own tag", "none"]
)
def test_inner_ocx_runs_the_call_choice(
    world: World,
    builds: Builds,
    form: str,
    source: str,
) -> None:
    """A tool gets the call's choice, with the digest added to a tag that was looked up.

    The inner call stands in a project that locks another version, which the choice beats. That
    version is published nowhere, so a build that reads the lock instead fails.
    """
    inner_project = world.locked("inner", "0.8.3", "0.8.3", _OTHER_DIGEST)
    outer_project = world.project("outer")
    builds.image.apply(world.ocx)
    world.install(builds.image, builds.newer, SECOND_VERSION)
    digest = builds.newer.digest
    typed, passed_on, version = {
        "tag": (SECOND_VERSION, f"{SECOND_VERSION}@{digest}", SECOND_VERSION),
        "digest": (digest, digest, SECOND_VERSION),
        "tag with digest": (
            f"{SECOND_VERSION}@{digest}",
            f"{SECOND_VERSION}@{digest}",
            SECOND_VERSION,
        ),
        "own tag": (world.own, world.own, world.own),
        "none": ("none", "none", world.own),
    }[form]
    inner = _script(
        world.tmp / "inner.py",
        _RUN_PY + f"os.chdir({str(inner_project)!r})\n"
        "print(json.dumps([os.environ.get('OCX_USE_VERSION'), "
        "run([os.environ['OCX_BINARY_PIN'], 'version']), "
        f"run([{str(world.ocx.binary)!r}, 'version'])]))\n",
    )
    flag = ["--use-version", typed] if source == "flag" else []
    env = {"OCX_USE_VERSION": typed} if source == "variable" else {}

    variable, pinned, installed = json.loads(
        _ok(world.run(*flag, "exec", "--", *inner, cwd=outer_project, env=env))
    )

    assert variable == passed_on
    assert (pinned[:2], installed[:2]) == ([0, f"{version}\n"], [0, f"{version}\n"]), (
        pinned,
        installed,
    )
    chosen = [world.own, SECOND_VERSION] if version == SECOND_VERSION else [world.own]
    # The outer call, the pinned `ocx` below the tool, then the installed one by its path.
    assert [start for start, _ in world.started()] == [
        *chosen,
        version,
        *chosen,
    ]


# ---------------------------------------------------------------------------
# Finding a version
# ---------------------------------------------------------------------------


def _document(result: subprocess.CompletedProcess[str]) -> tuple[int, str]:
    """``(exit code, slug)`` of a refused ``--format json`` run."""
    return result.returncode, _error(result)["detail"]


def _locked_stand_in(
    world: World,
    image: OcxImage,
    *,
    version: str = "0.8.3",
    install: bool = False,
) -> tuple[Path, Published, Path, Path | None]:
    """A project locked to a published stand-in: directory, publication, its calls and program."""
    published, calls = world.stand_in(image, version)
    program = world.install(image, published, version) if install else None
    project = world.locked("app", version, version, published.digest)
    return project, published, calls, program


def test_listed_version_needs_no_answer_of_the_canonical_registry(
    world: World, image: OcxImage
) -> None:
    """The registry the index names cannot be reached and a mirror serves it: the tag row proves.

    A mirror proves nothing and the canonical registry cannot answer, so the listed tag is all there is.
    """
    project, published, calls, _ = _locked_stand_in(world, image)
    host = image.registry.split(":", 1)[0]
    dead = f"{host}:1"  # a trusted host, and a port nothing listens on
    document = image.server.root / "p" / f"{image.repository}.json"
    content = json.loads(document.read_text(encoding="utf-8"))
    content["repository"] = f"oci://{dead}/{published.repository}"
    document.write_text(json.dumps(content), encoding="utf-8")
    (world.home / "config.toml").write_text(
        image.config
        + f'\n[mirrors."{dead}"]\nregistry = "http://{image.registry}"\n',
        encoding="utf-8",
    )

    result = world.run("version", cwd=project)

    assert (result.returncode, result.stdout) == (0, "0.8.3\n"), result.stderr
    assert len(recorded(calls)) == 1


@pytest.mark.parametrize(
    "record", ["no record", "not JSON", "another layout", "unknown field"]
)
def test_record_is_only_a_cache(world: World, image: OcxImage, record: str) -> None:
    """A complete version with a record that says nothing is asked again; unknown fields are not read."""
    project, published, _, _ = _locked_stand_in(world, image, install=True)
    path = write_record(world.home, published.digest, published.leaf, "0.8.3")
    sound = {"v": 1, "leaf": published.leaf, "version": "0.8.3"}
    if record == "no record":
        path.unlink()
    elif record == "not JSON":
        path.write_text("{", encoding="utf-8")
    elif record == "another layout":
        path.write_text(
            json.dumps(sound | {"v": 2, "version": "9.9.9"}), encoding="utf-8"
        )
    else:
        sound["later"] = True
        path.write_text(json.dumps(sound), encoding="utf-8")

    result = world.run("version", cwd=project)

    assert (result.returncode, result.stdout) == (0, "0.8.3\n"), result.stderr
    assert len(world.log.queries()) == (0 if record == "unknown field" else 1)
    assert json.loads(path.read_text(encoding="utf-8")) == sound


def _poison(
    image: OcxImage, root: Path, foreign: Published, tags: Sequence[str] = ("0.8.3",)
) -> None:
    """Writes an index under ``root`` that names a foreign package as versions of OCX."""
    image.write_index(root, {tag: foreign for tag in tags})
    document = root / "p" / f"{image.repository}.json"
    content = json.loads(document.read_text(encoding="utf-8"))
    content["repository"] = f"oci://{image.registry}/{foreign.repository}"
    document.write_text(json.dumps(content), encoding="utf-8")


def _other_home(world: World, name: str, config: str, *args: str) -> None:
    """A preparing run of the installed OCX in a second home, so nothing lands in the home under test."""
    home = world.tmp / name
    home.mkdir(exist_ok=True)
    (home / "config.toml").write_text(config, encoding="utf-8")
    result = run_limited(
        [world.ocx.binary, *args],
        env=world.ocx.env | {"OCX_HOME": str(home), "OCX_USE_VERSION": "none"},
        cwd=world.tmp,
    )
    assert result.returncode == 0, f"setup {args} failed:\n{result.stderr}"


@pytest.mark.parametrize(
    "source",
    [
        "content in the store",
        "local index copy",
        "index directory by flag",
        "index directory by variable",
        "index directory from a parent",
        "imported package",
        "registry mirror",
    ],
)
def test_foreign_package_is_never_started(
    world: World,
    image: OcxImage,
    source: str,
    request: pytest.FixtureRequest,
) -> None:
    """A lock that names another package's digest: none of these sources proves it is OCX.

    The other package has a ``bin/ocx`` that records every run of it. Each case is brought along
    the way a project or a parent would bring it.
    """
    sound, _ = world.stand_in(image, "0.9.0")
    repository = f"foreign-{uuid4().hex[:8]}"
    if source == "registry mirror":
        target = request.getfixturevalue("target_registry")
        mirror = OcxImage(
            OcxRunner(world.ocx.binary, world.tmp / "mirror-home", target),
            world.tmp / "mirror",
            None,
        )
        # The mirror holds the other package where the registry holds OCX.
        mirror.repository = image.repository
        foreign, calls = world.stand_in(mirror, "0.8.3")
    else:
        foreign, calls = world.stand_in(image, "0.8.3", repository=repository)
    tools: dict[str, str] = {}
    flags: list[str] = []
    env: dict[str, str] = {}
    directory = world.tmp / "victim" / "idx"

    if source == "content in the store":
        # The project lists the other package as a tool, so its own `pull` stores it.
        tools = {"helper": f"{image.registry}/{repository}:0.8.3"}
    victim = world.locked(
        "victim", "0.8.3", "0.8.3", foreign.digest, tools=tools, pull=bool(tools)
    )

    if source == "local index copy":
        _poison(image, image.server.root, foreign)
        world.setup("index", "update", image.ref("0.8.3"))
        image.move("0.9.0", sound)
        listed = world.setup("--offline", "index", "list", image.identifier)
        assert "0.8.3" in listed, listed
    elif source.startswith("index directory"):
        # The project's checkout carries the directory.
        _poison(image, directory / image.namespace, foreign, ("0.8.3", "only-here"))
        listed = world.setup(
            "--offline", "--index", str(directory), "index", "list", image.identifier
        )
        assert "only-here" in listed, listed
        if source == "index directory by flag":
            flags = ["--index", str(directory)]
        elif source == "index directory by variable":
            env = {"OCX_INDEX": str(directory)}
    elif source == "imported package":
        # The project's checkout carries the exported package.
        exported = victim / "exported"
        _poison(image, image.server.root, foreign)
        _other_home(
            world,
            "exporter",
            image.config,
            "package",
            "export",
            image.ref("0.8.3"),
            "-o",
            str(exported),
        )
        image.move("0.9.0", sound)
        world.setup("package", "import", str(exported))
        listed = world.setup("--offline", "index", "list", image.identifier)
        assert "0.8.3" in listed, listed
    elif source == "registry mirror":
        config = f'[mirrors."{image.registry}"]\nregistry = "http://{target}"\n'
        with (world.home / "config.toml").open("a", encoding="utf-8") as file:
            file.write(config)
        world.ocx.env["OCX_INSECURE_REGISTRIES"] += f",{target}"
        # The mirror does serve that digest under OCX's name.
        _other_home(
            world,
            "control",
            config,
            "package",
            "pull",
            f"{image.registry}/{image.repository}@{foreign.digest}",
        )

    words = ["--format", "json", "version"]
    if source == "index directory from a parent":
        parent = world.project("parent")
        inner = _script(
            world.tmp / "inner.py",
            _RUN_PY
            + f"print(json.dumps(run({[str(world.ocx.binary), *words]!r}, cwd={str(victim)!r})))\n",
        )
        code, out, err = json.loads(
            _ok(
                world.run(
                    "--index", str(directory), "exec", "--", *inner, cwd=parent
                )
            )
        )
        result = subprocess.CompletedProcess(words, code, out, err)
    else:
        result = world.run(*flags, *words, cwd=victim, env=env)

    assert _document(result) == (79, "use_version_not_found"), result.stderr
    assert not calls.exists(), recorded(calls, queries=True)
    assert {version for version, _ in world.started()} == {world.own}


def test_index_mirror_from_the_config_is_the_configured_index(
    world: World, image: OcxImage
) -> None:
    """The index itself cannot be reached; the mirror the user's config names for it proves."""
    project, _, calls, _ = _locked_stand_in(world, image)
    dead = "no-such-index.invalid"
    (world.home / "config.toml").write_text(
        image.config.replace(image.server.base_url, f"https://{dead}")
        + f'\n[mirrors."{dead}"]\nindex = "{image.server.base_url}"\n',
        encoding="utf-8",
    )

    result = world.run("version", cwd=project)

    assert (result.returncode, result.stdout) == (0, "0.8.3\n"), result.stderr
    assert len(recorded(calls)) == 1


def test_no_index_source_is_an_error(world: World) -> None:
    """Without a configured index there is no proof and no other way in."""
    with ocx_image(world.ocx, world.tmp / "no-index", indexed=False) as image:
        image.apply(world.ocx)
        project, _, calls, _ = _locked_stand_in(world, image)

        locked = world.run("--format", "json", "version", cwd=project)
        by_tag = world.run("--format", "json", "--use-version", "0.8.3", "version")

        for result in (locked, by_tag):
            assert _document(result) == (79, "use_version_not_found"), result.stderr
    assert not calls.exists(), recorded(calls, queries=True)


@pytest.mark.parametrize(
    ("number", "allowed"),
    [
        ("0.6.8", False),
        ("0.7.0-canary+20261224155959", True),
        ("1.0.0-rc.1", True),
    ],
    ids=["older release", "canary of the first", "later candidate with a dot"],
)
def test_lower_limit_ignores_the_suffix(
    world: World, image: OcxImage, number: str, allowed: bool
) -> None:
    """A lock below 0.7.0 is refused before any request; only the three numbers count."""
    published, calls = world.stand_in(image, number, tag="build")
    project = world.locked("app", published.digest, number, published.digest)
    image.server.requests.clear()

    if allowed:
        assert _ok(world.run("version", cwd=project)) == f"{number}\n"
        return
    result = world.run("--format", "json", "version", cwd=project)

    assert _document(result) == (78, "use_version_too_old"), result.stderr
    assert image.server.paths() == []
    assert not calls.exists()


@pytest.mark.parametrize("spelling", ["before", "after", "variable"])
@pytest.mark.parametrize("option", ["offline", "frozen"])
def test_offline_and_frozen(
    world: World, image: OcxImage, option: str, spelling: str
) -> None:
    """``--offline`` downloads nothing; ``--frozen`` downloads a locked version and looks up no tag."""
    project, _, calls, _ = _locked_stand_in(world, image)
    image.server.requests.clear()

    def run(*choice: str, form: bool = True) -> subprocess.CompletedProcess[str]:
        words = [*choice, "pull"]
        env: dict[str, str] = {}
        if spelling == "before":
            words = [f"--{option}", *words]
        elif spelling == "after":
            words = [*words, f"--{option}"]
        else:
            env = {f"OCX_{option.upper()}": "1"}
        return world.run(
            *(["--format", "json"] if form else []), *words, cwd=project, env=env
        )

    unknown = run("--use-version", "9.9.9")

    assert _document(unknown) == (81, "use_version_not_installed"), unknown.stderr
    if option == "offline":
        refused = run()

        assert _document(refused) == (81, "use_version_not_installed")
        assert image.server.paths() == []
        assert not calls.exists()
        return
    _ok(run(form=False))
    assert [version for version, _ in world.started()][-1] == "0.8.3"
    # The record of the download is proof enough for `--offline`.
    _ok(world.run("--offline", "pull", cwd=project))
    assert len(recorded(calls)) == 2


@pytest.mark.parametrize("parent", ["offline", "no project"])
def test_parent_policy_reaches_the_decision(
    world: World, image: OcxImage, parent: str
) -> None:
    """What a parent OCX forbade holds for the choice a tool's call makes."""
    project, _, calls, _ = _locked_stand_in(world, image)
    image.server.requests.clear()
    words = [str(world.ocx.binary), "--format", "json", "version"]

    if parent == "no project":
        state = encode({**default_state(), "policy": {"no_project": True}})
        result = world.run(
            *words[1:], cwd=project, env={"__OCX_ENV_STATE": state}
        )

        assert _ok(result)
        assert json.loads(result.stdout)["version"] == world.own, result.stdout
    else:
        outer = world.project("outer")
        inner = _script(
            world.tmp / "inner.py",
            # Only the state the parent passes down says offline here.
            _RUN_PY
            + "env = {k: v for k, v in os.environ.items() if k != 'OCX_OFFLINE'}\n"
            f"print(json.dumps(run({words!r}, cwd={str(project)!r}, env=env)))\n",
        )
        code, out, err = json.loads(
            _ok(world.run("--offline", "exec", "--", *inner, cwd=outer))
        )

        answer = subprocess.CompletedProcess(words, code, out, err)
        assert _document(answer) == (81, "use_version_not_installed"), err
        assert image.server.paths() == []
    assert not calls.exists()


def test_record_does_not_skip_the_checks(world: World, image: OcxImage) -> None:
    """A record that a call choice made never lets a lock name that version under another number."""
    published, _ = world.stand_in(image, "0.6.8")
    assert _ok(world.run("--use-version", "0.6.8", "version")) == "0.6.8\n"
    project = world.locked("app", "0.7.0", "0.7.0", published.digest)
    world.forget()

    result = world.run("--format", "json", "version", cwd=project)

    assert _document(result) == (65, "use_version_mismatch"), result.stderr
    assert world.started() == [(world.own, ("--format", "json", "version"))]


_LATER_VALUES = {
    "OCX_JOBS": "auto",
    "OCX_LAZY_MODE": "future",
    "OCX_UPDATE_CHECK_INTERVAL": "[[later",
    "OCX_LOG_LEVEL": "[[later",
    "OCX_PATCHES": '{"v": 9}',
}


@pytest.mark.skipif(sys.platform == "win32", reason="there is no pseudo terminal to read from")
def test_the_first_download_shows_progress(world: World, builds: Builds) -> None:
    """On a terminal the download ahead of a handover shows itself, as the download of a tool does; later calls are silent."""
    builds.image.apply(world.ocx)
    project = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)

    def on_a_terminal() -> str:
        return pty_session(
            [str(world.ocx.binary), "version"],
            [],
            cwd=project,
            env={**world.ocx.env, "TERM": "xterm-256color"},
            timeout=30,
            controlling_tty=True,
        )

    first, second = on_a_terminal(), on_a_terminal()

    assert first.rstrip().endswith(SECOND_VERSION), first
    assert "Downloading" in first and " MiB" in first, first
    assert second.strip() == SECOND_VERSION, second


@pytest.mark.parametrize("source", ["project", "variable"])
def test_a_value_of_a_later_release_reaches_the_version_it_is_for(
    world: World, image: OcxImage, source: str
) -> None:
    """The installed OCX fetches the version although it cannot read the variables set for it.

    A stand-in runs, because the second build knows no more values than the first.
    """
    project, _, calls, _ = _locked_stand_in(world, image)
    env = dict(_LATER_VALUES)
    if source == "variable":
        project = world.project("other")
        env["OCX_USE_VERSION"] = "0.8.3"
    assert not list((world.home / "packages").glob("*/*/*"))

    result = world.run("version", cwd=project, env=env)

    assert (_ok(result), result.stderr) == ("0.8.3\n", "")
    (call,) = recorded(calls)
    assert {name: call["env"].get(name) for name in _LATER_VALUES} == _LATER_VALUES
    # The same value still stops the command of a version that cannot read it.
    refused = world.run("--format", "json", "--use-version", "none", "pull", cwd=project, env=env)
    assert _document(refused) == (78, "invalid_env"), refused.stderr
    # Each one alone: a value that OCX learned to read proves nothing above and needs another text.
    for name, value in _LATER_VALUES.items():
        alone = world.run("--format", "json", "--use-version", "none", "pull", cwd=project, env={name: value})
        assert alone.returncode == 78, f"{name}={value} is readable: {alone.stdout}{alone.stderr}"
        assert name in _error(alone)["message"], alone.stdout


@pytest.mark.parametrize(
    ("name", "value"),
    [
        ("OCX_OFFLINE", "sometimes"),
        ("OCX_FROZEN", "sometimes"),
        ("OCX_NO_VERIFY", "sometimes"),
        ("OCX_MIRRORS", "[[later"),
    ],
)
def test_a_value_that_decides_trust_or_access_stops_the_download(
    world: World, image: OcxImage, name: str, value: str
) -> None:
    """What decides whom to trust or whether to use the network is never read as not set."""
    project, _, calls, _ = _locked_stand_in(world, image)
    image.server.requests.clear()

    result = world.run("--format", "json", "version", cwd=project, env={name: value})

    assert result.returncode == 78, (result.stdout, result.stderr)
    assert name in _error(result)["message"]
    assert image.server.paths() == []
    assert not calls.exists()


def test_the_config_file_is_read_whole_or_not_at_all(world: World, image: OcxImage) -> None:
    """A key of a later release does not stop the download; a value that this OCX cannot read does."""
    project, _, calls, _ = _locked_stand_in(world, image)
    sound = 'later_key = "x"\n[later_table]\nlater = 1\n'
    config = world.home / "config.toml"
    before = config.read_text(encoding="utf-8") if config.exists() else ""

    config.write_text(
        sound + before + '\n[registries."later.example"]\nindex_signature = "quorum"\n', encoding="utf-8"
    )
    image.server.requests.clear()
    refused = world.run("version", cwd=project)
    assert refused.returncode == 78, (refused.stdout, refused.stderr)
    # The value itself is not printed.
    assert "config.toml" in refused.stderr and "`enforce`" in refused.stderr, refused.stderr
    assert image.server.paths() == []
    assert not calls.exists()

    # The one place where an unknown key matters: it could take consent away.
    consent = '\n[shell.consent.namespaces]\ninclude = ["ocx.sh/a"]\nexclude = ["ocx.sh/b"]\nlater = ["c"]\n'
    config.write_text(sound + before + consent, encoding="utf-8")
    refused = world.run("version", cwd=project)
    assert refused.returncode == 78, (refused.stdout, refused.stderr)
    assert "config.toml" in refused.stderr, refused.stderr
    assert image.server.paths() == []
    assert not calls.exists()

    # Without an `exclude` only that table is left out, and the version is fetched.
    consent = consent.replace('exclude = ["ocx.sh/b"]\n', "")
    config.write_text(sound + before + consent, encoding="utf-8")
    assert _ok(world.run("version", cwd=project)) == "0.8.3\n"
    assert image.server.paths() != []


@pytest.mark.parametrize("chosen_by", ["the call", "the project"])
def test_a_config_warning_stands_once(world: World, builds: Builds, chosen_by: str) -> None:
    """The started version warns about the configuration; the installed OCX does when no version starts.

    It reads the configuration to download a version, so its own warnings would stand twice.
    """
    builds.image.apply(world.ocx)
    cache = world.tmp / "cache"
    cache.write_text("no directory", encoding="utf-8")
    config = world.home / "config.toml"
    before = config.read_text(encoding="utf-8") if config.exists() else ""
    config.write_text(
        f'{before}\n[facts]\n"Bad-Name" = "x"\n\n[cache]\ndir = {json.dumps(str(cache))}\n', encoding="utf-8"
    )
    plain = world.project("plain")
    records, newer = world.home / "state" / "ocx", builds.newer.digest.replace(":", "-")
    installed, both = [world.own], [world.own, SECOND_VERSION]
    if chosen_by == "the call":
        world.stand_in(builds.image, "0.8.0")
        runs = [
            ("unknown", plain, ["--use-version", "9.9.9"], 79, installed),
            ("downloaded and not started", plain, ["--use-version", "0.8.0"], 78, installed),
            ("downloaded", plain, ["--use-version", SECOND_VERSION], 0, both),
        ]
    else:
        world.stand_in(builds.image, "0.6.8")
        old = world.project("old", use_version="0.6.8")
        locked = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
        runs = [
            ("no other version", plain, [], 0, installed),
            ("downloaded and too old", old, [], 78, installed),
            ("downloaded", locked, [], 0, both),
            ("in the store", locked, [], 0, both),
        ]

    for what, project, choice, code, started in runs:
        world.forget()
        assert any(records.glob(f"{newer}*")) == (what == "in the store"), what

        # No OCX starts another one at this depth.
        env = {"__OCX_LAUNCHER_DEPTH": "32"} if what == "downloaded and not started" else {}
        result = world.run(*choice, "pull", cwd=project, env={"CI": "[[later", **env})

        assert result.returncode == code, (what, result.stdout, result.stderr)
        assert [version for version, _ in world.started()] == started, what
        for line in (
            "[facts] name `Bad-Name` is invalid",
            f"blob cache '{cache}' is not used",
            "environment variable 'CI' has an invalid value",
        ):
            assert (result.stdout + result.stderr).count(line) == 1, (what, line, result.stderr)


def _use_cache(ocx: OcxRunner, cache: Path, keys: str = "") -> None:
    """Appends ``cache`` to the ``config.toml`` of this home, with ``keys`` in its table."""
    with (ocx.ocx_home / "config.toml").open("a", encoding="utf-8") as config:
        config.write(f"\n[cache]\ndir = {json.dumps(str(cache))}\n{keys}")


def test_the_download_of_a_version_never_prunes_the_cache(world: World, image: OcxImage) -> None:
    """Nothing prints or waits ahead of a start; the next install prunes."""
    project, _, calls, _ = _locked_stand_in(world, image)
    cache = world.tmp / "cache"
    old = write_entry(cache, "old", 100, age_days=40)
    mark = (cache / MARK).read_bytes()
    _use_cache(world.ocx, cache, 'max_age = "30 days"\nprune_interval = "always"\n')

    result = world.run("version", cwd=project)

    assert (_ok(result), result.stderr) == ("0.8.3\n", "")
    assert len(recorded(calls)) == 1
    assert len(blob_data_files(cache)) > 1, "the download is in the cache"
    assert old.is_dir()
    assert (cache / MARK).read_bytes() == mark

    world.stand_in(image, "0.8.4")
    world.setup("package", "install", image.ref("0.8.4"))
    assert not old.exists(), "the same limits remove it after an install"


def test_a_read_only_cache_serves_the_download(world: World, image: OcxImage) -> None:
    """The version comes from the cache, and no byte or time in it changes."""
    project, published, calls, _ = _locked_stand_in(world, image)
    cache = world.tmp / "cache"
    _use_cache(world.ocx, cache)
    _ok(world.run("version", cwd=project))
    for data in blob_data_files(cache):
        set_age(data, 40)
    before = snapshot(cache)
    delete_manifest(world.ocx.registry, image.repository, published.digest)
    home = world.tmp / "reader"
    home.mkdir()
    reader = OcxRunner(world.ocx.binary, home, world.ocx.registry)
    image.apply(reader)
    reader.env["OCX_CEILING_PATH"] = world.ocx.env["OCX_CEILING_PATH"]

    def start() -> subprocess.CompletedProcess[str]:
        return dataclasses.replace(world, ocx=reader).run("version", cwd=project)

    assert start().returncode == 79, "the registry does not have it any more"
    _use_cache(reader, cache, "read_only = true\n")
    result = start()

    assert (_ok(result), result.stderr) == ("0.8.3\n", "")
    assert len(recorded(calls)) == 2
    assert snapshot(cache) == before


def test_a_wrong_cache_limit_does_not_stop_the_download(world: World, image: OcxImage) -> None:
    """Only a prune needs the limits, so a later form of them does not make the file unreadable."""
    project, _, calls, _ = _locked_stand_in(world, image)
    keys = "".join(f'{key} = "[[later"\n' for key in ("max_age", "max_size", "prune_interval"))
    _use_cache(world.ocx, world.tmp / "cache", keys)

    result = world.run("version", cwd=project)

    assert (_ok(result), result.stderr) == ("0.8.3\n", "")
    assert len(recorded(calls)) == 1


def test_a_later_value_of_read_only_stops_the_download(world: World, image: OcxImage) -> None:
    """It decides whether the download may write, so it is never read as not set."""
    project, _, calls, _ = _locked_stand_in(world, image)
    _use_cache(world.ocx, world.tmp / "cache", 'read_only = "later"\n')
    image.server.requests.clear()

    result = world.run("version", cwd=project)

    assert result.returncode == 78, (result.stdout, result.stderr)
    written = (world.ocx.ocx_home / "config.toml").read_text(encoding="utf-8")
    line = written.splitlines().index('read_only = "later"') + 1
    assert f"config.toml: line {line}" in result.stderr, result.stderr
    assert image.server.paths() == []
    assert not calls.exists()


def test_a_prune_leaves_the_chosen_version_startable(world: World, image: OcxImage) -> None:
    """The cache only holds what a home can fetch again; a version that is installed does not need it."""
    project, _, calls, _ = _locked_stand_in(world, image)
    cache = world.tmp / "cache"
    _use_cache(world.ocx, cache)
    _ok(world.run("version", cwd=project))
    assert blob_data_files(cache)

    world.setup("cache", "prune", "--max-size", "1 B")
    assert blob_data_files(cache) == []

    _ok(world.run("--offline", "version", cwd=project))
    assert len(recorded(calls)) == 2
    home = world.tmp / "empty"
    home.mkdir()
    empty = OcxRunner(world.ocx.binary, home, world.ocx.registry)
    image.apply(empty)
    empty.env["OCX_CEILING_PATH"] = world.ocx.env["OCX_CEILING_PATH"]
    _use_cache(empty, cache)
    refused = dataclasses.replace(world, ocx=empty).run("--offline", "--format", "json", "version", cwd=project)
    assert _document(refused) == (81, "use_version_not_installed"), refused.stderr


def test_a_value_the_download_cannot_use_names_the_way_out(world: World, image: OcxImage) -> None:
    """The error of a variable or a config file says what chose the version that it was read for."""
    project, _, calls, _ = _locked_stand_in(world, image)
    lock = str(project / "ocx.lock")
    config = world.home / "config.toml"
    before = config.read_text(encoding="utf-8") if config.exists() else ""

    def refused(*args: str, env: Mapping[str, str] | None = None) -> str:
        result = world.run("--format", "json", *args, "version", cwd=project, env=env)
        assert _document(result) == (78, _error(result)["detail"]), result.stderr
        return _error(result)["message"]

    variable = refused(env={"OCX_FROZEN": "sometimes"})
    assert "OCX_FROZEN" in variable and lock in variable, variable
    assert variable.count("OCX_USE_VERSION=none runs the installed OCX instead") == 1, variable
    config.write_text(before + '\n[registries."later.example"]\nindex_signature = "quorum"\n', encoding="utf-8")
    file = refused()
    assert "config.toml" in file and lock in file, file
    assert file.count("OCX_USE_VERSION=none runs the installed OCX instead") == 1, file
    typed = refused("--use-version", "0.8.4")
    assert typed.count("--use-version none runs the installed OCX instead") == 1, typed
    assert "OCX_USE_VERSION" not in typed, typed
    assert not calls.exists()


def test_a_later_authentication_type_asks_for_the_version_without_credentials(
    world: World, image: OcxImage
) -> None:
    """The one value about access that does not stop the download: it can only lose a credential."""
    project, _, calls, _ = _locked_stand_in(world, image)
    slug = re.sub(r"[^A-Za-z0-9]", "_", world.ocx.registry)

    result = world.run("version", cwd=project, env={f"OCX_AUTH_{slug}_TYPE": "later"})

    assert _ok(result) == "0.8.3\n"
    assert "falling back to anonymous" in result.stderr, result.stderr
    assert len(recorded(calls)) == 1


def _stored_config(world: World, unique_repo: str, body: str, requires: str | None) -> str:
    """Stores a required managed config with ``body`` and ``requires.ocx``; returns its reference."""
    ref = f"{world.ocx.registry}/{unique_repo}_config:1.0.0"
    documents.push_config_v2(world.ocx, ref, body, world.tmp / "config")
    write_home_config(world.ocx, f'[managed]\nsource = "{ref}"\nrequired = true\n')
    world.setup("config", "update")
    if requires is None:
        return ref
    # `config update` offers no document the installed OCX is too old for, so the stored one is swapped.
    chain = world.home / "state" / "config-chain"
    pointer = chain / "current.toml"
    text = pointer.read_bytes().decode("utf-8")
    old = tomllib.loads(text)["config_layer"][-1]["config_digest"]
    stored = (chain / "documents" / f"{old.replace(':', '-')}.toml").read_bytes()
    stored = f'requires = {{ ocx = "{requires}" }}\n'.encode() + stored
    new = documents.digest_of(stored)
    (chain / "documents" / f"{new.replace(':', '-')}.toml").write_bytes(stored)
    pointer.write_bytes(text.replace(old, new).encode())
    return ref


@pytest.mark.parametrize(
    ("requires", "code"),
    [(None, 75), (f">={SECOND_VERSION}", 0), (">=99.0.0", 82)],
    ids=["no requirement", "the version meets it", "the version does not meet it"],
)
def test_required_config_does_not_block_the_download(
    world: World, builds: Builds, unique_repo: str, requires: str | None, code: int
) -> None:
    """A managed config the installed OCX is too old for still lets it fetch the project's version.

    Nothing of such a config is used, its mirror included: that one leads nowhere, and stops the
    download when the config applies.
    """
    project = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
    mirror = f'[mirrors."{world.ocx.registry}"]\nregistry = "https://127.0.0.1:1"\n'
    _stored_config(world, unique_repo, mirror, requires)
    builds.image.apply(world.ocx)

    result = world.run(
        "--format", "json", "pull", cwd=project, env={"OCX_NO_CONFIG_REFRESH": "1"}
    )

    assert result.returncode == code, (result.stdout, result.stderr)
    if code == 82:
        assert _error(result)["detail"] == "config_requires_newer_ocx"
    started = [world.own] if requires is None else [world.own, SECOND_VERSION]
    assert [version for version, _ in world.started()] == started


def test_a_failed_download_names_the_config_it_did_without(
    world: World, builds: Builds, unique_repo: str
) -> None:
    """A mirror or a trust rule in the managed config could be what the download lacked."""
    project = world.project("app")
    ref = _stored_config(world, unique_repo, "", ">=99.0.0")
    builds.image.apply(world.ocx)

    result = world.run(
        "--format", "json", "--use-version", "9.9.9", "pull",
        cwd=project, env={"OCX_NO_CONFIG_REFRESH": "1"},
    )  # fmt: skip

    assert _document(result) == (79, "tag_not_found"), result.stderr
    message = _error(result)["message"]
    assert message.count("the managed configuration was left out") == 1, message
    assert ref in message and "requires ocx >=99.0.0" in message, message


# ---------------------------------------------------------------------------
# The publisher check
# ---------------------------------------------------------------------------

_KEY_PASSWORD = "test"
# A key signature needs no Sigstore service; anything that asks one fails instead of passing.
_NO_SIGSTORE = {
    "HTTPS_PROXY": "http://127.0.0.1:9",
    "https_proxy": "http://127.0.0.1:9",
    "NO_PROXY": "127.0.0.1,localhost",
    "no_proxy": "127.0.0.1,localhost",
}


@dataclasses.dataclass(frozen=True)
class Signer:
    key: Path
    entry: dict[str, str]
    """The entry of a publisher list that names this key."""


def _signer(directory: Path) -> Signer:
    directory.mkdir(parents=True)
    made = cosign.run(
        directory, "generate-key-pair", env={"COSIGN_PASSWORD": _KEY_PASSWORD}
    )
    assert made.returncode == 0, made.stderr
    public = (directory / "cosign.pub").read_text(encoding="utf-8")
    return Signer(directory / "cosign.key", {"kind": "key", "key_pem": public})


def _signed(
    world: World, image: OcxImage, version: str, signer: Signer
) -> tuple[Published, Path]:
    published, calls = world.stand_in(image, version)
    result = run_limited(
        [
            world.ocx.binary,
            "package",
            "sign",
            "--platform",
            current_platform(),
            "--key",
            signer.key,
            f"{image.registry}/{image.repository}:{version}",
        ],
        env=world.ocx.env
        | _NO_SIGSTORE
        | {"OCX_HOME": str(world.tmp / "signer-home"), "OCX_KEY_PASSWORD": _KEY_PASSWORD},
        cwd=world.tmp,
    )
    assert result.returncode == 0, result.stderr
    return published, calls


@pytest.mark.parametrize(
    "saved", [False, True], ids=["fresh home", "home with a saved list"]
)
def test_publisher_check_applies(world: World, image: OcxImage, saved: bool) -> None:
    """A version signed by someone the index does not list is refused; a listed signer's runs."""
    listed, other = _signer(world.tmp / "a"), _signer(world.tmp / "b")
    world.ocx.env.update(_NO_SIGSTORE)
    image.publishers = [listed.entry]
    if saved:
        _signed(world, image, "0.8.2", listed)
        world.setup("package", "install", image.ref("0.8.2"))
    _, calls = _signed(world, image, "0.8.3", other)
    _signed(world, image, "0.8.4", listed)

    refused = world.run("--format", "json", "--use-version", "0.8.3", "version")

    assert _document(refused) == (77, "publisher_mismatch"), refused.stderr
    assert not calls.exists()
    assert _ok(world.run("--use-version", "0.8.4", "version")) == "0.8.4\n"


def test_a_locked_version_is_checked(world: World, image: OcxImage) -> None:
    """A version the lock names is refused like one by tag when no listed signer signed it."""
    listed, other = _signer(world.tmp / "a"), _signer(world.tmp / "b")
    world.ocx.env.update(_NO_SIGSTORE)
    image.publishers = [listed.entry]
    published, calls = _signed(world, image, "0.8.3", other)
    project = world.locked("app", "0.8.3", "0.8.3", published.digest)

    refused = world.run("--format", "json", "version", cwd=project)

    assert _document(refused) == (77, "publisher_mismatch"), refused.stderr
    assert not calls.exists()


def test_required_signatures_refuse_a_version_without_listed_signers(
    world: World, image: OcxImage
) -> None:
    published, calls = world.stand_in(image, "0.8.3")
    project = world.locked("app", "0.8.3", "0.8.3", published.digest)
    config = world.home / "config.toml"
    table = f'[registries."{image.namespace}"]\n'
    text = config.read_text(encoding="utf-8")
    assert table in text
    config.write_text(
        text.replace(table, f'{table}signatures = "required"\n'), encoding="utf-8"
    )

    refused = world.run("--format", "json", "version", cwd=project)

    assert _document(refused) == (81, "publishers_required"), refused.stderr
    assert not calls.exists()


def test_swapped_publisher_list_is_refused(world: World, image: OcxImage) -> None:
    """A replaced publisher list does not pass, and an added publisher never reaches the saved list."""
    listed, added = _signer(world.tmp / "a"), _signer(world.tmp / "b")
    world.ocx.env.update(_NO_SIGSTORE)
    image.publishers = [listed.entry]
    _signed(world, image, "0.8.2", listed)
    world.setup("package", "install", image.ref("0.8.2"))
    image.publishers = [added.entry]
    swapped, calls = _signed(world, image, "0.8.3", added)
    words = ["--format", "json", "--use-version", "0.8.3", "version"]

    replaced = world.run(*words)
    image.publishers = [listed.entry, added.entry]
    _signed(world, image, "0.8.4", listed)
    passed = world.run("--use-version", "0.8.4", "version")
    image.publishers = [added.entry]
    image.move("0.8.3", swapped)
    after = world.run(*words)

    assert _document(replaced) == (77, "publisher_mismatch"), replaced.stderr
    assert _ok(passed) == "0.8.4\n"
    assert _document(after) == (77, "publisher_mismatch"), after.stderr
    assert not calls.exists()


def test_frozen_leaves_local_tags_unchanged(world: World, image: OcxImage) -> None:
    """``--frozen`` moves no local tag, also when it downloads the locked version."""
    world.stand_in(image, "0.8.2", also=["0.8"])
    world.setup("index", "update", image.identifier)
    published, calls = world.stand_in(image, "0.8.3", also=["0.8"])
    project = world.locked("app", "0.8", "0.8.3", published.digest)

    def tags() -> dict[str, bytes]:
        return {
            str(path): path.read_bytes()
            for path in (world.home / "index").glob("*/p/**/*.json")
            if "o" not in path.parts
        }

    before = tags()
    assert any(image.repository in name for name in before), sorted(before)

    _ok(world.run("--frozen", "pull", cwd=project))

    assert len(recorded(calls)) == 1
    assert tags() == before


# The credential helper as a native program, for Windows: no answer, exit 1.
_HELPER_RS = r"""
fn main() {
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    std::process::exit(1);
}
"""


def test_credential_helper_does_not_download_again(
    world: World, image: OcxImage, unique_repo: str
) -> None:
    """A helper that is itself a tool of the project cannot start a chain of downloads.

    The helper's launcher runs ``ocx`` below the download that asked it, where the version is
    still missing. That inner call has to stop instead of downloading it again.
    """
    name = "docker-credential-test"
    if sys.platform == "win32":
        program = compile_native("docker-credential-test", _HELPER_RS)
        image.publish("1.0.0", {f"bin/{name}.exe": program}, repository=unique_repo, bin_scan=True)
        helper = f"{world.ocx.registry}/{unique_repo}:1.0.0"
    else:
        helper = make_package(
            world.ocx,
            unique_repo,
            "1.0.0",
            world.tmp,
            bins=[name],
            bin_scripts={name: "#!/bin/sh\ncat >/dev/null\nexit 1\n"},
        ).fq
    published, _ = world.stand_in(image, "0.8.3")
    project = world.locked(
        "app", "0.8.3", "0.8.3", published.digest, tools={"helper": helper}, pull=True
    )
    docker = world.tmp / "docker"
    docker.mkdir()
    (docker / "config.json").write_text(
        json.dumps({"credHelpers": {world.ocx.registry: "test"}}), encoding="utf-8"
    )
    launchers = shell_bin(toolchain_home(project))
    assert (launchers / (name + (".exe" if sys.platform == "win32" else ""))).is_file()
    env = {
        "DOCKER_CONFIG": str(docker),
        "OCX_BINARY_PIN": str(world.ocx.binary),
        "PATH": f"{launchers}{os.pathsep}{world.ocx.env['PATH']}",
    }

    result = world.run("version", cwd=project, env=env)

    assert (result.returncode, result.stdout) == (0, "0.8.3\n"), result.stderr
    starts = world.started()
    inner = starts[1:-1]
    assert [starts[0], starts[-1]] == [
        (world.own, ("version",)),
        ("0.8.3", ("version",)),
    ]
    # A download asks once for each connection to the registry; a chain would not stop at four.
    assert 1 <= len(inner) <= 4, starts
    assert all(version == world.own and words[0] == "--project" for version, words in inner)


# ---------------------------------------------------------------------------
# Every refusal
# ---------------------------------------------------------------------------


@dataclasses.dataclass
class Refusal:
    args: list[str]
    code: int
    slug: str
    mentions: list[str] = dataclasses.field(default_factory=list)
    cwd: Path | None = None
    env: dict[str, str] = dataclasses.field(default_factory=dict)


_REFUSALS = [
    "flag without a value",
    "flag with an empty value",
    "flag twice",
    "flag with bad grammar",
    "version beside self",
    "version beside --global",
    "--global update --self",
    "update --self without the key",
    "digest of one platform",
    "stale self table",
    "lock names another number",
    "program cannot be started",
    "program of the flag cannot be started",
    "no home directory",
    "no home directory for the flag",
    "variable with bad grammar",
    "value none in ocx.toml",
    "key in the global file",
    "damaged project file",
    "version below the lower limit",
    "depth reached",
    "depth unreadable",
    "unknown tag",
    "digest of nothing published",
    "not installed under --offline",
    "unknown tag under --frozen",
    "unknown tag from the variable under --frozen",
    "publisher check",
    "no build for this platform",
]


_STOPPED_BY_A_CHOICE = {
    "lock names another number",
    "program cannot be started",
    "no home directory",
    "version below the lower limit",
    "depth reached",
    "depth unreadable",
    "not installed under --offline",
    "unknown tag from the variable under --frozen",
}
"""The rows where a project or the variable chose a version that cannot run the command."""
_STOPPED_BY_THE_FLAG = {
    "digest of one platform",
    "program of the flag cannot be started",
    "no home directory for the flag",
    "unknown tag",
    "digest of nothing published",
    "unknown tag under --frozen",
    "publisher check",
    "no build for this platform",
}
"""The same for ``--use-version``, which beats the variable, so the variable is no way out there."""


def _refusal(row: str, world: World, image: OcxImage) -> Refusal:
    """Sets up what ``row`` needs and says what the refusal must be."""
    usage = "invalid_command_line"
    choose = ["--use-version", "0.8.3"]
    match row:
        case "flag without a value":
            return Refusal(["--use-version"], 64, usage, ["--use-version"])
        case "flag with an empty value":
            return Refusal(["--use-version", "", "version"], 64, usage, ["--use-version"])
        case "flag twice":
            return Refusal([*choose, *choose, "version"], 64, usage, ["--use-version"])
        case "flag with bad grammar":
            return Refusal(["--use-version", "latest!", "version"], 64, "invalid_version_spec")
        case "version beside self":
            return Refusal([*choose, "self", "update", "--check"], 64, "use_version_not_applicable")
        case "version beside --global":
            return Refusal([*choose, "--global", "pull"], 64, "use_version_not_applicable")
        case "--global update --self":
            return Refusal(["--global", "update", "--self"], 64, "use_version_not_applicable")
        case "update --self without the key":
            project = world.project("app")
            return Refusal(
                ["update", "--self"], 64, "use_version_not_declared",
                [str(project / "ocx.toml")], project,
            )  # fmt: skip
        case "digest of one platform":
            published, _ = world.stand_in(image, "0.8.3")
            return Refusal(
                ["--use-version", published.leaf, "version"], 65, "use_version_single_platform"
            )
        case "stale self table":
            # The tag stands for the own number, so the installed OCX is the version that reads the lock.
            world.stand_in(image, world.own, tag="0.9")
            project = world.project(
                "app", use_version="0.9", lock_self=self_table("0.8", "0.8.3", _OTHER_DIGEST)
            )
            return Refusal(["pull"], 65, "lock_stale", cwd=project)
        case "lock names another number":
            published, _ = world.stand_in(image, "0.8.3")
            project = world.locked("app", "0.8.3", "0.8.4", published.digest)
            return Refusal(["version"], 65, "use_version_mismatch", cwd=project)
        case "program cannot be started":
            project, _, _, program = _locked_stand_in(world, image, install=True)
            break_program(program, "damaged")
            return Refusal(
                ["version"], 74, "use_version_start_failed",
                [f"{project}{os.sep}ocx.", "0.8.3"], project,
            )  # fmt: skip
        case "program of the flag cannot be started":
            published, _ = world.stand_in(image, "0.8.3")
            break_program(world.install(image, published, "0.8.3"), "damaged")
            return Refusal(
                ["--use-version", published.digest, "version"], 74, "use_version_start_failed",
                ["--use-version", "0.8.3"],
            )  # fmt: skip
        case "no home directory" | "no home directory for the flag":
            homeless = {"OCX_HOME": "", "__OCX_TESTING_NO_HOME": "1"}
            if row == "no home directory":
                args, homeless["OCX_USE_VERSION"] = ["version"], "0.8.3"
            else:
                args = [*choose, "version"]
            return Refusal(
                args, 78, "use_version_no_home",
                ["OCX_HOME", "OCX_USE_VERSION" if row == "no home directory" else "--use-version"],
                env=homeless,
            )  # fmt: skip
        case "variable with bad grammar":
            return Refusal(
                ["pull"], 78, "invalid_env", ["OCX_USE_VERSION"],
                world.project("app"), {"OCX_USE_VERSION": "latest!"},
            )  # fmt: skip
        case "value none in ocx.toml":
            project = world.project("app", use_version="none")
            return Refusal(
                ["pull"], 78, "use_version_invalid", [str(project / "ocx.toml")], project
            )
        case "key in the global file":
            manifest = world.home / "ocx.toml"
            manifest.write_text('use-version = "0.8.3"\n[tools]\n', encoding="utf-8")
            return Refusal(
                ["--global", "pull"], 78, "use_version_invalid", [str(manifest), "ocx self update"]
            )
        case "damaged project file":
            project = world.project("app")
            manifest = project / "ocx.toml"
            manifest.write_text(
                _merge_conflict('use-version = "0.8.3"\n', 'use-version = "0.8.4"\n')
                + manifest.read_text(encoding="utf-8"),
                encoding="utf-8",
            )
            return Refusal(["pull"], 78, "use_version_unreadable", [str(manifest)], project)
        case "version below the lower limit":
            project = world.locked("app", "0.6.8", "0.6.8", _OTHER_DIGEST)
            return Refusal(
                ["version"], 78, "use_version_too_old",
                [f"{project}{os.sep}ocx.", "0.6.8"], project,
            )  # fmt: skip
        case "depth reached" | "depth unreadable":
            project, _, _, _ = _locked_stand_in(world, image, install=True)
            depth = "32" if row == "depth reached" else "many"
            return Refusal(
                ["version"], 78, "use_version_loop",
                [f"{project}{os.sep}ocx.", world.own, "0.8.3"], project,
                {"__OCX_LAUNCHER_DEPTH": depth},
            )  # fmt: skip
        case "unknown tag":
            world.stand_in(image, "0.8.3")
            return Refusal(["--use-version", "9.9.9", "version"], 79, "tag_not_found")
        case "digest of nothing published":
            world.stand_in(image, "0.8.3")
            return Refusal(
                ["--use-version", _OTHER_DIGEST, "version"], 79, "use_version_not_found"
            )
        case "not installed under --offline":
            project, _, _, _ = _locked_stand_in(world, image)
            return Refusal(
                ["--offline", "version"], 81, "use_version_not_installed",
                [f"{project}{os.sep}ocx.", "0.8.3"], project,
            )  # fmt: skip
        case "unknown tag under --frozen":
            return Refusal(
                ["--frozen", "--use-version", "9.9.9", "version"], 81,
                "use_version_not_installed", ["--use-version", "9.9.9"],
            )  # fmt: skip
        case "unknown tag from the variable under --frozen":
            return Refusal(
                ["--frozen", "version"], 81, "use_version_not_installed",
                ["OCX_USE_VERSION", "9.9.9"], env={"OCX_USE_VERSION": "9.9.9"},
            )  # fmt: skip
        case "publisher check":
            world.ocx.env.update(_NO_SIGSTORE)
            image.publishers = [_signer(world.tmp / "key").entry]
            world.stand_in(image, "0.8.3")
            return Refusal([*choose, "version"], 79, "no_signatures_found")
        case "no build for this platform":
            published, _ = world.stand_in(image, "0.8.3")
            body = json.loads(published.body)
            # A platform no test host is.
            body["manifests"][0]["platform"] = {"os": "windows", "architecture": "arm64"}
            raw = json.dumps(body).encode()
            digest = f"sha256:{hashlib.sha256(raw).hexdigest()}"
            image.move("0.8.9", dataclasses.replace(published, digest=digest, body=raw))
            return Refusal(["--use-version", "0.8.9", "version"], 79, "package_not_found")
    raise AssertionError(row)


def test_a_very_long_text_is_not_printed_in_full(world: World) -> None:
    """A project file of a stranger can hold any amount of text."""
    project = world.project("app", use_version="0.8" + "!" * (1 << 20))

    result = world.run("--format", "json", "pull", cwd=project)

    assert _document(result) == (78, "use_version_invalid"), result.stderr
    message = _error(result)["message"]
    assert len(message) < 2000, len(message)
    assert str(project / "ocx.toml") in message and "0.8!!!" in message, message


def test_a_version_that_cannot_start_does_not_keep_a_consent(world: World, image: OcxImage) -> None:
    """The project's version stops ``shell revoke`` too, and the message names the way around it."""
    project, _, _, _ = _locked_stand_in(world, image)
    world.setup("--project", str(project / "ocx.toml"), "shell", "allow")
    stamps = world.home / "state" / "projects"
    assert len(list(stamps.glob("*/consent.json"))) == 1

    stopped = world.run("--offline", "shell", "revoke", cwd=project)

    assert stopped.returncode == 81, (stopped.stdout, stopped.stderr)
    assert stopped.stderr.count("OCX_USE_VERSION=none") == 1, stopped.stderr
    assert len(list(stamps.glob("*/consent.json"))) == 1

    way_out = world.run("--offline", "shell", "revoke", cwd=project, env={"OCX_USE_VERSION": "none"})

    assert way_out.returncode == 0, way_out.stderr
    assert not list(stamps.glob("*/consent.json"))


@pytest.mark.parametrize("row", _REFUSALS)
def test_use_version_error_table(world: World, image: OcxImage, row: str) -> None:
    """Every refusal of the deciding OCX, once as text and once as the error document.

    Exit 74, 78 and 81 name where the choice came from, and the version where there is one; for a
    project choice that is a file of the project. The refusal of ``ocx update --self`` without the
    key is not here yet.
    """
    refusal = _refusal(row, world, image)
    plain = world.run(*refusal.args, cwd=refusal.cwd, env=refusal.env)
    document = world.run(
        "--format", "json", *refusal.args, cwd=refusal.cwd, env=refusal.env
    )

    assert (plain.returncode, plain.stdout) == (refusal.code, ""), plain.stderr
    lines = [line for line in plain.stderr.splitlines() if line.startswith("error:")]
    assert len(lines) == 1, plain.stderr
    assert _document(document) == (refusal.code, refusal.slug), document.stderr
    ways_out = (int(row in _STOPPED_BY_A_CHOICE), int(row in _STOPPED_BY_THE_FLAG))
    for message in (plain.stderr, _error(document)["message"]):
        assert all(mention in message for mention in refusal.mentions), message
        found = (message.count("OCX_USE_VERSION=none"), message.count("--use-version none"))
        assert found == ways_out, message
        # The wording of a flag nobody knows would pass the exit code and the slug.
        assert "unexpected argument" not in message, message
    assert {version for version, _ in world.started()} == {world.own}


def test_time_of_a_handover(
    world: World,
    builds: Builds,
    newer_program: Path,
    record_property: Callable[[str, object], None],
) -> None:
    """Writes the median time of ``ocx version`` with and without a handover into the test report.

    A person judges the numbers against the budget, so nothing is asserted about them.
    """
    project = world.locked("app", SECOND_VERSION, SECOND_VERSION, builds.newer.digest)
    cases = {
        "with_handover": ({}, SECOND_VERSION),
        "without_handover": ({"OCX_USE_VERSION": "none"}, world.own),
    }
    seconds: dict[str, list[float]] = {name: [] for name in cases}

    for _, (name, (env, version)) in itertools.product(range(50), cases.items()):
        started = time.perf_counter()
        result = run_limited(
            [world.ocx.binary, "--offline", "version"],
            env={**world.ocx.env, **env},
            cwd=project,
        )
        seconds[name].append(time.perf_counter() - started)
        assert (result.returncode, result.stdout) == (0, f"{version}\n"), result.stderr

    for name, values in seconds.items():
        record_property(f"{name}_median_ms", round(statistics.median(values) * 1000, 2))
