# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""What comes back: a command line answers as if the chosen OCX had been started directly.

Each line runs once through the installed build, which has to hand over, and once by starting the
newer build's own file. Both runs get a fresh copy of one prepared home and project at the same path,
so no path is rewritten. Only the note line of a handover is taken out, by exact match. On disk the
value of ``stamped_at`` and the names of the lock files, which come from inodes, are not compared.

The note stands exactly once at every exit code 64 that the started OCX itself gives as text, the
help of a bare group included, and nowhere else. ``self`` and ``launcher`` are never handed over.
"""

from __future__ import annotations

import contextlib
import dataclasses
import json
import os
import re
import shlex
import sys
import time
from collections.abc import Iterator, Mapping, Sequence
from pathlib import Path

import pytest

from src.cache_fixtures import DAY, write_entry
from src.helpers import walk_dirs_no_links
from src.launcher_fixtures import python_script
from src.runner import OcxRunner
from src.use_version import (
    SECOND_VERSION,
    Case,
    SecondBuild,
    StartingPoints,
    StartLog,
    ocx_image,
    prepare_starting_points,
    program_files,
    run_limited,
)

pytestmark = [pytest.mark.command("version"), pytest.mark.requires_testing_build]

_PACKAGE = "localhost:1/none:1"
_REPOSITORY = "localhost:1/none"
_DIGEST = f"{_REPOSITORY}@sha256:{'0' * 64}"
_HINT = "help: write --use-version directly after ocx\n"

# One valid call for each command of the second build, as the words after the command. Every call runs
# offline, so a command that needs a registry or a forge fails in its known way.
_VALID_CALLS = {
    "about": "",
    "add": _PACKAGE,
    "cache": "",
    "cache prune": "--dry-run",
    "clean": "",
    "config": "",
    "config history": "",
    "config history undo": "",
    "config push": f"--identifier {_PACKAGE} missing",
    "config setup": f"--managed-config {_PACKAGE} --dry-run",
    "config test": "--legacy missing",
    "config update": "--check",
    "config upgrade": "--check",
    "config why": "nothing",
    "direnv": "",
    "direnv export": "",
    "direnv init": "",
    "env": "",
    "exec": "-- true",
    "export": "--output exported",
    "import": "missing",
    "index": "",
    "index catalog": "",
    "index list": _REPOSITORY,
    "index regenerate": "localhost:1",
    "index sign": "--registry localhost:1 --key missing missing",
    "index sync": "--dry-run localhost:1",
    "index update": _REPOSITORY,
    "init": "",
    "inspect": "",
    "launcher": "",
    "launcher exec": "/missing -- true",
    "launcher shim": f"{_DIGEST} -- true",
    "lock": "--check",
    "login": "--password-stdin --username u localhost:1",
    "logout": "localhost:1",
    "package": "",
    "package announce": f"--tags 1 {_PACKAGE}",
    "package attest": f"--predicate missing --type slsaprovenance {_PACKAGE}",
    "package cascade": "",
    "package cascade check": _REPOSITORY,
    "package cascade repair": f"--dry-run {_REPOSITORY}",
    "package claim": f"--repository oci://{_REPOSITORY} {_REPOSITORY}",
    "package copy": f"{_PACKAGE} --to localhost:1/other",
    "package create": "missing",
    "package deps": _PACKAGE,
    "package description": "",
    "package description pull": _REPOSITORY,
    "package description push": _REPOSITORY,
    "package deselect": _PACKAGE,
    "package env": _PACKAGE,
    "package exec": f"{_PACKAGE} -- true",
    "package export": f"--output exported {_PACKAGE}",
    "package import": "missing",
    "package inspect": _PACKAGE,
    "package install": _PACKAGE,
    "package prune": f"--dry-run {_REPOSITORY} 1",
    "package pull": _PACKAGE,
    "package push": f"--identifier {_PACKAGE} --platform linux/amd64 missing.tar.zst",
    "package receipt": "missing",
    "package sbom": _PACKAGE,
    "package select": _PACKAGE,
    "package sign": f"--key missing {_PACKAGE}",
    "package test": f"--identifier {_PACKAGE} missing.tar.zst -- true",
    "package uninstall": _PACKAGE,
    "package vendor": f"--output vendored {_PACKAGE}",
    "package verify": f"--key missing {_PACKAGE}",
    "package which": _PACKAGE,
    "patch": "",
    "patch freeze": "",
    "patch push": f"--identifier {_PACKAGE} missing",
    "patch sync": "",
    "patch test": f"--legacy --base {_PACKAGE} missing",
    "patch why": _PACKAGE,
    "pull": "--dry-run",
    "remove": "nothing",
    "run": "one two",
    "self": "",
    "self activate": "--shell=bash",
    "self setup": "--dry-run",
    "self update": "--check",
    "shell": "",
    "shell allow": "",
    "shell completion": "--shell bash",
    "shell revoke": "",
    "shell state": "",
    "status": "",
    "successor": "one two",
    "update": "--check",
    "upgrade": "--check",
    "vendor": "--output vendored",
    "version": "",
}
_STDIN = {"login": "password"}
# The project does not choose for these words.
_INSTALLED_WORDS = ("launcher", "self")
# The two commands of the second build that print their words, unknown options included.
_ECHOING = ("run", "successor")
# The second build has a root switch and a root option with a value that the installed one lacks.
_ADDED_ROOT_OPTIONS = {
    "root switch": ["--successor-switch", "successor"],
    "root option with a value": ["--successor-value=x", "successor"],
}


@dataclasses.dataclass(frozen=True, slots=True)
class World:
    """The prepared state of this module; every run works on a copy."""

    points: StartingPoints
    version: str
    """What the installed build reports."""
    programs: Mapping[str, Path]
    """``A`` and ``B`` to their program in the store, below the home."""


@dataclasses.dataclass(frozen=True, slots=True)
class Outcome:
    code: int
    out: str
    err: str
    starts: list[tuple[Path, str, str | None]]
    """File, version and marker state of every start of OCX."""


@dataclasses.dataclass(frozen=True, slots=True)
class Fresh:
    """One copy of the prepared home and projects."""

    work: Path
    env: dict[str, str]
    cwd: Path
    installed: Path
    """The installed OCX as it is started, through ``current``."""
    installed_file: Path
    chosen_file: Path
    log: StartLog
    before: dict[str, tuple[object, ...]]

    def run(
        self, program: Path, args: Sequence[str], stdin: str | None = None
    ) -> Outcome:
        result = run_limited([program, *args], env=self.env, cwd=self.cwd, stdin=stdin)
        starts = [
            (start.program, start.version, start.state) for start in self.log.starts()
        ]
        self.log.path.unlink(missing_ok=True)
        return Outcome(result.returncode, result.stdout, result.stderr, starts)

    def changes(self) -> dict[str, object]:
        """Every path that is new, gone or written since the copy was made, with what it holds now."""
        after = _tree(self.work)
        changes: dict[str, object] = {}
        locks = []
        for name in sorted(self.before.keys() | after.keys()):
            if self.before.get(name) == after.get(name):
                continue
            content = _content(self.work / name) if name in after else "gone"
            # A lock file is named after the inode of what it guards, which differs from copy to copy:
            # the lock files count, their names and the directories that hold them do not.
            if name.startswith("home/locks/"):
                if content != "directory":
                    locks.append(content)
            else:
                changes[name] = content
        return {**changes, "lock files": locks}


def _tree(root: Path) -> dict[str, tuple[object, ...]]:
    """What is below ``root``, links not followed; a written or replaced file gets another entry."""
    entries: dict[str, tuple[object, ...]] = {}
    for directory in walk_dirs_no_links(root):
        for entry in os.scandir(directory):
            name = Path(entry.path).relative_to(root).as_posix()
            if entry.is_symlink() or entry.is_junction():
                entries[name] = ("link", os.readlink(entry.path))
            elif entry.is_dir():
                entries[name] = ("directory",)
            else:
                info = os.stat(entry.path)
                entries[name] = (
                    "file",
                    info.st_ino,
                    info.st_size,
                    info.st_mtime_ns,
                    info.st_mode,
                )
    return entries


def _content(path: Path) -> object:
    if path.is_symlink() or path.is_junction():
        return ("link", os.readlink(path))
    if path.is_dir():
        return "directory"
    data = path.read_bytes()
    if path.name == "consent.json":
        # When the consent was given: the one time of day in what these runs write.
        data = re.sub(rb'"stamped_at": "[^"]*"', b'"stamped_at": "a time"', data)
    return (path.stat().st_mode, data)


@contextlib.contextmanager
def _fresh(world: World, tmp_path: Path, *, project: str = "B") -> Iterator[Fresh]:
    """A copy at ``tmp_path/work``, moved aside afterwards so that the next one gets the same path."""
    work = tmp_path / "work"
    point = world.points.case(Case(None, None, project, "A"), work)
    log = StartLog(tmp_path / "starts")
    user = work / "user"
    user.mkdir()
    env = {
        **point.env,
        **log.env,
        # Login data, shell files and the shell that `ocx shell` starts stay inside the copy.
        "HOME": str(user),
        "USERPROFILE": str(user),
        "DOCKER_CONFIG": str(user / "docker"),
        "SHELL": "/bin/sh",
    }
    real = Path(os.path.realpath(work))
    try:
        yield Fresh(
            work=real,
            env=env,
            cwd=point.cwd,
            installed=point.program,
            installed_file=real / "home" / world.programs["A"],
            chosen_file=real / "home" / world.programs["B"],
            log=log,
            before=_tree(real),
        )
    finally:
        aside = tmp_path / f"used-{len(list(tmp_path.glob('used-*')))}"
        deadline = time.monotonic() + 5
        while work.exists():
            try:
                work.rename(aside)
            except PermissionError:
                # On Windows a process that ended a moment ago can still hold its files.
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.05)


@dataclasses.dataclass(frozen=True, slots=True)
class Call:
    args: list[str]
    stdin: str | None = None
    tool: bool = False
    """The exit code is that of a tool which OCX started, not an answer of OCX."""


def _note(world: World, fresh: Fresh) -> str:
    lock = fresh.work / "projects" / "B" / "ocx.lock"
    return f"note: OCX {SECOND_VERSION} runs here because of {lock}; the installed OCX is {world.version}\n"


def _both_ways(world: World, tmp_path: Path, calls: Sequence[Call]) -> list[Outcome]:
    """Runs ``calls`` through the installed OCX and directly, asserts they answer alike; the direct outcomes."""
    with _fresh(world, tmp_path) as fresh:
        handed = [fresh.run(fresh.installed, call.args, call.stdin) for call in calls]
        handed_changes = fresh.changes()
    with _fresh(world, tmp_path) as fresh:
        direct = [fresh.run(fresh.chosen_file, call.args, call.stdin) for call in calls]
        direct_changes = fresh.changes()
    note = _note(world, fresh)
    handover = [
        (fresh.installed_file, world.version, None),
        (fresh.chosen_file, SECOND_VERSION, "locked"),
    ]
    for call, ours, theirs in zip(calls, handed, direct, strict=True):
        ran = shlex.join(["ocx", *call.args])
        # The direct start says whether OCX answered with a usage error as text.
        notes = int(theirs.code == 64 and "json" not in call.args and not call.tool)
        err = ours.err.replace(note, "", notes)
        assert (ours.code, ours.out, err) == (theirs.code, theirs.out, theirs.err), ran
        assert ours.err.splitlines(keepends=True).count(note) == notes, (
            f"{ran}: {ours.err!r}"
        )
        assert ours.starts == handover, (
            f"{ran}: the installed OCX did not hand over once"
        )
        assert theirs.starts == [(fresh.chosen_file, SECOND_VERSION, None)], ran
    assert handed_changes == direct_changes, [
        shlex.join(["ocx", *call.args]) for call in calls
    ]
    return direct


@pytest.fixture(scope="module")
def world(
    ocx_binary: Path,
    registry: str,
    second_build: SecondBuild,
    tmp_path_factory: pytest.TempPathFactory,
) -> Iterator[World]:
    work = tmp_path_factory.mktemp("result")
    ocx = OcxRunner(ocx_binary, work / "setup-home", registry)
    version = run_limited(
        [ocx_binary, "--offline", "version"], env=ocx.env, cwd=work
    ).stdout.strip()
    builds = {
        "A": (version, program_files(ocx_binary), version),
        "B": (SECOND_VERSION, program_files(second_build.program), SECOND_VERSION),
    }
    with ocx_image(ocx, work / "image") as image:
        points = prepare_starting_points(work / "template", ocx, image, builds)
        programs = {}
        for name in builds:
            probe = points.case(Case(None, None, None, name), work / f"probe-{name}")
            programs[name] = probe.program.resolve().relative_to(probe.home.resolve())
        yield World(points, version, programs)


@pytest.fixture(scope="module")
def commands(
    second_build: SecondBuild, tmp_path_factory: pytest.TempPathFactory
) -> None:
    """Fails every case of the table while the table and the second build's ``cli.json`` differ."""
    env = dict(os.environ)
    exported = run_limited(
        [second_build.schema, "cli"], env=env, cwd=tmp_path_factory.mktemp("cli")
    )
    assert exported.returncode == 0, exported.stderr
    paths = set()
    pending = [json.loads(exported.stdout)["root"]]
    while pending:
        command = pending.pop()
        pending.extend(command["commands"])
        paths.update(" ".join(child["path"]) for child in command["commands"])
    assert sorted(_VALID_CALLS) == sorted(paths), (
        "each command of the second build needs one row, and no other"
    )


