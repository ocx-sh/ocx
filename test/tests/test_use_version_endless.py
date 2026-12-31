# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""No command may start OCX versions without end.

Every test compares the version of each start in order, so a start too many fails by count.
Version queries are counted apart. Records: ``adr_ocx_version_selection.md`` and
``system_design_ocx_version_selection.md``, sections 9.3 and 9.5.

``A`` is the build under test, ``B`` the second build. The Windows branches of the helpers
used here have not run.
"""

from __future__ import annotations

import collections
import dataclasses
import json
import os
import socket
import subprocess
import sys
from collections.abc import Callable, Iterator
from pathlib import Path
from uuid import uuid4

import pytest

from src import previous_release
from src.helpers import make_package, write_ocx_toml
from src.launcher_fixtures import (
    compile_native,
    install_entrypoint_package,
    python_script,
)
from src.runner import OcxRunner, registry_dir
from src.toolchain_fixtures import (
    path_facing_bin,
    remove_package_tree,
    toolchain_home,
    trampoline_name,
)
from src.use_version import (
    EXECUTABLE,
    MATRIX,
    SECOND_VERSION,
    Case,
    OcxImage,
    SecondBuild,
    StartingPoint,
    StartingPoints,
    StartLog,
    behind_starter,
    break_program,
    install_version,
    ocx_image,
    prepare_starting_points,
    program_files,
    recorded,
    run_limited,
    self_table,
    write_project,
    write_record,
    write_stand_in,
)

pytestmark = [pytest.mark.command("version"), pytest.mark.requires_testing_build]

# What a tool sees of the choice; `null` when the variable is absent.
_PROBE = "import json, os; print(json.dumps(os.environ.get('OCX_USE_VERSION')))"

# A tool that calls `ocx` by name in each project given, one call below the other.
_CHAIN = """\
import shutil, subprocess, sys
tool, *projects = sys.argv[1:]
if projects:
    below = [sys.executable, __file__, tool, *projects[1:]]
    command = [shutil.which("ocx"), "package", "exec", tool, "--", *below]
    sys.exit(subprocess.run(command, cwd=projects[0]).returncode)
