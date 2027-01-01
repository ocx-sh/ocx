# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""What the commands that write ``ocx.lock`` put into ``[self]``, and who reads it.

Expected values come from ``adr_ocx_version_selection.md``.
"""

from __future__ import annotations

import dataclasses
import json
import os
import re
import subprocess
import sys
import tomllib
from collections.abc import Callable, Iterator, Mapping
from pathlib import Path

import pytest

from src.cache_fixtures import write_entry
from src.helpers import make_package
from src.registry import delete_manifest
from src.runner import OcxRunner, PackageInfo
from src.shell_matrix import pty_session
from src.use_version import (
    SECOND_VERSION,
    OcxImage,
    Published,
    SecondBuild,
    StartLog,
    behind_starter,
    install_version,
    ocx_image,
    program_files,
    run_limited,
    self_table,
    write_project,
    write_record,
    write_stand_in,
)

pytestmark = [
    pytest.mark.command("lock", "add", "remove", "update", "upgrade", "pull", "exec"),
    pytest.mark.requires_testing_build,
]

_PYTHON = os.path.realpath(sys.executable)
_OTHER_DIGEST = "sha256:" + "b" * 64
_KEY = "0.9"
_OLD_SELF = self_table("0.8", "0.8.3", _OTHER_DIGEST)


# ---------------------------------------------------------------------------
# Means
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class Newer:
    """The second build, published twice: two digests of one version."""

    image: OcxImage
    tagged: Published
    """What the tag ``0.9`` stands for."""
    kept: Published
    """Another publication, which only a lock can name."""


@pytest.fixture(scope="module")
def newer(
    ocx_binary: Path,
    registry: str,
    second_build: SecondBuild,
    tmp_path_factory: pytest.TempPathFactory,
) -> Iterator[Newer]:
    work = tmp_path_factory.mktemp("newer")
    publisher = OcxRunner(ocx_binary, work / "home", registry)
    with ocx_image(publisher, work / "image") as offered:
        files = program_files(second_build.program)
        kept = offered.publish(SECOND_VERSION, files)
        yield Newer(offered, offered.publish(_KEY, files), kept)


@dataclasses.dataclass
class Project:
    ocx: OcxRunner
    directory: Path

    def run(
        self, *args: str, env: Mapping[str, str] | None = None
    ) -> subprocess.CompletedProcess[str]:
        return run_limited(
            [self.ocx.binary, *args],
            env={**self.ocx.env, **(env or {})},
            cwd=self.directory,
        )

    def files(self) -> tuple[bytes, bytes | None]:
        lock = self.directory / "ocx.lock"
        return (
            (self.directory / "ocx.toml").read_bytes(),
            lock.read_bytes() if lock.exists() else None,
        )

    def lock(self) -> dict:
        return tomllib.loads((self.directory / "ocx.lock").read_text(encoding="utf-8"))

    def bindings(self) -> list[str]:
        return [tool["name"] for tool in self.lock()["tool"]]


def _project(
    ocx: OcxRunner,
    directory: Path,
    tools: Mapping[str, PackageInfo],
    *,
    key: str | None = _KEY,
    lock_self: str | None = None,
) -> Project:
    """A locked project; the key and the table are written by hand, so they may disagree."""
    body = "[tools]\n" + "".join(
        f'{name} = "{tool.fq}"\n' for name, tool in tools.items()
    )
    write_project(ocx, directory, use_version=key, lock_self=lock_self, body=body)
    return Project(ocx, directory)


def _detail(result: subprocess.CompletedProcess[str]) -> str:
    """The slug of a refused ``--format json`` run."""
    try:
        return json.loads(result.stdout)["error"]["detail"]
    except ValueError, KeyError:
        pytest.fail(
            f"no error document (exit {result.returncode})\n{result.stdout}\n{result.stderr}"
        )


def _ok(result: subprocess.CompletedProcess[str]) -> None:
    assert result.returncode == 0, (result.returncode, result.stdout, result.stderr)


def _written(published: Published) -> dict[str, str]:
    """``[self]`` for the key, with the second build's number."""
    return {"declared": _KEY, "version": SECOND_VERSION, "digest": published.digest}


@pytest.fixture()
def offered(ocx: OcxRunner, tmp_path: Path, newer: Newer) -> Newer:
    # No project above the test's own directory may take part.
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    newer.image.apply(ocx)
    return newer