def _calls_of(command: str) -> list[list[str]]:
    """Its help, one unknown option and one valid call."""
    words = ["--offline", *command.split()]
    return [
        [*words, "--help"],
        [*words, "--no-such-option"],
        [*words, *_VALID_CALLS[command].split()],
    ]


def _first_word(command: str) -> str:
    return command.split()[0]


@pytest.mark.parametrize(
    "command",
    [
        command
        for command in _VALID_CALLS
        if _first_word(command) not in _INSTALLED_WORDS
    ],
)
def test_result_equals_a_direct_start(
    world: World, commands: None, tmp_path: Path, command: str
) -> None:
    echoes = command in _ECHOING
    help_call, unknown, valid = _calls_of(command)
    direct = _both_ways(
        world,
        tmp_path,
        [Call(help_call), Call(unknown), Call(valid, stdin=_STDIN.get(command))],
    )
    # What makes the three calls what the table says they are.
    assert (direct[0].code, direct[1].code) == (0, 0 if echoes else 64), command
    assert "For more information, try '--help'." not in direct[2].err, (
        f"{command}: the valid call is not valid"
    )


def test_cache_prune_runs_in_the_chosen_version(world: World, tmp_path: Path) -> None:
    """A prune that removes something: the same report and the same entries left as by a direct start."""
    now = time.time()

    def prune(*, direct: bool) -> tuple[Outcome, list[bool]]:
        with _fresh(world, tmp_path) as fresh:
            cache = fresh.work / "cache"
            old, used = write_entry(cache, "old", 100, 40), write_entry(cache, "used", 100, 1)
            # One time for both runs, because the report prints it.
            os.utime(old / "data", (now - 40 * DAY, now - 40 * DAY))
            words = ["--format", "json", "--cache-dir", str(cache), "cache", "prune", "--max-age", "30 days"]
            outcome = fresh.run(fresh.chosen_file if direct else fresh.installed, words)
            handover = [(fresh.installed_file, world.version, None), (fresh.chosen_file, SECOND_VERSION, "locked")]
            assert outcome.starts == ([(fresh.chosen_file, SECOND_VERSION, None)] if direct else handover)
            return outcome, [old.exists(), used.exists()]

    ours, left = prune(direct=False)
    theirs, wanted = prune(direct=True)

    assert (ours.code, ours.out, ours.err) == (theirs.code, theirs.out, theirs.err) and ours.code == 0
    assert left == wanted == [False, True], ours.out