"""


def _run(
    program: Path, args: list[str], env: dict[str, str], cwd: Path
) -> subprocess.CompletedProcess[str]:
    result = run_limited([program, *args], env=env, cwd=cwd)
    assert result.returncode == 0, (
        f"{args} exited {result.returncode}:\n{result.stderr}"
    )
    return result


def _starts(log: StartLog) -> tuple[list[str], list[str]]:
    """The versions that started, in order, and those that were only asked their version."""
    return [s.version for s in log.starts()], [q.version for q in log.queries()]


# ---------------------------------------------------------------------------
# Both builds installed once, copied for each test
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True, slots=True)
class _Prepared:
    points: StartingPoints
    tool: str
    """A package to run a probe beside, with or without a project."""

    def runner(self, point: StartingPoint) -> OcxRunner:
        """For setting the copy up further; nothing it runs writes to the start log."""
        image = self.points.image
        runner = OcxRunner(self.points.binary, point.home, image.registry)
        runner.env = dict(point.env)
        return runner

    def probe(self, *command: str) -> list[str]:
        return ["package", "exec", self.tool, "--", sys.executable, *command]

    def start_point(
        self, case: Case, directory: Path
    ) -> tuple[StartingPoint, dict[str, str], StartLog]:
        """A copy set up as ``case``, its environment with a start log of its own."""
        point = self.points.case(case, directory)
        log = StartLog(directory / "starts")
        return point, {**point.env, **log.env}, log


@pytest.fixture(scope="module")
def prepared(
    tmp_path_factory: pytest.TempPathFactory,
    ocx_binary: Path,
    registry: str,
    second_build: SecondBuild,
) -> Iterator[_Prepared]:
    root = tmp_path_factory.mktemp("endless")
    runner = OcxRunner(ocx_binary, root / "runner-home", registry)
    own = runner.json("version")["version"]
    builds = {
        "A": (own, program_files(ocx_binary), own),
        "B": (SECOND_VERSION, program_files(second_build.program), SECOND_VERSION),
    }
    with ocx_image(runner, root / "image") as image:
        points = prepare_starting_points(root / "prepared", runner, image, builds)
        image.move("0.7", points.published["B"])
        home = OcxRunner(ocx_binary, points.directory / "home", registry)
        home.env = dict(points.env)
        (root / "tool").mkdir()
        tool = make_package(
            home,
            f"probe-{uuid4().hex[:8]}",
            "1.0.0",
            root / "tool",
            bins=["probe"],
        )
        home.plain("package", "install", tool.fq)
        yield _Prepared(points, tool.fq)


# ---------------------------------------------------------------------------
# Flag and variable together
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_flag_beats_variable(ocx: OcxRunner, tmp_path: Path) -> None:
    """The flag's version runs, and ``ocx`` below it gets that version again.

    Stand-ins only, so the smoke job needs no second build. The ``ocx`` below a tool is the
    installed one, started with what the started version was handed, the marker dropped as a
    real build drops it.
    """
    own = ocx.json("version")["version"]
    home = Path(ocx.env["OCX_HOME"])
    log = StartLog(tmp_path / "starts")
    calls = tmp_path / "calls"
    flag, variable = "0.8.3", "0.9.1"
    digests = {}
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        for number in (flag, variable):
            program, _ = write_stand_in(tmp_path / number, version=number, log=calls)
            files = behind_starter(
                tmp_path / f"starter-{number}", program, version=number, log=log
            )
            published = image.publish(number, files)
            install_version(ocx, image.ref(number))
            write_record(home, published.digest, published.leaf, number)
            digests[number] = published.digest

        env = {
            **ocx.env,
            **log.env,
            "OCX_USE_VERSION": variable,
            "OCX_CEILING_PATH": str(tmp_path),
        }
        chosen = f"{flag}@{digests[flag]}"

        _run(ocx.binary, ["--use-version", flag, "tool"], env, tmp_path)
        (first,) = recorded(calls)
        assert (first["argv"], first["env"].get("OCX_USE_VERSION")) == (
            ["tool"],
            chosen,
        )

        below = dict(first["env"])
        below.pop("__OCX_HANDOVER", None)
        _run(ocx.binary, ["leaf"], below, tmp_path)
        assert [
            (call["argv"], call["env"].get("OCX_USE_VERSION"))
            for call in recorded(calls)
        ] == [(["tool"], chosen), (["leaf"], chosen)]
        assert _starts(log) == ([own, flag, own, flag], [])

        # The flag that names the installed OCX costs no second start.
        log.path.unlink()
        _run(ocx.binary, ["--use-version", "none", "version"], env, tmp_path)
        assert _starts(log) == ([own], [])


# ---------------------------------------------------------------------------
# Every combination
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True, slots=True)
class _Row:
    """One row of the table in design section 9.3."""

    flag: tuple[str | None, ...]
    variable: tuple[str | None, ...]
    project: tuple[str | None, ...]
    runs: str
    """``flag``, ``variable``, ``project`` or ``installed``."""
    tools: str
    """``flag``, ``variable``, ``none`` or ``unchanged``."""
    cases: int
    with_handover: int


_ANY_VARIABLE = (None, "", "A", "B", "none")
_ANY_PROJECT = (None, "A", "B")
_UNSET = (None, "")

# fmt: off
_ROWS = (
    _Row(("A", "B"), _ANY_VARIABLE, _ANY_PROJECT, "flag",      "flag",      60, 30),
    _Row(("none",),  _ANY_VARIABLE, _ANY_PROJECT, "installed", "none",      30,  0),
    _Row((None,),    ("A", "B"),    _ANY_PROJECT, "variable",  "variable",  12,  6),
    _Row((None,),    ("none",),     _ANY_PROJECT, "installed", "none",       6,  0),
    _Row((None,),    _UNSET,        (None,),      "installed", "unchanged",  4,  0),
    _Row((None,),    _UNSET,        ("A", "B"),   "project",   "unchanged",  8,  4),
)
# fmt: on


def _row(case: Case) -> _Row:
    (row,) = [
        row
        for row in _ROWS
        if case.flag in row.flag
        and case.variable in row.variable
        and case.project in row.project
    ]
    return row


def _runs(case: Case) -> str:
    """``A`` or ``B``: the version that runs the command."""
    runs = _row(case).runs
    return case.installed if runs == "installed" else getattr(case, runs)


@pytest.mark.parametrize("case", MATRIX, ids=str)
def test_use_version_matrix(prepared: _Prepared, tmp_path: Path, case: Case) -> None:
    """Flag, variable, project and installed version against the table of section 9.3."""
    handovers = collections.Counter(int(_runs(c) != c.installed) for c in MATRIX)
    assert (len(MATRIX), handovers[0], handovers[1]) == (120, 80, 40)
    for row in _ROWS:
        of_row = [c for c in MATRIX if _row(c) is row]
        switched = sum(_runs(c) != c.installed for c in of_row)
        assert (len(of_row), switched) == (row.cases, row.with_handover), row

    published = prepared.points.published
    row, chosen = _row(case), _runs(case)
    versions = [published[case.installed].tag]
    if chosen != case.installed:
        versions.append(published[chosen].tag)
    match row.tools:
        case "unchanged":
            tools = case.variable
        case "none":
            tools = "none"
        case source:
            named = published[getattr(case, source)]
            tools = f"{named.tag}@{named.digest}"

    point, env, log = prepared.start_point(case, tmp_path / "case")
    args = [*point.args, *prepared.probe("-c", _PROBE)]
    result = _run(point.program, args, env, point.cwd)

    assert (_starts(log), json.loads(result.stdout)) == ((versions, []), tools), case


# ---------------------------------------------------------------------------
# One number is not one build
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "differs", ["reports-installed-number", "tag-is-installed-number"]
)
def test_tag_reports_another_number(
    ocx: OcxRunner, tmp_path: Path, second_build: SecondBuild, differs: str
) -> None:
    """The build the tag's digest names runs, whatever number it reports."""
    own = ocx.json("version")["version"]
    home = Path(ocx.env["OCX_HOME"])
    tag, program, reports = {
        "reports-installed-number": ("0.9.1", ocx.binary, own),
        "tag-is-installed-number": (own, second_build.program, SECOND_VERSION),
    }[differs]
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        programs = []
        for name, source, number, select in (
            ("0.8.0", ocx.binary, own, True),
            (tag, program, reports, False),
        ):
            published = image.publish(name, program_files(source))
            installed = install_version(ocx, image.ref(name), select=select)
            write_record(home, published.digest, published.leaf, number)
            programs.append(installed.resolve())

        log = StartLog(tmp_path / "starts")
        env = {**ocx.env, **log.env, "OCX_CEILING_PATH": str(tmp_path)}
        args = ["--use-version", tag, "--format", "json", "version"]
        result = _run(programs[0], args, env, tmp_path)

    assert [(s.program, s.version) for s in log.starts()] == [
        (programs[0], own),
        (programs[1], reports),
    ]
    assert log.queries() == []
    assert json.loads(result.stdout)["version"] == reports