@pytest.fixture()
def tools(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> dict[str, PackageInfo]:
    return {
        name: make_package(
            ocx, f"{unique_repo}_{name}", "1.0.0", tmp_path / name, cascade=False
        )
        for name in ("first", "second", "third")
    }


def _install_first(ocx: OcxRunner, image: OcxImage, held: Published) -> None:
    """Installs what the lock holds in a process of its own, ahead of the command line under test.

    Unpacking the second build is most of the work in these tests, and on a busy machine one of them
    can use up the limit of a process. The command line under test shares its limit with none, or
    with the version that it moves to.
    """
    install_version(ocx, image.ref(held.digest))


def _two(tools: Mapping[str, PackageInfo]) -> dict[str, PackageInfo]:
    return {name: tools[name] for name in ("first", "second")}


# Each command line that writes the lock, on a project that declares ``first`` and ``second``.
_Line = Callable[[Mapping[str, PackageInfo]], list[str]]
_WRITERS: dict[str, _Line] = {
    "lock": lambda tools: ["lock"],
    "update": lambda tools: ["update"],
    "update name": lambda tools: ["update", "first"],
    "update group": lambda tools: ["update", "-g", "default"],
    "upgrade": lambda tools: ["upgrade"],
    "upgrade self": lambda tools: ["upgrade", "--self"],
    "add": lambda tools: ["add", tools["third"].fq],
    "add again": lambda tools: ["add", f"first={tools['first'].fq}"],
    "remove": lambda tools: ["remove", "second"],
    "update self": lambda tools: ["update", "--self"],
    "update self name": lambda tools: ["update", "--self", "first"],
    "update no self": lambda tools: ["update", "--no-self"],
}

# The command lines that move the OCX version to what the tag of the key stands for now.
_MOVING = ("update", "update self", "update self name")


def _newer_release(ocx: OcxRunner, tool: PackageInfo, tmp_path: Path) -> None:
    """Gives ``upgrade`` something to move to, inside the major that it stays in."""
    make_package(ocx, tool.repo, "1.1.0", tmp_path / "next", cascade=False, index=False)


# ---------------------------------------------------------------------------
# The key and the table
# ---------------------------------------------------------------------------


def test_lock_follows_the_key(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, tools: dict[str, PackageInfo]
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)
    before = project.lock()
    files = project.files()
    log = StartLog(tmp_path / "starts")
    own = run_limited(
        [ocx.binary, "--offline", "version"], env=ocx.env, cwd=tmp_path
    ).stdout.strip()

    stale = project.run("lock", "--check")
    assert (stale.returncode, project.files()) == (88, files), stale.stderr

    _ok(project.run("lock", env=log.env))
    lock = project.lock()
    assert lock["self"] == _written(offered.tagged)
    assert list(lock) == ["metadata", "self", "tool"]
    assert lock["tool"] == before["tool"]
    # The version that the key stands for wrote it.
    assert [(start.version, start.words) for start in log.starts()] == [
        (own, ("lock",)),
        (SECOND_VERSION, ("lock",)),
    ]

    current = project.run("lock", "--check")
    assert current.returncode == 0, current.stderr


def test_a_lock_that_fetches_ocx_prunes_like_an_install(ocx: OcxRunner, tmp_path: Path, offered: Newer) -> None:
    """The version that runs `ocx lock` is not the locked one here, so the command itself downloads it."""
    project = _project(ocx, tmp_path / "app", {})
    old = write_entry(tmp_path / "cache", "old", 100, age_days=40)
    with (ocx.ocx_home / "config.toml").open("a", encoding="utf-8") as config:
        config.write(f'\n[cache]\ndir = {json.dumps(str(tmp_path / "cache"))}\nmax_age = "30 days"\n')

    _ok(project.run("--use-version", "none", "lock"))

    assert project.lock()["self"] == _written(offered.tagged)
    assert not old.exists()


@pytest.mark.parametrize("writer", [*_WRITERS, "pull"])
def test_a_table_that_fits_the_key_is_kept(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    """Not looked up again, although the tag stands for another digest, and unknown fields stay.

    The lines that move the OCX version write what the tag stands for.
    """
    table = self_table(_KEY, SECOND_VERSION, offered.kept.digest, "future = 1")
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    _newer_release(ocx, tools["first"], tmp_path)
    if writer in _MOVING:
        _install_first(ocx, offered.image, offered.kept)

    _ok(project.run(*_WRITERS.get(writer, lambda _: ["pull"])(tools)))

    if writer in _MOVING:
        assert project.lock()["self"] == _written(offered.tagged)
    else:
        assert project.lock()["self"] == {**_written(offered.kept), "future": 1}
    if writer == "upgrade":
        # A retag proves that this case wrote the lock at all.
        assert b":1.1.0" in project.files()[0]


_REFUSING = [
    "update name",
    "update group",
    "upgrade",
    "upgrade self",
    "add",
    "add again",
    "remove",
]


@pytest.mark.parametrize(
    "writer", ["lock", "update", "update self", "update self name", "update no self"]
)
def test_only_self_drifted_is_written(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)

    _ok(project.run(*_WRITERS[writer](tools)))

    assert project.lock()["self"] == _written(offered.tagged)
    assert project.bindings() == ["first", "second"]


@pytest.mark.parametrize("writer", _REFUSING)
def test_only_self_drifted_is_refused(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    """A command that moves named tools never moves the OCX version, not even when nothing else changes."""
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)
    files = project.files()

    refused = project.run("--format", "json", *_WRITERS[writer](tools))

    assert refused.returncode == 65, (refused.stdout, refused.stderr)
    assert _detail(refused) == "lock_stale"
    assert project.files() == files


@pytest.mark.parametrize(
    "writer", ["lock", "update", "update no self", "add", "remove"]
)
def test_a_missing_lock_is_created_with_self(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools))
    (project.directory / "ocx.lock").unlink()

    _ok(project.run(*_WRITERS[writer](tools)))

    assert project.lock()["self"] == _written(offered.tagged)


@pytest.mark.parametrize(
    "writer",
    [
        "update name",
        "update group",
        "upgrade",
        "upgrade self",
        "update self",
        "update self name",
    ],
)
def test_a_missing_lock_is_not_created(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools))
    (project.directory / "ocx.lock").unlink()
    files = project.files()

    refused = project.run(*_WRITERS[writer](tools))

    assert (refused.returncode, project.files()) == (78, files), refused.stderr