@pytest.mark.parametrize("args", _ADDED_ROOT_OPTIONS.values(), ids=_ADDED_ROOT_OPTIONS)
def test_added_root_options_answer_as_a_direct_start(
    world: World, tmp_path: Path, args: list[str]
) -> None:
    (direct,) = _both_ways(world, tmp_path, [Call(["--offline", *args])])

    assert direct.code == 0, direct.err


@pytest.mark.parametrize(
    "command",
    [command for command in _VALID_CALLS if _first_word(command) in _INSTALLED_WORDS],
)
def test_words_of_the_installed_ocx_are_not_handed_over(
    world: World, commands: None, tmp_path: Path, command: str
) -> None:
    """``self`` belongs to the installed OCX, and ``launcher`` stays in the one that was started."""
    with _fresh(world, tmp_path) as fresh:
        for args in _calls_of(command):
            outcome = fresh.run(fresh.installed, args)
            ran = shlex.join(["ocx", *args])

            assert outcome.starts == [(fresh.installed_file, world.version, None)], ran
            assert "runs here because of" not in outcome.err, ran


@pytest.mark.parametrize(
    "args",
    [
        ["frobnicate"],
        ["package", "frobnicate"],
        ["--color", "sometimes", "about"],
    ],
    ids=["unknown command", "unknown subcommand", "unknown value of a known option"],
)
def test_unknown_words_reach_the_started_version(
    world: World, tmp_path: Path, args: list[str]
) -> None:
    (direct,) = _both_ways(world, tmp_path, [Call(["--offline", *args])])

    assert direct.code == 64, direct.err