def test_two_builds_one_number(ocx: OcxRunner, tmp_path: Path) -> None:
    """Two builds report one number; the one the lock names by digest runs."""
    own = ocx.json("version")["version"]
    home = Path(ocx.env["OCX_HOME"])
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        programs, digests = [], []
        for tag, select in (("0.8.1", True), ("0.8.2", False)):
            published = image.publish(tag, program_files(ocx.binary))
            installed = install_version(ocx, image.ref(tag), select=select)
            write_record(home, published.digest, published.leaf, own)
            programs.append(installed.resolve())
            digests.append(published.digest)
        project = tmp_path / "project"
        write_project(
            ocx,
            project,
            use_version="0.8.2",
            lock_self=self_table("0.8.2", own, digests[1]),
        )

        log = StartLog(tmp_path / "starts")
        env = {**ocx.env, **log.env, "OCX_CEILING_PATH": str(tmp_path)}
        result = _run(programs[0], ["--format", "json", "version"], env, project)

    assert [(s.program, s.version) for s in log.starts()] == [
        (programs[0], own),
        (programs[1], own),
    ]
    assert log.queries() == []
    assert json.loads(result.stdout)["version"] == own


# ---------------------------------------------------------------------------
# The forms of a value
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("source", ["flag", "variable"])
@pytest.mark.parametrize(
    ("typed", "passed_on"),
    [
        pytest.param("0.7", "0.7@{digest}", id="floating-tag"),
        pytest.param(SECOND_VERSION, SECOND_VERSION + "@{digest}", id="exact-tag"),
        pytest.param("{digest}", "{digest}", id="digest"),
        pytest.param(
            SECOND_VERSION + "@{digest}",
            SECOND_VERSION + "@{digest}",
            id="tag-and-digest",
        ),
        pytest.param(
            "{installed}@{digest}",
            "{installed}@{digest}",
            id="tag-and-digest-that-disagree",
        ),
    ],
)
def test_value_forms(
    prepared: _Prepared, tmp_path: Path, typed: str, passed_on: str, source: str
) -> None:
    """Every form names the same build, and tools get it with its digest.

    A looked-up tag is passed on as ``tag@digest``; a value that already holds the digest
    stays as typed.
    """
    published = prepared.points.published
    digest = published["B"].digest
    installed = published["A"].tag
    value = typed.format(digest=digest, installed=installed)
    case = Case(flag=None, variable=None, project=None, installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    args = prepared.probe("-c", _PROBE)
    if source == "flag":
        args = ["--use-version", value, *args]
    else:
        env["OCX_USE_VERSION"] = value

    result = _run(point.program, args, env, point.cwd)

    assert _starts(log) == ([published["A"].tag, published["B"].tag], [])
    assert json.loads(result.stdout) == passed_on.format(
        digest=digest, installed=installed
    )


@pytest.mark.parametrize("value", ["ghcr.io/x/y:1.0", "ocx.sh/other/tool:1"])
@pytest.mark.parametrize(
    ("source", "code", "detail"),
    [
        ("flag", 64, "invalid_version_spec"),
        ("variable", 78, "invalid_env"),
        ("file", 78, "use_version_invalid"),
    ],
)
def test_no_other_repository_can_be_named(
    prepared: _Prepared,
    tmp_path: Path,
    source: str,
    code: int,
    detail: str,
    value: str,
) -> None:
    """Refused as it is read: nothing is asked of the named host or of the image of OCX."""
    case = Case(flag=None, variable=None, project=None, installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    server = prepared.points.image.server
    assert server is not None
    server.requests.clear()
    words = ["--format", "json", "version"]
    directory = point.cwd
    if source == "flag":
        words = ["--use-version", value, *words]
    elif source == "variable":
        env["OCX_USE_VERSION"] = value
    else:
        directory = tmp_path / "project"
        write_project(prepared.runner(point), directory, use_version=value)
        words = ["--format", "json", "pull"]

    # A request for a host elsewhere would come to this proxy and wait in its queue.
    with socket.create_server(("127.0.0.1", 0)) as proxy:
        address = f"http://127.0.0.1:{proxy.getsockname()[1]}"
        for name in ("http_proxy", "https_proxy"):
            env[name] = env[name.upper()] = address
        env["no_proxy"] = env["NO_PROXY"] = "127.0.0.1,localhost"

        result = run_limited([point.program, *words], env=env, cwd=directory)

        proxy.setblocking(False)
        with pytest.raises(BlockingIOError):
            proxy.accept()

    assert result.returncode == code, (result.stdout, result.stderr)
    assert json.loads(result.stdout)["error"]["detail"] == detail
    assert server.paths() == []
    assert [start.version for start in log.starts()] == [
        prepared.points.published["A"].tag
    ]


# ---------------------------------------------------------------------------
# Projects below projects
# ---------------------------------------------------------------------------


def test_nested_projects(prepared: _Prepared, tmp_path: Path) -> None:
    """A tool calls ``ocx`` in the same project, in a second one and in the first again.

    The installed OCX is ``B`` and the first project names ``A``, so a marker left in a tool's
    environment would keep ``A`` running in the second project. ``ocx`` by name is the version
    that started the tool (design section 7), so the way back starts ``B`` and then ``A``.
    """
    published = prepared.points.published
    a, b = published["A"].tag, published["B"].tag
    case = Case(flag=None, variable=None, project="A", installed="B")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    env["PATH"] = f"{point.program.parent}{os.pathsep}{env['PATH']}"
    chain = tmp_path / "chain.py"
    chain.write_text(_CHAIN, encoding="utf-8")
    second = point.cwd.parent / "B"
    calls = [str(point.cwd), str(second), str(point.cwd)]

    args = prepared.probe(str(chain), prepared.tool, *calls)
    _run(point.program, args, env, point.cwd)

    lines = [
        [b, a],  # the command line typed, in the first project
        [a],  # same project
        [a, b],  # second project
        [b, a],  # first project again
    ]
    assert _starts(log) == ([version for line in lines for version in line], [])


# ---------------------------------------------------------------------------
# A version that cannot hand over
# ---------------------------------------------------------------------------


def _install_current(ocx: OcxRunner, image: OcxImage) -> tuple[Path, str]:
    """Publishes and selects the build under test; returns its ``current`` path and digest."""
    own = ocx.json("version")["version"]
    published = image.publish(own, program_files(ocx.binary))
    install_version(ocx, image.ref(own), select=True)
    write_record(Path(ocx.env["OCX_HOME"]), published.digest, published.leaf, own)
    home = Path(os.path.realpath(ocx.env["OCX_HOME"]))
    current = home / "symlinks" / registry_dir(image.namespace) / image.repository
    program = current / "current" / "content" / "bin" / EXECUTABLE
    return program, published.digest


def test_version_before_the_handover_exists(
    ocx: OcxRunner,
    tmp_path: Path,
    previous_ocx: Callable[[str | None], OcxRunner],
) -> None:
    """A release without the handover runs, and ``ocx`` below its tool starts it once more.

    The release passes the marker on; it names the release's file, so the installed OCX
    takes it as absent and reads the inherited variable again.
    """
    previous = previous_ocx(None).binary
    said = json.loads(
        _run(previous, ["--format", "json", "version"], ocx.env, tmp_path).stdout
    )["version"]
    tag = previous_release.pinned_tag()
    log = StartLog(tmp_path / "starts")
    chain = tmp_path / "chain.py"
    chain.write_text(_CHAIN, encoding="utf-8")
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        current, _ = _install_current(ocx, image)
        own = ocx.json("version")["version"]
        files = behind_starter(tmp_path / "starter", previous, version=said, log=log)
        published = image.publish(tag, files)
        install_version(ocx, image.ref(tag))
        write_record(Path(ocx.env["OCX_HOME"]), published.digest, published.leaf, said)
        tool = make_package(
            ocx, f"probe-{uuid4().hex[:8]}", "1.0.0", tmp_path, bins=["probe"]
        ).fq
        ocx.plain("package", "install", tool)

        env = {
            **ocx.env,
            **log.env,
            "PATH": f"{current.parent}{os.pathsep}{ocx.env['PATH']}",
            "OCX_CEILING_PATH": str(tmp_path),
        }
        below = [sys.executable, str(chain), tool, str(tmp_path)]
        args = ["--use-version", tag, "package", "exec", tool, "--", *below]
        _run(current, args, env, tmp_path)

    assert _starts(log) == ([own, said, own, said], [])


# ---------------------------------------------------------------------------
# Ways into OCX other than a command typed
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "entry", ["project-launcher", "package-launcher", "plugin", "shell-hook"]
)
def test_entry_points_with_variable(
    prepared: _Prepared, tmp_path: Path, entry: str
) -> None:
    """A launcher and a plugin run in the variable's version, with one handover.

    The shell hook stays the installed OCX and takes the project part of the variable's version.
    """
    published = prepared.points.published
    case = Case(flag=None, variable=None, project=None, installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    runner = prepared.runner(point)
    work = tmp_path / "work"
    work.mkdir()
    repo = f"{entry}-{uuid4().hex[:8]}"
    args: list[str] = []
    cwd = point.cwd
    match entry:
        case "project-launcher":
            tool = make_package(runner, repo, "1.0.0", work, bins=["hello"])
            project = point.home.parent / "projects" / "launched"
            project.mkdir()
            write_ocx_toml(project, f'[tools]\nhello = "{tool.fq}"\n')
            for command in ("lock", "pull"):
                _run(runner.binary, [command], runner.env, project)
            program = path_facing_bin(toolchain_home(project)) / trampoline_name(
                "hello"
            )
        case "package-launcher":
            program = install_entrypoint_package(runner, repo, work).launcher
        case "shell-hook":
            tool = make_package(runner, repo, "1.0.0", work, bins=["hello"])
            cwd = point.home.parent / "projects" / "prompted"
            cwd.mkdir()
            write_ocx_toml(cwd, f'activate = "env"\n\n[tools]\nhello = "{tool.fq}"\n')
            for command in ("lock", "pull"):
                _run(runner.binary, [command], runner.env, cwd)
            program = point.program
            args = ["--format", "json", "self", "activate", "--reconcile"]
            args += ["--shell=nushell"]
        case _:
            calls = tmp_path / "plugin-calls"
            write_stand_in(work, version=None, log=calls, name="ocx-probe")
            env["PATH"] = f"{work}{os.pathsep}{env['PATH']}"
            program, args = point.program, ["probe"]
    env["OCX_BINARY_PIN"] = str(point.program)
    env["OCX_USE_VERSION"] = published["B"].tag

    result = _run(program, args, env, cwd)

    assert _starts(log) == ([published["A"].tag, published["B"].tag], [])
    if entry == "shell-hook":
        applied = [entry["key"] for entry in json.loads(result.stdout)["sets"]]
        assert "PATH" in applied, result.stdout
    if entry == "plugin":
        assert [call["argv"] for call in recorded(calls)] == [[]]


# ---------------------------------------------------------------------------
# A version that cannot be started
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("how", "offline", "code", "slug"),
    [
        pytest.param("gone", False, 0, None, id="package-gone"),
        pytest.param(
            "gone", True, 81, "use_version_not_installed", id="package-gone-offline"
        ),
        pytest.param(
            "missing", False, 74, "use_version_start_failed", id="program-missing"
        ),
        pytest.param(
            "damaged", False, 74, "use_version_start_failed", id="program-damaged"
        ),
        pytest.param(
            "not_executable",
            False,
            74,
            "use_version_start_failed",
            id="program-not-executable",
        ),
    ],
)
def test_broken_version_is_one_error(
    prepared: _Prepared,
    tmp_path: Path,
    how: str,
    offline: bool,
    code: int,
    slug: str | None,
) -> None:
    """A package that is gone is downloaded again; any other damage is one error.

    No error starts a second OCX, the installed one included.
    """
    published = prepared.points.published
    case = Case(flag=None, variable=None, project=None, installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    reference = prepared.points.image.ref(published["B"].tag)
    program = install_version(prepared.runner(point), reference).resolve()
    if how == "gone":
        remove_package_tree(program.parents[2])
    else:
        break_program(program, how)
    env["OCX_USE_VERSION"] = published["B"].tag
    args = ["--offline"] if offline else []
    args += ["--format", "json", "version"]

    result = run_limited([point.program, *args], env=env, cwd=point.cwd)

    versions = [published["A"].tag]
    if code == 0:
        versions.append(published["B"].tag)
    assert (result.returncode, _starts(log)) == (code, (versions, [])), result.stderr
    document = json.loads(result.stdout)
    if code == 0:
        assert document["version"] == published["B"].tag
        assert program.is_file(), "the package was not installed again"
    else:
        assert document["error"]["detail"] == slug, document
        # What chose the version, and which one. `OCX_USE_VERSION=none` in the advice names neither.
        message = document["error"]["message"]
        assert "(chosen by OCX_USE_VERSION)" in message, message
        assert f"OCX {published['B'].tag}" in message, message
        assert len(result.stderr.splitlines()) == 1, result.stderr


# ---------------------------------------------------------------------------
# A new OCX setting itself up
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("variable", ["set", "absent"])
def test_self_update_inside_a_project(
    prepared: _Prepared, tmp_path: Path, variable: str
) -> None:
    """``ocx self update`` starts the new binary once, for ``self setup … --handoff``.

    The marker names that binary. Without it the inherited ``__OCX_INSTALLED``, as below
    ``ocx exec``, sends the word ``self`` back to the old one.
    """
    published = prepared.points.published
    old, new = published["A"].tag, published["B"].tag
    case = Case(flag=None, variable=None, project="B", installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    profile = tmp_path / "user"
    profile.mkdir()
    # The setup writes to the user's profiles and search path: keep it off this machine's.
    env |= {"HOME": str(profile), "USERPROFILE": str(profile), "OCX_NO_MODIFY_PATH": "1"}
    env["__OCX_INSTALLED"] = str(point.program)
    if variable == "set":
        env["OCX_USE_VERSION"] = new

    result = _run(point.program, ["--format", "json", "self", "update"], env, point.cwd)

    report = json.loads(result.stdout)
    assert (report["status"], report["to"]) == ("installed", new), report
    assert _starts(log) == ([old, new], [])
    handed = log.starts()[1]
    # The platform manifest that was just pulled, not the image index: the hand-off's existing contract.
    setup = ("self", "setup", f"{new}@{published['B'].leaf}", "--handoff")
    assert handed.words == setup
    named = handed.marker.split(" ", 4)[-1]
    assert named and Path(named).resolve() == handed.program, handed.marker


# ---------------------------------------------------------------------------
# The net: a loop that the marker cannot end
# ---------------------------------------------------------------------------

_LOOP_LIMIT = 50
"""Well above the 33 starts that the depth allows."""

_GATE = """\
import os, sys
with open(os.environ["_GATE_COUNT"], "ab") as count:
    count.write(b".")
    over = count.tell() > int(os.environ["_GATE_LIMIT"])
if over:
    sys.exit("the depth did not end the loop")
installed = os.environ["_GATE_INSTALLED"]
os.execv(installed, [installed, *sys.argv[1:]])
"""

_GATE_RS = r"""
use std::io::{Seek, Write};
use std::env::var;
fn main() {
    let path = var("_GATE_COUNT").expect("_GATE_COUNT");
    let mut count = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("count");
    count.write_all(b".").expect("count");
    let limit: u64 = var("_GATE_LIMIT").expect("_GATE_LIMIT").parse().expect("a number");
    if count.stream_position().expect("count") > limit {
        eprintln!("the depth did not end the loop");
        std::process::exit(3);
    }
    let status = std::process::Command::new(var("_GATE_INSTALLED").expect("_GATE_INSTALLED"))
        .args(std::env::args_os().skip(1))
        .status()
        .expect("start the installed ocx");
    std::process::exit(status.code().unwrap_or(1));
}
"""


def test_depth_ends_a_forced_loop(ocx: OcxRunner, tmp_path: Path) -> None:
    """A version that drops the marker and calls the installed OCX is ended with 78.

    The installed OCX starts 33 times: once typed and once below each of 32 handovers. A
    gate between the two ends the loop by count, should OCX not.
    """
    own = ocx.json("version")["version"]
    number = "0.8.3"
    log = StartLog(tmp_path / "starts")
    if sys.platform == "win32":
        gate = compile_native("loop-gate", _GATE_RS)
    else:
        gate = python_script(tmp_path / "gate", _GATE)
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        program, _ = write_stand_in(
            tmp_path / "loop", version=None, log=tmp_path / "calls", installed=gate
        )
        files = behind_starter(tmp_path / "starter", program, version=number, log=log)
        published = image.publish(number, files)
        install_version(ocx, image.ref(number))
        write_record(
            Path(ocx.env["OCX_HOME"]), published.digest, published.leaf, number
        )
        env = {
            **ocx.env,
            **log.env,
            "OCX_USE_VERSION": number,
            "OCX_CEILING_PATH": str(tmp_path),
            "_GATE_COUNT": str(tmp_path / "count"),
            "_GATE_LIMIT": str(_LOOP_LIMIT),
            "_GATE_INSTALLED": str(ocx.binary),
        }
        args = [ocx.binary, "--format", "json", "version"]
        result = run_limited(args, env=env, cwd=tmp_path)

    assert _starts(log) == ([own, number] * 32 + [own], [])
    assert result.returncode == 78, result.stderr
    assert json.loads(result.stdout)["error"]["detail"] == "use_version_loop"


# ---------------------------------------------------------------------------
# The marker
# ---------------------------------------------------------------------------

# Stands where the handover's marker points: it changes the lock, puts the second build in its
# own place and becomes it. So the two reads of the lock differ.
_SWAP = """\
import os, shutil, sys
program = os.path.realpath(sys.argv[0])
shutil.copyfile(os.environ["_SWAP_LOCK_NEXT"], os.environ["_SWAP_LOCK"])
os.chmod(os.path.dirname(program), 0o755)
shutil.copy(os.environ["_SWAP_PROGRAM"], program + ".next")
os.replace(program + ".next", program)
os.execv(program, [program, *sys.argv[1:]])
"""

_SWAP_RS = r"""
use std::env::{current_exe, var};
fn main() {
    std::fs::copy(var("_SWAP_LOCK_NEXT").expect("next"), var("_SWAP_LOCK").expect("lock")).expect("swap the lock");
    let me = current_exe().expect("own path");
    // A running program may be renamed on Windows, not overwritten.
    std::fs::rename(&me, me.with_extension("old")).expect("move aside");
    std::fs::copy(var("_SWAP_PROGRAM").expect("program"), &me).expect("put the build in place");
    let status = std::process::Command::new(&me)
        .args(std::env::args_os().skip(1))
        .status()
        .expect("start the build");
    std::process::exit(status.code().unwrap_or(1));
}
"""


@pytest.mark.parametrize("marker", ["written-by-the-handover", "set-by-hand"])
def test_marker_for_this_file_runs(
    ocx: OcxRunner, tmp_path: Path, second_build: SecondBuild, marker: str
) -> None:
    """A process that the marker names runs, whatever the lock says by now."""
    own = ocx.json("version")["version"]
    home = Path(ocx.env["OCX_HOME"])
    project = tmp_path / "project"
    log = StartLog(tmp_path / "starts")
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        current, digest = _install_current(ocx, image)
        if sys.platform == "win32":
            swap = compile_native("lock-swap", _SWAP_RS)
        else:
            swap = python_script(tmp_path / "swap", _SWAP)
        other = image.publish(SECOND_VERSION, program_files(swap))
        install_version(ocx, image.ref(SECOND_VERSION))
        write_record(home, other.digest, other.leaf, SECOND_VERSION)

        # The same key, locked to the other build now and to the installed one later.
        now = self_table("0.7", SECOND_VERSION, other.digest)
        write_project(ocx, project, use_version="0.7", lock_self=now)
        lock = project / "ocx.lock"
        later = tmp_path / "later.lock"
        later.write_text(
            lock.read_text(encoding="utf-8").replace(
                now, self_table("0.7", own, digest)
            ),
            encoding="utf-8",
        )
        assert later.read_text(encoding="utf-8") != lock.read_text(encoding="utf-8")

        env = {
            **ocx.env,
            **log.env,
            "OCX_CEILING_PATH": str(tmp_path),
            "_SWAP_LOCK": str(lock),
            "_SWAP_LOCK_NEXT": str(later),
            "_SWAP_PROGRAM": str(second_build.program),
        }
        args = ["--format", "json", "version"]
        if marker == "set-by-hand":
            env["__OCX_HANDOVER"] = f"1 {own} locked - {current.resolve()}"
            result = _run(current, args, env, project)
            assert _starts(log) == ([own], [])
            assert json.loads(result.stdout)["version"] == own
            # The control: without the marker the same line starts the locked build.
            del env["__OCX_HANDOVER"]
            log.path.unlink()

        result = _run(current, args, env, project)

    assert _starts(log) == ([own, SECOND_VERSION], [])
    assert json.loads(result.stdout)["version"] == SECOND_VERSION


@pytest.mark.parametrize(
    "marker",
    ["2 0.9.0 call - /opt/ocx/bin/ocx", "not a marker"],
    ids=["later-format", "no-format"],
)
def test_unknown_marker_format_runs(
    prepared: _Prepared, tmp_path: Path, marker: str
) -> None:
    """A marker that cannot be read means: do not hand over."""
    published = prepared.points.published
    case = Case(flag=None, variable="B", project=None, installed="A")
    point, env, log = prepared.start_point(case, tmp_path / "case")
    args = ["--format", "json", "version"]

    result = _run(point.program, args, {**env, "__OCX_HANDOVER": marker}, point.cwd)

    assert _starts(log) == ([published["A"].tag], [])
    assert json.loads(result.stdout)["version"] == published["A"].tag
    # The control: without the marker the variable's build is started.
    log.path.unlink()
    _run(point.program, args, env, point.cwd)
    assert _starts(log) == ([published["A"].tag, published["B"].tag], [])