@pytest.mark.parametrize("writer", ["lock", "update", "update no self"])
def test_drifted_tools_are_locked_and_self_follows_the_key(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    table = self_table(_KEY, SECOND_VERSION, offered.kept.digest)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    with (project.directory / "ocx.toml").open("a", encoding="utf-8") as manifest:
        manifest.write(f'third = "{tools["third"].fq}"\n')
    if writer in _MOVING:
        _install_first(ocx, offered.image, offered.kept)

    _ok(project.run(*_WRITERS[writer](tools)))

    assert project.bindings() == ["first", "second", "third"]
    moved = offered.tagged if writer in _MOVING else offered.kept
    assert project.lock()["self"] == _written(moved)


@pytest.mark.parametrize("writer", ["update self", "update self name"])
def test_drifted_tools_refuse_update_self(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    writer: str,
) -> None:
    table = self_table(_KEY, SECOND_VERSION, offered.kept.digest)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    with (project.directory / "ocx.toml").open("a", encoding="utf-8") as manifest:
        manifest.write(f'third = "{tools["third"].fq}"\n')
    files = project.files()
    _install_first(ocx, offered.image, offered.kept)

    refused = project.run("--format", "json", *_WRITERS[writer](tools))

    assert refused.returncode == 65, (refused.stdout, refused.stderr)
    assert _detail(refused) == "lock_stale"
    assert project.files() == files


@pytest.mark.parametrize("command", ["lock", "update"])
def test_check_answers_for_self(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    command: str,
) -> None:
    stale = _project(ocx, tmp_path / "stale", _two(tools), lock_self=_OLD_SELF)
    holds = offered.tagged if command == "update" else offered.kept
    table = self_table(_KEY, SECOND_VERSION, holds.digest)
    current = _project(ocx, tmp_path / "current", _two(tools), lock_self=table)

    for project, code in ((stale, 88), (current, 0)):
        files = project.files()
        checked = project.run(command, "--check")
        assert (checked.returncode, project.files()) == (code, files), checked.stderr


@pytest.mark.parametrize("line", [["update"], ["update", "--no-self"]])
def test_update_drops_the_table_of_a_removed_key(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    line: list[str],
) -> None:
    project = _project(
        ocx, tmp_path / "app", _two(tools), key=None, lock_self=_OLD_SELF
    )

    _ok(project.run(*line))

    assert "self" not in project.lock()


_FLOATING = ("first", "second", "third")


def _floating(
    ocx: OcxRunner, directory: Path, unique_repo: str, tmp_path: Path, *, table: str
) -> tuple[Project, Callable[..., None]]:
    """``first`` and ``second`` in ``[tools]``, ``third`` in a group, each declared by its major tag.

    The second value releases a newer version of the named tools, so their tag moves.
    """
    repos = {name: f"{unique_repo}_{name}" for name in _FLOATING}
    declared = {}
    for name, repo in repos.items():
        first = make_package(ocx, repo, "1.0.0", tmp_path / name)
        declared[name] = f'{name} = "{first.fq.rsplit(":", 1)[0]}:1"\n'
    body = f"[tools]\n{declared['first']}{declared['second']}[group.extra.tools]\n{declared['third']}"
    write_project(ocx, directory, use_version=_KEY, lock_self=table, body=body)

    def release(*names: str) -> None:
        for name in names:
            make_package(
                ocx, repos[name], "1.1.0", tmp_path / f"next-{name}", index=False
            )

    return Project(ocx, directory), release


def _pins(project: Project) -> dict[str, dict]:
    return {tool["name"]: tool for tool in project.lock()["tool"]}


@pytest.mark.parametrize(
    ("args", "moves_ocx", "tools_moved"),
    [
        ([], True, {"first", "second"}),
        (["--self"], True, set()),
        (["--no-self"], False, {"first", "second"}),
        (["first"], False, {"first"}),
        (["-g", "extra"], False, {"third"}),
        (["--self", "first"], True, {"first"}),
        (["--self", "-g", "extra"], True, {"third"}),
        (["--self", "--no-self"], False, {"first", "second"}),
        (["--no-self", "--self"], True, set()),
    ],
    ids=lambda value: " ".join(value) if isinstance(value, list) else "",
)
def test_update_moves_exactly_the_named_entries(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    unique_repo: str,
    args: list[str],
    moves_ocx: bool,
    tools_moved: set[str],
) -> None:
    table = self_table(_KEY, SECOND_VERSION, offered.kept.digest)
    project, release = _floating(
        ocx, tmp_path / "app", unique_repo, tmp_path, table=table
    )
    before = _pins(project)
    release(*_FLOATING)
    _install_first(ocx, offered.image, offered.kept)

    _ok(project.run("update", *args))

    after = _pins(project)
    assert {name for name in _FLOATING if after[name] != before[name]} == tools_moved
    holds = offered.tagged if moves_ocx else offered.kept
    assert project.lock()["self"] == _written(holds)


def _ocx_change(image: OcxImage, held: Published, moved_to: Published) -> dict:
    """The ``ocx`` object of an update report, between two publications of the second build."""
    return {
        "declared": _KEY,
        "from_pinned_identifier": image.ref(held.digest),
        "to_pinned_identifier": image.ref(moved_to.digest),
        "from_version": SECOND_VERSION,
        "to_version": SECOND_VERSION,
    }


def _locked_ocx(image: OcxImage, holds: Published) -> dict:
    """The ``ocx`` object of a lock report."""
    return {
        "declared": _KEY,
        "pinned_identifier": image.ref(holds.digest),
        "version": SECOND_VERSION,
    }


def _report(project: Project, *args: str, code: int = 0) -> dict:
    ran = project.run("--format", "json", *args)
    assert ran.returncode == code, f"{args}\n{ran.stdout}\n{ran.stderr}"
    return json.loads(ran.stdout)


def test_update_report_ocx_object(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, unique_repo: str
) -> None:
    image, kept, tagged = offered.image, offered.kept, offered.tagged
    project, _release = _floating(
        ocx,
        tmp_path / "app",
        unique_repo,
        tmp_path,
        table=self_table(_KEY, SECOND_VERSION, kept.digest),
    )
    _ok(project.run("lock"))

    # What never moves OCX says nothing about it.
    for args in (
        ["update", "first"],
        ["update", "-g", "extra"],
        ["update", "--no-self"],
    ):
        assert "ocx" not in _report(project, *args), args
    assert "ocx" not in _report(project, "upgrade")["lock"]

    checked = _report(project, "update", "--self", "--check", code=88)["ocx"]
    assert checked == {
        key: value
        for key, value in _ocx_change(image, kept, tagged).items()
        if key != "to_version"
    }
    assert _report(project, "update", "--self")["ocx"] == _ocx_change(
        image, kept, tagged
    )
    for args, code in ((["update"], 0), (["update", "--check"], 0)):
        moved = _report(project, *args, code=code)["ocx"]
        assert moved == _ocx_change(image, tagged, tagged), args

    extra = make_package(ocx, f"{unique_repo}_extra", "1.0.0", tmp_path / "extra")
    assert _report(project, "lock")["ocx"] == _locked_ocx(image, tagged)
    assert _report(project, "add", extra.fq)["ocx"] == _locked_ocx(image, tagged)
    again = _report(project, "add", extra.fq)
    assert again["ocx"] == _locked_ocx(image, tagged), "nothing to add"
    removed = _report(project, "remove", f"{unique_repo}_extra")
    assert removed["ocx"] == _locked_ocx(image, tagged)

    lock = project.directory / "ocx.lock"
    text = lock.read_text(encoding="utf-8")
    table = self_table(_KEY, SECOND_VERSION, tagged.digest)
    assert table in text
    lock.write_text(text.replace(table, ""), encoding="utf-8")
    written = _report(project, "update", "--no-self")["ocx"]
    assert written == {
        key: value
        for key, value in _ocx_change(image, tagged, tagged).items()
        if not key.startswith("from_")
    }

    plain = _project(ocx, tmp_path / "plain", {}, key=None)
    for args in (
        ["lock"],
        ["update"],
        ["add", extra.fq],
        ["remove", f"{unique_repo}_extra"],
    ):
        assert "ocx" not in _report(plain, *args), args


def test_update_check_names_the_release_behind_the_tag(
    ocx: OcxRunner, tmp_path: Path, image: OcxImage, second_build: SecondBuild
) -> None:
    files = program_files(second_build.program)
    locked = image.publish(SECOND_VERSION, files)
    offered = image.publish("0.9.5", files, also=[_KEY])
    project = _project(
        ocx,
        tmp_path / "app",
        {},
        lock_self=self_table(_KEY, SECOND_VERSION, locked.digest),
    )

    checked = _report(project, "update", "--check", code=88)["ocx"]

    assert checked["to_pinned_identifier"] == image.ref(offered.digest)
    assert checked["to_version"] == "0.9.5"


@pytest.mark.parametrize(
    ("newer_ocx", "newer_tool", "args", "code"),
    [
        (False, False, [], 0),
        (True, False, [], 88),
        (False, True, [], 88),
        (True, False, ["--self"], 88),
        (True, False, ["--no-self"], 0),
        (False, True, ["--self"], 0),
        (True, False, ["first"], 0),
    ],
)
def test_update_check(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    unique_repo: str,
    newer_ocx: bool,
    newer_tool: bool,
    args: list[str],
    code: int,
) -> None:
    """Exit 88 when the run without ``--check`` would move something; nothing written, nothing installed."""
    holds = offered.kept if newer_ocx else offered.tagged
    project, release = _floating(
        ocx,
        tmp_path / "app",
        unique_repo,
        tmp_path,
        table=self_table(_KEY, SECOND_VERSION, holds.digest),
    )
    if newer_tool:
        release("first")
    # Installs the locked version, so that what the check installs can be told apart.
    _ok(project.run("version"))
    files = project.files()
    packages = Path(ocx.env["OCX_HOME"]) / "packages"
    installed = sorted(packages.glob("*/*/*/*"))
    log = StartLog(tmp_path / "starts")

    checked = project.run("--format", "json", "update", "--check", *args, env=log.env)

    assert (checked.returncode, project.files()) == (code, files), checked.stderr
    assert installed and sorted(packages.glob("*/*/*/*")) == installed
    # The starting process and the locked version; no further handover.
    assert len(log.starts()) == 2, log.lines()
    moves = args in ([], ["--self"])
    target = _ocx_change(offered.image, holds, offered.tagged)
    if newer_ocx:
        # The tag ``0.9`` lists no full release, so the newer version has no number yet.
        del target["to_version"]
    assert json.loads(checked.stdout).get("ocx") == (target if moves else None)


def test_a_table_without_the_key_is_dropped(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, tools: dict[str, PackageInfo]
) -> None:
    """Every reader of the lock treats it as drift; the installed OCX runs, and ``lock`` drops it."""
    project = _project(
        ocx, tmp_path / "app", _two(tools), key=None, lock_self=_OLD_SELF
    )
    files = project.files()
    own = run_limited(
        [ocx.binary, "--offline", "version"], env=ocx.env, cwd=tmp_path
    ).stdout.strip()

    checked = project.run("lock", "--check")
    assert (checked.returncode, project.files()) == (88, files), checked.stderr
    updating = project.run("update", "--check")
    assert (updating.returncode, project.files()) == (88, files), updating.stderr
    pulled = project.run("--format", "json", "pull")
    assert (pulled.returncode, _detail(pulled)) == (65, "lock_stale"), pulled.stderr
    status = project.run("--format", "json", "status")
    _ok(status)
    assert json.loads(status.stdout)["lock"]["current"] == "stale", status.stdout
    assert project.run("version").stdout.strip() == own

    _ok(project.run("lock"))
    assert "self" not in project.lock()
    _ok(project.run("lock", "--check"))


@pytest.mark.parametrize("choice", ["none", "digest"])
def test_a_call_choice_is_not_recorded(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    choice: str,
) -> None:
    """The lock records what the key says, not the version of the call."""
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)
    value = "none" if choice == "none" else offered.kept.digest
    if choice == "digest":
        _install_first(ocx, offered.image, offered.kept)

    _ok(project.run("--use-version", value, "lock"))

    assert project.lock()["self"] == _written(offered.tagged)