@pytest.mark.parametrize(
    "older", ["removed command", "renamed option", "older form of an option"]
)
def test_older_spellings_reach_the_started_version(
    world: World, tmp_path: Path, older: str
) -> None:
    call = {
        "removed command": Call(["run", "-x", "word"]),
        "renamed option": Call(
            [
                "login",
                "--verify",
                "--username",
                "u",
                "--password-stdin",
                "--allow-insecure-store",
            ]
            + [world.points.image.registry],
            stdin="password",
        ),
        "older form of an option": Call(["index", "catalog", "--tags"]),
    }[older]

    (direct,) = _both_ways(
        world,
        tmp_path,
        [dataclasses.replace(call, args=["--offline", *call.args])],
    )

    assert direct.code == 0, direct.err


@pytest.mark.parametrize(
    "args",
    [
        [],
        ["--help"],
        ["help", "successor"],
        ["--version"],
        ["version"],
        ["shell", "completion", "--shell", "bash"],
        ["foo", "one", "--two"],
    ],
    ids=[
        "alone",
        "--help",
        "help of a command",
        "--version",
        "version",
        "completion",
        "plugin",
    ],
)
def test_informational_calls(world: World, tmp_path: Path, args: list[str]) -> None:
    # The plugin says which OCX found it and what it was given.
    plugins = tmp_path / "plugins"
    plugins.mkdir()
    if sys.platform == "win32":
        (plugins / "ocx-foo.cmd").write_text(
            "@echo %OCX_BINARY_PIN% %*\n", encoding="utf-8"
        )
    else:
        source = (
            "import os, sys\nprint(os.environ['OCX_BINARY_PIN'])\nprint(sys.argv[1:])\n"
        )
        python_script(plugins / "ocx-foo", source)
    # The points carry the PATH of this process.
    env = {
        **world.points.env,
        "PATH": f"{plugins}{os.pathsep}{world.points.env['PATH']}",
    }
    with_plugin = dataclasses.replace(
        world, points=dataclasses.replace(world.points, env=env)
    )

    (direct,) = _both_ways(with_plugin, tmp_path, [Call(args)])

    if args:
        assert direct.code == 0, direct.err
    if args[:1] == ["foo"]:
        chosen = (
            Path(os.path.realpath(tmp_path)) / "work" / "home" / world.programs["B"]
        )
        # The batch file prints one line, its arguments as typed.
        said = (
            f"{chosen} one --two\r\n"
            if sys.platform == "win32"
            else f"{chosen}\n['one', '--two']\n"
        )
        assert direct.out == said