def test_a_version_below_the_limit_is_not_written(
    ocx: OcxRunner, tmp_path: Path, tools: dict[str, PackageInfo]
) -> None:
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        program, _ = write_stand_in(tmp_path / "stand-in", version="0.6.8")
        files = behind_starter(
            tmp_path / "starter",
            program,
            version="0.6.8",
            log=StartLog(tmp_path / "starts"),
        )
        image.publish("0.6", files)
        project = _project(
            ocx, tmp_path / "app", _two(tools), key="0.6", lock_self=_OLD_SELF
        )
        before = project.files()

        refused = project.run("--format", "json", "--use-version", "none", "lock")

    assert refused.returncode == 78, (refused.stdout, refused.stderr)
    assert _detail(refused) == "use_version_too_old"
    assert project.files() == before


# ---------------------------------------------------------------------------
# An edit between the choice and the lock
# ---------------------------------------------------------------------------


def test_key_edited_during_the_handover(
    ocx: OcxRunner,
    tmp_path: Path,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
) -> None:
    """The started version gets the marker its starter left, after the key has changed.

    The control shows that with an unchanged key it records itself without asking, although its
    tag has moved since. So an edited key must not get that digest.
    """
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    own = run_limited(
        [ocx.binary, "--offline", "version"], env=ocx.env, cwd=tmp_path
    ).stdout.strip()
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        files = program_files(second_build.program)
        decided = image.publish("0.8", files)
        program = install_version(ocx, image.ref(decided.digest))
        write_record(
            Path(ocx.env["OCX_HOME"]), decided.digest, decided.leaf, SECOND_VERSION
        )
        image.publish("0.8", files)
        stand_in, _ = write_stand_in(tmp_path / "stand-in", version="0.9.1")
        nine = image.publish(
            _KEY,
            behind_starter(
                tmp_path / "starter",
                stand_in,
                version="0.9.1",
                log=StartLog(tmp_path / "starts"),
            ),
        )
        marker = f"1 {own} resolved 0.8@{decided.digest} {os.path.realpath(program)}"

        def lock_as_started(directory: Path, key: str) -> dict:
            project = _project(
                ocx,
                directory,
                _two(tools),
                key=key,
                lock_self=_OLD_SELF.replace("0.8", "0.7"),
            )
            _ok(
                run_limited(
                    [program, "lock"],
                    env={**ocx.env, "__OCX_HANDOVER": marker},
                    cwd=project.directory,
                )
            )
            return project.lock()["self"]

        unchanged = lock_as_started(tmp_path / "unchanged", "0.8")
        edited = lock_as_started(tmp_path / "edited", _KEY)

    assert unchanged == {
        "declared": "0.8",
        "version": SECOND_VERSION,
        "digest": decided.digest,
    }
    assert edited == {"declared": _KEY, "version": "0.9.1", "digest": nine.digest}