def test_json_usage_error_is_the_started_versions(world: World, tmp_path: Path) -> None:
    args = [
        "--offline",
        "--format",
        "json",
        "--successor-switch",
        "about",
        "--no-such-option",
    ]

    (direct,) = _both_ways(world, tmp_path, [Call(args)])

    assert direct.code == 64, direct.err
    assert isinstance(json.loads(direct.out), dict), direct.out


def test_usage_error_names_both_versions(world: World, tmp_path: Path) -> None:
    """One line on stderr, for text only, and never for what a tool reports."""
    text = ["--offline", "about", "--no-such-option"]
    document = ["--offline", "--format", "json", "about", "--no-such-option"]
    tool = ["--offline", "exec", "--", sys.executable, "-c", "raise SystemExit(64)"]

    direct = _both_ways(
        world,
        tmp_path,
        [Call(text), Call(document), Call(tool, tool=True)],
    )

    assert [outcome.code for outcome in direct] == [64, 64, 64]
    for outcome in direct:
        assert "runs here because of" not in outcome.out + outcome.err


@pytest.mark.parametrize("source", ["--use-version", "OCX_USE_VERSION"])
def test_usage_error_names_the_option_or_variable_that_chose(
    world: World, tmp_path: Path, source: str
) -> None:
    """Outside a project: the option or the variable is the reason."""
    args = ["--offline", "about", "--no-such-option"]
    with _fresh(world, tmp_path, project="none") as fresh:
        if source == "OCX_USE_VERSION":
            fresh.env[source] = SECOND_VERSION
        else:
            args = [source, SECOND_VERSION, *args]
        outcome = fresh.run(fresh.installed, args)

        assert outcome.starts == [
            (fresh.installed_file, world.version, None),
            (fresh.chosen_file, SECOND_VERSION, "call"),
        ]
    assert outcome.code == 64, outcome.err
    notes = [line for line in outcome.err.splitlines() if line.startswith("note: ")]
    assert len(notes) == 1, outcome.err
    assert notes[0].startswith(f"note: OCX {SECOND_VERSION} runs here because of ")
    assert notes[0].endswith(f"; the installed OCX is {world.version}"), notes[0]
    assert source in notes[0], notes[0]


@pytest.mark.parametrize(
    ("words", "state"),
    [(["self"], "installed"), (["--use-version", "none", "about"], "call")],
    ids=["self", "none"],
)
def test_usage_error_of_the_installed_ocx_has_no_note(
    world: World, tmp_path: Path, words: list[str], state: str
) -> None:
    """A tool below the started version asks for the installed OCX, which answers and adds nothing."""
    call = (
        "import os, subprocess; "
        f"words = {[*words, '--no-such-option']!r}; "
        "raise SystemExit(subprocess.run([os.environ['OCX_BINARY_PIN'], *words]).returncode)"
    )
    with _fresh(world, tmp_path) as fresh:
        outcome = fresh.run(
            fresh.installed,
            ["--offline", "exec", "--", sys.executable, "-c", call],
        )

        assert outcome.starts == [
            (fresh.installed_file, world.version, None),
            (fresh.chosen_file, SECOND_VERSION, "locked"),
            (fresh.chosen_file, SECOND_VERSION, None),
            (fresh.installed_file, world.version, state),
        ]
        assert outcome.code == 64, outcome.err
        assert "runs here because of" not in outcome.err


@pytest.mark.parametrize(
    "written",
    [["--use-version", SECOND_VERSION], [f"--use-version={SECOND_VERSION}"]],
    ids=["apart", "joined"],
)
def test_use_version_after_the_command_gets_a_hint(
    world: World, tmp_path: Path, written: list[str]
) -> None:
    """The installed OCX reports this error itself, outside any project that names a version."""
    with _fresh(world, tmp_path, project="none") as fresh:
        outcome = fresh.run(fresh.installed, ["--offline", "about", *written])

        assert outcome.starts == [(fresh.installed_file, world.version, None)]
        assert (outcome.code, outcome.out) == (64, ""), outcome.err
        assert outcome.err.splitlines(keepends=True).count(_HINT) == 1, outcome.err