# ---------------------------------------------------------------------------
# Readers
# ---------------------------------------------------------------------------


def test_reading_commands_refuse_a_stale_self(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, tools: dict[str, PackageInfo]
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)
    files = project.files()

    for line in (["exec", "--", _PYTHON, "-c", "pass"], ["pull"], ["update", "first"]):
        refused = project.run("--format", "json", *line)
        assert refused.returncode == 65, (line, refused.stdout, refused.stderr)
        assert _detail(refused) == "lock_stale", line
        assert project.files() == files, line

    _ok(project.run("lock"))
    assert project.lock()["self"] == _written(offered.tagged)


def test_lock_without_use_version_is_read_by_previous_release(
    ocx: OcxRunner,
    tmp_path: Path,
    tools: dict[str, PackageInfo],
    previous_ocx: Callable[[str | None], OcxRunner],
) -> None:
    """The release run here is the one ``test/ocx.toml`` pins as ``ocx-previous``, 0.6.6."""
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    previous = previous_ocx(None)

    def check(project: Project) -> int:
        return run_limited(
            [previous.binary, "lock", "--check"],
            env=previous.env,
            cwd=project.directory,
        ).returncode

    plain = _project(ocx, tmp_path / "plain", _two(tools), key=None)
    removed = _project(
        ocx, tmp_path / "removed", _two(tools), key=None, lock_self=_OLD_SELF
    )
    # The control: the table is what that release cannot read.
    assert check(removed) == 78
    _ok(plain.run("lock"))
    _ok(removed.run("lock"))

    assert (check(plain), check(removed)) == (0, 0)


def test_the_digest_of_the_key_wins_over_its_tag(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
) -> None:
    """The tag ``0.9`` stands for one publication and the digest beside it names another."""
    named = f"{_KEY}@{offered.kept.digest}"
    project = _project(ocx, tmp_path / "app", _two(tools), key=named)
    _install_first(ocx, offered.image, offered.kept)

    _ok(project.run("lock"))

    table = project.lock()["self"]
    assert (table["declared"], table["digest"]) == (named, offered.kept.digest)


@pytest.mark.parametrize("source", ["flag", "variable"])
@pytest.mark.parametrize("command", ["lock", "update", "add"])
def test_a_choice_leaves_the_key_as_it_was(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    command: str,
    source: str,
) -> None:
    table = self_table(_KEY, SECOND_VERSION, offered.tagged.digest)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    _install_first(ocx, offered.image, offered.kept)
    _install_first(ocx, offered.image, offered.tagged)
    written = (project.directory / "ocx.toml").read_bytes()
    log = StartLog(tmp_path / "starts")
    env = dict(log.env)
    words = ["add", tools["third"].fq] if command == "add" else [command]
    if source == "flag":
        words = ["--use-version", offered.kept.digest, *words]
    else:
        env["OCX_USE_VERSION"] = offered.kept.digest

    _ok(project.run(*words, env=env))

    assert SECOND_VERSION in [start.version for start in log.starts()]
    manifest = (project.directory / "ocx.toml").read_bytes()
    if command == "add":
        document = tomllib.loads(manifest.decode())
        assert document["use-version"] == _KEY
        assert "third" in str(document["tools"])
    else:
        assert manifest == written


# ---------------------------------------------------------------------------
# `ocx update` moves OCX: the newer version writes the lock
# ---------------------------------------------------------------------------


@pytest.fixture()
def image(ocx: OcxRunner, tmp_path: Path) -> Iterator[OcxImage]:
    """An image of its own: the test moves its tag or deletes from it."""
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    with ocx_image(ocx, tmp_path / "image") as offered:
        offered.apply(ocx)
        yield offered


def test_update_starts_three_versions_at_most(
    ocx: OcxRunner, tmp_path: Path, image: OcxImage, second_build: SecondBuild
) -> None:
    """The installed OCX, the locked version and the one the tag stands for now; then no further one.

    Every second time the index is asked, the tag stands for another digest, so a version that asked
    again would not be the end.
    """
    files = program_files(second_build.program)
    locked = image.publish(SECOND_VERSION, files)
    # A tag of its own for each, or the registry drops the one the key's tag leaves.
    answers = [image.publish(tag, files) for tag in ("first", "second")]
    documents = []
    for answer in answers:
        image.move(_KEY, answer)
        documents.append(
            (image.server.root / "p" / f"{image.repository}.json").read_bytes()
        )
    image.server.scripted_bodies[f"/p/{image.repository}.json"] = documents * 8
    project = _project(
        ocx,
        tmp_path / "app",
        {},
        lock_self=self_table(_KEY, SECOND_VERSION, locked.digest),
    )
    log = StartLog(tmp_path / "starts")
    _install_first(ocx, image, locked)

    _ok(project.run("update", env=log.env))

    starts = log.starts()
    assert [start.state for start in starts] == [None, "locked", "resolved"], (
        log.lines()
    )
    # The newer version wrote the lock, with the version the handover to it named.
    written = project.lock()["self"]
    assert written["digest"] in [answer.digest for answer in answers]
    assert f"@{written['digest']} " in starts[2].marker, starts[2].marker
    assert len({start.program for start in starts}) == 3, log.lines()


# ---------------------------------------------------------------------------
# `ocx upgrade` moves the tag of `use-version`
# ---------------------------------------------------------------------------

_OLD_KEY = "0.8"


def _upgradable(
    ocx: OcxRunner, directory: Path, unique_repo: str, tmp_path: Path, holds: Published, key: str = _OLD_KEY
) -> Project:
    """``first`` and ``second`` in ``[tools]``, ``third`` in a group, each with a newer release; the key is old too."""
    declared = {}
    for name in _FLOATING:
        repo = f"{unique_repo}_{name}"
        held = make_package(ocx, repo, "1.0.0", tmp_path / name, cascade=False)
        make_package(ocx, repo, "1.1.0", tmp_path / f"next-{name}", cascade=False, index=False)
        declared[name] = f'{name} = "{held.fq}"\n'
    body = f"[tools]\n{declared['first']}{declared['second']}[group.extra.tools]\n{declared['third']}"
    table = self_table(key, SECOND_VERSION, holds.digest)
    write_project(ocx, directory, use_version=key, lock_self=table, body=body)
    return Project(ocx, directory)


@pytest.mark.parametrize(
    ("args", "moves_ocx", "tools_moved"),
    [
        ([], True, {"first", "second"}),
        (["--self"], True, set()),
        (["--no-self"], False, {"first", "second"}),
        (["first"], False, {"first"}),
        (["-g", "extra"], False, {"third"}),
        (["--self", "first"], True, {"first"}),
        (["--self", "-g", "extra"], True, {"third"}),
    ],
    ids=lambda value: " ".join(value) if isinstance(value, list) else "",
)
def test_upgrade_moves_exactly_the_named_entries(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    unique_repo: str,
    args: list[str],
    moves_ocx: bool,
    tools_moved: set[str],
) -> None:
    project = _upgradable(ocx, tmp_path / "app", unique_repo, tmp_path, offered.kept)
    manifest = project.files()[0].decode()
    _install_first(ocx, offered.image, offered.kept)
    log = StartLog(tmp_path / "starts")

    _ok(project.run("upgrade", *args, env=log.env))

    for name in tools_moved:
        manifest = manifest.replace(f"_{name}:1.0.0", f"_{name}:1.1.0")
    if moves_ocx:
        manifest = manifest.replace(f'"{_OLD_KEY}"', f'"{_KEY}"')
    assert project.files()[0].decode() == manifest
    held = {"declared": _OLD_KEY, "version": SECOND_VERSION, "digest": offered.kept.digest}
    assert project.lock()["self"] == (_written(offered.tagged) if moves_ocx else held)
    # The version that the new tag stands for writes the lock.
    states = [None, "locked", "resolved"] if moves_ocx else [None, "locked"]
    assert [start.state for start in log.starts()] == states, log.lines()
    _ok(project.run("lock", "--check"))


def test_upgrade_check_reports_ocx_and_writes_nothing(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, unique_repo: str
) -> None:
    project = _upgradable(ocx, tmp_path / "app", unique_repo, tmp_path, offered.kept)
    _ok(project.run("version"))
    files = project.files()
    packages = Path(ocx.env["OCX_HOME"]) / "packages"
    installed = sorted(packages.glob("*/*/*/*"))
    log = StartLog(tmp_path / "starts")

    checked = project.run("--format", "json", "upgrade", "--self", "--check", env=log.env)

    assert (checked.returncode, project.files()) == (88, files), checked.stderr
    assert installed and sorted(packages.glob("*/*/*/*")) == installed
    assert len(log.starts()) == 2, log.lines()
    report = json.loads(checked.stdout)
    assert report["ocx"] == {"from_tag": _OLD_KEY, "to_tag": _KEY}
    assert report["upgrades"] == []
    moved = _ocx_change(offered.image, offered.kept, offered.tagged)
    # The tag ``0.9`` lists no full release, so the newer version has no number yet.
    del moved["to_version"]
    assert report["lock"]["ocx"] == moved
    plain = project.run("upgrade", "--self", "--check")
    assert re.search(rf"^OCX +- +{_OLD_KEY} +{_KEY}$", plain.stdout, re.MULTILINE), plain.stdout
    assert "1 tag would move; run `ocx upgrade` to apply" in plain.stderr


def test_upgrade_crosses_a_major_of_ocx_only_when_asked(
    ocx: OcxRunner, tmp_path: Path, image: OcxImage, second_build: SecondBuild
) -> None:
    held = image.publish(_KEY, program_files(second_build.program), also=["1.0"])
    table = self_table(_KEY, SECOND_VERSION, held.digest)
    project = _project(ocx, tmp_path / "app", {}, lock_self=table)
    files = project.files()

    stays = _report(project, "upgrade")
    assert stays["ocx"] == {"from_tag": _KEY, "reason": "up_to_date", "newest_tag": "1.0"}
    assert "ocx" not in stays["lock"]
    assert project.files() == files
    hint = project.run("upgrade")
    assert f"OCX {_KEY}: 1.0 is available; re-run with --major to move to it" in hint.stdout + hint.stderr

    crosses = _report(project, "upgrade", "--major", "--check", code=88)
    assert crosses["ocx"] == {"from_tag": _KEY, "to_tag": "1.0"}


def test_upgrade_leaves_a_pinned_ocx(
    ocx: OcxRunner, tmp_path: Path, offered: Newer
) -> None:
    _install_first(ocx, offered.image, offered.kept)
    digest = offered.kept.digest
    for number, (key, tag) in enumerate(((digest, {}), (f"0.8@{digest}", {"from_tag": "0.8"}))):
        table = self_table(key, SECOND_VERSION, digest)
        project = _project(ocx, tmp_path / f"app{number}", {}, key=key, lock_self=table)
        files = project.files()
        assert _report(project, "upgrade", "--self")["ocx"] == {**tag, "reason": "digest_pinned"}
        assert project.files() == files


def test_upgrade_under_a_call_choice_never_hands_over(
    ocx: OcxRunner, tmp_path: Path, offered: Newer
) -> None:
    table = self_table(_OLD_KEY, SECOND_VERSION, offered.kept.digest)
    project = _project(ocx, tmp_path / "app", {}, key=_OLD_KEY, lock_self=table)
    log = StartLog(tmp_path / "starts")

    _ok(project.run("--use-version", "none", "upgrade", env=log.env))

    assert len(log.starts()) == 1, log.lines()
    assert tomllib.loads(project.files()[0].decode())["use-version"] == _KEY
    assert project.lock()["self"] == _written(offered.tagged)


def test_upgrade_self_needs_a_project_with_the_key(
    ocx: OcxRunner, tmp_path: Path, offered: Newer
) -> None:
    project = _project(ocx, tmp_path / "app", {}, key=None)
    for args, slug in (
        (["upgrade", "--self"], "use_version_not_declared"),
        (["--global", "upgrade", "--self"], "use_version_not_applicable"),
    ):
        refused = project.run("--format", "json", *args)
        assert (refused.returncode, _detail(refused)) == (64, slug), refused.stderr
    assert "ocx" not in _report(project, "upgrade")


def test_a_refusal_after_the_second_handover_names_the_installed_ocx(
    ocx: OcxRunner, tmp_path: Path, offered: Newer
) -> None:
    """The note names the OCX that the command line was typed to, not the locked version in between."""
    installed = ocx.plain("version").stdout.strip()
    project = _project(
        ocx,
        tmp_path / "app",
        {},
        lock_self=self_table(_KEY, SECOND_VERSION, offered.kept.digest),
    )
    log = StartLog(tmp_path / "starts")
    _install_first(ocx, offered.image, offered.kept)

    refused = project.run("update", "--self", "no-such-binding", env=log.env)

    assert refused.returncode == 64, refused.stderr
    assert len(log.starts()) == 3, log.lines()
    assert refused.stderr.rstrip().endswith(f"; the installed OCX is {installed}"), (
        refused.stderr
    )


@pytest.mark.parametrize("case", ["installed", "not installed", "named"])
def test_pruned_version_has_a_way_out(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    case: str,
) -> None:
    """The registry no longer has the locked digest: it runs where it is, else the message leads out."""
    files = program_files(second_build.program)
    pruned = image.publish(SECOND_VERSION, files)
    if case == "installed":
        install_version(ocx, image.ref(pruned.digest))
    offered = image.publish(_KEY, files)
    declared = SECOND_VERSION if case == "named" else _KEY
    delete_manifest(image.registry, image.repository, pruned.digest)
    project = _project(
        ocx,
        tmp_path / "app",
        {},
        key=declared,
        lock_self=self_table(declared, SECOND_VERSION, pruned.digest),
    )

    pulled = project.run("pull")

    if case == "installed":
        _ok(pulled)
        return
    assert pulled.returncode == 79, (pulled.returncode, pulled.stderr)
    if case == "named":
        assert "change use-version in ocx.toml and run `ocx lock`" in pulled.stderr
        return
    command = f"--use-version {_KEY} update --self"
    assert f"run `ocx {command}`" in pulled.stderr, pulled.stderr
    _ok(project.run(*command.split()))
    assert project.lock()["self"] == _written(offered)
    _ok(project.run("pull"))


# ---------------------------------------------------------------------------
# What `ocx update` prints, and when it looks up and refuses a version
# ---------------------------------------------------------------------------


def _own_version(ocx: OcxRunner, tmp_path: Path) -> str:
    """The number of the installed OCX."""
    ran = run_limited(
        [ocx.binary, "--offline", "version"], env=ocx.env, cwd=tmp_path
    )
    return ran.stdout.strip()


@pytest.mark.parametrize(
    ("args", "code", "hint", "said"),
    [
        (["update"], 0, True, ""),
        (["update", "--self"], 0, False, ""),
        (["update", "--check"], 88, True, "OCX would move; run `ocx update` to apply\n"),
    ],
    ids=["update", "self", "check"],
)
def test_a_move_of_ocx_alone_is_printed(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
    args: list[str],
    code: int,
    hint: bool,
    said: str,
) -> None:
    """The whole plain output: both numbers of OCX, although no tool moves."""
    own = _own_version(ocx, tmp_path)
    locked = image.publish(own, program_files(ocx.binary))
    newer = image.publish(
        SECOND_VERSION, program_files(second_build.program), also=[_KEY]
    )
    project = _project(
        ocx,
        tmp_path / "app",
        _two(tools),
        lock_self=self_table(_KEY, own, locked.digest),
    )
    _install_first(ocx, image, locked)
    # Or the download of the newer version stands in the output too.
    _install_first(ocx, image, newer)

    # Errors only: the test registry is unsigned, and each install warns about that.
    ran = project.run("--log-level", "error", *args)

    cell = f"{own} →"
    width = max(len("From"), len(cell))
    # `--check` installs nothing, and the tag `0.9` lists no release that could name the version.
    release = "?" if "--check" in args else SECOND_VERSION
    to = max(len("To"), len(release))
    lines = [
        f"{'Binding'}  {'From':<{width}}  {'To':<{to}}",
        f"{'OCX':<7}  {cell:<{width}}  {release:<{to}}",
    ]
    if hint:
        lines.append(
            "2 unchanged tools not shown; re-run with --verbose to list them"
        )
    assert (ran.returncode, ran.stdout, ran.stderr) == (
        code,
        "".join(f"{line}\n" for line in lines),
        said,
    )


@pytest.mark.parametrize("args", [["update"], ["update", "--self"]], ids=["update", "self"])
def test_a_real_move_of_ocx_is_said_in_the_closing_line(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
    args: list[str],
) -> None:
    """Off a terminal the closing line is a log record, so it is read at the ``info`` level."""
    own = _own_version(ocx, tmp_path)
    locked = image.publish(own, program_files(ocx.binary))
    newer = image.publish(
        SECOND_VERSION, program_files(second_build.program), also=[_KEY]
    )
    project = _project(
        ocx,
        tmp_path / "app",
        _two(tools),
        lock_self=self_table(_KEY, own, locked.digest),
    )
    _install_first(ocx, image, locked)
    _install_first(ocx, image, newer)

    ran = project.run("--log-level", "info", *args)

    _ok(ran)
    assert ran.stderr.rstrip().endswith("OCX moved"), ran.stderr
    # The newer version is checked twice on the way, and said once.
    said = f"no trust policy covers '{image.namespace}/{image.repository}'"
    assert ran.stderr.count(said) == 1, ran.stderr


@pytest.mark.skipif(
    sys.platform == "win32", reason="there is no pseudo terminal to read from"
)
def test_a_terminal_says_ocx_moved(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
) -> None:
    """A real update, read as a user reads it: the line stands below the table."""
    own = _own_version(ocx, tmp_path)
    locked = image.publish(own, program_files(ocx.binary))
    newer = image.publish(
        SECOND_VERSION, program_files(second_build.program), also=[_KEY]
    )
    project = _project(
        ocx,
        tmp_path / "app",
        _two(tools),
        lock_self=self_table(_KEY, own, locked.digest),
    )
    _install_first(ocx, image, locked)
    _install_first(ocx, image, newer)

    shown = pty_session(
        [str(ocx.binary), "update"],
        [],
        cwd=project.directory,
        env={**ocx.env, "TERM": "xterm-256color", "NO_COLOR": "1"},
        timeout=60,
        controlling_tty=True,
    )

    text = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", shown).rstrip()
    assert text.splitlines()[-1].endswith("OCX moved"), shown
    assert project.lock()["self"]["digest"] == newer.digest


def test_update_hands_over_below_a_release_candidate(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
) -> None:
    """An OCX that calls itself ``1.0.0-rc.1`` started this one, and the newer version still takes over."""
    own = _own_version(ocx, tmp_path)
    locked = image.publish(own, program_files(ocx.binary))
    newer = image.publish(
        SECOND_VERSION, program_files(second_build.program), also=[_KEY]
    )
    project = _project(
        ocx,
        tmp_path / "app",
        _two(tools),
        lock_self=self_table(_KEY, own, locked.digest),
    )
    _install_first(ocx, image, locked)
    _install_first(ocx, image, newer)
    log = StartLog(tmp_path / "starts")
    marker = f"1 1.0.0-rc.1 locked - {os.path.realpath(ocx.binary)}"

    _ok(project.run("update", env={**log.env, "__OCX_HANDOVER": marker}))

    assert [start.version for start in log.starts()] == [own, SECOND_VERSION]
    assert project.lock()["self"]["digest"] == newer.digest


def test_status_calls_a_self_that_does_not_fit_stale(
    ocx: OcxRunner, tmp_path: Path, offered: Newer, tools: dict[str, PackageInfo]
) -> None:
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)

    lock = _report(project, "status")["lock"]
    assert lock["current"] == "stale"
    assert lock["declaration_hash"] == lock["declaration_hash_expected"]
    plain = project.run("status")
    _ok(plain)
    assert "lock: stale (does not match ocx.toml; run `ocx lock`)" in plain.stdout


@pytest.mark.parametrize("source", ["flag", "variable"])
def test_update_under_a_call_choice_never_hands_over(
    ocx: OcxRunner,
    tmp_path: Path,
    offered: Newer,
    tools: dict[str, PackageInfo],
    source: str,
) -> None:
    """The version of the call does the whole update, although ``use-version`` names another one."""
    table = self_table(_KEY, SECOND_VERSION, offered.kept.digest)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    log = StartLog(tmp_path / "starts")
    _install_first(ocx, offered.image, offered.kept)
    args, env = ["update"], dict(log.env)
    if source == "flag":
        args = ["--use-version", offered.kept.digest, *args]
    else:
        env["OCX_USE_VERSION"] = offered.kept.digest

    _ok(project.run(*args, env=env))

    assert len(log.starts()) == 2, log.lines()
    assert project.lock()["self"] == _written(offered.tagged)


def _below_the_limit(
    ocx: OcxRunner, image: OcxImage, tmp_path: Path
) -> None:
    """Points the tag of the key at an OCX from before the first one that can be chosen."""
    program, _ = write_stand_in(tmp_path / "stand-in", version="0.6.8")
    files = behind_starter(
        tmp_path / "starter",
        program,
        version="0.6.8",
        log=StartLog(tmp_path / "stand-in-starts"),
    )
    image.publish("0.6.8", files, also=[_KEY])


def _refused_as_too_old(project: Project, *args: str) -> None:
    files = project.files()
    refused = project.run("--format", "json", *args)
    assert refused.returncode == 78, (args, refused.stdout, refused.stderr)
    assert _detail(refused) == "use_version_too_old", args
    assert project.files() == files, args


def test_update_refuses_a_tag_that_moved_below_the_limit(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    second_build: SecondBuild,
    tools: dict[str, PackageInfo],
) -> None:
    locked = image.publish(SECOND_VERSION, program_files(second_build.program))
    _below_the_limit(ocx, image, tmp_path)
    table = self_table(_KEY, SECOND_VERSION, locked.digest)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=table)
    _install_first(ocx, image, locked)

    for args in (["update"], ["update", "--self"]):
        _refused_as_too_old(project, *args)


def test_a_stale_self_never_leads_below_the_limit(
    ocx: OcxRunner,
    tmp_path: Path,
    image: OcxImage,
    tools: dict[str, PackageInfo],
) -> None:
    _below_the_limit(ocx, image, tmp_path)
    project = _project(ocx, tmp_path / "app", _two(tools), lock_self=_OLD_SELF)

    for args in (["version"], ["pull"], ["lock"], ["update"]):
        _refused_as_too_old(project, *args)


def test_update_asks_for_a_tag_that_is_known_here(
    ocx: OcxRunner, tmp_path: Path, image: OcxImage, second_build: SecondBuild
) -> None:
    """The local index keeps the old answer for the tag; ``update`` finds the new one."""
    files = program_files(second_build.program)
    old, new = (image.publish(tag, files) for tag in ("first", "second"))
    image.move(_KEY, old)
    project = _project(ocx, tmp_path / "app", {})
    _ok(project.run("lock"))
    image.move(_KEY, new)
    image.server.requests.clear()

    _ok(project.run("lock"))
    assert image.server.paths() == []
    assert project.lock()["self"]["digest"] == old.digest

    checked = _report(project, "update", "--check", code=88)["ocx"]
    assert checked["to_pinned_identifier"] == image.ref(new.digest)
    _ok(project.run("update"))
    assert project.lock()["self"]["digest"] == new.digest


def test_update_check_offline(
    ocx: OcxRunner, tmp_path: Path, image: OcxImage, second_build: SecondBuild
) -> None:
    """Without a network the local index answers, as for a tool: 81 while it has no answer."""
    files = program_files(second_build.program)
    locked, newer = (image.publish(tag, files) for tag in ("first", "second"))
    image.move(_KEY, locked)
    project = _project(
        ocx,
        tmp_path / "app",
        {},
        lock_self=self_table(_KEY, SECOND_VERSION, locked.digest),
    )
    # Installs the locked version and records it, which is all `--offline` can prove it by.
    _ok(project.run("version"))
    before = project.files()

    def check(code: int) -> dict:
        report = _report(project, "--offline", "update", "--check", code=code)
        assert project.files() == before
        return report

    assert check(81)["error"]["detail"] == "use_version_not_installed"
    _ok(ocx.run("index", "update", image.ref(_KEY), check=False))
    held = check(0)
    assert (held["ocx"], held["changes"], held["metadata_changed"]) == (
        _ocx_change(image, locked, locked),
        [],
        False,
    )

    image.move(_KEY, newer)
    assert check(0) == held, "the local index still has the old answer"
    _ok(ocx.run("index", "update", image.ref(_KEY), check=False))
    moved = _ocx_change(image, locked, newer)
    del moved["to_version"]
    log = StartLog(tmp_path / "starts")
    image.server.requests.clear()
    ran = project.run(
        "--offline", "--format", "json", "update", "--check", env=log.env
    )

    assert (ran.returncode, project.files()) == (88, before), ran.stderr
    report = json.loads(ran.stdout)
    assert (report["ocx"], report["changes"], report["metadata_changed"]) == (
        moved,
        [],
        False,
    )
    assert len(log.starts()) == 2, log.lines()
    assert image.server.paths() == []
